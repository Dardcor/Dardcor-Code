/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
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
        let mut command = if cfg!(target_os = "windows") {
            let mut command = Command::new("cmd.exe");
            command.arg("/C").arg(cmd_str);
            command
        } else {
            let mut command = Command::new("bash");
            command.arg("-c").arg(cmd_str);
            command
        };
        let mut child = command
            .current_dir(cwd)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;

        let stdout_handle = child.stdout.take();
        let stderr_handle = child.stderr.take();
        let stdout_task = tokio::spawn(async move {
            let mut buffer = Vec::new();
            if let Some(mut reader) = stdout_handle {
                reader.read_to_end(&mut buffer).await?;
            }
            Ok::<_, std::io::Error>(buffer)
        });
        let stderr_task = tokio::spawn(async move {
            let mut buffer = Vec::new();
            if let Some(mut reader) = stderr_handle {
                reader.read_to_end(&mut buffer).await?;
            }
            Ok::<_, std::io::Error>(buffer)
        });

        let timeout_duration = Duration::from_millis(timeout_ms);
        let status_res = tokio::time::timeout(timeout_duration, child.wait()).await;

        match status_res {
            Ok(Ok(status)) => {
                let stdout_buf = stdout_task
                    .await
                    .map_err(|error| std::io::Error::other(error.to_string()))??;
                let stderr_buf = stderr_task
                    .await
                    .map_err(|error| std::io::Error::other(error.to_string()))??;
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
                let _ = child.wait().await;
                stdout_task.abort();
                stderr_task.abort();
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
