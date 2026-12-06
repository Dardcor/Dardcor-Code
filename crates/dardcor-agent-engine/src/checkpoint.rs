/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use std::path::{Path, PathBuf};
use std::process::Command;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: String,
    pub description: String,
    pub timestamp_ms: u64,
    pub tree_hash: String,
}

#[derive(Debug, thiserror::Error)]
pub enum CheckpointError {
    #[error("Git command failed: {0}")]
    GitExecutionFailed(String),
    #[error("Invalid checkpoint reference: {0}")]
    InvalidReference(String),
    #[error("Workspace path does not exist: {0}")]
    PathNotFound(String),
}

pub struct CheckpointManager {
    workspace_root: PathBuf,
}

impl CheckpointManager {
    pub fn new<P: AsRef<Path>>(workspace_root: P) -> Self {
        Self {
            workspace_root: workspace_root.as_ref().to_path_buf(),
        }
    }

    pub fn create_checkpoint(&self, description: &str) -> Result<Checkpoint, CheckpointError> {
        let tree_output = Command::new("git")
            .arg("write-tree")
            .current_dir(&self.workspace_root)
            .output()
            .map_err(|e| CheckpointError::GitExecutionFailed(e.to_string()))?;

        if !tree_output.status.success() {
            return Err(CheckpointError::GitExecutionFailed(
                String::from_utf8_lossy(&tree_output.stderr).to_string(),
            ));
        }

        let tree_hash = String::from_utf8_lossy(&tree_output.stdout).trim().to_string();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;

        let commit_output = Command::new("git")
            .args(["commit-tree", &tree_hash, "-m", description])
            .current_dir(&self.workspace_root)
            .output()
            .map_err(|e| CheckpointError::GitExecutionFailed(e.to_string()))?;

        if !commit_output.status.success() {
            return Err(CheckpointError::GitExecutionFailed(
                String::from_utf8_lossy(&commit_output.stderr).to_string(),
            ));
        }

        let commit_hash = String::from_utf8_lossy(&commit_output.stdout).trim().to_string();
        let ref_name = format!("refs/dardcor/checkpoints/{}", &commit_hash[..12.min(commit_hash.len())]);

        let _ = Command::new("git")
            .args(["update-ref", &ref_name, &commit_hash])
            .current_dir(&self.workspace_root)
            .output();

        Ok(Checkpoint {
            id: commit_hash,
            description: description.to_string(),
            timestamp_ms: timestamp,
            tree_hash,
        })
    }

    pub fn restore_checkpoint(&self, checkpoint_id: &str) -> Result<(), CheckpointError> {
        let checkout_output = Command::new("git")
            .args(["read-tree", "-u", "--reset", checkpoint_id])
            .current_dir(&self.workspace_root)
            .output()
            .map_err(|e| CheckpointError::GitExecutionFailed(e.to_string()))?;

        if !checkout_output.status.success() {
            return Err(CheckpointError::GitExecutionFailed(
                String::from_utf8_lossy(&checkout_output.stderr).to_string(),
            ));
        }

        Ok(())
    }
}
