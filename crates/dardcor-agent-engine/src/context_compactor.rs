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

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn zero_character_limit_still_truncates_nonempty_content() {
        let result = ContextCompactor::truncate_tool_output("x", Some(0), Some(10));
        assert!(result.truncated);
        assert!(result.text.contains("showing first 0 of 1 characters"));
    }

    #[test]
    fn line_limit_is_applied_before_character_limit() {
        let result = ContextCompactor::truncate_tool_output("12345\n67890", Some(6), Some(1));
        assert!(result.text.contains("showing first 1 of 2 lines"));
    }
}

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

        let lines: Vec<&str> = content.split('\n').collect();
        if lines.len() > max_l {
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

        if max_c == 0 || content.len() > max_c {
            let mut slice_idx = max_c.min(content.len());
            while slice_idx > 0 && !content.is_char_boundary(slice_idx) {
                slice_idx -= 1;
            }

            let notice = format!(
                "\n\n[... Truncated: showing first {} of {} characters. Full output omitted to preserve context window. ...]",
                slice_idx,
                content.len()
            );
            return TruncationResult {
                text: format!("{}{}", &content[..slice_idx], notice),
                truncated: true,
                original_length: content.len(),
            };
        }

        TruncationResult {
            text: content.to_string(),
            truncated: false,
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

#[cfg(test)]
mod threshold_parity_tests {
    use super::ContextCompactor;

    #[test]
    fn zero_token_limit_never_compacts() {
        assert!(!ContextCompactor::should_compact(100, 0, None));
    }

    #[test]
    fn default_threshold_is_point_eight() {
        assert!(!ContextCompactor::should_compact(79, 100, None));
        assert!(ContextCompactor::should_compact(80, 100, None));
    }

    #[test]
    fn custom_threshold_is_inclusive() {
        assert!(!ContextCompactor::should_compact(2, 10, Some(0.3)));
        assert!(ContextCompactor::should_compact(3, 10, Some(0.3)));
    }
}
