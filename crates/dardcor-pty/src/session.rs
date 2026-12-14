/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use parking_lot::Mutex;
use portable_pty::{
    native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize as NativePtySize,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
}

impl Default for PtySize {
    fn default() -> Self {
        Self { cols: 80, rows: 24 }
    }
}

impl From<PtySize> for NativePtySize {
    fn from(size: PtySize) -> Self {
        NativePtySize {
            rows: size.rows,
            cols: size.cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnConfig {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: HashMap<String, String>,
    pub size: PtySize,
}

impl SpawnConfig {
    pub fn default_shell(cwd: PathBuf) -> Self {
        let (program, args) = if cfg!(target_os = "windows") {
            let shell = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string());
            (shell, vec!["/Q".to_string()])
        } else {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
            (shell, vec![])
        };
        Self {
            program,
            args,
            cwd,
            env: HashMap::new(),
            size: PtySize::default(),
        }
    }
}

pub struct PtyRingBuffer {
    buffer: VecDeque<u8>,
    capacity: usize,
}

impl PtyRingBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            buffer: VecDeque::with_capacity(capacity.min(1024 * 1024)),
            capacity,
        }
    }

    pub fn write(&mut self, data: &[u8]) {
        if self.capacity == 0 {
            return;
        }
        if data.len() >= self.capacity {
            self.buffer.clear();
            self.buffer
                .extend(data[data.len() - self.capacity..].iter().copied());
            return;
        }
        let overflow = self
            .buffer
            .len()
            .saturating_add(data.len())
            .saturating_sub(self.capacity);
        if overflow >= self.buffer.len() {
            self.buffer.clear();
        } else {
            self.buffer.drain(..overflow);
        }
        self.buffer.extend(data.iter().copied());
    }

    pub fn read_all(&self) -> Vec<u8> {
        self.buffer.iter().copied().collect()
    }

    /// Returns the newest `max` bytes without copying the whole scrollback.
    pub fn read_tail(&self, max: usize) -> Vec<u8> {
        let skip = self.buffer.len().saturating_sub(max);
        self.buffer.iter().skip(skip).copied().collect()
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn clear(&mut self) {
        self.buffer.clear();
    }
}

/// Builds host-terminal replies for the control sequences emitted by ConPTY and
/// full-screen programs (device status report and device attributes).
fn terminal_query_reply(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reply = Vec::new();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == 0x1b && bytes[index + 1] == b'[' {
            let mut end = index + 2;
            while end < bytes.len() && !(0x40..=0x7e).contains(&bytes[end]) {
                end += 1;
            }
            if end >= bytes.len() {
                break;
            }
            match bytes[end] {
                b'n' if &bytes[index + 2..end] == b"6" => {
                    reply.extend_from_slice(b"\x1b[1;1R");
                }
                b'c' => reply.extend_from_slice(b"\x1b[?1;2c"),
                _ => {}
            }
            index = end + 1;
        } else {
            index += 1;
        }
    }
    if reply.is_empty() {
        None
    } else {
        Some(reply)
    }
}

pub struct TerminalSession {
    pub id: String,
    pub size: Mutex<PtySize>,
    pub buffer: Arc<Mutex<PtyRingBuffer>>,
    pub is_active: Arc<Mutex<bool>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Arc<Mutex<Option<Box<dyn Write + Send>>>>,
    output_tx: broadcast::Sender<Vec<u8>>,
    pid_val: Mutex<Option<u32>>,
    exit_status: Arc<Mutex<Option<i32>>>,
    killer: Mutex<Option<Box<dyn ChildKiller + Send + Sync>>>,
}

impl TerminalSession {
    pub fn new(id: &str, initial_size: PtySize, buffer_capacity: usize) -> Self {
        let (output_tx, _) = broadcast::channel(256);
        Self {
            id: id.to_string(),
            size: Mutex::new(initial_size),
            buffer: Arc::new(Mutex::new(PtyRingBuffer::new(buffer_capacity))),
            is_active: Arc::new(Mutex::new(true)),
            master: Mutex::new(None),
            writer: Arc::new(Mutex::new(None)),
            output_tx,
            pid_val: Mutex::new(None),
            exit_status: Arc::new(Mutex::new(None)),
            killer: Mutex::new(None),
        }
    }

    pub async fn spawn(
        id: &str,
        config: SpawnConfig,
        buffer_capacity: usize,
    ) -> std::io::Result<Arc<Self>> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(config.size.into())
            .map_err(|e| std::io::Error::other(format!("Cannot open pseudo-terminal: {e}")))?;

