/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use axum::{http::StatusCode, response::IntoResponse, Json};
use dardcor_agent_engine::{SmartEditOptions, SmartEditor};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Deserialize)]
pub struct SmartEditRequest {
    pub original: String,
    pub target: String,
    pub replacement: String,
    #[serde(default)]
    pub options: Option<SmartEditOptions>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmartEditResponse {
    pub success: bool,
    pub new_content: String,
    pub layer_matched: u8,
    pub replacements_count: usize,
}

pub async fn handle_smart_edit(
    Json(payload): Json<SmartEditRequest>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let opts = payload.options.unwrap_or_default();
    match SmartEditor::replace(
        &payload.original,
        &payload.target,
        &payload.replacement,
        &opts,
    ) {
        Ok(res) => Ok(Json(SmartEditResponse {
            success: res.success,
            new_content: res.new_content,
            layer_matched: res.layer_matched,
            replacements_count: res.replacements_count,
        })),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "success": false,
                "error": e.to_string()
            })),
        )),
    }
}
