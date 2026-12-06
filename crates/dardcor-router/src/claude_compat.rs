/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaudeThinkingBlock {
    pub thinking_text: String,
    pub content_text: String,
}

pub struct ClaudeCompat;

impl ClaudeCompat {
    pub fn build_anthropic_headers(api_key: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        headers.insert(
            "anthropic-beta",
            HeaderValue::from_static("prompt-caching-2024-07-31,interleaved-thinking-2025-05-14"),
        );

        if let Ok(val) = HeaderValue::from_str(api_key) {
            headers.insert("x-api-key", val);
        }
        if let Ok(val) = HeaderValue::from_str(&format!("Bearer {}", api_key)) {
            headers.insert(AUTHORIZATION, val);
        }

        headers
    }

    pub fn apply_prompt_cache_breakpoints(body: &mut Value) {
        if let Some(sys_val) = body.get("system").cloned() {
            match sys_val {
                Value::String(s) if s.len() >= 1024 => {
                    body["system"] = json!([{
                        "type": "text",
                        "text": s,
                        "cache_control": { "type": "ephemeral" }
                    }]);
                }
                Value::Array(mut blocks) => {
                    if let Some(last) = blocks.last_mut().and_then(|v| v.as_object_mut()) {
                        last.entry("cache_control".to_string())
                            .or_insert_with(|| json!({ "type": "ephemeral" }));
                    }
                    body["system"] = Value::Array(blocks);
                }
                _ => {}
            }
        }

        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            if let Some(last_user) = messages
                .iter_mut()
                .rev()
                .find(|m| m.get("role").and_then(|r| r.as_str()) == Some("user"))
            {
                if let Some(blocks) = last_user.get_mut("content").and_then(|c| c.as_array_mut()) {
                    if let Some(last_block) = blocks.last_mut().and_then(|b| b.as_object_mut()) {
                        last_block
                            .entry("cache_control".to_string())
                            .or_insert_with(|| json!({ "type": "ephemeral" }));
                    }
                }
            }
        }
    }

    pub fn normalize_thinking_signatures(body: &mut Value) {
        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            for msg in messages {
                if let Some(blocks) = msg.get_mut("content").and_then(|c| c.as_array_mut()) {
                    blocks.retain(|b| {
                        let btype = b.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if btype == "thinking" {
                            let has_sig = b
                                .get("signature")
                                .and_then(|v| v.as_str())
                                .map(|s| !s.trim().is_empty())
                                .unwrap_or(false);
                            let has_text = b
                                .get("thinking")
                                .and_then(|v| v.as_str())
                                .map(|s| !s.is_empty())
                                .unwrap_or(false);
                            has_sig && has_text
                        } else {
                            true
                        }
                    });
                }
            }
        }
    }

    pub fn extract_thinking(raw: &str) -> ClaudeThinkingBlock {
        if let Some(start) = raw.find("<thinking>") {
            let content_after = &raw[start + 10..];
            if let Some(end) = content_after.find("</thinking>") {
                let thinking = content_after[..end].trim().to_string();
                let before = &raw[..start];
                let after = &content_after[end + 11..];
                let content = match (before.trim(), after.trim()) {
                    ("", a) => a.to_string(),
                    (b, "") => b.to_string(),
                    (b, a) => format!("{} {}", b, a),
                };
                return ClaudeThinkingBlock {
                    thinking_text: thinking,
                    content_text: content,
                };
            }
        }

        ClaudeThinkingBlock {
            thinking_text: String::new(),
            content_text: raw.to_string(),
        }
    }

    pub fn format_message_start(model: &str) -> String {
        serde_json::json!({
            "type": "message_start",
            "message": {
                "id": format!("msg_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis()),
                "type": "message",
                "role": "assistant",
                "model": model,
                "content": [],
                "stop_reason": null,
                "stop_sequence": null,
                "usage": { "input_tokens": 0, "output_tokens": 0 }
            }
        })
        .to_string()
    }
}
