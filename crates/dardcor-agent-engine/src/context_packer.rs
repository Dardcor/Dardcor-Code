/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessageItem {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheBreakpoint {
    pub cache_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaggedChatMessage {
    pub role: String,
    pub content: String,
    pub cache_control: Option<CacheBreakpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextBudget {
    pub max_tokens: usize,
    pub system_budget: usize,
    pub history_budget: usize,
    pub open_files_budget: usize,
}

impl Default for ContextBudget {
    fn default() -> Self {
        Self {
            max_tokens: 128000,
            system_budget: 4000,
            history_budget: 64000,
            open_files_budget: 32000,
        }
    }
}

pub struct ContextPacker;

impl ContextPacker {
    pub fn estimate_tokens(text: &str) -> usize {
        let char_count = text.chars().count();
        char_count.div_ceil(4)
    }

    pub fn pack_conversation(
        system_instruction: &str,
        history: &[ChatMessageItem],
        open_files_context: &[(&str, &str)],
        budget: &ContextBudget,
    ) -> Vec<ChatMessageItem> {
        let mut result = Vec::new();

        let mut sys_text = system_instruction.to_string();
        if !open_files_context.is_empty() {
            sys_text.push_str("\n\n=== REPOSITORIES & ACTIVE FILES ===\n");
            for (path, content) in open_files_context {
                let file_tokens = Self::estimate_tokens(content);
                let allowed_content = if file_tokens > budget.open_files_budget {
                    let max_chars = budget.open_files_budget.saturating_mul(4);
                    let mut end = max_chars.min(content.len());
                    while end > 0 && !content.is_char_boundary(end) {
                        end -= 1;
                    }
                    &content[..end]
                } else {
                    content
                };
                sys_text.push_str(&format!("--- FILE: {} ---\n{}\n", path, allowed_content));
            }
        }

        result.push(ChatMessageItem {
            role: "system".to_string(),
            content: sys_text,
        });

        let mut current_history_tokens: usize = 0;
        let mut included_history: Vec<ChatMessageItem> = Vec::new();

        for msg in history.iter().rev() {
            let tokens = Self::estimate_tokens(&msg.content);
            if current_history_tokens.saturating_add(tokens) > budget.history_budget {
                break;
            }
            current_history_tokens += tokens;
            included_history.push(msg.clone());
        }

        included_history.reverse();
        result.extend(included_history);

        result
    }

    pub fn mark_cache_breakpoints(messages: &[ChatMessageItem]) -> Vec<TaggedChatMessage> {
        if messages.is_empty() {
            return Vec::new();
        }

        let last_assistant_idx = messages.iter().rposition(|m| m.role == "assistant");

        messages
            .iter()
            .enumerate()
            .map(|(idx, msg)| {
                let is_system_end = msg.role == "system"
                    && messages
                        .get(idx + 1)
                        .map(|next| next.role != "system")
                        .unwrap_or(true);
                let is_recent_assistant = last_assistant_idx == Some(idx);

                let cache_control = if is_system_end || is_recent_assistant {
                    Some(CacheBreakpoint {
                        cache_type: "ephemeral".to_string(),
                    })
                } else {
                    None
                };

                TaggedChatMessage {
                    role: msg.role.clone(),
                    content: msg.content.clone(),
                    cache_control,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_file_truncation_keeps_utf8_boundaries() {
        let packed = ContextPacker::pack_conversation(
            "system",
            &[],
            &[("src/lib.rs", "éééé")],
            &ContextBudget {
                max_tokens: 10,
                system_budget: 1,
                history_budget: 10,
                open_files_budget: 1,
            },
        );

        assert!(packed[0].content.contains("éé"));
    }

    #[test]
    fn test_mark_cache_breakpoints_tags_system_and_recent_turn() {
        let msgs = vec![
            ChatMessageItem {
                role: "system".to_string(),
                content: "You are a helpful coding assistant.".to_string(),
            },
            ChatMessageItem {
                role: "user".to_string(),
                content: "First question".to_string(),
            },
            ChatMessageItem {
                role: "assistant".to_string(),
                content: "First answer".to_string(),
            },
            ChatMessageItem {
                role: "user".to_string(),
                content: "Second question".to_string(),
            },
        ];

        let tagged = ContextPacker::mark_cache_breakpoints(&msgs);
        assert_eq!(tagged.len(), 4);
        assert!(tagged[0].cache_control.is_some());
        assert!(tagged[1].cache_control.is_none());
        assert!(tagged[2].cache_control.is_some());
        assert!(tagged[3].cache_control.is_none());
    }

    #[test]
    fn test_mark_cache_breakpoints_handles_empty() {
        let tagged = ContextPacker::mark_cache_breakpoints(&[]);
        assert!(tagged.is_empty());
    }
}
