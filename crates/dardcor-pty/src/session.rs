/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStdin, Command};
use tokio::sync::{broadcast, Mutex as AsyncMutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
}

impl Default for PtySize {
    fn default() -> Self {
        Self { cols: 80, rows: 24 }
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
            ("cmd.exe".to_string(), vec!["/Q".to_string()])
        } else {
            ("/bin/sh".to_string(), vec![])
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
            buffer: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    pub fn write(&mut self, data: &[u8]) {
        for &byte in data {
            if self.buffer.len() >= self.capacity {
                self.buffer.pop_front();
            }
            self.buffer.push_back(byte);
        }
    }

    pub fn read_all(&self) -> Vec<u8> {
        self.buffer.iter().copied().collect()
    }

    pub fn clear(&mut self) {
        self.buffer.clear();
    }
}

pub struct TerminalSession {
    pub id: String,
    pub size: Mutex<PtySize>,
    pub buffer: Arc<Mutex<PtyRingBuffer>>,
    pub is_active: Arc<Mutex<bool>>,
    stdin: Arc<AsyncMutex<Option<ChildStdin>>>,
    output_tx: broadcast::Sender<Vec<u8>>,
    pid_val: Mutex<Option<u32>>,
    exit_status: Arc<Mutex<Option<i32>>>,
    kill_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl TerminalSession {
    pub fn new(id: &str, initial_size: PtySize, buffer_capacity: usize) -> Self {
        let (output_tx, _) = broadcast::channel(256);
        Self {
            id: id.to_string(),
            size: Mutex::new(initial_size),
            buffer: Arc::new(Mutex::new(PtyRingBuffer::new(buffer_capacity))),
            is_active: Arc::new(Mutex::new(true)),
            stdin: Arc::new(AsyncMutex::new(None)),
            output_tx,
            pid_val: Mutex::new(None),
            exit_status: Arc::new(Mutex::new(None)),
            kill_tx: Mutex::new(None),
        }
    }

    pub async fn spawn(
        id: &str,
        config: SpawnConfig,
        buffer_capacity: usize,
    ) -> std::io::Result<Arc<Self>> {
        let mut cmd = Command::new(&config.program);
        cmd.args(&config.args)
            .current_dir(&config.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        for (k, v) in &config.env {
            cmd.env(k, v);
        }

        let mut child = cmd.spawn()?;
        let child_pid = child.id();
        let child_stdin = child.stdin.take();
        let child_stdout = child.stdout.take();
        let child_stderr = child.stderr.take();

        let (kill_tx, kill_rx) = tokio::sync::oneshot::channel();
        let session = Arc::new(Self::new(id, config.size, buffer_capacity));
        *session.pid_val.lock() = child_pid;
        *session.kill_tx.lock() = Some(kill_tx);
        {
            let mut stdin_guard = session.stdin.lock().await;
            *stdin_guard = child_stdin;
        }

        if let Some(mut stdout) = child_stdout {
            let buf = session.buffer.clone();
            let tx = session.output_tx.clone();
            tokio::spawn(async move {
                let mut chunk = [0u8; 4096];
                while let Ok(n) = stdout.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    let slice = chunk[..n].to_vec();
                    buf.lock().write(&slice);
                    let _ = tx.send(slice);
                }
            });
        }

        if let Some(mut stderr) = child_stderr {
            let buf = session.buffer.clone();
            let tx = session.output_tx.clone();
            tokio::spawn(async move {
                let mut chunk = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    let slice = chunk[..n].to_vec();
                    buf.lock().write(&slice);
                    let _ = tx.send(slice);
                }
            });
        }

        let active_flag = session.is_active.clone();
        let exit_flag = session.exit_status.clone();
        tokio::spawn(async move {
            tokio::select! {
                status = child.wait() => {
                    if let Ok(st) = status {
                        *exit_flag.lock() = st.code();
                    }
                    *active_flag.lock() = false;
                }
                _ = kill_rx => {
                    let _ = child.kill().await;
                    *active_flag.lock() = false;
                }
            }
        });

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

    pub async fn write_input(&self, data: &[u8]) -> std::io::Result<()> {
        let mut guard = self.stdin.lock().await;
        if let Some(stdin) = guard.as_mut() {
            stdin.write_all(data).await?;
            stdin.flush().await?;
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "Terminal stdin is not attached",
            ))
        }
    }

    pub fn resize(&self, new_size: PtySize) {
        let mut s = self.size.lock();
        *s = new_size;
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

    pub fn terminate(&self) {
        let mut active = self.is_active.lock();
        *active = false;
        if let Some(tx) = self.kill_tx.lock().take() {
            let _ = tx.send(());
        }
    }

    pub fn is_running(&self) -> bool {
        *self.is_active.lock()
    }
}
