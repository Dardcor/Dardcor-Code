/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyConfig {
    pub max_line_diff_ratio: u32,
    pub max_file_size_bytes: usize,
    pub forbid_null_bytes: bool,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            max_line_diff_ratio: 20,
            max_file_size_bytes: 50 * 1024 * 1024,
            forbid_null_bytes: true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SafetyError {
    #[error("File exceeds maximum allowable size: {0} bytes")]
    FileTooLarge(usize),
    #[error("Content contains binary null bytes")]
    BinaryContentDetected,
    #[error("Disproportionate edit detected: target lines {target_lines}, replacement lines {replacement_lines}")]
    DisproportionateEdit {
        target_lines: usize,
        replacement_lines: usize,
    },
}

pub struct SafetyGuard;

impl SafetyGuard {
    pub fn validate_file_content(content: &[u8], config: &SafetyConfig) -> Result<(), SafetyError> {
        if content.len() > config.max_file_size_bytes {
            return Err(SafetyError::FileTooLarge(content.len()));
        }

        if config.forbid_null_bytes && content.contains(&0) {
            return Err(SafetyError::BinaryContentDetected);
        }

        Ok(())
    }

    pub fn validate_replacement(
        target: &str,
        replacement: &str,
        config: &SafetyConfig,
    ) -> Result<(), SafetyError> {
        let target_lines = target.split('\n').count().max(1);
        let replacement_lines = replacement.split('\n').count().max(1);
        let larger = target_lines.max(replacement_lines);
        let smaller = target_lines.min(replacement_lines);

        if (larger as u128) > (smaller as u128) * (config.max_line_diff_ratio as u128) {
            return Err(SafetyError::DisproportionateEdit {
                target_lines,
                replacement_lines,
            });
        }

        Ok(())
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn disproportionate_line_ratio_does_not_round_down() {
        let config = SafetyConfig {
            max_line_diff_ratio: 2,
            ..SafetyConfig::default()
        };
        let target = "a\nb\nc\nd\ne\nf";
        let replacement = "x\ny";
        assert!(matches!(
            SafetyGuard::validate_replacement(target, replacement, &config),
            Err(SafetyError::DisproportionateEdit { .. })
        ));
    }
}
