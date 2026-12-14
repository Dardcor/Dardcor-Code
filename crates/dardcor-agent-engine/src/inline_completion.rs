/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::VecDeque;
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
    cache: Mutex<CompletionCache>,
}

#[derive(Default)]
struct CompletionCache {
    entries: HashMap<String, String>,
    order: VecDeque<String>,
}

impl Default for InlineCompletionEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl InlineCompletionEngine {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(CompletionCache::default()),
        }
    }

    pub fn construct_prompt(req: &CompletionRequest) -> String {
        let max_prefix_lines = 20;
        let max_suffix_lines = 20;
        let prefix_lines: Vec<&str> = req.prefix.split('\n').collect();
        let trimmed_prefix = if prefix_lines.len() > max_prefix_lines {
            prefix_lines[prefix_lines.len() - max_prefix_lines..].join("\n")
        } else {
            req.prefix.clone()
        };

        let suffix_lines: Vec<&str> = req.suffix.split('\n').collect();
        let trimmed_suffix = if suffix_lines.len() > max_suffix_lines {
            suffix_lines[..max_suffix_lines].join("\n")
        } else {
            req.suffix.clone()
        };

        format!(
            "<PRE> {}\n{}<SUF>{}<MID>",
            req.file_path, trimmed_prefix, trimmed_suffix
        )
    }

    pub fn sanitize_completion(raw_text: &str, prefix: &str, suffix: &str) -> String {
        let mut clean = raw_text.to_string();
        let first_marker = ["<MID>", "<EOT>", "<PRE>", "<SUF>", "<|endoftext|>", "```"]
            .iter()
            .filter_map(|marker| clean.find(marker))
            .min();
        if let Some(position) = first_marker {
            clean.truncate(position);
        }

        let prefix_last_line = prefix.split('\n').next_back().unwrap_or("");
        let indent = prefix_last_line
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect::<String>();

        let mut out_lines = Vec::new();
        let lines: Vec<&str> = clean.split('\n').collect();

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

        let suffix_first_line = suffix.split('\n').next().unwrap_or("").trim();
        if !suffix_first_line.is_empty() && result.trim() == suffix_first_line {
            return String::new();
        }

        result
    }

    pub fn get_cached(&self, key: &str) -> Option<String> {
        let mut cache = self.cache.lock().unwrap();
        let value = cache.entries.get(key).cloned();
        if value.is_some() {
            cache.order.retain(|cached_key| cached_key != key);
            cache.order.push_back(key.to_owned());
        }
        value
    }

    pub fn set_cached(&self, key: String, val: String) {
        let mut cache = self.cache.lock().unwrap();
        if !cache.entries.contains_key(&key) && cache.entries.len() >= 1000 {
            if let Some(oldest_key) = cache.order.pop_front() {
                cache.entries.remove(&oldest_key);
            }
        }
        cache.entries.insert(key.clone(), val);
        cache.order.retain(|cached_key| cached_key != &key);
        cache.order.push_back(key);
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn cache_does_not_evict_when_updating_existing_key_at_capacity() {
        let engine = InlineCompletionEngine::new();
        for index in 0..1000 {
            engine.set_cached(format!("key-{index}"), format!("value-{index}"));
        }

        engine.set_cached("key-999".into(), "updated".into());

        assert_eq!(engine.get_cached("key-999").as_deref(), Some("updated"));
        assert_eq!(engine.get_cached("key-0").as_deref(), Some("value-0"));
    }

    #[test]
    fn sanitizer_preserves_trailing_empty_completion_line() {
        let result = InlineCompletionEngine::sanitize_completion("first\n", "", "");
        assert_eq!(result, "first\n");
    }

    #[test]
    fn sanitizer_stops_at_the_earliest_model_marker() {
        let result = InlineCompletionEngine::sanitize_completion(
            "use std::fmt;\n```rust\nfn main() {}\n",
            "",
            "",
        );
        assert_eq!(result, "use std::fmt;\n");
    }

    #[test]
    fn sanitizer_removes_completion_identical_to_suffix_first_line() {
        let result = InlineCompletionEngine::sanitize_completion("next();", "", "next();\nmore();");
        assert_eq!(result, "");
    }

    #[test]
    fn prompt_uses_the_reference_file_and_context_layout() {
        let req = CompletionRequest {
            file_path: "src/main.rs".into(),
            language_id: "rust".into(),
            prefix: "fn main() {".into(),
            suffix: "}".into(),
            max_tokens: 128,
            temperature: 0.0,
            stop_sequences: Vec::new(),
        };
        assert_eq!(
            InlineCompletionEngine::construct_prompt(&req),
            "<PRE> src/main.rs\nfn main() {<SUF>}<MID>"
        );
    }
}
