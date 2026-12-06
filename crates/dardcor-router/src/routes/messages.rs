/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::security::check_model_access_for_headers;
use crate::translator::WireFormat;
use crate::upstream::{dispatch_llm_with_headers, AppState};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn handle_messages(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    let Some(model_str) = model else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "type": "error",
                "error": { "type": "invalid_request_error", "message": "Missing required field 'model'" }
            })),
        )
            .into_response();
    };

    if let Err(resp) = check_model_access_for_headers(&state.store, &headers, model_str) {
        return *resp;
    }

    let stream = payload
        .get("stream")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let model_owned = model_str.to_string();
    dispatch_llm_with_headers(
        state,
        Some(&headers),
        WireFormat::AnthropicMessages,
        payload,
        &model_owned,
        stream,
    )
    .await
}