        let mut command = CommandBuilder::new(&config.program);
        for arg in &config.args {
            command.arg(arg);
        }
        command.cwd(&config.cwd);
        for (key, value) in &config.env {
            command.env(key, value);
        }
        if let Some(term) = std::env::var_os("TERM") {
            command.env("TERM", term);
        } else {
            command.env("TERM", "xterm-256color");
        }

        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|e| std::io::Error::other(format!("Cannot spawn terminal process: {e}")))?;
        drop(pair.slave);

        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| std::io::Error::other(format!("Cannot read pseudo-terminal: {e}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| std::io::Error::other(format!("Cannot write pseudo-terminal: {e}")))?;

        let session = Arc::new(Self::new(id, config.size, buffer_capacity));
        *session.pid_val.lock() = child.process_id();
        *session.killer.lock() = Some(child.clone_killer());
        *session.master.lock() = Some(pair.master);
        {
            let mut writer_guard = session.writer.lock();
            *writer_guard = Some(writer);
        }

        let reader_buffer = session.buffer.clone();
        let reader_tx = session.output_tx.clone();
        let reply_writer = session.writer.clone();
        std::thread::Builder::new()
            .name(format!("pty-read-{id}"))
            .spawn(move || {
                let mut reader = reader;
                let mut chunk = [0u8; 8192];
                let mut tail: Vec<u8> = Vec::with_capacity(16);
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let slice = &chunk[..n];
                            reader_buffer.lock().write(slice);
                            let _ = reader_tx.send(slice.to_vec());
                            // ConPTY and full-screen programs query the host terminal for
                            // cursor/device status. An unanswered DSR stalls the shell,
                            // so reply like a real terminal would.
                            let mut combined = tail.clone();
                            combined.extend_from_slice(slice);
                            if let Some(reply) = terminal_query_reply(&combined) {
                                if let Some(writer) = reply_writer.lock().as_mut() {
                                    let _ = writer.write_all(&reply);
                                    let _ = writer.flush();
                                }
                                // The query was answered; do not replay it on the next read.
                                tail.clear();
                            } else {
                                let keep = combined.len().min(16);
                                tail.clear();
                                tail.extend_from_slice(&combined[combined.len() - keep..]);
                            }
                        }
                    }
                }
            })?;

        let active_flag = session.is_active.clone();
        let exit_flag = session.exit_status.clone();
        let wait_id = id.to_string();
        std::thread::Builder::new()
            .name(format!("pty-wait-{wait_id}"))
            .spawn(move || {
                if let Ok(status) = child.wait() {
                    *exit_flag.lock() = Some(status.exit_code() as i32);
                }
                *active_flag.lock() = false;
            })?;

        Ok(session)
    }

    pub fn pid(&self) -> Option<u32> {
        *self.pid_val.lock()
    }

    pub fn exit_code(&self) -> Option<i32> {
        *self.exit_status.lock()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Vec<u8>> {
        self.output_tx.subscribe()
    }

    /// Writes raw keyboard/terminal input to the pseudo-terminal.
    pub async fn write_input(&self, data: &[u8]) -> std::io::Result<()> {
        let mut guard = self.writer.lock();
        if let Some(writer) = guard.as_mut() {
            writer.write_all(data)?;
            writer.flush()?;
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "Terminal stdin is not attached",
            ))
        }
    }

    /// Resizes both the pseudo-terminal and the tracked cell grid.
    pub fn resize(&self, new_size: PtySize) {
        {
            let mut size = self.size.lock();
            *size = new_size;
        }
        if let Some(master) = self.master.lock().as_ref() {
            let _ = master.resize(new_size.into());
        }
    }

    pub fn write_output(&self, data: &[u8]) {
        let mut buf = self.buffer.lock();
        buf.write(data);
        let _ = self.output_tx.send(data.to_vec());
    }

    pub fn read_output(&self) -> Vec<u8> {
        let buf = self.buffer.lock();
        buf.read_all()
    }

    /// Returns the newest `max` bytes of scrollback for the terminal viewport.
    pub fn read_output_tail(&self, max: usize) -> Vec<u8> {
        let buf = self.buffer.lock();
        buf.read_tail(max)
    }

    pub fn terminate(&self) {
        let mut active = self.is_active.lock();
        *active = false;
        drop(active);
        if let Some(killer) = self.killer.lock().as_mut() {
            let _ = killer.kill();
        }
    }

    pub fn is_running(&self) -> bool {
        *self.is_active.lock()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_keeps_newest_bytes_and_tail_views() {
        let mut buffer = PtyRingBuffer::new(6);
        buffer.write(b"abcdefgh");
        assert_eq!(buffer.read_all(), b"cdefgh");
        assert_eq!(buffer.read_tail(3), b"fgh");
        assert_eq!(buffer.read_tail(100), b"cdefgh");
        assert_eq!(buffer.len(), 6);

        buffer.write(b"ij");
        assert_eq!(buffer.read_tail(4), b"ghij");
        assert_eq!(buffer.read_tail(0), b"");
        assert!(!buffer.is_empty());
        buffer.clear();
        assert!(buffer.is_empty());
    }

    #[test]
    fn answers_console_device_queries() {
        assert_eq!(
            terminal_query_reply(b"\x1b[6n"),
            Some(b"\x1b[1;1R".to_vec())
        );
        assert_eq!(
            terminal_query_reply(b"\x1b[c"),
            Some(b"\x1b[?1;2c".to_vec())
        );
        assert_eq!(
            terminal_query_reply(b"text\x1b[6ntext\x1b[c"),
            Some(b"\x1b[1;1R\x1b[?1;2c".to_vec())
        );
        assert_eq!(terminal_query_reply(b"plain output"), None);
        assert_eq!(terminal_query_reply(b"\x1b[6"), None);
    }
}
