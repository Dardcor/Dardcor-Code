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

pub async fn translate_payload(Json(payload): Json<Value>) -> impl IntoResponse {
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

pub async fn load_translator_state(State(state): State<Arc<AppState>>) -> Json<Value> {
    let saved = state.store.get_translator_state();
    Json(json!({
        "state": saved
    }))
}

pub async fn save_translator_state(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let to_save = payload.get("state").cloned().unwrap_or(payload);
    state.store.save_translator_state(to_save.clone());
    (
        StatusCode::OK,
        Json(json!({
            "saved": true,
            "state": to_save
        })),
    )
}
