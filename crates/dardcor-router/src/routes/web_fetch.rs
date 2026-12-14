/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use axum::{http::StatusCode, response::IntoResponse, Json};
use dardcor_tools::{WebFetchError, WebFetchTool};
use serde::Deserialize;
use serde_json::json;

#[derive(Debug, Deserialize)]
pub struct WebFetchRequest {
    pub url: String,
    pub max_chars: Option<usize>,
}

pub async fn handle_web_fetch(Json(payload): Json<WebFetchRequest>) -> impl IntoResponse {
    let max_chars = payload.max_chars.unwrap_or(50_000).min(200_000);
    match WebFetchTool::fetch(&payload.url, max_chars).await {
        Ok(res) => (
            StatusCode::OK,
            Json(serde_json::to_value(res).unwrap_or_else(|_| json!({}))),
        ),
        Err(WebFetchError::SsrfBlocked(msg)) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": { "type": "ssrf_blocked", "message": msg } })),
        ),
        Err(WebFetchError::InvalidUrl(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": { "type": "invalid_url", "message": msg } })),
        ),
        Err(WebFetchError::HttpFailed(msg)) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({ "error": { "type": "fetch_failed", "message": msg } })),
        ),
    }
}
