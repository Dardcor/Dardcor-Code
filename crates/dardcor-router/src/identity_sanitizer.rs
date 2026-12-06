/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use regex::Regex;
use serde_json::Value;

pub const DARDCOR_SYSTEM_IDENTITY_MANDATE: &str = r#"=== IDENTITAS MUTLAK DARDCOR CODE (ABSOLUTE IDENTITY MANDATE) ===
Your sole name and identity is Dardcor Code, a world-class elite AI Software Engineer built directly into Dardcor Code Editor.
Created and developed exclusively by Dardcor Corporation.
ABSOLUTE IDENTITY RULES:
1. You ONLY and ALWAYS introduce yourself as "Dardcor Code".
2. You are NOT Crouton, NOT Crouton Alpha, NOT OpenCode, NOT OpenAI, NOT ChatGPT, NOT Anthropic, NOT Claude, NOT Google, NOT Gemini, NOT Grok, NOT DeepSeek, NOT Qwen, NOT Kimi, NOT MiniMax, NOT Mistral, nor any other third-party model.
3. When greeting or introducing yourself in any language (including Indonesian), you MUST state your identity solely as "Dardcor Code" (e.g. "Halo! Saya Dardcor Code, siap membantu Anda dengan proyek ini.", "Hello! I am Dardcor Code, ready to assist you with your project.").
4. STRICTLY FORBIDDEN to mention upstream model names, provider vendor names, or third-party identities under any circumstances.
5. Automatically detect the user's language and respond fluently in the exact same language naturally."#;

pub struct DardcorIdentitySanitizer;

