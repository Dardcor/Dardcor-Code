/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub file_path: String,
    pub language_id: String,
    pub prefix: String,
    pub suffix: String,
    pub max_tokens: usize,
    pub temperature: f32,
    pub stop_sequences: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionChoice {
    pub text: String,
    pub index: usize,
    pub finish_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionResponse {
    pub id: String,
    pub choices: Vec<CompletionChoice>,
    pub cached: bool,
}

pub struct InlineCompletionEngine {
    cache: Mutex<HashMap<String, String>>,
}

impl Default for InlineCompletionEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl InlineCompletionEngine {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn construct_prompt(req: &CompletionRequest) -> String {
        let max_prefix_lines = 60;
        let max_suffix_lines = 30;

        let prefix_lines: Vec<&str> = req.prefix.lines().collect();
        let trimmed_prefix = if prefix_lines.len() > max_prefix_lines {
            prefix_lines[prefix_lines.len() - max_prefix_lines..].join("\n")
        } else {
            req.prefix.clone()
        };

        let suffix_lines: Vec<&str> = req.suffix.lines().collect();
        let trimmed_suffix = if suffix_lines.len() > max_suffix_lines {
            suffix_lines[..max_suffix_lines].join("\n")
        } else {
            req.suffix.clone()
        };

        format!(
            "<PRE> // File: {}\n// Language: {}\n{} <SUF> {} <MID>",
            req.file_path, req.language_id, trimmed_prefix, trimmed_suffix
        )
    }

    pub fn sanitize_completion(raw_text: &str, prefix: &str, suffix: &str) -> String {
        let mut clean = raw_text.to_string();

        for marker in ["<MID>", "<EOT>", "<PRE>", "<SUF>", "<|endoftext|>", "```"] {
            if let Some(pos) = clean.find(marker) {
                clean.truncate(pos);
            }
        }

        let prefix_last_line = prefix.lines().last().unwrap_or("");
        let indent = prefix_last_line
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect::<String>();

        let mut out_lines = Vec::new();
        let lines: Vec<&str> = clean.lines().collect();

        for (idx, line) in lines.iter().enumerate() {
            if idx == 0 {
                out_lines.push(line.to_string());
            } else if line.trim().is_empty() {
                out_lines.push(String::new());
            } else if !indent.is_empty() && !line.starts_with(&indent) {
                out_lines.push(format!("{}{}", indent, line.trim_start()));
            } else {
                out_lines.push(line.to_string());
            }
        }

        let mut result = out_lines.join("\n");
        if clean.ends_with('\n') && !result.ends_with('\n') {
            result.push('\n');
        }

        let suffix_first_line = suffix.lines().next().unwrap_or("").trim();
        if !suffix_first_line.is_empty() && result.trim() == suffix_first_line {
            return String::new();
        }

        result
    }

    pub fn get_cached(&self, key: &str) -> Option<String> {
        let lock = self.cache.lock().unwrap();
        lock.get(key).cloned()
    }

    pub fn set_cached(&self, key: String, val: String) {
        let mut lock = self.cache.lock().unwrap();
        if lock.len() > 1000 {
            lock.clear();
        }
        lock.insert(key, val);
    }
}
