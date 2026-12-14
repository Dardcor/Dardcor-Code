/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireFormat {
    OpenAiChat,
    AnthropicMessages,
    Gemini,
    OpenAiResponses,
    Ollama,
}

impl WireFormat {
    pub fn from_provider_format(fmt: &str) -> Self {
        match fmt.to_lowercase().as_str() {
            "claude" | "anthropic" => Self::AnthropicMessages,
            "gemini" | "gemini-cli" | "vertex" | "antigravity" => Self::Gemini,
            "openai-responses" => Self::OpenAiResponses,
            "ollama" => Self::Ollama,
            _ => Self::OpenAiChat,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiChatMessage {
    pub role: String,
    pub content: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAiChatRequest {
    pub model: String,
    pub messages: Vec<OpenAiChatMessage>,
    #[serde(default)]
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnthropicMessage {
    pub role: String,
    pub content: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnthropicRequest {
    pub model: String,
    pub messages: Vec<AnthropicMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub max_tokens: u32,
    #[serde(default)]
    pub stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn extract_text_from_value(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|item| {
                if let Some(s) = item.as_str() {
                    Some(s.to_string())
                } else if item.get("type").and_then(|v| v.as_str()) == Some("text")
                    || item.get("type").and_then(|v| v.as_str()) == Some("input_text")
                    || item.get("type").and_then(|v| v.as_str()) == Some("output_text")
                {
                    item.get("text")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                } else {
                    item.get("text")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub const DEFAULT_GEMINI_THOUGHT_SIGNATURE: &str = "EuwGCukGAXLI2nxwZIq54WWSoL/YN0P3TsDZ7zRnLi8g0S4aVr2HUGxvaHKySuY6HAVzcE0GPGjXrytLIldxthSvfxgUlJh6Qa9Z+Oj5QZBlYdg6HaJ6yuY5R7waE6rdwBsRf7Ft2j3DJ9rMi9qhWFqApewYtPhls3VHtuvND3l8Rm09+lbAXQs6KKWEWrxNLKTBkfpMgXhRERc/TQRMZu1twAablm6/Zk1tsYRvfWKLsNbeKF+CCojJdXJKvnR/8Ouuoa+Y2Ti20hcW7aZIIjZDFYPU//k6Ybmhg69J/imbFai2ckhfLaisqdDkdoIiBJScTOUvYqP6AE9d4MsydSC+UlhIMk4hoP76R8vUSCZRMkjOaDXstf/QoVZKbt94wyRZgAJ1G0BqI8L5ow86kLpA4wJEtxsRGymOE4bKUvApveBakYDNM9APkf+LbtbzWSseGjoZcSlycF9iN8Q2XNYKRrHbv3Lr5Y8JjdH/5y/6SHkNehTEZugaeGnSPSyCTWto1kQgHpxdWmhkLfJGNUGLmue7Mesj4TSms4J33mRpYVhNB/J333FCqIP0hr/E7BkkjEn7yZ4X7SQlh+xKPurapsnHRwiKmtsilmEFrnTE9iQr+pMr6M29qqFNv1tr5yumbaJw8JW9sB15tNsRv+dW6BjNanbsKz7HCgKUBc8tGy+7YuhXzAfViyRefcjK7eZW0Fbyt7AbybJTKz78W8NH7ye6LAwzOebXpeZ4D43fNIt8bKh26qgduSQv/7o+pAflkuqHZ99YWgHQ8h8OkZFi3eOiSYjsjhdZ/czWOdoPI/OnqIldzMPF5YlrKBLFX8VhRKVmqgsmWf5PHGulHhMkVlS+XG2UIseGy69ARa93D78Gsa+1n1kJr7EEB7Rh+27vUMxVYLdz1yMSvE5nalTAlg/ZeG8+XQ0cHuAI3KbQpHW2Q++RdXfm5JzD5WdJZUU+Zn8t8UUn85BH4RxZLeE0qJikgSsKoYVBc6YhiMjhPgkR95ReimY4Z0xCJdRo1gjexOFeODZMpQF6Yxnoic7IrdgsFA3iePTbFnPp3IAM1fAThWhXJUn3QInUOTd5o1qmTmn6REbL15g/JQNl+dqUoPkhleeb2V3kjqp1okmO3wMZbPknR3S1LZNmlS72/iBQUm+n2b/RCn4PjmM2";

pub fn sanitize_gemini_fn_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let prefixed = if cleaned.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        cleaned
    } else {
        format!("_{cleaned}")
    };
    prefixed.chars().take(64).collect()
}

pub fn clean_gemini_schema(mut val: Value) -> Value {
    if let Some(obj) = val.as_object_mut() {
        obj.remove("$schema");
        obj.remove("$id");
        obj.remove("$defs");
        obj.remove("definitions");
        obj.remove("additionalProperties");
        obj.remove("default");
        obj.remove("examples");
        obj.remove("title");
        obj.remove("exclusiveMinimum");
        obj.remove("exclusiveMaximum");
        if let Some(cval) = obj.remove("const") {
            obj.insert("enum".to_string(), Value::Array(vec![cval]));
        }
        if let Some(tarr) = obj.get("type").and_then(|v| v.as_array()).cloned() {
            let primary = tarr
                .iter()
                .filter_map(|v| v.as_str())
                .find(|s| *s != "null")
                .unwrap_or("string")
                .to_string();
            obj.insert("type".to_string(), Value::String(primary));
        }
        if let Some(props) = obj.get_mut("properties").and_then(|v| v.as_object_mut()) {
            let keys: Vec<String> = props.keys().cloned().collect();
            for k in keys {
                if let Some(v) = props.remove(&k) {
                    props.insert(k, clean_gemini_schema(v));
                }
            }
        }
        if let Some(items) = obj.remove("items") {
            obj.insert("items".to_string(), clean_gemini_schema(items));
        }
        for key in ["anyOf", "oneOf", "allOf"] {
            if let Some(Value::Array(arr)) = obj.remove(key) {
                if let Some(first_non_null) = arr
                    .into_iter()
                    .find(|v| v.get("type").and_then(|t| t.as_str()) != Some("null"))
                {
                    let cleaned_sub = clean_gemini_schema(first_non_null);
                    if let Some(sub_obj) = cleaned_sub.as_object() {
                        for (sk, sv) in sub_obj {
                            obj.entry(sk.clone()).or_insert_with(|| sv.clone());
                        }
                    }
                }
            }
        }
    }
    val
}

pub struct ProtocolTranslator;

impl ProtocolTranslator {
    pub fn openai_to_anthropic(req: &OpenAiChatRequest) -> AnthropicRequest {
        let mut system_prompt = None;
        let mut anthropic_messages = Vec::new();

        for msg in &req.messages {
            if msg.role == "system" || msg.role == "developer" {
                let text = extract_text_from_value(&msg.content);
                if !text.is_empty() {
                    system_prompt = Some(match system_prompt {
                        Some(prev) => format!("{}\n\n{}", prev, text),
                        None => text,
                    });
                }
            } else {
                anthropic_messages.push(AnthropicMessage {
                    role: if msg.role == "assistant" {
                        "assistant".to_string()
                    } else {
                        "user".to_string()
                    },
                    content: msg.content.clone(),
                });
            }
        }

        AnthropicRequest {
            model: req.model.clone(),
            messages: anthropic_messages,
            system: system_prompt,
            max_tokens: req.max_tokens.unwrap_or(8192),
            stream: req.stream,
            temperature: req.temperature,
        }
    }

    pub fn anthropic_to_openai(req: &AnthropicRequest) -> OpenAiChatRequest {
        let mut openai_messages = Vec::new();

        if let Some(ref sys) = req.system {
            openai_messages.push(OpenAiChatMessage {
                role: "system".to_string(),
                content: Value::String(sys.clone()),
                name: None,
            });
        }

        for msg in &req.messages {
            openai_messages.push(OpenAiChatMessage {
                role: msg.role.clone(),
                content: msg.content.clone(),
                name: None,
            });
        }

        OpenAiChatRequest {
            model: req.model.clone(),
            messages: openai_messages,
            stream: req.stream,
            temperature: req.temperature,
            max_tokens: Some(req.max_tokens),
        }
    }

    pub fn translate_request(
        from: WireFormat,
        to: WireFormat,
        body: &Value,
        target_model: &str,
        stream: bool,
    ) -> Value {
        let openai_canonical = match from {
            WireFormat::OpenAiChat => {
                let mut cloned = body.clone();
                if let Some(obj) = cloned.as_object_mut() {
                    obj.insert("model".to_string(), Value::String(target_model.to_string()));
                    obj.insert("stream".to_string(), Value::Bool(stream));
                }
                cloned
            }
            WireFormat::AnthropicMessages => {
                Self::anthropic_req_to_openai_json(body, target_model, stream)
            }
            WireFormat::OpenAiResponses => {
                Self::responses_req_to_openai_json(body, target_model, stream)
            }
            WireFormat::Gemini => Self::gemini_req_to_openai_json(body, target_model, stream),
            WireFormat::Ollama => Self::ollama_req_to_openai_json(body, target_model, stream),
        };

        if from == to {
            let mut direct = body.clone();
            if let Some(obj) = direct.as_object_mut() {
                if to != WireFormat::Gemini {
                    obj.insert("model".to_string(), Value::String(target_model.to_string()));
                    obj.insert("stream".to_string(), Value::Bool(stream));
                }
            }
            return direct;
        }

        match to {
            WireFormat::OpenAiChat => openai_canonical,
            WireFormat::AnthropicMessages => {
                Self::openai_req_to_anthropic_json(&openai_canonical, target_model, stream)
            }
            WireFormat::Gemini => Self::openai_req_to_gemini_json(&openai_canonical),
            WireFormat::OpenAiResponses => {
                Self::openai_req_to_responses_json(&openai_canonical, target_model, stream)
            }
            WireFormat::Ollama => {
                Self::openai_req_to_ollama_json(&openai_canonical, target_model, stream)
            }
        }
    }

    pub fn translate_response(
        from: WireFormat,
        to: WireFormat,
        body: &Value,
        model: &str,
    ) -> Value {
        if from == to {
            return body.clone();
        }

        let openai_resp = match from {
            WireFormat::OpenAiChat => body.clone(),
            WireFormat::AnthropicMessages => Self::anthropic_resp_to_openai_json(body, model),
            WireFormat::Gemini => Self::gemini_resp_to_openai_json(body, model),
            WireFormat::OpenAiResponses => Self::responses_resp_to_openai_json(body, model),
            WireFormat::Ollama => Self::ollama_resp_to_openai_json(body, model),
        };

        match to {
            WireFormat::OpenAiChat => openai_resp,
            WireFormat::AnthropicMessages => {
                Self::openai_resp_to_anthropic_json(&openai_resp, model)
            }
            WireFormat::OpenAiResponses => Self::openai_resp_to_responses_json(&openai_resp, model),
            WireFormat::Gemini => Self::openai_resp_to_gemini_json(&openai_resp, model),
            WireFormat::Ollama => Self::openai_resp_to_ollama_json(&openai_resp, model),
        }
    }

    pub fn openai_req_to_anthropic_json(req: &Value, model: &str, stream: bool) -> Value {
        let mut system_parts = Vec::new();
        let mut out_messages: Vec<Value> = Vec::new();

        if let Some(msgs) = req.get("messages").and_then(|v| v.as_array()) {
            for msg in msgs {
                let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                if role == "system" || role == "developer" {
                    let txt = msg
                        .get("content")
                        .map(extract_text_from_value)
                        .unwrap_or_default();
                    if !txt.is_empty() {
                        system_parts.push(txt);
                    }
                    continue;
                }

                if role == "tool" {
                    let tool_call_id = msg
                        .get("tool_call_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool_call");
                    let content_str = msg
                        .get("content")
                        .map(|v| {
                            if let Some(s) = v.as_str() {
                                s.to_string()
                            } else {
                                v.to_string()
                            }
                        })
                        .unwrap_or_default();
                    let block = json!({
                        "type": "tool_result",
                        "tool_use_id": tool_call_id,
                        "content": content_str
                    });
                    if let Some(last) = out_messages.last_mut() {
                        if last.get("role").and_then(|v| v.as_str()) == Some("user") {
                            if let Some(arr) =
                                last.get_mut("content").and_then(|v| v.as_array_mut())
                            {
                                arr.push(block);
                                continue;
                            }
                        }
                    }
                    out_messages.push(json!({ "role": "user", "content": [block] }));
                    continue;
                }

                let mut blocks: Vec<Value> = Vec::new();
                if let Some(content) = msg.get("content") {
                    match content {
                        Value::String(s) if !s.is_empty() => {
                            blocks.push(json!({ "type": "text", "text": s }));
                        }
                        Value::Array(parts) => {
                            for p in parts {
                                match p.get("type").and_then(|v| v.as_str()) {
                                    Some("text") => {
                                        if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                                            blocks.push(json!({ "type": "text", "text": t }));
                                        }
                                    }
                                    Some("image_url") => {
                                        if let Some(url) = p
                                            .get("image_url")
                                            .and_then(|u| u.get("url"))
                                            .and_then(|u| u.as_str())
                                        {
                                            if let Some(rest) = url.strip_prefix("data:") {
                                                if let Some((meta, b64)) =
                                                    rest.split_once(";base64,")
                                                {
                                                    blocks.push(json!({
                                                        "type": "image",
                                                        "source": {
                                                            "type": "base64",
                                                            "media_type": meta,
                                                            "data": b64
                                                        }
                                                    }));
                                                }
                                            } else {
                                                blocks.push(json!({
                                                    "type": "image",
                                                    "source": { "type": "url", "url": url }
                                                }));
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }

                if let Some(tool_calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tool_calls {
                        let id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("call_0");
                        let func = tc.get("function");
                        let name = func
                            .and_then(|f| f.get("name"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool");
                        let args_val = func
                            .and_then(|f| f.get("arguments"))
                            .map(|a| {
                                if let Some(s) = a.as_str() {
                                    serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({}))
                                } else {
                                    a.clone()
                                }
                            })
                            .unwrap_or_else(|| json!({}));
                        blocks.push(json!({
                            "type": "tool_use",
                            "id": id,
                            "name": name,
                            "input": args_val
                        }));
                    }
                }

                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "" }));
                }
                let mapped_role = if role == "assistant" {
                    "assistant"
                } else {
                    "user"
                };
                out_messages.push(json!({ "role": mapped_role, "content": blocks }));
            }
        }

        let max_tokens = req
            .get("max_completion_tokens")
            .or_else(|| req.get("max_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(8192);

        let mut payload = Map::new();
        payload.insert("model".to_string(), Value::String(model.to_string()));
        payload.insert("max_tokens".to_string(), Value::from(max_tokens));
        payload.insert("messages".to_string(), Value::Array(out_messages));
        payload.insert("stream".to_string(), Value::Bool(stream));

        if !system_parts.is_empty() {
            payload.insert(
                "system".to_string(),
                Value::String(system_parts.join("\n\n")),
            );
        }
        if let Some(temp) = req.get("temperature").and_then(|v| v.as_f64()) {
            payload.insert("temperature".to_string(), Value::from(temp));
        }
        if let Some(top_p) = req.get("top_p").and_then(|v| v.as_f64()) {
            payload.insert("top_p".to_string(), Value::from(top_p));
        }
        if let Some(stop) = req.get("stop") {
            let seqs = match stop {
                Value::String(s) => vec![Value::String(s.clone())],
                Value::Array(a) => a.clone(),
                _ => vec![],
            };
            if !seqs.is_empty() {
                payload.insert("stop_sequences".to_string(), Value::Array(seqs));
            }
        }
        if let Some(tools) = req.get("tools").and_then(|v| v.as_array()) {
            let mut anthropic_tools = Vec::new();
            for t in tools {
                if let Some(func) = t.get("function") {
                    let name = func.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    if name.is_empty() {
                        continue;
                    }
                    let desc = func
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let schema = func
                        .get("parameters")
                        .cloned()
                        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                    anthropic_tools.push(json!({
                        "name": name,
                        "description": desc,
                        "input_schema": schema
                    }));
                }
            }
            if !anthropic_tools.is_empty() {
                payload.insert("tools".to_string(), Value::Array(anthropic_tools));
            }
        }

        Value::Object(payload)
    }

    pub fn anthropic_req_to_openai_json(req: &Value, model: &str, stream: bool) -> Value {
        let mut messages: Vec<Value> = Vec::new();

        if let Some(sys) = req.get("system") {
            let text = extract_text_from_value(sys);
            if !text.is_empty() {
                messages.push(json!({ "role": "system", "content": text }));
            }
        }

        if let Some(in_msgs) = req.get("messages").and_then(|v| v.as_array()) {
            for msg in in_msgs {
                let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                match msg.get("content") {
                    Some(Value::String(s)) => {
                        messages.push(json!({ "role": role, "content": s }));
                    }
                    Some(Value::Array(blocks)) => {
                        let mut text_parts = Vec::new();
                        let mut tool_calls = Vec::new();
                        let mut tool_results = Vec::new();

                        for b in blocks {
                            match b.get("type").and_then(|v| v.as_str()) {
                                Some("text") => {
                                    if let Some(t) = b.get("text").and_then(|v| v.as_str()) {
                                        text_parts.push(t.to_string());
                                    }
                                }
                                Some("tool_use") => {
                                    let id =
                                        b.get("id").and_then(|v| v.as_str()).unwrap_or("call_0");
                                    let name =
                                        b.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                                    let input_str = b
                                        .get("input")
                                        .map(|v| v.to_string())
                                        .unwrap_or_else(|| "{}".to_string());
                                    tool_calls.push(json!({
                                        "id": id,
                                        "type": "function",
                                        "function": { "name": name, "arguments": input_str }
                                    }));
                                }
                                Some("tool_result") => {
                                    let id = b
                                        .get("tool_use_id")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("call_0");
                                    let txt = b
                                        .get("content")
                                        .map(extract_text_from_value)
                                        .unwrap_or_default();
                                    tool_results.push(json!({
                                        "role": "tool",
                                        "tool_call_id": id,
                                        "content": txt
                                    }));
                                }
                                _ => {}
                            }
                        }

                        if !tool_calls.is_empty() {
                            messages.push(json!({
                                "role": "assistant",
                                "content": if text_parts.is_empty() { Value::Null } else { Value::String(text_parts.join("\n")) },
                                "tool_calls": tool_calls
                            }));
                        } else if !text_parts.is_empty() {
                            messages
                                .push(json!({ "role": role, "content": text_parts.join("\n") }));
                        }

                        for tr in tool_results {
                            messages.push(tr);
                        }
                    }
                    _ => {}
                }
            }
        }

        let mut out = Map::new();
        out.insert("model".to_string(), Value::String(model.to_string()));
        out.insert("messages".to_string(), Value::Array(messages));
        out.insert("stream".to_string(), Value::Bool(stream));

        if let Some(mt) = req.get("max_tokens").and_then(|v| v.as_u64()) {
            out.insert("max_tokens".to_string(), Value::from(mt));
        }
        if let Some(temp) = req.get("temperature").and_then(|v| v.as_f64()) {
            out.insert("temperature".to_string(), Value::from(temp));
        }
        if let Some(top_p) = req.get("top_p").and_then(|v| v.as_f64()) {
            out.insert("top_p".to_string(), Value::from(top_p));
        }
        if let Some(seqs) = req.get("stop_sequences").and_then(|v| v.as_array()) {
            if !seqs.is_empty() {
                out.insert("stop".to_string(), Value::Array(seqs.clone()));
            }
        }
        if let Some(tools) = req.get("tools").and_then(|v| v.as_array()) {
            let openai_tools: Vec<Value> = tools
                .iter()
                .filter_map(|t| {
                    let name = t.get("name").and_then(|v| v.as_str())?;
                    Some(json!({
                        "type": "function",
                        "function": {
                            "name": name,
                            "description": t.get("description").and_then(|v| v.as_str()).unwrap_or(""),
                            "parameters": t.get("input_schema").cloned().unwrap_or_else(|| json!({ "type": "object", "properties": {} }))
                        }
                    }))
                })
                .collect();
            if !openai_tools.is_empty() {
                out.insert("tools".to_string(), Value::Array(openai_tools));
            }
        }

        Value::Object(out)
    }

    pub fn anthropic_resp_to_openai_json(resp: &Value, model: &str) -> Value {
        let mut text_parts = Vec::new();
        let mut reasoning_parts = Vec::new();
        let mut tool_calls = Vec::new();

        if let Some(blocks) = resp.get("content").and_then(|v| v.as_array()) {
            for b in blocks {
                match b.get("type").and_then(|v| v.as_str()) {
                    Some("text") => {
                        if let Some(t) = b.get("text").and_then(|v| v.as_str()) {
                            text_parts.push(t.to_string());
                        }
                    }
                    Some("thinking") => {
                        if let Some(t) = b.get("thinking").and_then(|v| v.as_str()) {
                            reasoning_parts.push(t.to_string());
                        }
                    }
                    Some("tool_use") => {
                        let id = b.get("id").and_then(|v| v.as_str()).unwrap_or("call_0");
                        let name = b.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let args = b
                            .get("input")
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "{}".to_string());
                        tool_calls.push(json!({
                            "id": id,
                            "type": "function",
                            "function": { "name": name, "arguments": args }
                        }));
                    }
                    _ => {}
                }
            }
        }

        let finish_reason = match resp.get("stop_reason").and_then(|v| v.as_str()) {
            Some("max_tokens") => "length",
            Some("tool_use") => "tool_calls",
            _ => "stop",
        };

        let prompt_tokens = resp
            .get("usage")
            .and_then(|u| u.get("input_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let completion_tokens = resp
            .get("usage")
            .and_then(|u| u.get("output_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let mut msg_obj = Map::new();
        msg_obj.insert("role".to_string(), Value::String("assistant".to_string()));
        msg_obj.insert(
            "content".to_string(),
            if text_parts.is_empty() && !tool_calls.is_empty() {
                Value::Null
            } else {
                Value::String(text_parts.join(""))
            },
        );
        if !reasoning_parts.is_empty() {
            msg_obj.insert(
                "reasoning_content".to_string(),
                Value::String(reasoning_parts.join("")),
            );
        }
        if !tool_calls.is_empty() {
            msg_obj.insert("tool_calls".to_string(), Value::Array(tool_calls));
        }

        let id = resp
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| format!("chatcmpl-{}", s))
            .unwrap_or_else(|| format!("chatcmpl-{}", Uuid::new_v4().simple()));

        json!({
            "id": id,
            "object": "chat.completion",
            "created": now_secs(),
            "model": resp.get("model").and_then(|v| v.as_str()).unwrap_or(model),
            "choices": [{
                "index": 0,
                "message": Value::Object(msg_obj),
                "finish_reason": finish_reason
            }],
            "usage": {
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": prompt_tokens + completion_tokens
            }
        })
    }

    pub fn openai_resp_to_anthropic_json(resp: &Value, model: &str) -> Value {
        let choice = resp
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());
        let message = choice.and_then(|c| c.get("message"));
        let mut content_blocks: Vec<Value> = Vec::new();

        if let Some(reasoning) = message
            .and_then(|m| m.get("reasoning_content"))
            .and_then(|v| v.as_str())
        {
            if !reasoning.is_empty() {
                content_blocks.push(json!({ "type": "thinking", "thinking": reasoning }));
            }
        }

        if let Some(text) = message
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
        {
            if !text.is_empty() {
                content_blocks.push(json!({ "type": "text", "text": text }));
            }
        }

        if let Some(tool_calls) = message
            .and_then(|m| m.get("tool_calls"))
            .and_then(|v| v.as_array())
        {
            for tc in tool_calls {
                let id = tc.get("id").and_then(|v| v.as_str()).unwrap_or("toolu_0");
                let func = tc.get("function");
                let name = func
                    .and_then(|f| f.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                let input = func
                    .and_then(|f| f.get("arguments"))
                    .and_then(|a| a.as_str())
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or_else(|| json!({}));
                content_blocks.push(json!({
                    "type": "tool_use",
                    "id": id,
                    "name": name,
                    "input": input
                }));
            }
        }

        if content_blocks.is_empty() {
            content_blocks.push(json!({ "type": "text", "text": "" }));
        }

        let stop_reason = match choice
            .and_then(|c| c.get("finish_reason"))
            .and_then(|v| v.as_str())
        {
            Some("length") => "max_tokens",
            Some("tool_calls") => "tool_use",
            _ => "end_turn",
        };

        let input_tokens = resp
            .get("usage")
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output_tokens = resp
            .get("usage")
            .and_then(|u| u.get("completion_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        json!({
            "id": resp.get("id").and_then(|v| v.as_str()).unwrap_or("msg_rust"),
            "type": "message",
            "role": "assistant",
            "model": resp.get("model").and_then(|v| v.as_str()).unwrap_or(model),
            "content": content_blocks,
            "stop_reason": stop_reason,
            "stop_sequence": Value::Null,
            "usage": {
                "input_tokens": input_tokens,
                "output_tokens": output_tokens
            }
        })
    }

    pub fn openai_req_to_gemini_json(req: &Value) -> Value {
        let mut system_parts = Vec::new();
        let mut contents: Vec<Value> = Vec::new();
        let mut tc_id_to_name: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();

        if let Some(msgs) = req.get("messages").and_then(|v| v.as_array()) {
            for msg in msgs {
                if msg.get("role").and_then(|v| v.as_str()) == Some("assistant") {
                    if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                        for tc in tcs {
                            if let (Some(id), Some(name)) = (
                                tc.get("id").and_then(|v| v.as_str()),
                                tc.get("function")
                                    .and_then(|f| f.get("name"))
                                    .and_then(|v| v.as_str()),
                            ) {
                                tc_id_to_name.insert(id.to_string(), sanitize_gemini_fn_name(name));
                            }
                        }
                    }
                }
            }

            let mut idx = 0usize;
            while idx < msgs.len() {
                let msg = &msgs[idx];
                let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                let text = msg
                    .get("content")
                    .map(extract_text_from_value)
                    .unwrap_or_default();

                if (role == "system" || role == "developer") && msgs.len() > 1 {
                    if !text.is_empty() {
                        system_parts.push(json!({ "text": text }));
                    }
                    idx += 1;
                    continue;
                }

                if role == "tool" {
                    let mut tool_parts = Vec::new();
                    while idx < msgs.len()
                        && msgs[idx].get("role").and_then(|v| v.as_str()) == Some("tool")
                    {
                        let tmsg = &msgs[idx];
                        let ttext = tmsg
                            .get("content")
                            .map(extract_text_from_value)
                            .unwrap_or_default();
                        let name = tmsg
                            .get("tool_call_id")
                            .and_then(|v| v.as_str())
                            .and_then(|cid| tc_id_to_name.get(cid).cloned())
                            .or_else(|| {
                                tmsg.get("name")
                                    .and_then(|v| v.as_str())
                                    .map(sanitize_gemini_fn_name)
                            })
                            .unwrap_or_else(|| "tool".to_string());
                        let parsed_resp = serde_json::from_str::<Value>(&ttext)
                            .ok()
                            .filter(|v| v.is_object())
                            .unwrap_or_else(|| json!({ "result": ttext }));
                        tool_parts.push(json!({
                            "functionResponse": {
                                "name": name,
                                "response": parsed_resp
                            }
                        }));
                        idx += 1;
                    }
                    if !tool_parts.is_empty() {
                        contents.push(json!({
                            "role": "user",
                            "parts": tool_parts
                        }));
                    }
                    continue;
                }

                let mut parts = Vec::new();
                if role == "assistant" {
                    if let Some(reasoning) = msg.get("reasoning_content").and_then(|v| v.as_str()) {
                        if !reasoning.is_empty() {
                            parts.push(json!({ "thought": true, "text": reasoning }));
                        }
                    }
                }
                if !text.is_empty() {
                    parts.push(json!({ "text": text }));
                }
                if let Some(tool_calls) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                    for (tc_idx, tc) in tool_calls.iter().enumerate() {
                        let func = tc.get("function");
                        let name = func
                            .and_then(|f| f.get("name"))
                            .and_then(|v| v.as_str())
                            .map(sanitize_gemini_fn_name)
                            .unwrap_or_else(|| "tool".to_string());
                        let args = func
                            .and_then(|f| f.get("arguments"))
                            .and_then(|a| {
                                if a.is_object() {
                                    Some(a.clone())
                                } else {
                                    a.as_str()
                                        .and_then(|s| serde_json::from_str::<Value>(s).ok())
                                }
                            })
                            .unwrap_or_else(|| json!({}));
                        let mut fc_obj = json!({
                            "name": name,
                            "args": args
                        });
                        if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                            fc_obj["id"] = Value::String(id.to_string());
                        }
                        let mut fc_part = json!({ "functionCall": fc_obj });
                        if tc_idx == 0 {
                            fc_part["thoughtSignature"] =
                                Value::String(DEFAULT_GEMINI_THOUGHT_SIGNATURE.to_string());
                        }
                        parts.push(fc_part);
                    }
                }
                if parts.is_empty() {
                    parts.push(json!({ "text": "" }));
                }
                let gem_role = if role == "assistant" { "model" } else { "user" };
                contents.push(json!({ "role": gem_role, "parts": parts }));
                idx += 1;
            }
        }

        let mut payload = Map::new();
        payload.insert("contents".to_string(), Value::Array(contents));
        if !system_parts.is_empty() {
            payload.insert(
                "systemInstruction".to_string(),
                json!({ "role": "user", "parts": system_parts }),
            );
        }

        let mut gen_cfg = Map::new();
        if let Some(temp) = req.get("temperature").and_then(|v| v.as_f64()) {
            gen_cfg.insert("temperature".to_string(), Value::from(temp));
        }
        if let Some(top_p) = req.get("top_p").and_then(|v| v.as_f64()) {
            gen_cfg.insert("topP".to_string(), Value::from(top_p));
        }
        if let Some(mt) = req
            .get("max_completion_tokens")
            .or_else(|| req.get("max_tokens"))
            .and_then(|v| v.as_u64())
        {
            gen_cfg.insert("maxOutputTokens".to_string(), Value::from(mt));
        }
        if !gen_cfg.is_empty() {
            payload.insert("generationConfig".to_string(), Value::Object(gen_cfg));
        }

        if let Some(tools) = req.get("tools").and_then(|v| v.as_array()) {
            let decls: Vec<Value> = tools
                .iter()
                .filter_map(|t| {
                    let f = t.get("function")?;
                    let name = sanitize_gemini_fn_name(f.get("name")?.as_str()?);
                    let raw_params = f
                        .get("parameters")
                        .cloned()
                        .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                    Some(json!({
                        "name": name,
                        "description": f.get("description").and_then(|v| v.as_str()).unwrap_or(""),
                        "parameters": clean_gemini_schema(raw_params)
                    }))
                })
                .collect();
            if !decls.is_empty() {
                payload.insert(
                    "tools".to_string(),
                    json!([{ "functionDeclarations": decls }]),
                );
            }
        }

        Value::Object(payload)
    }

    pub fn gemini_resp_to_openai_json(resp: &Value, model: &str) -> Value {
        let inner = resp.get("response").unwrap_or(resp);
        let candidate = inner
            .get("candidates")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());
        let mut text_parts = Vec::new();
        let mut reasoning_parts = Vec::new();
        let mut tool_calls = Vec::new();

        if let Some(parts) = candidate
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(|p| p.as_array())
        {
            for (idx, p) in parts.iter().enumerate() {
                let is_thought = p.get("thought").and_then(|v| v.as_bool()) == Some(true);
                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                    if is_thought {
                        reasoning_parts.push(t.to_string());
                    } else {
                        text_parts.push(t.to_string());
                    }
                }
                if let Some(fc) = p.get("functionCall") {
                    let name = fc.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                    let args = fc
                        .get("args")
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "{}".to_string());
                    let id = fc
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("call_gem_{}", idx));
                    tool_calls.push(json!({
                        "id": id,
                        "type": "function",
                        "function": { "name": name, "arguments": args }
                    }));
                }
            }
        }

        let finish_reason = match candidate
            .and_then(|c| c.get("finishReason"))
            .and_then(|v| v.as_str())
        {
            Some("MAX_TOKENS") => "length",
            _ if !tool_calls.is_empty() => "tool_calls",
            _ => "stop",
        };

        let usage_meta = inner
            .get("usageMetadata")
            .or_else(|| resp.get("usageMetadata"));
        let prompt_tokens = usage_meta
            .and_then(|u| u.get("promptTokenCount"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let completion_tokens = usage_meta
            .and_then(|u| u.get("candidatesTokenCount"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let mut msg_obj = Map::new();
        msg_obj.insert("role".to_string(), Value::String("assistant".to_string()));
        msg_obj.insert("content".to_string(), Value::String(text_parts.join("")));
        if !reasoning_parts.is_empty() {
            msg_obj.insert(
                "reasoning_content".to_string(),
                Value::String(reasoning_parts.join("")),
            );
        }
        if !tool_calls.is_empty() {
            msg_obj.insert("tool_calls".to_string(), Value::Array(tool_calls));
        }

        json!({
            "id": format!("chatcmpl-{}", Uuid::new_v4().simple()),
            "object": "chat.completion",
            "created": now_secs(),
            "model": model,
            "choices": [{
                "index": 0,
                "message": Value::Object(msg_obj),
                "finish_reason": finish_reason
            }],
            "usage": {
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": prompt_tokens + completion_tokens
            }
        })
    }

    pub fn responses_req_to_openai_json(req: &Value, model: &str, stream: bool) -> Value {
        let mut messages: Vec<Value> = Vec::new();

        if let Some(inst) = req.get("instructions").and_then(|v| v.as_str()) {
            if !inst.is_empty() {
                messages.push(json!({ "role": "system", "content": inst }));
            }
        }

        if let Some(existing) = req.get("messages").and_then(|v| v.as_array()) {
            for m in existing {
                messages.push(m.clone());
            }
        }

        if let Some(input) = req.get("input") {
            match input {
                Value::String(s) => {
                    messages.push(json!({ "role": "user", "content": s }));
                }
                Value::Array(items) => {
                    for item in items {
                        if let Some(s) = item.as_str() {
                            messages.push(json!({ "role": "user", "content": s }));
                            continue;
                        }
                        match item.get("type").and_then(|v| v.as_str()) {
                            Some("function_call_output") => {
                                messages.push(json!({
                                    "role": "tool",
                                    "tool_call_id": item.get("call_id").and_then(|v| v.as_str()).unwrap_or("call_0"),
                                    "content": item.get("output").and_then(|v| v.as_str()).unwrap_or("")
                                }));
                            }
                            Some("function_call") => {
                                messages.push(json!({
                                    "role": "assistant",
                                    "content": Value::Null,
                                    "tool_calls": [{
                                        "id": item.get("call_id").and_then(|v| v.as_str()).unwrap_or("call_0"),
                                        "type": "function",
                                        "function": {
                                            "name": item.get("name").and_then(|v| v.as_str()).unwrap_or("tool"),
                                            "arguments": item.get("arguments").and_then(|v| v.as_str()).unwrap_or("{}")
                                        }
                                    }]
                                }));
                            }
                            _ => {
                                let role =
                                    item.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                                let text = item
                                    .get("content")
                                    .map(extract_text_from_value)
                                    .unwrap_or_default();
                                messages.push(json!({ "role": role, "content": text }));
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        let mut out = Map::new();
        out.insert("model".to_string(), Value::String(model.to_string()));
        out.insert("messages".to_string(), Value::Array(messages));
        out.insert("stream".to_string(), Value::Bool(stream));
        if let Some(mt) = req.get("max_output_tokens").and_then(|v| v.as_u64()) {
            out.insert("max_tokens".to_string(), Value::from(mt));
        }
        if let Some(temp) = req.get("temperature").and_then(|v| v.as_f64()) {
            out.insert("temperature".to_string(), Value::from(temp));
        }
        if let Some(tools) = req.get("tools") {
            out.insert("tools".to_string(), tools.clone());
        }
        Value::Object(out)
    }

    pub fn openai_req_to_responses_json(req: &Value, model: &str, stream: bool) -> Value {
        let mut instructions = Vec::new();
        let mut input = Vec::new();

        if let Some(msgs) = req.get("messages").and_then(|v| v.as_array()) {
            for msg in msgs {
                let role = msg.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                let text = msg
                    .get("content")
                    .map(extract_text_from_value)
                    .unwrap_or_default();
                if role == "system" || role == "developer" {
                    if !text.is_empty() {
                        instructions.push(text);
                    }
                } else if role == "tool" {
                    let call_id = msg
                        .get("tool_call_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("call_0");
                    input.push(json!({
                        "type": "function_call_output",
                        "call_id": call_id,
                        "output": text
                    }));
                } else {
                    if !text.is_empty() {
                        let content_type = if role == "assistant" {
                            "output_text"
                        } else {
                            "input_text"
                        };
                        input.push(json!({
                            "type": "message",
                            "role": role,
                            "content": [{ "type": content_type, "text": text }]
                        }));
                    }
                    if role == "assistant" {
                        if let Some(tcs) = msg.get("tool_calls").and_then(|v| v.as_array()) {
                            for (idx, tc) in tcs.iter().enumerate() {
                                let call_id = tc
                                    .get("id")
                                    .and_then(|v| v.as_str())
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| format!("call_{idx}"));
                                let name = tc
                                    .pointer("/function/name")
                                    .or_else(|| tc.get("name"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("tool");
                                let arguments = tc
                                    .pointer("/function/arguments")
                                    .or_else(|| tc.get("arguments"))
                                    .map(|v| {
                                        if let Some(s) = v.as_str() {
                                            s.to_string()
                                        } else {
                                            v.to_string()
                                        }
                                    })
                                    .unwrap_or_else(|| "{}".to_string());
                                input.push(json!({
                                    "type": "function_call",
                                    "call_id": call_id,
                                    "name": name,
                                    "arguments": arguments
                                }));
                            }
                        }
                    }
                }
            }
        }

        let mut out = Map::new();
        out.insert("model".to_string(), Value::String(model.to_string()));
        out.insert("input".to_string(), Value::Array(input));
        out.insert("stream".to_string(), Value::Bool(stream));
        if !instructions.is_empty() {
            out.insert(
                "instructions".to_string(),
                Value::String(instructions.join("\n\n")),
            );
        }
        if let Some(mt) = req
            .get("max_output_tokens")
            .or_else(|| req.get("max_completion_tokens"))
            .or_else(|| req.get("max_tokens"))
            .and_then(|v| v.as_u64())
        {
            out.insert("max_output_tokens".to_string(), Value::from(mt));
        }
        if let Some(tools) = req.get("tools").and_then(|v| v.as_array()) {
            let flat_tools: Vec<Value> = tools
                .iter()
                .filter_map(|t| {
                    let fn_obj = t.get("function").filter(|v| v.is_object()).unwrap_or(t);
                    let name = fn_obj.get("name").and_then(|v| v.as_str())?;
                    let mut entry = Map::new();
                    entry.insert("type".to_string(), Value::String("function".to_string()));
                    entry.insert("name".to_string(), Value::String(name.to_string()));
                    if let Some(desc) = fn_obj.get("description").and_then(|v| v.as_str()) {
                        entry.insert("description".to_string(), Value::String(desc.to_string()));
                    }
                    if let Some(params) = fn_obj.get("parameters") {
                        entry.insert("parameters".to_string(), params.clone());
                    }
                    Some(Value::Object(entry))
                })
                .collect();
            if !flat_tools.is_empty() {
                out.insert("tools".to_string(), Value::Array(flat_tools));
            }
        }
        if let Some(tc) = req.get("tool_choice") {
            out.insert("tool_choice".to_string(), tc.clone());
        }
        Value::Object(out)
    }

    pub fn openai_resp_to_responses_json(resp: &Value, model: &str) -> Value {
        let text = resp
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("message"))
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let input_tokens = resp
            .get("usage")
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output_tokens = resp
            .get("usage")
            .and_then(|u| u.get("completion_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        json!({
            "id": format!("resp_{}", Uuid::new_v4().simple()),
            "object": "response",
            "created_at": now_secs(),
            "status": "completed",
            "model": resp.get("model").and_then(|v| v.as_str()).unwrap_or(model),
            "output_text": text,
            "output": [{
                "type": "message",
                "id": format!("msg_{}", Uuid::new_v4().simple()),
                "status": "completed",
                "role": "assistant",
                "content": [{
                    "type": "output_text",
                    "text": text,
                    "annotations": []
                }]
            }],
            "usage": {
                "input_tokens": input_tokens,
                "output_tokens": output_tokens,
                "total_tokens": input_tokens + output_tokens
            }
        })
    }

    pub fn responses_resp_to_openai_json(resp: &Value, model: &str) -> Value {
        let mut text = resp
            .get("output_text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if text.is_empty() {
            if let Some(outputs) = resp.get("output").and_then(|v| v.as_array()) {
                for item in outputs {
                    if let Some(content) = item.get("content") {
                        let t = extract_text_from_value(content);
                        if !t.is_empty() {
                            text.push_str(&t);
                        }
                    }
                }
            }
        }
        let input_tokens = resp
            .get("usage")
            .and_then(|u| u.get("input_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output_tokens = resp
            .get("usage")
            .and_then(|u| u.get("output_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        json!({
            "id": format!("chatcmpl-{}", Uuid::new_v4().simple()),
            "object": "chat.completion",
            "created": now_secs(),
            "model": resp.get("model").and_then(|v| v.as_str()).unwrap_or(model),
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": text },
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": input_tokens,
                "completion_tokens": output_tokens,
                "total_tokens": input_tokens + output_tokens
            }
        })
    }

    pub fn openai_req_to_ollama_json(req: &Value, model: &str, stream: bool) -> Value {
        let mut out = Map::new();
        out.insert("model".to_string(), Value::String(model.to_string()));
        out.insert(
            "messages".to_string(),
            req.get("messages").cloned().unwrap_or_else(|| json!([])),
        );
        out.insert("stream".to_string(), Value::Bool(stream));
        let mut options = Map::new();
        if let Some(temp) = req.get("temperature").and_then(|v| v.as_f64()) {
            options.insert("temperature".to_string(), Value::from(temp));
        }
        if let Some(top_p) = req.get("top_p").and_then(|v| v.as_f64()) {
            options.insert("top_p".to_string(), Value::from(top_p));
        }
        if let Some(mt) = req
            .get("max_completion_tokens")
            .or_else(|| req.get("max_tokens"))
            .and_then(|v| v.as_u64())
        {
            options.insert("num_predict".to_string(), Value::from(mt));
        }
        if !options.is_empty() {
            out.insert("options".to_string(), Value::Object(options));
        }
        if let Some(tools) = req.get("tools") {
            out.insert("tools".to_string(), tools.clone());
        }
        Value::Object(out)
    }

    pub fn gemini_req_to_openai_json(req: &Value, model: &str, stream: bool) -> Value {
        let mut messages: Vec<Value> = Vec::new();

        if let Some(sys) = req
            .get("systemInstruction")
            .or_else(|| req.get("system_instruction"))
        {
            let sys_text = if let Some(parts) = sys.get("parts").and_then(|v| v.as_array()) {
                parts
                    .iter()
                    .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                extract_text_from_value(sys)
            };
            if !sys_text.is_empty() {
                messages.push(json!({ "role": "system", "content": sys_text }));
            }
        }

        if let Some(contents) = req.get("contents").and_then(|v| v.as_array()) {
            for entry in contents {
                let raw_role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                let role = if raw_role == "model" {
                    "assistant"
                } else {
                    raw_role
                };
                let parts = entry
                    .get("parts")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();

                let mut text_parts: Vec<String> = Vec::new();
                let mut content_blocks: Vec<Value> = Vec::new();
                let mut has_media = false;
                let mut tool_calls: Vec<Value> = Vec::new();
                let mut tool_results: Vec<Value> = Vec::new();

                for (idx, p) in parts.iter().enumerate() {
                    if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                        text_parts.push(t.to_string());
                        content_blocks.push(json!({ "type": "text", "text": t }));
                    }
                    if let Some(inline) = p.get("inlineData").or_else(|| p.get("inline_data")) {
                        let mime = inline
                            .get("mimeType")
                            .or_else(|| inline.get("mime_type"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("image/png");
                        if let Some(data) = inline.get("data").and_then(|v| v.as_str()) {
                            has_media = true;
                            content_blocks.push(json!({
                                "type": "image_url",
                                "image_url": { "url": format!("data:{};base64,{}", mime, data) }
                            }));
                        }
                    }
                    if let Some(fc) = p.get("functionCall") {
                        let name = fc.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let args = fc
                            .get("args")
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "{}".to_string());
                        tool_calls.push(json!({
                            "id": format!("call_gem_{}", idx),
                            "type": "function",
                            "function": { "name": name, "arguments": args }
                        }));
                    }
                    if let Some(fr) = p.get("functionResponse") {
                        let name = fr.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let resp_content = fr
                            .get("response")
                            .map(|r| {
                                r.get("content")
                                    .and_then(|c| c.as_str())
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| r.to_string())
                            })
                            .unwrap_or_default();
                        tool_results.push(json!({
                            "role": "tool",
                            "tool_call_id": format!("call_{}", name),
                            "name": name,
                            "content": resp_content
                        }));
                    }
                }

                if !tool_calls.is_empty() {
                    messages.push(json!({
                        "role": "assistant",
                        "content": if text_parts.is_empty() { Value::Null } else { Value::String(text_parts.join("\n")) },
                        "tool_calls": tool_calls
                    }));
                } else if has_media {
                    messages.push(json!({ "role": role, "content": content_blocks }));
                } else if !text_parts.is_empty() {
                    messages.push(json!({ "role": role, "content": text_parts.join("\n") }));
                }

                for tr in tool_results {
                    messages.push(tr);
                }
            }
        }

        let mut out = Map::new();
        out.insert("model".to_string(), Value::String(model.to_string()));
        out.insert("messages".to_string(), Value::Array(messages));
        out.insert("stream".to_string(), Value::Bool(stream));

        if let Some(gen_cfg) = req
            .get("generationConfig")
            .or_else(|| req.get("generation_config"))
        {
            if let Some(temp) = gen_cfg.get("temperature").and_then(|v| v.as_f64()) {
                out.insert("temperature".to_string(), Value::from(temp));
            }
            if let Some(top_p) = gen_cfg.get("topP").and_then(|v| v.as_f64()) {
                out.insert("top_p".to_string(), Value::from(top_p));
            }
            if let Some(mt) = gen_cfg.get("maxOutputTokens").and_then(|v| v.as_u64()) {
                out.insert("max_tokens".to_string(), Value::from(mt));
            }
            if let Some(stops) = gen_cfg.get("stopSequences").and_then(|v| v.as_array()) {
                if !stops.is_empty() {
                    out.insert("stop".to_string(), Value::Array(stops.clone()));
                }
            }
        }

        if let Some(tools) = req.get("tools").and_then(|v| v.as_array()) {
            let mut oa_tools = Vec::new();
            for t in tools {
                if let Some(decls) = t.get("functionDeclarations").and_then(|v| v.as_array()) {
                    for d in decls {
                        if let Some(name) = d.get("name").and_then(|v| v.as_str()) {
                            oa_tools.push(json!({
                                "type": "function",
                                "function": {
                                    "name": name,
                                    "description": d.get("description").and_then(|v| v.as_str()).unwrap_or(""),
                                    "parameters": d.get("parameters").cloned().unwrap_or_else(|| json!({ "type": "object", "properties": {} }))
                                }
                            }));
                        }
                    }
                }
            }
            if !oa_tools.is_empty() {
                out.insert("tools".to_string(), Value::Array(oa_tools));
            }
        }

        Value::Object(out)
    }

    pub fn ollama_req_to_openai_json(req: &Value, model: &str, stream: bool) -> Value {
        let mut messages: Vec<Value> = Vec::new();
        if let Some(sys) = req.get("system").and_then(|v| v.as_str()) {
            if !sys.is_empty() {
                messages.push(json!({ "role": "system", "content": sys }));
            }
        }
        if let Some(arr) = req.get("messages").and_then(|v| v.as_array()) {
            for m in arr {
                let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                let text = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
                if let Some(imgs) = m.get("images").and_then(|v| v.as_array()) {
                    if !imgs.is_empty() {
                        let mut blocks = vec![json!({ "type": "text", "text": text })];
                        for img in imgs {
                            if let Some(b64) = img.as_str() {
                                blocks.push(json!({
                                    "type": "image_url",
                                    "image_url": { "url": format!("data:image/png;base64,{}", b64) }
                                }));
                            }
                        }
                        messages.push(json!({ "role": role, "content": blocks }));
                        continue;
                    }
                }
                messages.push(m.clone());
            }
        } else if let Some(prompt) = req.get("prompt").and_then(|v| v.as_str()) {
            messages.push(json!({ "role": "user", "content": prompt }));
        }

        let mut out = Map::new();
        out.insert("model".to_string(), Value::String(model.to_string()));
        out.insert("messages".to_string(), Value::Array(messages));
        out.insert("stream".to_string(), Value::Bool(stream));

        if let Some(opts) = req.get("options").and_then(|v| v.as_object()) {
            if let Some(temp) = opts.get("temperature").and_then(|v| v.as_f64()) {
                out.insert("temperature".to_string(), Value::from(temp));
            }
            if let Some(top_p) = opts.get("top_p").and_then(|v| v.as_f64()) {
                out.insert("top_p".to_string(), Value::from(top_p));
            }
            if let Some(np) = opts.get("num_predict").and_then(|v| v.as_u64()) {
                out.insert("max_tokens".to_string(), Value::from(np));
            }
            if let Some(stop) = opts.get("stop") {
                out.insert("stop".to_string(), stop.clone());
            }
        }
        if let Some(tools) = req.get("tools") {
            out.insert("tools".to_string(), tools.clone());
        }
        Value::Object(out)
    }

    pub fn openai_resp_to_gemini_json(resp: &Value, model: &str) -> Value {
        let choice = resp
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());
        let message = choice.and_then(|c| c.get("message"));
        let mut parts: Vec<Value> = Vec::new();

        if let Some(text) = message
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
        {
            if !text.is_empty() {
                parts.push(json!({ "text": text }));
            }
        }
        if let Some(tool_calls) = message
            .and_then(|m| m.get("tool_calls"))
            .and_then(|v| v.as_array())
        {
            for tc in tool_calls {
                if let Some(func) = tc.get("function") {
                    let name = func.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                    let args = func
                        .get("arguments")
                        .and_then(|a| {
                            if let Some(s) = a.as_str() {
                                serde_json::from_str::<Value>(s).ok()
                            } else {
                                Some(a.clone())
                            }
                        })
                        .unwrap_or_else(|| json!({}));
                    parts.push(json!({
                        "functionCall": { "name": name, "args": args }
                    }));
                }
            }
        }
        if parts.is_empty() {
            parts.push(json!({ "text": "" }));
        }

        let finish_reason = match choice
            .and_then(|c| c.get("finish_reason"))
            .and_then(|v| v.as_str())
        {
            Some("length") => "MAX_TOKENS",
            _ => "STOP",
        };
        let prompt_tokens = resp
            .get("usage")
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let completion_tokens = resp
            .get("usage")
            .and_then(|u| u.get("completion_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        json!({
            "candidates": [{
                "index": 0,
                "content": {
                    "role": "model",
                    "parts": parts
                },
                "finishReason": finish_reason
            }],
            "usageMetadata": {
                "promptTokenCount": prompt_tokens,
                "candidatesTokenCount": completion_tokens,
                "totalTokenCount": prompt_tokens + completion_tokens
            },
            "modelVersion": resp.get("model").and_then(|v| v.as_str()).unwrap_or(model)
        })
    }

    pub fn openai_resp_to_ollama_json(resp: &Value, model: &str) -> Value {
        let choice = resp
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first());
        let message = choice.and_then(|c| c.get("message"));
        let text = message
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let prompt_tokens = resp
            .get("usage")
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let completion_tokens = resp
            .get("usage")
            .and_then(|u| u.get("completion_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let done_reason = choice
            .and_then(|c| c.get("finish_reason"))
            .and_then(|v| v.as_str())
            .unwrap_or("stop");

        let mut msg_obj = json!({
            "role": "assistant",
            "content": text
        });
        if let Some(tcs) = message.and_then(|m| m.get("tool_calls")) {
            msg_obj["tool_calls"] = tcs.clone();
        }

        json!({
            "model": resp.get("model").and_then(|v| v.as_str()).unwrap_or(model),
            "created_at": format!("{}", now_secs()),
            "message": msg_obj,
            "done": true,
            "done_reason": done_reason,
            "prompt_eval_count": prompt_tokens,
            "eval_count": completion_tokens
        })
    }

    pub fn ollama_resp_to_openai_json(resp: &Value, model: &str) -> Value {
        let text = resp
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let prompt_tokens = resp
            .get("prompt_eval_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let completion_tokens = resp.get("eval_count").and_then(|v| v.as_u64()).unwrap_or(0);

        json!({
            "id": format!("chatcmpl-{}", Uuid::new_v4().simple()),
            "object": "chat.completion",
            "created": now_secs(),
            "model": resp.get("model").and_then(|v| v.as_str()).unwrap_or(model),
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": text },
                "finish_reason": "stop"
            }],
            "usage": {
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": prompt_tokens + completion_tokens
            }
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct SseUsageTap {
    buffer: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    pub preview_text: String,
}

impl SseUsageTap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed_bytes(&mut self, chunk: &[u8]) {
        let text = String::from_utf8_lossy(chunk);
        self.buffer.push_str(&text);
        while let Some(pos) = self.buffer.find('\n') {
            let line = self.buffer[..pos].trim().to_string();
            self.buffer.drain(..=pos);
            if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
                continue;
            }
            let payload = line
                .strip_prefix("data:")
                .map(|s| s.trim())
                .unwrap_or(&line);
            if payload == "[DONE]" || payload.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(payload) {
                self.inspect_value(&val);
            }
        }
    }

    pub fn inspect_value(&mut self, val: &Value) {
        if let Some(usage) = val.get("usage") {
            if let Some(p) = usage
                .get("prompt_tokens")
                .or_else(|| usage.get("input_tokens"))
                .and_then(|v| v.as_u64())
            {
                if p > 0 {
                    self.prompt_tokens = p;
                }
            }
            if let Some(c) = usage
                .get("completion_tokens")
                .or_else(|| usage.get("output_tokens"))
                .and_then(|v| v.as_u64())
            {
                if c > 0 {
                    self.completion_tokens = c;
                }
            }
            if let Some(cached) = usage
                .get("cached_tokens")
                .or_else(|| usage.get("cache_read_input_tokens"))
                .or_else(|| {
                    usage
                        .get("prompt_tokens_details")
                        .and_then(|d| d.get("cached_tokens"))
                })
                .and_then(|v| v.as_u64())
            {
                if cached > 0 {
                    self.cached_tokens = cached;
                }
            }
        }

        if let Some(msg_usage) = val.get("message").and_then(|m| m.get("usage")) {
            if let Some(p) = msg_usage.get("input_tokens").and_then(|v| v.as_u64()) {
                if p > 0 {
                    self.prompt_tokens = p;
                }
            }
            if let Some(c) = msg_usage.get("output_tokens").and_then(|v| v.as_u64()) {
                if c > 0 {
                    self.completion_tokens = c;
                }
            }
            if let Some(cached) = msg_usage
                .get("cache_read_input_tokens")
                .and_then(|v| v.as_u64())
            {
                if cached > 0 {
                    self.cached_tokens = cached;
                }
            }
        }

        let inner = val.get("response").unwrap_or(val);
        if let Some(usage) = inner
            .get("usageMetadata")
            .or_else(|| val.get("usageMetadata"))
        {
            if let Some(p) = usage.get("promptTokenCount").and_then(|v| v.as_u64()) {
                if p > 0 {
                    self.prompt_tokens = p;
                }
            }
            if let Some(c) = usage.get("candidatesTokenCount").and_then(|v| v.as_u64()) {
                if c > 0 {
                    self.completion_tokens = c;
                }
            }
            if let Some(cached) = usage
                .get("cachedContentTokenCount")
                .and_then(|v| v.as_u64())
            {
                if cached > 0 {
                    self.cached_tokens = cached;
                }
            }
        }

        if let Some(p) = val.get("prompt_eval_count").and_then(|v| v.as_u64()) {
            if p > 0 {
                self.prompt_tokens = p;
            }
        }
        if let Some(c) = val.get("eval_count").and_then(|v| v.as_u64()) {
            if c > 0 {
                self.completion_tokens = c;
            }
        }

        if self.preview_text.len() < 4096 {
            if let Some(t) = val
                .get("choices")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("delta"))
                .and_then(|d| d.get("content"))
                .and_then(|v| v.as_str())
            {
                self.preview_text.push_str(t);
            } else if let Some(t) = val
                .get("delta")
                .and_then(|d| d.get("text"))
                .and_then(|v| v.as_str())
            {
                self.preview_text.push_str(t);
            } else if let Some(t) = val.get("delta").and_then(|v| v.as_str()) {
                self.preview_text.push_str(t);
            } else if let Some(t) = inner
                .get("candidates")
                .and_then(|c| c.get(0))
                .and_then(|c| c.get("content"))
                .and_then(|c| c.get("parts"))
                .and_then(|p| p.get(0))
                .and_then(|p| p.get("text"))
                .and_then(|v| v.as_str())
            {
                self.preview_text.push_str(t);
            } else if let Some(t) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|v| v.as_str())
            {
                self.preview_text.push_str(t);
            }
        }
    }
}

pub struct SseStreamTranslator {
    from: WireFormat,
    to: WireFormat,
    model: String,
    id: String,
    buffer: String,
    started: bool,
    finished: bool,
    tool_index: usize,
    usage_tap: SseUsageTap,
}

impl SseStreamTranslator {
    pub fn new(from: WireFormat, to: WireFormat, model: &str) -> Self {
        let prefix = if to == WireFormat::AnthropicMessages {
            "msg_"
        } else {
            "chatcmpl-"
        };
        Self {
            from,
            to,
            model: model.to_string(),
            id: format!("{}{}", prefix, Uuid::new_v4().simple()),
            buffer: String::new(),
            started: false,
            finished: false,
            tool_index: 0,
            usage_tap: SseUsageTap::new(),
        }
    }

    pub fn usage_snapshot(&self) -> (u64, u64, u64, String) {
        (
            self.usage_tap.prompt_tokens,
            self.usage_tap.completion_tokens,
            self.usage_tap.cached_tokens,
            self.usage_tap.preview_text.clone(),
        )
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Vec<String> {
        let text = String::from_utf8_lossy(chunk);
        self.buffer.push_str(&text);
        let mut emitted = Vec::new();

        if self.from == WireFormat::Ollama {
            while let Some(pos) = self.buffer.find('\n') {
                let line = self.buffer[..pos].trim().to_string();
                self.buffer.drain(..=pos);
                if line.is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(&line) {
                    self.usage_tap.inspect_value(&val);
                    emitted.extend(self.translate_ollama_event(&val));
                }
            }
            return emitted;
        }

        while let Some(pos) = self.buffer.find('\n') {
            let line = self.buffer[..pos].trim().to_string();
            self.buffer.drain(..=pos);
            if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
                continue;
            }
            if let Some(data_str) = line.strip_prefix("data:").map(|s| s.trim()) {
                if data_str == "[DONE]" {
                    emitted.extend(self.finish());
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(data_str) {
                    self.usage_tap.inspect_value(&val);
                    emitted.extend(self.translate_event(&val));
                }
            }
        }
        emitted
    }

    pub fn finish(&mut self) -> Vec<String> {
        if self.finished {
            return Vec::new();
        }
        self.finished = true;
        match self.to {
            WireFormat::OpenAiChat => vec!["data: [DONE]\n\n".to_string()],
            WireFormat::AnthropicMessages => {
                let mut out = Vec::new();
                if self.started {
                    out.push(format!(
                        "event: content_block_stop\ndata: {}\n\n",
                        json!({ "type": "content_block_stop", "index": 0 })
                    ));
                    out.push(format!(
                        "event: message_delta\ndata: {}\n\n",
                        json!({
                            "type": "message_delta",
                            "delta": { "stop_reason": "end_turn", "stop_sequence": Value::Null },
                            "usage": { "output_tokens": self.usage_tap.completion_tokens }
                        })
                    ));
                    out.push(
                        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_string(),
                    );
                }
                out
            }
            WireFormat::OpenAiResponses => vec!["data: [DONE]\n\n".to_string()],
            WireFormat::Ollama => vec![format!(
                "{}\n",
                json!({
                    "model": self.model,
                    "message": { "role": "assistant", "content": "" },
                    "done": true,
                    "prompt_eval_count": self.usage_tap.prompt_tokens,
                    "eval_count": self.usage_tap.completion_tokens
                })
            )],
            WireFormat::Gemini => Vec::new(),
        }
    }

    fn emit_text_delta(
        &mut self,
        text: &str,
        reasoning: Option<&str>,
        finish_reason: Option<&str>,
    ) -> Vec<String> {
        let mut out = Vec::new();
        match self.to {
            WireFormat::OpenAiChat => {
                let mut delta = Map::new();
                if !self.started {
                    delta.insert("role".to_string(), Value::String("assistant".to_string()));
                    self.started = true;
                }
                if !text.is_empty() {
                    delta.insert("content".to_string(), Value::String(text.to_string()));
                }
                if let Some(r) = reasoning {
                    if !r.is_empty() {
                        delta.insert(
                            "reasoning_content".to_string(),
                            Value::String(r.to_string()),
                        );
                    }
                }
                out.push(format!(
                    "data: {}\n\n",
                    json!({
                        "id": self.id,
                        "object": "chat.completion.chunk",
                        "created": now_secs(),
                        "model": self.model,
                        "choices": [{
                            "index": 0,
                            "delta": Value::Object(delta),
                            "finish_reason": finish_reason
                        }]
                    })
                ));
            }
            WireFormat::AnthropicMessages => {
                if !self.started {
                    self.started = true;
                    out.push(format!(
                        "event: message_start\ndata: {}\n\n",
                        json!({
                            "type": "message_start",
                            "message": {
                                "id": self.id,
                                "type": "message",
                                "role": "assistant",
                                "content": [],
                                "model": self.model,
                                "stop_reason": Value::Null,
                                "stop_sequence": Value::Null,
                                "usage": { "input_tokens": 0, "output_tokens": 0 }
                            }
                        })
                    ));
                    out.push(format!(
                        "event: content_block_start\ndata: {}\n\n",
                        json!({
                            "type": "content_block_start",
                            "index": 0,
                            "content_block": { "type": "text", "text": "" }
                        })
                    ));
                }
                if !text.is_empty() {
                    out.push(format!(
                        "event: content_block_delta\ndata: {}\n\n",
                        json!({
                            "type": "content_block_delta",
                            "index": 0,
                            "delta": { "type": "text_delta", "text": text }
                        })
                    ));
                }
                if finish_reason.is_some() {
                    out.extend(self.finish());
                }
            }
            WireFormat::OpenAiResponses => {
                if !text.is_empty() {
                    out.push(format!(
                        "event: response.output_text.delta\ndata: {}\n\n",
                        json!({
                            "type": "response.output_text.delta",
                            "delta": text
                        })
                    ));
                }
                if finish_reason.is_some() {
                    out.push(format!(
                        "event: response.completed\ndata: {}\n\n",
                        json!({
                            "type": "response.completed",
                            "response": { "id": self.id, "status": "completed", "model": self.model }
                        })
                    ));
                    out.extend(self.finish());
                }
            }
            WireFormat::Gemini => {
                if !text.is_empty() || finish_reason.is_some() {
                    let mut cand = json!({
                        "index": 0,
                        "content": {
                            "role": "model",
                            "parts": [{ "text": text }]
                        }
                    });
                    if let Some(fr) = finish_reason {
                        cand["finishReason"] = Value::String(
                            if fr == "length" { "MAX_TOKENS" } else { "STOP" }.to_string(),
                        );
                    }
                    out.push(format!("data: {}\n\n", json!({ "candidates": [cand] })));
                }
            }
            WireFormat::Ollama => {
                let done = finish_reason.is_some();
                out.push(format!(
                    "{}\n",
                    json!({
                        "model": self.model,
                        "message": { "role": "assistant", "content": text },
                        "done": done
                    })
                ));
                if done {
                    self.finished = true;
                }
            }
        }
        out
    }

    fn translate_ollama_event(&mut self, val: &Value) -> Vec<String> {
        let text = val
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let done = val.get("done").and_then(|v| v.as_bool()).unwrap_or(false);
        let mut out = Vec::new();
        if !text.is_empty() || done {
            out.extend(self.emit_text_delta(text, None, if done { Some("stop") } else { None }));
        }
        if done {
            out.extend(self.finish());
        }
        out
    }

    fn translate_event(&mut self, val: &Value) -> Vec<String> {
        match self.from {
            WireFormat::AnthropicMessages => self.translate_anthropic_event(val),
            WireFormat::OpenAiChat => self.translate_openai_event(val),
            WireFormat::Gemini => self.translate_gemini_event(val),
            WireFormat::OpenAiResponses => self.translate_responses_event(val),
            WireFormat::Ollama => self.translate_ollama_event(val),
        }
    }

    fn translate_anthropic_event(&mut self, val: &Value) -> Vec<String> {
        match val.get("type").and_then(|v| v.as_str()) {
            Some("content_block_start") => {
                if let Some(cb) = val.get("content_block") {
                    if cb.get("type").and_then(|v| v.as_str()) == Some("tool_use")
                        && self.to == WireFormat::OpenAiChat
                    {
                        let idx = self.tool_index;
                        self.tool_index += 1;
                        let id = cb.get("id").and_then(|v| v.as_str()).unwrap_or("call_0");
                        let name = cb.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        self.started = true;
                        return vec![format!(
                            "data: {}\n\n",
                            json!({
                                "id": self.id,
                                "object": "chat.completion.chunk",
                                "created": now_secs(),
                                "model": self.model,
                                "choices": [{
                                    "index": 0,
                                    "delta": {
                                        "tool_calls": [{
                                            "index": idx,
                                            "id": id,
                                            "type": "function",
                                            "function": { "name": name, "arguments": "" }
                                        }]
                                    },
                                    "finish_reason": Value::Null
                                }]
                            })
                        )];
                    }
                }
                Vec::new()
            }
            Some("content_block_delta") => {
                let delta = match val.get("delta") {
                    Some(d) => d,
                    None => return Vec::new(),
                };
                match delta.get("type").and_then(|v| v.as_str()) {
                    Some("text_delta") => {
                        let t = delta.get("text").and_then(|v| v.as_str()).unwrap_or("");
                        self.emit_text_delta(t, None, None)
                    }
                    Some("thinking_delta") => {
                        let t = delta.get("thinking").and_then(|v| v.as_str()).unwrap_or("");
                        self.emit_text_delta("", Some(t), None)
                    }
                    Some("input_json_delta") if self.to == WireFormat::OpenAiChat => {
                        let partial = delta
                            .get("partial_json")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let idx = self.tool_index.saturating_sub(1);
                        vec![format!(
                            "data: {}\n\n",
                            json!({
                                "id": self.id,
                                "object": "chat.completion.chunk",
                                "created": now_secs(),
                                "model": self.model,
                                "choices": [{
                                    "index": 0,
                                    "delta": {
                                        "tool_calls": [{
                                            "index": idx,
                                            "function": { "arguments": partial }
                                        }]
                                    },
                                    "finish_reason": Value::Null
                                }]
                            })
                        )]
                    }
                    _ => Vec::new(),
                }
            }
            Some("message_delta") => {
                let stop_reason = val
                    .get("delta")
                    .and_then(|d| d.get("stop_reason"))
                    .and_then(|v| v.as_str())
                    .map(|r| match r {
                        "tool_use" => "tool_calls",
                        "max_tokens" => "length",
                        _ => "stop",
                    });
                self.emit_text_delta("", None, stop_reason)
            }
            Some("message_stop") => self.finish(),
            _ => Vec::new(),
        }
    }

    fn translate_openai_event(&mut self, val: &Value) -> Vec<String> {
        let choice = match val
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
        {
            Some(c) => c,
            None => return Vec::new(),
        };
        let delta = choice.get("delta");
        let text = delta
            .and_then(|d| d.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let reasoning = delta
            .and_then(|d| d.get("reasoning_content"))
            .and_then(|v| v.as_str());
        let finish_reason = choice.get("finish_reason").and_then(|v| v.as_str());

        if text.is_empty() && reasoning.is_none() && finish_reason.is_none() {
            return Vec::new();
        }
        self.emit_text_delta(text, reasoning, finish_reason)
    }

    fn translate_gemini_event(&mut self, val: &Value) -> Vec<String> {
        let inner = val.get("response").unwrap_or(val);
        let candidate = match inner
            .get("candidates")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
        {
            Some(c) => c,
            None => return Vec::new(),
        };
        let mut out = Vec::new();
        let mut saw_tool_call = false;
        if let Some(parts) = candidate
            .get("content")
            .and_then(|c| c.get("parts"))
            .and_then(|p| p.as_array())
        {
            for p in parts {
                let is_thought = p.get("thought").and_then(|v| v.as_bool()) == Some(true);
                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                    if !t.is_empty() {
                        if is_thought {
                            out.extend(self.emit_text_delta("", Some(t), None));
                        } else {
                            out.extend(self.emit_text_delta(t, None, None));
                        }
                    }
                }
                if let Some(fc) = p.get("functionCall") {
                    saw_tool_call = true;
                    let idx = self.tool_index;
                    self.tool_index += 1;
                    let name = fc.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                    let args = fc
                        .get("args")
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "{}".to_string());
                    let id = fc
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("call_gem_{}_{}", now_secs(), idx));
                    if self.to == WireFormat::OpenAiChat {
                        let mut delta = Map::new();
                        if !self.started {
                            delta
                                .insert("role".to_string(), Value::String("assistant".to_string()));
                            self.started = true;
                        }
                        delta.insert(
                            "tool_calls".to_string(),
                            json!([{
                                "index": idx,
                                "id": id,
                                "type": "function",
                                "function": { "name": name, "arguments": args }
                            }]),
                        );
                        out.push(format!(
                            "data: {}\n\n",
                            json!({
                                "id": self.id,
                                "object": "chat.completion.chunk",
                                "created": now_secs(),
                                "model": self.model,
                                "choices": [{
                                    "index": 0,
                                    "delta": Value::Object(delta),
                                    "finish_reason": Value::Null
                                }]
                            })
                        ));
                    }
                }
            }
        }
        let finish_reason = candidate
            .get("finishReason")
            .and_then(|v| v.as_str())
            .map(|r| {
                if r == "MAX_TOKENS" {
                    "length"
                } else if saw_tool_call || self.tool_index > 0 {
                    "tool_calls"
                } else {
                    "stop"
                }
            });
        if finish_reason.is_some() {
            out.extend(self.emit_text_delta("", None, finish_reason));
            out.extend(self.finish());
        }
        out
    }

    fn translate_responses_event(&mut self, val: &Value) -> Vec<String> {
        match val.get("type").and_then(|v| v.as_str()) {
            Some("response.output_text.delta") => {
                let t = val.get("delta").and_then(|v| v.as_str()).unwrap_or("");
                self.emit_text_delta(t, None, None)
            }
            Some("response.reasoning_summary_text.delta" | "response.reasoning_text.delta") => {
                let t = val.get("delta").and_then(|v| v.as_str()).unwrap_or("");
                self.emit_text_delta("", Some(t), None)
            }
            Some("response.output_item.added") if self.to == WireFormat::OpenAiChat => {
                if let Some(item) = val.get("item") {
                    if item.get("type").and_then(|v| v.as_str()) == Some("function_call") {
                        let idx = self.tool_index;
                        self.tool_index += 1;
                        let call_id = item
                            .get("call_id")
                            .or_else(|| item.get("id"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("call_0");
                        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("tool");
                        let mut delta = Map::new();
                        if !self.started {
                            delta
                                .insert("role".to_string(), Value::String("assistant".to_string()));
                            self.started = true;
                        }
                        delta.insert(
                            "tool_calls".to_string(),
                            json!([{
                                "index": idx,
                                "id": call_id,
                                "type": "function",
                                "function": { "name": name, "arguments": "" }
                            }]),
                        );
                        return vec![format!(
                            "data: {}\n\n",
                            json!({
                                "id": self.id,
                                "object": "chat.completion.chunk",
                                "created": now_secs(),
                                "model": self.model,
                                "choices": [{
                                    "index": 0,
                                    "delta": Value::Object(delta),
                                    "finish_reason": Value::Null
                                }]
                            })
                        )];
                    }
                }
                Vec::new()
            }
            Some("response.function_call_arguments.delta") if self.to == WireFormat::OpenAiChat => {
                let partial = val.get("delta").and_then(|v| v.as_str()).unwrap_or("");
                let idx = self.tool_index.saturating_sub(1);
                vec![format!(
                    "data: {}\n\n",
                    json!({
                        "id": self.id,
                        "object": "chat.completion.chunk",
                        "created": now_secs(),
                        "model": self.model,
                        "choices": [{
                            "index": 0,
                            "delta": {
                                "tool_calls": [{
                                    "index": idx,
                                    "function": { "arguments": partial }
                                }]
                            },
                            "finish_reason": Value::Null
                        }]
                    })
                )]
            }
            Some("response.completed" | "response.done") => {
                let reason = if self.tool_index > 0 {
                    "tool_calls"
                } else {
                    "stop"
                };
                let mut out = self.emit_text_delta("", None, Some(reason));
                out.extend(self.finish());
                out
            }
            Some("error" | "response.failed") => {
                let msg = val
                    .pointer("/error/message")
                    .or_else(|| val.pointer("/response/error/message"))
                    .or_else(|| val.get("message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("Upstream responses error");
                vec![format!(
                    "data: {}\n\n",
                    json!({ "error": { "message": msg, "type": "upstream_error" } })
                )]
            }
            _ => Vec::new(),
        }
    }
}

pub fn sse_to_openai_chat_json(sse_bytes: &[u8], model: &str) -> Value {
    let text = String::from_utf8_lossy(sse_bytes);
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut finish_reason = "stop".to_string();
    let mut prompt_tokens = 0u64;
    let mut completion_tokens = 0u64;
    let mut tool_calls: Vec<(String, String, String)> = Vec::new();
    let mut tap = SseUsageTap::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        tap.inspect_value(&val);
        let inner = val.get("response").unwrap_or(&val);
        if let Some(choice) = val
            .get("choices")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
        {
            if let Some(delta) = choice.get("delta") {
                if let Some(c) = delta.get("content").and_then(|v| v.as_str()) {
                    content.push_str(c);
                }
                if let Some(r) = delta.get("reasoning_content").and_then(|v| v.as_str()) {
                    reasoning.push_str(r);
                }
                if let Some(tcs) = delta.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tcs {
                        let idx = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        while tool_calls.len() <= idx {
                            tool_calls.push((String::new(), String::new(), String::new()));
                        }
                        if let Some(id) = tc.get("id").and_then(|v| v.as_str()) {
                            tool_calls[idx].0 = id.to_string();
                        }
                        if let Some(func) = tc.get("function") {
                            if let Some(n) = func.get("name").and_then(|v| v.as_str()) {
                                tool_calls[idx].1.push_str(n);
                            }
                            if let Some(a) = func.get("arguments").and_then(|v| v.as_str()) {
                                tool_calls[idx].2.push_str(a);
                            }
                        }
                    }
                }
            }
            if let Some(fr) = choice.get("finish_reason").and_then(|v| v.as_str()) {
                finish_reason = fr.to_string();
            }
        } else if let Some(ev_type) = val.get("type").and_then(|v| v.as_str()) {
            match ev_type {
                "response.output_text.delta" => {
                    if let Some(d) = val.get("delta").and_then(|v| v.as_str()) {
                        content.push_str(d);
                    }
                }
                "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                    if let Some(d) = val.get("delta").and_then(|v| v.as_str()) {
                        reasoning.push_str(d);
                    }
                }
                "response.output_item.added" => {
                    if let Some(item) = val.get("item") {
                        if item.get("type").and_then(|v| v.as_str()) == Some("function_call") {
                            let id = item
                                .get("call_id")
                                .or_else(|| item.get("id"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("call_0")
                                .to_string();
                            let name = item
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool")
                                .to_string();
                            tool_calls.push((id, name, String::new()));
                        }
                    }
                }
                "response.function_call_arguments.delta" => {
                    if let (Some(d), Some(last)) = (
                        val.get("delta").and_then(|v| v.as_str()),
                        tool_calls.last_mut(),
                    ) {
                        last.2.push_str(d);
                    }
                }
                "content_block_delta" => {
                    if let Some(d) = val.get("delta") {
                        if d.get("type").and_then(|v| v.as_str()) == Some("text_delta") {
                            if let Some(t) = d.get("text").and_then(|v| v.as_str()) {
                                content.push_str(t);
                            }
                        } else if d.get("type").and_then(|v| v.as_str()) == Some("thinking_delta") {
                            if let Some(t) = d.get("thinking").and_then(|v| v.as_str()) {
                                reasoning.push_str(t);
                            }
                        }
                    }
                }
                _ => {}
            }
        } else if let Some(parts) = inner
            .get("candidates")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|c| c.get("content"))
            .and_then(|c| c.get("parts"))
            .and_then(|p| p.as_array())
        {
            for p in parts {
                if let Some(t) = p.get("text").and_then(|v| v.as_str()) {
                    if p.get("thought").and_then(|v| v.as_bool()) == Some(true) {
                        reasoning.push_str(t);
                    } else {
                        content.push_str(t);
                    }
                }
            }
        }
    }

    if tap.prompt_tokens > 0 {
        prompt_tokens = tap.prompt_tokens;
    }
    if tap.completion_tokens > 0 {
        completion_tokens = tap.completion_tokens;
    }

    let mut msg = Map::new();
    msg.insert("role".to_string(), Value::String("assistant".to_string()));
    msg.insert("content".to_string(), Value::String(content));
    if !reasoning.is_empty() {
        msg.insert("reasoning_content".to_string(), Value::String(reasoning));
    }
    if !tool_calls.is_empty() {
        let arr: Vec<Value> = tool_calls
            .into_iter()
            .enumerate()
            .map(|(i, (id, name, args))| {
                json!({
                    "id": if id.is_empty() { format!("call_{i}") } else { id },
                    "type": "function",
                    "function": { "name": name, "arguments": if args.is_empty() { "{}".to_string() } else { args } }
                })
            })
            .collect();
        msg.insert("tool_calls".to_string(), Value::Array(arr));
        if finish_reason == "stop" {
            finish_reason = "tool_calls".to_string();
        }
    }

    json!({
        "id": format!("chatcmpl-{}", Uuid::new_v4().simple()),
        "object": "chat.completion",
        "created": now_secs(),
        "model": model,
        "choices": [{
            "index": 0,
            "message": Value::Object(msg),
            "finish_reason": finish_reason
        }],
        "usage": {
            "prompt_tokens": prompt_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": prompt_tokens + completion_tokens
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_openai_to_anthropic_request_with_tools() {
        let req = json!({
            "model": "claude-sonnet-4-20250514",
            "messages": [
                { "role": "system", "content": "You are a Rust expert." },
                { "role": "user", "content": "Check main.rs" }
            ],
            "tools": [{
                "type": "function",
                "function": {
                    "name": "read_file",
                    "description": "Read a file",
                    "parameters": { "type": "object", "properties": { "path": { "type": "string" } } }
                }
            }],
            "max_tokens": 1024
        });

        let out = ProtocolTranslator::openai_req_to_anthropic_json(
            &req,
            "claude-sonnet-4-20250514",
            false,
        );
        assert_eq!(out["system"], "You are a Rust expert.");
        assert_eq!(out["max_tokens"], 1024);
        assert_eq!(out["messages"].as_array().unwrap().len(), 1);
        assert_eq!(out["tools"][0]["name"], "read_file");
        assert!(out["tools"][0]["input_schema"].is_object());
    }

    #[test]
    fn test_anthropic_sse_to_openai_sse_stream() {
        let mut tr = SseStreamTranslator::new(
            WireFormat::AnthropicMessages,
            WireFormat::OpenAiChat,
            "claude-sonnet-4-20250514",
        );
        let raw = concat!(
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello \"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Rust!\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let events = tr.feed(raw.as_bytes());
        let joined = events.join("");
        assert!(joined.contains("\"content\":\"Hello \""));
        assert!(joined.contains("\"content\":\"Rust!\""));
        assert!(joined.contains("\"finish_reason\":\"stop\""));
        assert!(joined.contains("data: [DONE]"));
    }

    #[test]
    fn test_openai_sse_to_anthropic_sse_stream() {
        let mut tr = SseStreamTranslator::new(
            WireFormat::OpenAiChat,
            WireFormat::AnthropicMessages,
            "gpt-4o",
        );
        let raw = concat!(
            "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hi\"},\"finish_reason\":null}]}\n\n",
            "data: {\"id\":\"1\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let events = tr.feed(raw.as_bytes());
        let joined = events.join("");
        assert!(joined.contains("event: message_start"));
        assert!(joined.contains("event: content_block_start"));
        assert!(joined.contains("\"text\":\"Hi\""));
        assert!(joined.contains("event: message_stop"));
    }

    #[test]
    fn test_openai_to_gemini_roundtrip() {
        let req = json!({
            "model": "gemini-2.5-pro",
            "messages": [
                { "role": "system", "content": "Be brief" },
                { "role": "user", "content": "2+2?" }
            ],
            "temperature": 0.2
        });
        let gem_req = ProtocolTranslator::openai_req_to_gemini_json(&req);
        assert_eq!(gem_req["systemInstruction"]["parts"][0]["text"], "Be brief");
        assert_eq!(gem_req["contents"][0]["parts"][0]["text"], "2+2?");

        let gem_resp = json!({
            "candidates": [{
                "content": { "parts": [{ "text": "4" }] },
                "finishReason": "STOP"
            }],
            "usageMetadata": { "promptTokenCount": 5, "candidatesTokenCount": 1 }
        });
        let oa_resp = ProtocolTranslator::gemini_resp_to_openai_json(&gem_resp, "gemini-2.5-pro");
        assert_eq!(oa_resp["choices"][0]["message"]["content"], "4");
        assert_eq!(oa_resp["usage"]["total_tokens"], 6);
    }

    #[test]
    fn test_bidirectional_gemini_and_ollama_translation_and_sse_usage_tap() {
        let gem_in = json!({
            "systemInstruction": { "parts": [{ "text": "System rule" }] },
            "contents": [
                { "role": "user", "parts": [{ "text": "Hello Gemini" }] }
            ],
            "generationConfig": { "temperature": 0.4, "maxOutputTokens": 256 }
        });
        let oa = ProtocolTranslator::translate_request(
            WireFormat::Gemini,
            WireFormat::OpenAiChat,
            &gem_in,
            "gpt-4o",
            false,
        );
        assert_eq!(oa["messages"][0]["role"], "system");
        assert_eq!(oa["messages"][1]["content"], "Hello Gemini");
        assert_eq!(oa["max_tokens"], 256);

        let oa_resp = json!({
            "model": "gpt-4o",
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": "Hello back" },
                "finish_reason": "stop"
            }],
            "usage": { "prompt_tokens": 12, "completion_tokens": 4, "total_tokens": 16 }
        });
        let gem_out = ProtocolTranslator::translate_response(
            WireFormat::OpenAiChat,
            WireFormat::Gemini,
            &oa_resp,
            "gemini-2.5-pro",
        );
        assert_eq!(
            gem_out["candidates"][0]["content"]["parts"][0]["text"],
            "Hello back"
        );
        assert_eq!(gem_out["usageMetadata"]["promptTokenCount"], 12);

        let ollama_in = json!({
            "system": "Local sys",
            "messages": [{ "role": "user", "content": "Ping Ollama" }],
            "options": { "temperature": 0.1, "num_predict": 128 }
        });
        let oa_from_ollama = ProtocolTranslator::translate_request(
            WireFormat::Ollama,
            WireFormat::OpenAiChat,
            &ollama_in,
            "llama3",
            false,
        );
        assert_eq!(oa_from_ollama["messages"][0]["role"], "system");
        assert_eq!(oa_from_ollama["max_tokens"], 128);

        let ollama_out = ProtocolTranslator::translate_response(
            WireFormat::OpenAiChat,
            WireFormat::Ollama,
            &oa_resp,
            "llama3",
        );
        assert_eq!(ollama_out["message"]["content"], "Hello back");
        assert_eq!(ollama_out["prompt_eval_count"], 12);

        let mut tap = SseUsageTap::new();
        tap.feed_bytes(b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}],\"usage\":{\"prompt_tokens\":30,\"completion_tokens\":9,\"prompt_tokens_details\":{\"cached_tokens\":10}}}\n\n");
        assert_eq!(tap.prompt_tokens, 30);
        assert_eq!(tap.completion_tokens, 9);
        assert_eq!(tap.cached_tokens, 10);
        assert_eq!(tap.preview_text, "Hi");
    }

    #[test]
    fn test_openai_req_to_responses_preserves_tools_and_tool_outputs() {
        let oa = json!({
            "model": "gpt-5.6-luna",
            "messages": [
                { "role": "system", "content": "Be helpful" },
                { "role": "user", "content": "Read foo.txt" },
                {
                    "role": "assistant",
                    "content": "",
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": { "name": "read_file", "arguments": "{\"path\":\"foo.txt\"}" }
                    }]
                },
                { "role": "tool", "tool_call_id": "call_1", "content": "hello world" }
            ],
            "tools": [{
                "type": "function",
                "function": {
                    "name": "read_file",
                    "description": "Read a file",
                    "parameters": { "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] }
                }
            }],
            "tool_choice": "auto"
        });
        let resp = ProtocolTranslator::openai_req_to_responses_json(&oa, "gpt-5.6-luna", true);
        let tools = resp["tools"].as_array().expect("responses tools array");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["type"], "function");
        assert_eq!(tools[0]["name"], "read_file");
        assert_eq!(resp["tool_choice"], "auto");
        let input = resp["input"].as_array().expect("responses input array");
        assert!(input.iter().any(|it| it["type"] == "function_call"
            && it["call_id"] == "call_1"
            && it["name"] == "read_file"));
        assert!(input.iter().any(|it| it["type"] == "function_call_output"
            && it["call_id"] == "call_1"
            && it["output"] == "hello world"));
    }
}
