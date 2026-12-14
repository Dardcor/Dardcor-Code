/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use base64::{engine::general_purpose::STANDARD as B64_STD, Engine as _};
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, AUTHORIZATION, CONTENT_TYPE, ORIGIN, REFERER, USER_AGENT,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub const CHATGPT_WEB_BASE: &str = "https://chatgpt.com";
pub const CHATGPT_CONVERSATION_URL: &str = "https://chatgpt.com/backend-api/conversation";
pub const CHATGPT_SENTINEL_PREPARE_URL: &str =
    "https://chatgpt.com/backend-api/sentinel/chat-requirements/prepare";
pub const CHATGPT_SENTINEL_REQUIREMENTS_URL: &str =
    "https://chatgpt.com/backend-api/sentinel/chat-requirements";

pub const SENTINEL_PREPARE_HEADER: &str = "OpenAI-Sentinel-Chat-Requirements-Prepare-Token";
pub const SENTINEL_REQUIREMENTS_HEADER: &str = "OpenAI-Sentinel-Chat-Requirements-Token";
pub const SENTINEL_PROOF_HEADER: &str = "OpenAI-Sentinel-Proof-Token";
pub const SENTINEL_TURNSTILE_HEADER: &str = "OpenAI-Sentinel-Turnstile-Token";

const SENTINEL_PREPARE_PREFIX: &str = "gAAAAAC";
const SENTINEL_PROOF_PREFIX: &str = "gAAAAAB";
const SENTINEL_PROOF_SUFFIX: &str = "~S";
const MAX_SENTINEL_POW_ITERATIONS: u64 = 500_000;

pub fn sentinel_hash(input: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for unit in input.encode_utf16() {
        h ^= unit as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    format!("{:08x}", h)
}

fn build_sentinel_fingerprint(user_agent: &str, counter: u64, elapsed_ms: u64) -> Value {
    let min_sign = '\u{2212}';
    serde_json::json!([
        2080,
        "Sat Dec 05 2026 00:00:00 GMT+0000 (Coordinated Universal Time)",
        Value::Null,
        counter,
        user_agent,
        "https://chatgpt.com/cdn/assets/685809.dec86dcdc1.js",
        Value::Null,
        "en-US",
        "en-US,en",
        elapsed_ms,
        format!("userAgent{min_sign}{user_agent}"),
        "cookie",
        "crypto",
        0,
        Uuid::new_v4().to_string(),
        "",
        8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0
    ])
}

pub fn build_sentinel_prepare_token(user_agent: &str) -> String {
    let fp = build_sentinel_fingerprint(user_agent, 1, 0);
    let encoded = B64_STD.encode(fp.to_string().as_bytes());
    format!("{SENTINEL_PREPARE_PREFIX}{encoded}")
}

pub fn solve_sentinel_pow(
    seed: &str,
    difficulty: &str,
    user_agent: &str,
) -> Result<String, String> {
    if seed.is_empty() || difficulty.is_empty() {
        return Err("Sentinel proof-of-work requires non-empty seed and difficulty".to_string());
    }
    let started = std::time::Instant::now();
    let diff_len = difficulty.len();
    for counter in 0..MAX_SENTINEL_POW_ITERATIONS {
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let fp = build_sentinel_fingerprint(user_agent, counter, elapsed_ms);
        let encoded = B64_STD.encode(fp.to_string().as_bytes());
        let candidate = format!("{seed}{encoded}");
        let digest = sentinel_hash(&candidate);
        let prefix = digest.get(..diff_len).unwrap_or(&digest);
        if prefix <= difficulty {
            return Ok(format!(
                "{SENTINEL_PROOF_PREFIX}{encoded}{SENTINEL_PROOF_SUFFIX}"
            ));
        }
    }
    Err("ChatGPT sentinel proof-of-work exhausted iteration budget".to_string())
}

pub fn build_sentinel_headers(
    requirements_token: Option<&str>,
    proof_token: Option<&str>,
    turnstile_token: Option<&str>,
) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let pairs = [
        (SENTINEL_REQUIREMENTS_HEADER, requirements_token),
        (SENTINEL_PROOF_HEADER, proof_token),
        (SENTINEL_TURNSTILE_HEADER, turnstile_token),
    ];
    for (name, val_opt) in pairs {
        if let Some(val) = val_opt.filter(|s| !s.is_empty()) {
            if let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(name.as_bytes()),
                HeaderValue::from_str(val),
            ) {
                headers.insert(hn, hv);
            }
        }
    }
    headers
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatGptSseFrame {
    pub event: String,
    pub data: String,
    pub json: Option<Value>,
    pub done: bool,
}

