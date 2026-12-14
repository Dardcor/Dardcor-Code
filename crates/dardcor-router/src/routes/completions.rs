/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::translator::WireFormat;
use crate::upstream::{dispatch_llm, AppState};
use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use dardcor_agent_engine::{
    CompletionChoice, CompletionRequest, CompletionResponse, InlineCompletionEngine,
};
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

pub async fn handle_inline_completions(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CompletionRequest>,
) -> Response {
    let cache_key = format!(
        "{}:{}:{}",
        req.file_path,
        req.prefix.len(),
        req.suffix.len()
    );

    if let Some(cached) = state.inline_completion.get_cached(&cache_key) {
        return (
            StatusCode::OK,
            Json(json!(CompletionResponse {
                id: Uuid::new_v4().to_string(),
                choices: vec![CompletionChoice {
                    text: cached,
                    index: 0,
                    finish_reason: "stop".to_string(),
                }],
                cached: true,
            })),
        )
            .into_response();
    }

    let prompt = InlineCompletionEngine::construct_prompt(&req);
    let payload = json!({
        "model": "openai/gpt-4o-mini",
        "messages": [
            { "role": "system", "content": "You are a code completion engine. Output only the inserted code without explanation or markdown backticks." },
            { "role": "user", "content": prompt }
        ],
        "max_tokens": req.max_tokens,
        "temperature": req.temperature,
        "stream": false
    });

    dispatch_llm(
        state,
        WireFormat::OpenAiChat,
        payload,
        "openai/gpt-4o-mini",
        false,
    )
    .await
}
