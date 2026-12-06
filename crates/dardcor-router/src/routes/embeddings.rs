/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::upstream::{dispatch_media, AppState, EndpointKind};
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn handle_embeddings(
    State(state): State<Arc<AppState>>,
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
            Json(json!({ "error": { "message": "Missing required field 'model'", "type": "invalid_request_error" } })),
        )
            .into_response();
    };

    let model_owned = model_str.to_string();
    dispatch_media(state, EndpointKind::Embeddings, &model_owned, payload).await
}