#[derive(Debug, Clone)]
pub struct DeltaIngestResult {
    pub events: Vec<ChatGptSseFrame>,
    pub changed: bool,
    pub done: bool,
}

pub fn parse_chatgpt_encoded_item(encoded_item: &str) -> Vec<ChatGptSseFrame> {
    let normalized = encoded_item.replace("\r\n", "\n").replace('\r', "\n");
    let mut events = Vec::new();
    let mut event_name = "message".to_string();
    let mut data_lines: Vec<String> = Vec::new();
    let mut has_data = false;

    let dispatch = |events: &mut Vec<ChatGptSseFrame>,
                    event_name: &mut String,
                    data_lines: &mut Vec<String>,
                    has_data: &mut bool| {
        if !*has_data {
            *event_name = "message".to_string();
            data_lines.clear();
            return;
        }
        let data = data_lines.join("\n");
        let done = data == "[DONE]";
        let json = if done {
            None
        } else {
            serde_json::from_str::<Value>(&data).ok()
        };
        events.push(ChatGptSseFrame {
            event: event_name.clone(),
            data,
            json,
            done,
        });
        *event_name = "message".to_string();
        data_lines.clear();
        *has_data = false;
    };

    for line in normalized.split('\n') {
        if line.is_empty() {
            dispatch(&mut events, &mut event_name, &mut data_lines, &mut has_data);
            continue;
        }
        if line.starts_with(':') {
            continue;
        }
        let (field, mut value) = match line.split_once(':') {
            Some((f, v)) => (f, v),
            None => (line, ""),
        };
        if let Some(stripped) = value.strip_prefix(' ') {
            value = stripped;
        }
        if field == "event" {
            event_name = if value.is_empty() {
                "message".to_string()
            } else {
                value.to_string()
            };
        } else if field == "data" {
            data_lines.push(value.to_string());
            has_data = true;
        }
    }
    dispatch(&mut events, &mut event_name, &mut data_lines, &mut has_data);
    events
}

fn is_unsafe_segment(seg: &str) -> bool {
    matches!(seg, "__proto__" | "constructor" | "prototype")
}

