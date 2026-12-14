/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod manager;
pub mod session;

pub use manager::PtyManager;
pub use session::{PtyRingBuffer, PtySize, SpawnConfig, TerminalSession};

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_pty_ring_buffer() {
        let mut buf = PtyRingBuffer::new(5);
        buf.write(b"hello");
        assert_eq!(buf.read_all(), b"hello");

        buf.write(b"!");
        assert_eq!(buf.read_all(), b"ello!");
    }

    #[test]
    fn test_pty_session_lifecycle() {
        let manager = PtyManager::new(1024);
        assert_eq!(manager.active_session_count(), 0);

        let session = manager.spawn_session(Some(PtySize {
            cols: 120,
            rows: 40,
        }));
        assert_eq!(manager.active_session_count(), 1);
        assert!(session.is_running());

        session.write_output(b"Welcome to Dardcor Code PTY");
        let output = session.read_output();
        assert_eq!(output, b"Welcome to Dardcor Code PTY");

        session.resize(PtySize {
            cols: 160,
            rows: 50,
        });
        assert_eq!(session.size.lock().cols, 160);

        assert!(manager.close_session(&session.id));
        assert_eq!(manager.active_session_count(), 0);
        assert!(!session.is_running());
    }

    #[tokio::test]
    async fn test_pty_spawn_real_process_and_io() {
        let manager = PtyManager::new(65536);
        let cfg = SpawnConfig::default_shell(std::env::current_dir().unwrap());
        let session = manager.spawn_process(cfg).await.unwrap();
        assert!(session.pid().is_some());

        let mut rx = session.subscribe();
        // ConPTY and interactive shells need a moment to reach their prompt before
        // they accept input; wait for the first output bytes instead of racing them.
        let ready_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < ready_deadline && session.read_output().is_empty() {
            let _ = tokio::time::timeout(Duration::from_millis(100), rx.recv()).await;
        }
        let cmd = if cfg!(target_os = "windows") {
            "echo DARDCOR_PTY_REAL_OK\r\nexit\r\n"
        } else {
            "echo DARDCOR_PTY_REAL_OK\nexit\n"
        };
        session.write_input(cmd.as_bytes()).await.unwrap();

        let mut collected = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            if let Ok(Ok(chunk)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
            {
                collected.extend_from_slice(&chunk);
                if String::from_utf8_lossy(&collected).contains("DARDCOR_PTY_REAL_OK") {
                    break;
                }
            }
            if String::from_utf8_lossy(&session.read_output()).contains("DARDCOR_PTY_REAL_OK") {
                break;
            }
        }

        let final_out = String::from_utf8_lossy(&session.read_output()).to_string();
        assert!(
            final_out.contains("DARDCOR_PTY_REAL_OK"),
            "got output: {}",
            final_out
        );
        manager.close_session(&session.id);
    }
}
