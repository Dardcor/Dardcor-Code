/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

pub const DEFAULT_MAX_CHARS: usize = 2000;
pub const DEFAULT_MAX_LINES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruncationResult {
    pub text: String,
    pub truncated: bool,
    pub original_length: usize,
}

pub struct ContextCompactor;

impl ContextCompactor {
    pub fn truncate_tool_output(
        content: &str,
        max_chars: Option<usize>,
        max_lines: Option<usize>,
    ) -> TruncationResult {
        let max_c = max_chars.unwrap_or(DEFAULT_MAX_CHARS);
        let max_l = max_lines.unwrap_or(DEFAULT_MAX_LINES);

        if content.is_empty() {
            return TruncationResult {
                text: String::new(),
                truncated: false,
                original_length: 0,
            };
        }

        if content.len() <= max_c {
            let lines: Vec<&str> = content.lines().collect();
            if lines.len() <= max_l {
                return TruncationResult {
                    text: content.to_string(),
                    truncated: false,
                    original_length: content.len(),
                };
            }

            let truncated_lines = lines[..max_l].join("\n");
            let notice = format!(
                "\n\n[... Truncated: showing first {} of {} lines. Full output omitted to preserve context window. ...]",
                max_l,
                lines.len()
            );

            return TruncationResult {
                text: format!("{}{}", truncated_lines, notice),
                truncated: true,
                original_length: content.len(),
            };
        }

        let mut slice_idx = max_c;
        while slice_idx > 0 && !content.is_char_boundary(slice_idx) {
            slice_idx -= 1;
        }

        let truncated_text = &content[..slice_idx];
        let notice = format!(
            "\n\n[... Truncated: showing first {} of {} characters. Full output omitted to preserve context window. ...]",
            slice_idx,
            content.len()
        );

        TruncationResult {
            text: format!("{}{}", truncated_text, notice),
            truncated: true,
            original_length: content.len(),
        }
    }

    pub fn should_compact(
        current_token_count: usize,
        max_tokens: usize,
        threshold_ratio: Option<f64>,
    ) -> bool {
        if max_tokens == 0 {
            return false;
        }
        let threshold = threshold_ratio.unwrap_or(0.8);
        (current_token_count as f64 / max_tokens as f64) >= threshold
    }
}
