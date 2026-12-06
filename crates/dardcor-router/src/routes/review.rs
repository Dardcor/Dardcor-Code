/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::upstream::AppState;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use dardcor_agent_engine::CodeReviewEngine;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct CodeReviewReq {
    pub diff: String,
}

pub async fn handle_code_review(
    State(_state): State<Arc<AppState>>,
    Json(payload): Json<CodeReviewReq>,
) -> impl IntoResponse {
    let report = CodeReviewEngine::analyze_diff(&payload.diff);
    (StatusCode::OK, Json(json!(report)))
}
