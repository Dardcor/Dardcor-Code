/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::translator::{ProtocolTranslator, WireFormat};
use crate::upstream::{dispatch_llm, AppState};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

fn parse_wire_format(raw: &str) -> WireFormat {
    match raw.trim().to_lowercase().as_str() {
        "claude" | "anthropic" | "anthropic-messages" | "messages" => WireFormat::AnthropicMessages,
        "gemini" | "google" | "vertex" => WireFormat::Gemini,
        "responses" | "openai-responses" => WireFormat::OpenAiResponses,
        "ollama" => WireFormat::Ollama,
        _ => WireFormat::OpenAiChat,
    }
}

const ALLOWED_PIPELINE_FILES: &[&str] = &[
    "1_req_client.json",
    "2_req_source.json",
    "3_req_openai.json",
    "4_req_target.json",
    "5_res_provider.txt",
    "6_res_openai.txt",
    "7_res_client.txt",
    "7_res_client.json",
];

fn detect_wire_format_from_body(body: &Value) -> (&'static str, WireFormat) {
    if body.get("contents").is_some() {
        ("gemini", WireFormat::Gemini)
    } else if body.get("input").is_some() && body.get("messages").is_none() {
        ("responses", WireFormat::OpenAiResponses)
    } else if body.get("system").is_some()
        || (body.get("max_tokens").is_some()
            && body
                .get("anthropic_version")
                .or_else(|| body.get("metadata"))
                .is_some())
    {
        ("anthropic", WireFormat::AnthropicMessages)
    } else {
        ("openai", WireFormat::OpenAiChat)
    }
}

fn target_wire_format_for_provider(provider: &str) -> (&'static str, WireFormat) {
    match provider.trim().to_ascii_lowercase().as_str() {
        "claude" | "anthropic" | "vertex-claude" => ("anthropic", WireFormat::AnthropicMessages),
        "gemini" | "gemini-cli" | "antigravity" | "vertex" => ("gemini", WireFormat::Gemini),
        "codex" | "opencode-responses" => ("responses", WireFormat::OpenAiResponses),
        "ollama" | "ollama-local" => ("ollama", WireFormat::Ollama),
        _ => ("openai", WireFormat::OpenAiChat),
    }
}

fn split_model_provider(raw: &str) -> (String, String) {
    if let Some((p, m)) = raw.split_once('/') {
        (p.trim().to_string(), m.trim().to_string())
    } else if raw.starts_with("claude-") {
        ("claude".to_string(), raw.trim().to_string())
    } else if raw.starts_with("gemini-") {
        ("gemini".to_string(), raw.trim().to_string())
    } else {
        ("openai".to_string(), raw.trim().to_string())
    }
}

