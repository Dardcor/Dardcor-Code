/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use axum::{http::StatusCode, Json};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Deserialize)]
pub struct CountTokensRequest {
    pub model: Option<String>,
    pub system: Option<Value>,
    pub messages: Option<Vec<Value>>,
    pub tools: Option<Value>,
}

#[derive(Debug, Serialize)]
pub struct CountTokensResponse {
    pub input_tokens: usize,
}

fn estimate_value_tokens(val: &Value) -> usize {
    match val {
        Value::Null => 0,
        Value::Bool(_) | Value::Number(_) => 1,
        Value::String(s) => s.len().div_ceil(4),
        Value::Array(arr) => arr.iter().map(estimate_value_tokens).sum(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| k.len().div_ceil(4) + estimate_value_tokens(v))
            .sum(),
    }
}

pub async fn handle_count_tokens(
    Json(payload): Json<CountTokensRequest>,
) -> Result<Json<CountTokensResponse>, (StatusCode, Json<Value>)> {
    let mut total_tokens = 0;

    if let Some(sys) = &payload.system {
        total_tokens += estimate_value_tokens(sys);
    }
    if let Some(tools) = &payload.tools {
        total_tokens += estimate_value_tokens(tools);
    }
    if let Some(messages) = &payload.messages {
        for msg in messages {
            total_tokens += estimate_value_tokens(msg);
        }
    }

    if total_tokens == 0 {
        total_tokens = 1;
    }

    Ok(Json(CountTokensResponse {
        input_tokens: total_tokens,
    }))
}