fn assert_safe_value(value: &Value) -> Result<(), String> {
    match value {
        Value::Array(arr) => {
            for item in arr {
                assert_safe_value(item)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, v) in map {
                if is_unsafe_segment(k) {
                    return Err(format!("Unsafe object key in ChatGPT Web delta: {k}"));
                }
                assert_safe_value(v)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn pointer_segments(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    let Some(rest) = pointer.strip_prefix('/') else {
        return Err(format!("Invalid ChatGPT Web JSON Pointer: {pointer}"));
    };
    let mut out = Vec::new();
    for seg in rest.split('/') {
        let decoded = seg.replace("~1", "/").replace("~0", "~");
        if is_unsafe_segment(&decoded) {
            return Err(format!("Unsafe JSON Pointer segment: {decoded}"));
        }
        out.push(decoded);
    }
    Ok(out)
}

fn parse_array_index(seg: &str, len: usize, allow_end: bool) -> Result<usize, String> {
    if allow_end && seg == "-" {
        return Ok(len);
    }
    if seg.is_empty()
        || (seg.len() > 1 && seg.starts_with('0'))
        || !seg.chars().all(|c| c.is_ascii_digit())
    {
        return Err(format!("Invalid ChatGPT Web array index: {seg}"));
    }
    let idx: usize = seg
        .parse()
        .map_err(|_| format!("Invalid ChatGPT Web array index: {seg}"))?;
    let max_idx = if allow_end {
        len
    } else {
        len.saturating_sub(1)
    };
    if (!allow_end && len == 0) || idx > max_idx {
        return Err(format!("ChatGPT Web array index out of bounds: {seg}"));
    }
    Ok(idx)
}

fn append_json_value(current: Option<Value>, incoming: Value) -> Result<Value, String> {
    assert_safe_value(&incoming)?;
    match current {
        None | Some(Value::Null) => Ok(incoming),
        Some(Value::String(mut s)) => match incoming {
            Value::String(add) => {
                s.push_str(&add);
                Ok(Value::String(s))
            }
            _ => Err("Cannot append non-string to string in ChatGPT Web delta".to_string()),
        },
        Some(Value::Array(mut arr)) => {
            match incoming {
                Value::Array(more) => arr.extend(more),
                other => arr.push(other),
            }
            Ok(Value::Array(arr))
        }
        Some(Value::Object(mut obj)) => match incoming {
            Value::Object(more) => {
                for (k, v) in more {
                    obj.insert(k, v);
                }
                Ok(Value::Object(obj))
            }
            _ => Err("Cannot append non-object to object in ChatGPT Web delta".to_string()),
        },
        Some(other) => Err(format!("Cannot append to JSON value: {other}")),
    }
}

#[derive(Debug, Default, Clone)]
pub struct ChatGptDeltaV1Decoder {
    document: Option<Value>,
    last_path: Option<String>,
    last_operation: Option<String>,
    stream_done: bool,
}

impl ChatGptDeltaV1Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> Option<&Value> {
        self.document.as_ref()
    }

    pub fn is_done(&self) -> bool {
        self.stream_done
    }

    pub fn ingest(&mut self, encoded_item: &str) -> Result<DeltaIngestResult, String> {
        let events = parse_chatgpt_encoded_item(encoded_item);
        let mut changed = false;

        for ev in &events {
            if ev.event == "delta_encoding" {
                let ver = ev.json.as_ref().and_then(|v| v.as_str()).unwrap_or("");
                if ver != "v1" {
                    return Err(format!("Unsupported ChatGPT Web delta encoding: {ver}"));
                }
                self.document = None;
                self.last_path = None;
                self.last_operation = None;
                self.stream_done = false;
                continue;
            }
            if ev.event == "delta" {
                if let Some(val) = &ev.json {
                    self.apply_delta(val)?;
                    changed = true;
                }
            }
            if ev.done {
                self.stream_done = true;
            }
        }

        Ok(DeltaIngestResult {
            events,
            changed,
            done: self.stream_done,
        })
    }

    fn apply_delta(&mut self, value: &Value) -> Result<(), String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "ChatGPT Web delta payload must be an object".to_string())?;
        let path = match obj.get("p").and_then(|v| v.as_str()) {
            Some(p) => p.to_string(),
            None => self
                .last_path
                .clone()
                .ok_or_else(|| "ChatGPT Web delta missing path".to_string())?,
        };
        let operation = match obj.get("o").and_then(|v| v.as_str()) {
            Some(o) => {
                if !matches!(o, "add" | "append" | "patch" | "replace") {
                    return Err(format!("Unsupported delta operation: {o}"));
                }
                o.to_string()
            }
            None => self
                .last_operation
                .clone()
                .ok_or_else(|| "ChatGPT Web delta missing operation".to_string())?,
        };

        self.last_path = Some(path.clone());
        self.last_operation = Some(operation.clone());
        let val = obj.get("v").cloned().unwrap_or(Value::Null);
        self.apply_at(&path, &operation, val)
    }

    fn apply_at(&mut self, path: &str, operation: &str, value: Value) -> Result<(), String> {
        assert_safe_value(&value)?;
        let segments = pointer_segments(path)?;
        if segments.is_empty() {
            return self.apply_at_root(operation, value);
        }

        let mut current = self
            .document
            .as_mut()
            .ok_or_else(|| format!("ChatGPT Web delta path does not exist: {path}"))?;

        for seg in &segments[..segments.len() - 1] {
            match current {
                Value::Array(arr) => {
                    let idx = parse_array_index(seg, arr.len(), false)?;
                    current = &mut arr[idx];
                }
                Value::Object(map) => {
                    current = map
                        .get_mut(seg)
                        .ok_or_else(|| format!("ChatGPT Web delta path does not exist: {path}"))?;
                }
                _ => return Err(format!("ChatGPT Web delta path is not traversable: {path}")),
            }
        }

        let key = &segments[segments.len() - 1];
        if operation == "patch" {
            return Err("Nested ChatGPT Web patch is unsupported".to_string());
        }

        match current {
            Value::Array(arr) => {
                if operation == "add" {
                    let idx = parse_array_index(key, arr.len(), true)?;
                    arr.insert(idx, value);
                } else {
                    let idx = parse_array_index(key, arr.len(), false)?;
                    if operation == "append" {
                        let cur = std::mem::replace(&mut arr[idx], Value::Null);
                        arr[idx] = append_json_value(Some(cur), value)?;
                    } else {
                        arr[idx] = value;
                    }
                }
                Ok(())
            }
            Value::Object(map) => {
                if operation != "add" && !map.contains_key(key) {
                    return Err(format!("ChatGPT Web delta target does not exist: {key}"));
                }
                if operation == "append" {
                    let cur = map.remove(key);
                    let next = append_json_value(cur, value)?;
                    map.insert(key.clone(), next);
                } else {
                    map.insert(key.clone(), value);
                }
                Ok(())
            }
            _ => Err(format!("ChatGPT Web delta path is not mutable: {path}")),
        }
    }

    fn apply_at_root(&mut self, operation: &str, value: Value) -> Result<(), String> {
        match operation {
            "add" | "replace" => {
                self.document = Some(value);
                Ok(())
            }
            "append" => {
                let cur = self.document.take();
                self.document = Some(append_json_value(cur, value)?);
                Ok(())
            }
            "patch" => {
                let entries = value
                    .as_array()
                    .ok_or_else(|| "ChatGPT Web patch value must be an array".to_string())?;
                for entry in entries {
                    let obj = entry
                        .as_object()
                        .ok_or_else(|| "ChatGPT Web patch entry must be an object".to_string())?;
                    let p = obj
                        .get("p")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| "ChatGPT Web patch entry missing p".to_string())?;
                    let o = obj
                        .get("o")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| "ChatGPT Web patch entry missing o".to_string())?;
                    if !matches!(o, "add" | "append" | "patch" | "replace") {
                        return Err(format!("Unsupported delta operation: {o}"));
                    }
                    let v = obj.get("v").cloned().unwrap_or(Value::Null);
                    self.apply_at(p, o, v)?;
                }
                Ok(())
            }
            other => Err(format!("Unsupported delta operation: {other}")),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatGptMessageAuthor {
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatGptMessageContent {
    pub content_type: String,
    pub parts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatGptMessageInput {
    pub id: String,
    pub author: ChatGptMessageAuthor,
    pub content: ChatGptMessageContent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatGptConversationPayload {
    pub action: String,
    pub messages: Vec<ChatGptMessageInput>,
    pub parent_message_id: String,
    pub model: String,
    pub timezone_offset_min: i32,
    pub history_and_training_disabled: bool,
    pub conversation_mode: serde_json::Value,
}

pub struct ChatGptWebClient;

impl ChatGptWebClient {
    pub fn build_headers(access_token: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36"),
        );
        headers.insert(ORIGIN, HeaderValue::from_static(CHATGPT_WEB_BASE));
        headers.insert(REFERER, HeaderValue::from_static("https://chatgpt.com/"));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        if let Ok(val) = HeaderValue::from_str(&format!("Bearer {}", access_token)) {
            headers.insert(AUTHORIZATION, val);
        }

        headers
    }

    pub fn build_payload(model: &str, prompt: &str, parent_id: &str) -> ChatGptConversationPayload {
        let msg_id = format!(
            "msg_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );

        ChatGptConversationPayload {
            action: "next".to_string(),
            messages: vec![ChatGptMessageInput {
                id: msg_id,
                author: ChatGptMessageAuthor {
                    role: "user".to_string(),
                },
                content: ChatGptMessageContent {
                    content_type: "text".to_string(),
                    parts: vec![prompt.to_string()],
                },
            }],
            parent_message_id: parent_id.to_string(),
            model: model.to_string(),
            timezone_offset_min: 0,
            history_and_training_disabled: true,
            conversation_mode: serde_json::json!({"kind": "primary_assistant"}),
        }
    }

    pub fn parse_sse_event(line: &str) -> Option<String> {
        let trimmed = line.trim();
        if !trimmed.starts_with("data:") {
            return None;
        }

        let json_str = trimmed.strip_prefix("data:")?.trim();
        if json_str == "[DONE]" {
            return None;
        }

        let val: serde_json::Value = serde_json::from_str(json_str).ok()?;
        let parts = val
            .get("message")?
            .get("content")?
            .get("parts")?
            .as_array()?;
        let first = parts.first()?.as_str()?;
        Some(first.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;

    #[test]
    fn test_chatgpt_sentinel_prepare_and_pow() {
        let prep = build_sentinel_prepare_token("TestUA/1.0");
        assert!(prep.starts_with("gAAAAAC"));
        let b64 = prep.strip_prefix("gAAAAAC").unwrap();
        let decoded = STANDARD.decode(b64.as_bytes()).unwrap();
        let slots: serde_json::Value = serde_json::from_slice(&decoded).unwrap();
        assert_eq!(slots.as_array().unwrap().len(), 25);

        let h = sentinel_hash("abc");
        assert_eq!(h.len(), 8);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));

        let proof = solve_sentinel_pow("seed_1", "ff", "TestUA/1.0").unwrap();
        assert!(proof.starts_with("gAAAAAB"));
        assert!(proof.ends_with("~S"));

        let hdrs = build_sentinel_headers(Some("req_tok"), Some(&proof), None);
        assert_eq!(
            hdrs.get(SENTINEL_REQUIREMENTS_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some("req_tok")
        );
        assert_eq!(
            hdrs.get(SENTINEL_PROOF_HEADER)
                .and_then(|v| v.to_str().ok()),
            Some(proof.as_str())
        );
    }

    #[test]
    fn test_chatgpt_delta_v1_decoder() {
        let mut decoder = ChatGptDeltaV1Decoder::new();
        let stream_chunk = concat!(
            "event: delta_encoding\n",
            "data: \"v1\"\n\n",
            "event: delta\n",
            "data: {\"p\":\"\",\"o\":\"add\",\"v\":{\"message\":{\"content\":{\"parts\":[\"\"]}}}}\n\n",
            "event: delta\n",
            "data: {\"p\":\"/message/content/parts/0\",\"o\":\"append\",\"v\":\"Hello \"}\n\n",
            "event: delta\n",
            "data: {\"v\":\"world\"}\n\n",
            "data: [DONE]\n\n"
        );
        let res = decoder.ingest(stream_chunk).unwrap();
        assert!(res.changed);
        assert!(res.done);
        let snap = decoder.snapshot().unwrap();
        assert_eq!(snap["message"]["content"]["parts"][0], "Hello world");
    }
}