pub async fn translate_payload(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Some(step) = payload.get("step").and_then(|v| v.as_u64()) {
        let raw_body = payload.get("body").cloned().unwrap_or_else(|| json!({}));
        let client_body = raw_body
            .get("body")
            .cloned()
            .unwrap_or_else(|| raw_body.clone());
        return match step {
            1 => {
                let model_raw = client_body
                    .get("model")
                    .and_then(|v| v.as_str())
                    .unwrap_or("openai/gpt-4o");
                let (provider, model) = split_model_provider(model_raw);
                let (source_format, _) = detect_wire_format_from_body(&client_body);
                let (target_format, _) = target_wire_format_for_provider(&provider);
                (
                    StatusCode::OK,
                    Json(json!({
                        "success": true,
                        "result": {
                            "provider": provider,
                            "model": model,
                            "sourceFormat": source_format,
                            "targetFormat": target_format
                        }
                    })),
                )
            }
            2 => {
                let model_raw = client_body
                    .get("model")
                    .and_then(|v| v.as_str())
                    .unwrap_or("openai/gpt-4o");
                let (_, model) = split_model_provider(model_raw);
                let (_, source_fmt) = detect_wire_format_from_body(&client_body);
                let stream = client_body
                    .get("stream")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let openai_body = ProtocolTranslator::translate_request(
                    source_fmt,
                    WireFormat::OpenAiChat,
                    &client_body,
                    &model,
                    stream,
                );
                (
                    StatusCode::OK,
                    Json(json!({
                        "success": true,
                        "result": { "body": openai_body }
                    })),
                )
            }
            3 => {
                let provider = raw_body
                    .get("provider")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        let mr = client_body
                            .get("model")
                            .and_then(|v| v.as_str())
                            .unwrap_or("openai/gpt-4o");
                        split_model_provider(mr).0
                    });
                let model = raw_body
                    .get("model")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        let mr = client_body
                            .get("model")
                            .and_then(|v| v.as_str())
                            .unwrap_or("openai/gpt-4o");
                        split_model_provider(mr).1
                    });
                let (_, target_fmt) = target_wire_format_for_provider(&provider);
                let stream = client_body
                    .get("stream")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let final_body = ProtocolTranslator::translate_request(
                    WireFormat::OpenAiChat,
                    target_fmt,
                    &client_body,
                    &model,
                    stream,
                );
                let base_url = state
                    .registry
                    .get(&provider)
                    .map(|p| p.base_url.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("https://api.{provider}.com/v1/chat/completions"));
                (
                    StatusCode::OK,
                    Json(json!({
                        "success": true,
                        "result": {
                            "provider": provider,
                            "model": model,
                            "url": base_url,
                            "headers": { "Content-Type": "application/json" },
                            "body": final_body
                        }
                    })),
                )
            }
            _ => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "success": false, "error": "Invalid step (1-3)" })),
            ),
        };
    }

    let from = payload
        .get("from")
        .or_else(|| payload.get("sourceFormat"))
        .and_then(|v| v.as_str())
        .map(parse_wire_format)
        .unwrap_or(WireFormat::OpenAiChat);
    let to = payload
        .get("to")
        .or_else(|| payload.get("targetFormat"))
        .and_then(|v| v.as_str())
        .map(parse_wire_format)
        .unwrap_or(WireFormat::AnthropicMessages);
    let direction = payload
        .get("direction")
        .and_then(|v| v.as_str())
        .unwrap_or("request");
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("gpt-4o");
    let stream = payload
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let body = payload
        .get("body")
        .or_else(|| payload.get("payload"))
        .cloned()
        .unwrap_or_else(|| json!({}));

    let translated = if direction.eq_ignore_ascii_case("response") {
        ProtocolTranslator::translate_response(from, to, &body, model)
    } else {
        ProtocolTranslator::translate_request(from, to, &body, model, stream)
    };

    (
        StatusCode::OK,
        Json(json!({
            "translated": translated,
            "direction": direction,
            "model": model
        })),
    )
}

pub async fn send_translated(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Response {
    let from = payload
        .get("from")
        .or_else(|| payload.get("format"))
        .and_then(|v| v.as_str())
        .map(parse_wire_format)
        .unwrap_or(WireFormat::OpenAiChat);
    let body = payload
        .get("body")
        .or_else(|| payload.get("payload"))
        .cloned()
        .unwrap_or_else(|| payload.clone());
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .or_else(|| body.get("model").and_then(|v| v.as_str()))
        .unwrap_or("")
        .trim()
        .to_string();
    if model.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing required field 'model'" })),
        )
            .into_response();
    }
    let stream = payload
        .get("stream")
        .and_then(|v| v.as_bool())
        .or_else(|| body.get("stream").and_then(|v| v.as_bool()))
        .unwrap_or(false);

    dispatch_llm(state, from, body, &model, stream).await
}

pub async fn get_translator_console_logs(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(200)
        .clamp(1, 400);
    let logs = state.store.get_console_logs(limit);
    Json(json!({
        "logs": logs,
        "count": logs.len()
    }))
}

pub async fn load_translator_state(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let saved = state.store.get_translator_state();
    if let Some(file) = params.get("file") {
        if !ALLOWED_PIPELINE_FILES.contains(&file.as_str()) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "success": false, "error": "Invalid file name" })),
            );
        }
        let content = saved
            .get("pipeline_files")
            .and_then(|pf| pf.get(file))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        return (
            StatusCode::OK,
            Json(json!({
                "success": true,
                "file": file,
                "content": content
            })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "state": saved
        })),
    )
}

pub async fn save_translator_state(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Some(file) = payload.get("file").and_then(|v| v.as_str()) {
        if !ALLOWED_PIPELINE_FILES.contains(&file) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "success": false, "error": "Invalid file name" })),
            );
        }
        let content = payload
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mut cur = state.store.get_translator_state();
        if !cur.is_object() {
            cur = json!({});
        }
        if let Some(obj) = cur.as_object_mut() {
            let files_entry = obj
                .entry("pipeline_files".to_string())
                .or_insert_with(|| json!({}));
            if let Some(fmap) = files_entry.as_object_mut() {
                fmap.insert(file.to_string(), Value::String(content.to_string()));
            }
        }
        state.store.save_translator_state(cur);
        return (
            StatusCode::OK,
            Json(json!({
                "success": true,
                "saved": true,
                "file": file
            })),
        );
    }
    let to_save = payload.get("state").cloned().unwrap_or(payload);
    state.store.save_translator_state(to_save.clone());
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "saved": true,
            "state": to_save
        })),
    )
}
