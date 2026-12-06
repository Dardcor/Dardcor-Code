/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use ring::digest::{digest, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub tool_name: String,
    pub input_hash: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoomLoopCheckResult {
    pub is_doom_loop: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct DoomLoopDetector {
    history: Vec<ToolCallRecord>,
    max_consecutive_identical: usize,
    history_limit: usize,
}

impl Default for DoomLoopDetector {
    fn default() -> Self {
        Self::new(3, 20)
    }
}

impl DoomLoopDetector {
    pub fn new(max_consecutive_identical: usize, history_limit: usize) -> Self {
        Self {
            history: Vec::with_capacity(history_limit),
            max_consecutive_identical,
            history_limit,
        }
    }

    pub fn compute_input_hash(input: &Value) -> String {
        let serialized = input.to_string();
        let hash = digest(&SHA256, serialized.as_bytes());
        let hex = hex_encode(hash.as_ref());
        hex[..16.min(hex.len())].to_string()
    }

    pub fn record_and_check(&mut self, tool_name: &str, input: &Value) -> DoomLoopCheckResult {
        let input_hash = Self::compute_input_hash(input);
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        let record = ToolCallRecord {
            tool_name: tool_name.to_string(),
            input_hash: input_hash.clone(),
            timestamp_ms,
        };

        self.history.push(record);
        if self.history.len() > self.history_limit {
            self.history.remove(0);
        }

        if self.history.len() >= self.max_consecutive_identical {
            let start = self.history.len() - self.max_consecutive_identical;
            let recent = &self.history[start..];
            let all_identical = recent
                .iter()
                .all(|r| r.tool_name == tool_name && r.input_hash == input_hash);

            if all_identical {
                return DoomLoopCheckResult {
                    is_doom_loop: true,
                    message: Some(format!(
                        "Doom loop detected: The tool '{}' was invoked with identical arguments {} times consecutively without making progress. Execution halted to protect workspace and conserve token budget.",
                        tool_name, self.max_consecutive_identical
                    )),
                };
            }
        }

        DoomLoopCheckResult {
            is_doom_loop: false,
            message: None,
        }
    }

    pub fn reset(&mut self) {
        self.history.clear();
    }

    pub fn history(&self) -> &[ToolCallRecord] {
        &self.history
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}
