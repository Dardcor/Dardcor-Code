/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::upstream::{dispatch_media, dispatch_media_raw, AppState, EndpointKind};
use axum::{
    body::to_bytes,
    extract::{Request, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn handle_audio_speech(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Response {
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("openai/tts-1")
        .to_string();

    dispatch_media(state, EndpointKind::Speech, &model, payload).await
}

fn extract_multipart_model(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw);
    let marker = "name=\"model\"";
    let idx = text.find(marker)?;
    let rest = &text[idx + marker.len()..];
    let body_start = rest
        .find("\r\n\r\n")
        .map(|i| i + 4)
        .or_else(|| rest.find("\n\n").map(|i| i + 2))?;
    let val_rest = &rest[body_start..];
    let val_end = val_rest
        .find("\r\n--")
        .or_else(|| val_rest.find("\n--"))
        .unwrap_or(val_rest.len());
    let model = val_rest[..val_end].trim();
    if model.is_empty() {
        None
    } else {
        Some(model.to_string())
    }
}

pub async fn handle_audio_transcriptions(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Response {
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();

    let header_model = request
        .headers()
        .get("x-dardcor-model")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let Ok(bytes) = to_bytes(request.into_body(), 32 * 1024 * 1024).await else {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({ "error": { "message": "Audio payload exceeds 32 MiB limit" } })),
        )
            .into_response();
    };

    if content_type.to_lowercase().contains("application/json") {
        let Ok(payload) = serde_json::from_slice::<Value>(&bytes) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": { "message": "Invalid JSON body" } })),
            )
                .into_response();
        };
        let model = payload
            .get("model")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .or(header_model.as_deref())
            .unwrap_or("openai/whisper-1")
            .to_string();
        return dispatch_media(state, EndpointKind::Transcriptions, &model, payload).await;
    }

    let model = extract_multipart_model(&bytes)
        .or(header_model)
        .unwrap_or_else(|| "openai/whisper-1".to_string());

    dispatch_media_raw(
        state,
        EndpointKind::Transcriptions,
        &model,
        &content_type,
        bytes,
    )
    .await
}

pub async fn list_audio_voices() -> Json<Value> {
    Json(json!({
        "voices": [
            { "id": "alloy", "name": "Alloy", "language": "en" },
            { "id": "echo", "name": "Echo", "language": "en" },
            { "id": "fable", "name": "Fable", "language": "en" },
            { "id": "onyx", "name": "Onyx", "language": "en" },
            { "id": "nova", "name": "Nova", "language": "en" },
            { "id": "shimmer", "name": "Shimmer", "language": "en" }
        ]
    }))
}
