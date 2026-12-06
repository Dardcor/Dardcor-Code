/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::security::check_model_access_for_headers;
use crate::translator::WireFormat;
use crate::upstream::{dispatch_llm_with_headers, dispatch_media, AppState, EndpointKind};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn handle_web_search(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let model = payload
        .get("model")
        .or_else(|| payload.get("provider"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("brave-search/search")
        .to_string();

    if let Err(resp) = check_model_access_for_headers(&state.store, &headers, &model) {
        return *resp;
    }

    dispatch_media(state, EndpointKind::Search, &model, payload).await
}

pub async fn handle_video_generations(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("openrouter/veo-3")
        .to_string();

    if let Err(resp) = check_model_access_for_headers(&state.store, &headers, &model) {
        return *resp;
    }

    dispatch_media(state, EndpointKind::Videos, &model, payload).await
}

pub async fn handle_systemone(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("openrouter/auto")
        .to_string();

    if let Err(resp) = check_model_access_for_headers(&state.store, &headers, &model) {
        return *resp;
    }

    dispatch_media(state, EndpointKind::SystemOne, &model, payload).await
}

pub async fn handle_gemini_native(
    State(state): State<Arc<AppState>>,
    Path(path): Path<String>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let cleaned = path.trim_start_matches('/');
    let (model_part, action) = match cleaned.split_once(':') {
        Some((m, act)) => (m.trim(), act.trim()),
        None => (cleaned.trim(), "generateContent"),
    };

    if model_part.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "message": "Missing Gemini model in path" } })),
        )
            .into_response();
    }

    let model_str = if model_part.contains('/') {
        model_part.to_string()
    } else {
        format!("gemini/{}", model_part)
    };

    if let Err(resp) = check_model_access_for_headers(&state.store, &headers, &model_str) {
        return *resp;
    }

    let stream = action.eq_ignore_ascii_case("streamGenerateContent");
    dispatch_llm_with_headers(
        state,
        Some(&headers),
        WireFormat::Gemini,
        payload,
        &model_str,
        stream,
    )
    .await
}
