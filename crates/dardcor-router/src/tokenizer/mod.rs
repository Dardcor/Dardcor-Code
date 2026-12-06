/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde_json::Value;

pub struct TokenCounter;

impl TokenCounter {
    pub fn count_text(model: &str, text: &str) -> usize {
        let m = model.to_lowercase();

        if m.contains("gpt-4o") || m.contains("o1") || m.contains("o3") {
            Self::estimate_o200k(text)
        } else if m.contains("claude") {
            Self::estimate_claude(text)
        } else if m.contains("gemini") {
            Self::estimate_gemini(text)
        } else {
            Self::estimate_generic_bpe(text)
        }
    }

    pub fn count_messages(model: &str, messages: &[Value]) -> usize {
        let mut total = 3;

        for msg in messages {
            total += 4;
            if let Some(role) = msg.get("role").and_then(|r| r.as_str()) {
                total += Self::count_text(model, role);
            }
            if let Some(content) = msg.get("content") {
                if let Some(s) = content.as_str() {
                    total += Self::count_text(model, s);
                } else if let Some(arr) = content.as_array() {
                    for part in arr {
                        if let Some(text) = part.get("text").and_then(|t| t.as_str()) {
                            total += Self::count_text(model, text);
                        }
                    }
                }
            }
        }

        total
    }

    fn estimate_o200k(text: &str) -> usize {
        let chars = text.chars().count();
        if chars == 0 {
            return 0;
        }
        let words = text.split_whitespace().count();
        let base = (chars * 3) / 10;
        base.max(words) + 1
    }

    fn estimate_claude(text: &str) -> usize {
        let chars = text.chars().count();
        if chars == 0 {
            return 0;
        }
        let words = text.split_whitespace().count();
        let base = (chars * 33) / 100;
        base.max(words) + 1
    }

    fn estimate_gemini(text: &str) -> usize {
        let chars = text.chars().count();
        if chars == 0 {
            return 0;
        }
        chars.div_ceil(4)
    }

    fn estimate_generic_bpe(text: &str) -> usize {
        let chars = text.chars().count();
        if chars == 0 {
            return 0;
        }
        let words = text.split_whitespace().count();
        let token_estimate = chars.div_ceil(3);
        token_estimate.max(words)
    }
}
