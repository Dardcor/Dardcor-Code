/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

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

        let tree_hash = String::from_utf8_lossy(&tree_output.stdout)
            .trim()
            .to_string();
        if !is_git_object_id(&tree_hash) {
            return Err(CheckpointError::GitExecutionFailed(
                "git write-tree returned an invalid object id".into(),
            ));
        }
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

        let commit_hash = String::from_utf8_lossy(&commit_output.stdout)
            .trim()
            .to_string();
        if !is_git_object_id(&commit_hash) {
            return Err(CheckpointError::GitExecutionFailed(
                "git commit-tree returned an invalid object id".into(),
            ));
        }
        let ref_name = format!(
            "refs/dardcor/checkpoints/{}",
            &commit_hash[..12.min(commit_hash.len())]
        );

        let ref_output = Command::new("git")
            .args(["update-ref", &ref_name, &commit_hash])
            .current_dir(&self.workspace_root)
            .output()
            .map_err(|e| CheckpointError::GitExecutionFailed(e.to_string()))?;
        if !ref_output.status.success() {
            return Err(CheckpointError::GitExecutionFailed(
                String::from_utf8_lossy(&ref_output.stderr).to_string(),
            ));
        }

        Ok(Checkpoint {
            id: commit_hash,
            description: description.to_string(),
            timestamp_ms: timestamp,
            tree_hash,
        })
    }

    pub fn restore_checkpoint(&self, checkpoint_id: &str) -> Result<(), CheckpointError> {
        if checkpoint_id.is_empty()
            || !checkpoint_id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !(4..=64).contains(&checkpoint_id.len())
        {
            return Err(CheckpointError::InvalidReference(checkpoint_id.to_owned()));
        }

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

fn is_git_object_id(id: &str) -> bool {
    (40..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod validation_tests {
    use super::*;

    #[test]
    fn restore_rejects_option_like_reference_before_invoking_git() {
        let manager = CheckpointManager::new(".");
        assert!(matches!(
            manager.restore_checkpoint("--help"),
            Err(CheckpointError::InvalidReference(_))
        ));
    }

    #[test]
    fn accepts_sha256_git_object_ids() {
        assert!(is_git_object_id(&"a".repeat(64)));
        assert!(!is_git_object_id(&"g".repeat(40)));
    }
}
