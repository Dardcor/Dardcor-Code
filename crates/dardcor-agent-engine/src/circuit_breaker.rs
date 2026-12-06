/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use std::collections::VecDeque;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub tool_name: String,
    pub arguments_hash: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CircuitBreakerConfig {
    pub max_identical_repeats: usize,
    pub history_window_size: usize,
}

impl Default for CircuitBreakerConfig {
    fn default() -> Self {
        Self {
            max_identical_repeats: 3,
            history_window_size: 10,
        }
    }
}

pub struct CircuitBreaker {
    config: CircuitBreakerConfig,
    history: Mutex<VecDeque<ToolCallRecord>>,
    tripped: Mutex<bool>,
}

impl CircuitBreaker {
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            config,
            history: Mutex::new(VecDeque::new()),
            tripped: Mutex::new(false),
        }
    }
}

impl Default for CircuitBreaker {
    fn default() -> Self {
        Self::new(CircuitBreakerConfig::default())
    }
}

impl CircuitBreaker {

    pub fn record_call(&self, tool_name: &str, arguments_hash: &str) -> bool {
        let mut tripped = self.tripped.lock();
        if *tripped {
            return false;
        }

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;

        let record = ToolCallRecord {
            tool_name: tool_name.to_string(),
            arguments_hash: arguments_hash.to_string(),
            timestamp_ms: now,
        };

        let mut hist = self.history.lock();
        hist.push_back(record);
        if hist.len() > self.config.history_window_size {
            hist.pop_front();
        }

        let mut identical_consecutive = 0;
        for item in hist.iter().rev() {
            if item.tool_name == tool_name && item.arguments_hash == arguments_hash {
                identical_consecutive += 1;
                if identical_consecutive >= self.config.max_identical_repeats {
                    *tripped = true;
                    return false;
                }
            } else {
                break;
            }
        }

        true
    }

    pub fn is_tripped(&self) -> bool {
        *self.tripped.lock()
    }

    pub fn reset(&self) {
        let mut tripped = self.tripped.lock();
        *tripped = false;
        let mut hist = self.history.lock();
        hist.clear();
    }
}
