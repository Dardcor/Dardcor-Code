/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::upstream::{dispatch_media, AppState, EndpointKind};
use axum::{
    extract::State,
    response::Response,
    Json,
};
use serde_json::Value;
use std::sync::Arc;

pub async fn handle_image_generations(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Response {
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("openai/dall-e-3")
        .to_string();

    dispatch_media(state, EndpointKind::Images, &model, payload).await
}
