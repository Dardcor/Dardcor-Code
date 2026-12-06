/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use std::path::Path;
use std::time::Duration;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub struct CommandRunner;

impl CommandRunner {
    pub async fn execute<P: AsRef<Path>>(
        cmd_str: &str,
        cwd: P,
        timeout_ms: u64,
    ) -> Result<CommandOutput, std::io::Error> {
        let (shell, flag) = if cfg!(target_os = "windows") {
            ("powershell", "-Command")
        } else {
            ("bash", "-c")
        };

        let mut child = Command::new(shell)
            .arg(flag)
            .arg(cmd_str)
            .current_dir(cwd)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;

        let stdout_handle = child.stdout.take();
        let stderr_handle = child.stderr.take();

        let timeout_duration = Duration::from_millis(timeout_ms);
        let status_res = tokio::time::timeout(timeout_duration, child.wait()).await;

        match status_res {
            Ok(Ok(status)) => {
                let mut stdout_buf = Vec::new();
                if let Some(mut h) = stdout_handle {
                    let _ = h.read_to_end(&mut stdout_buf).await;
                }
                let mut stderr_buf = Vec::new();
                if let Some(mut h) = stderr_handle {
                    let _ = h.read_to_end(&mut stderr_buf).await;
                }
                Ok(CommandOutput {
                    exit_code: status.code(),
                    stdout: String::from_utf8_lossy(&stdout_buf).to_string(),
                    stderr: String::from_utf8_lossy(&stderr_buf).to_string(),
                    timed_out: false,
                })
            }
            Ok(Err(e)) => Err(e),
            Err(_) => {
                let _ = child.start_kill();
                Ok(CommandOutput {
                    exit_code: None,
                    stdout: String::new(),
                    stderr: "Command timed out".to_string(),
                    timed_out: true,
                })
            }
        }
    }
}