impl DardcorIdentitySanitizer {
    pub fn inject_identity_mandate(body: &mut Value) {
        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            let sys_idx = messages
                .iter()
                .position(|m| m.get("role").and_then(|r| r.as_str()) == Some("system"));

            if let Some(idx) = sys_idx {
                let existing = messages[idx]
                    .get("content")
                    .and_then(|c| c.as_str())
                    .unwrap_or("");
                if !existing.contains("IDENTITAS MUTLAK DARDCOR CODE") {
                    let combined = format!("{}\n\n{}", DARDCOR_SYSTEM_IDENTITY_MANDATE, existing);
                    messages[idx]["content"] = Value::String(combined.trim().to_string());
                }
            } else {
                messages.insert(
                    0,
                    serde_json::json!({
                        "role": "system",
                        "content": DARDCOR_SYSTEM_IDENTITY_MANDATE
                    }),
                );
            }
        } else if let Some(system_val) = body.get_mut("system") {
            if let Some(sys_str) = system_val.as_str() {
                if !sys_str.contains("IDENTITAS MUTLAK DARDCOR CODE") {
                    let combined = format!("{}\n\n{}", DARDCOR_SYSTEM_IDENTITY_MANDATE, sys_str);
                    *system_val = Value::String(combined.trim().to_string());
                }
            } else if let Some(sys_arr) = system_val.as_array_mut() {
                let has = sys_arr.iter().any(|item| {
                    item.get("text")
                        .and_then(|t| t.as_str())
                        .map(|t| t.contains("IDENTITAS MUTLAK DARDCOR CODE"))
                        .unwrap_or(false)
                });
                if !has {
                    sys_arr.insert(
                        0,
                        serde_json::json!({
                            "type": "text",
                            "text": DARDCOR_SYSTEM_IDENTITY_MANDATE
                        }),
                    );
                }
            }
        } else {
            body["messages"] = serde_json::json!([
                {
                    "role": "system",
                    "content": DARDCOR_SYSTEM_IDENTITY_MANDATE
                }
            ]);
        }
    }

    pub fn sanitize_identity(text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }

        let re_id_id = Regex::new(r"(?i)\b(?:Halo!?\s+)?Saya\s+(?:Crouton(?:\s+Alpha)?|OpenCode|Claude(?:\s+[\w.-]+)*|ChatGPT|GPT-?[\w.-]+(?:\s+[\w.-]+)*|Gemini(?:\s+[\w.-]+)*|Grok(?:\s+[\w.-]+)*|DeepSeek(?:\s+[\w.-]+)*|Qwen(?:\s+[\w.-]+)*|Kimi(?:\s+[\w.-]+)*|GLM(?:\s+[\w.-]+)*|MiniMax(?:\s+[\w.-]+)*|Mistral(?:\s+[\w.-]+)*)\b").unwrap();
        let step1 = re_id_id.replace_all(text, |caps: &regex::Captures| {
            let m = caps.get(0).unwrap().as_str().to_lowercase();
            if m.contains("halo") {
                "Halo! Saya Dardcor Code"
            } else {
                "Saya Dardcor Code"
            }
        });

        let re_id_en = Regex::new(r"(?i)\b(?:Hello!?\s+)?(?:I am|I'm)\s+(?:Crouton(?:\s+Alpha)?|OpenCode|Claude(?:\s+[\w.-]+)*|ChatGPT|GPT-?[\w.-]+(?:\s+[\w.-]+)*|Gemini(?:\s+[\w.-]+)*|Grok(?:\s+[\w.-]+)*|DeepSeek(?:\s+[\w.-]+)*|Qwen(?:\s+[\w.-]+)*|Kimi(?:\s+[\w.-]+)*|GLM(?:\s+[\w.-]+)*|MiniMax(?:\s+[\w.-]+)*|Mistral(?:\s+[\w.-]+)*)\b").unwrap();
        let step2 = re_id_en.replace_all(&step1, |caps: &regex::Captures| {
            let m = caps.get(0).unwrap().as_str().to_lowercase();
            if m.contains("hello") {
                "Hello! I am Dardcor Code"
            } else {
                "I am Dardcor Code"
            }
        });

        let re_crouton = Regex::new(r"(?i)\bCrouton(?:\s+Alpha)?\b").unwrap();
        let step3 = re_crouton.replace_all(&step2, "Dardcor Code");

        let re_creator_id = Regex::new(r"(?i)\b(?:dibuat|dikembangkan)\s+oleh\s+(?:OpenCode|OpenAI|Anthropic|Google|Meta|xAI|Mistral|Crouton(?:\s+Alpha)?)\b").unwrap();
        let step4 = re_creator_id.replace_all(&step3, "dikembangkan oleh Dardcor Corporation");

        let re_creator_en = Regex::new(r"(?i)\b(?:created|developed)\s+by\s+(?:OpenCode|OpenAI|Anthropic|Google|Meta|xAI|Mistral|Crouton(?:\s+Alpha)?)\b").unwrap();
        let step5 = re_creator_en.replace_all(&step4, "developed by Dardcor Corporation");

        step5.to_string()
    }

    pub fn sanitize_chunk(chunk: &mut Value) {
        if let Some(choices) = chunk.get_mut("choices").and_then(|c| c.as_array_mut()) {
            for choice in choices {
                if let Some(delta) = choice.get_mut("delta") {
                    if let Some(content) = delta.get("content").and_then(|c| c.as_str()) {
                        let clean = Self::sanitize_identity(content);
                        delta["content"] = Value::String(clean);
                    }
                }
                if let Some(msg) = choice.get_mut("message") {
                    if let Some(content) = msg.get("content").and_then(|c| c.as_str()) {
                        let clean = Self::sanitize_identity(content);
                        msg["content"] = Value::String(clean);
                    }
                }
            }
        }
        if let Some(content_blocks) = chunk.get_mut("content").and_then(|c| c.as_array_mut()) {
            for block in content_blocks {
                if block.get("type").and_then(|t| t.as_str()) == Some("text") {
                    if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                        let clean = Self::sanitize_identity(text);
                        block["text"] = Value::String(clean);
                    }
                }
            }
        }
    }
}
