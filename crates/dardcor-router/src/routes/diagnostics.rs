/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::translator::WireFormat;
use crate::upstream::{dispatch_llm, AppState};
use axum::{extract::State, response::Response, Json};
use dardcor_agent_engine::DiagnosticEngine;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct DiagnosticsRepairReq {
    pub compiler_output: String,
    pub file_content: Option<String>,
    pub model: Option<String>,
}

pub async fn handle_diagnostics_repair(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<DiagnosticsRepairReq>,
) -> Response {
    let items = DiagnosticEngine::parse_compiler_output(&payload.compiler_output);
    let prompt = DiagnosticEngine::build_repair_prompt(&items, payload.file_content.as_deref());

    let target_model = payload.model.unwrap_or_else(|| "openai/gpt-4o".to_string());
    let req_body = json!({
        "model": target_model,
        "messages": [
            { "role": "system", "content": "You are Dardcor Code autonomous diagnostics repair engine. Provide precise code patches to fix compiler errors." },
            { "role": "user", "content": prompt }
        ],
        "stream": false
    });

    dispatch_llm(
        state,
        WireFormat::OpenAiChat,
        req_body,
        &target_model,
        false,
    )
    .await
}
