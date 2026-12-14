/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::store::ProxyPoolRecord;
use crate::upstream::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub async fn test_proxy_url(proxy_url: &str, target_url: Option<&str>) -> Value {
    let trimmed = proxy_url.trim();
    if trimmed.is_empty() {
        return json!({
            "success": false,
            "status": 0,
            "latencyMs": 0,
            "error": "Proxy URL is empty"
        });
    }
    let proxy = match reqwest::Proxy::all(trimmed) {
        Ok(p) => p,
        Err(e) => {
            return json!({
                "success": false,
                "status": 0,
                "latencyMs": 0,
                "error": format!("Invalid proxy URL: {}", e)
            });
        }
    };
    let client = match reqwest::Client::builder()
        .proxy(proxy)
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(8))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return json!({
                "success": false,
                "status": 0,
                "latencyMs": 0,
                "error": format!("Failed to build proxy client: {}", e)
            });
        }
    };

    let probe_url = target_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("https://api.openai.com/v1/models");
    let started = Instant::now();
    match client.get(probe_url).send().await {
        Ok(resp) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            let status = resp.status().as_u16();
            let reachable = status < 500;
            json!({
                "success": reachable,
                "status": status,
                "latencyMs": latency_ms,
                "url": trimmed,
                "target": probe_url,
                "error": if reachable { Value::Null } else { json!(format!("Upstream returned HTTP {}", status)) }
            })
        }
        Err(e) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            json!({
                "success": false,
                "status": 0,
                "latencyMs": latency_ms,
                "url": trimmed,
                "target": probe_url,
                "error": e.to_string()
            })
        }
    }
}

pub async fn list_proxy_pools(State(state): State<Arc<AppState>>) -> Json<Value> {
    let pools = state.store.list_proxy_pools();
    Json(json!({
        "proxyPools": pools,
        "pools": pools,
        "count": pools.len()
    }))
}

pub async fn create_proxy_pool(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let url = payload
        .get("url")
        .or_else(|| payload.get("proxyUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if url.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing required field 'url'" })),
        );
    }
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Proxy Pool")
        .to_string();
    let is_active = payload
        .get("isActive")
        .or_else(|| payload.get("is_active"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let no_proxy = payload
        .get("noProxy")
        .or_else(|| payload.get("no_proxy"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let strict_proxy = payload
        .get("strictProxy")
        .or_else(|| payload.get("strict_proxy"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let saved = state.store.upsert_proxy_pool(ProxyPoolRecord {
        id: payload
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        name,
        url,
        is_active,
        test_status: Some("untested".to_string()),
        created_at: None,
        no_proxy,
        strict_proxy,
    });
    (
        StatusCode::CREATED,
        Json(json!({ "proxyPool": saved, "pool": saved })),
    )
}

pub async fn update_proxy_pool(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let url = payload
        .get("url")
        .or_else(|| payload.get("proxyUrl"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let is_active = payload
        .get("isActive")
        .or_else(|| payload.get("is_active"))
        .and_then(|v| v.as_bool());
    let test_status = payload
        .get("testStatus")
        .or_else(|| payload.get("test_status"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let no_proxy = payload
        .get("noProxy")
        .or_else(|| payload.get("no_proxy"))
        .map(|v| {
            v.as_str()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    let strict_proxy = payload
        .get("strictProxy")
        .or_else(|| payload.get("strict_proxy"))
        .and_then(|v| v.as_bool());

    let res = state
        .store
        .update_proxy_pool(&id, name, url, is_active, test_status);
    let final_res = if res.is_some() && (no_proxy.is_some() || strict_proxy.is_some()) {
        state
            .store
            .update_proxy_pool_options(&id, no_proxy, strict_proxy)
    } else {
        res
    };
    match final_res {
        Some(updated) => (
            StatusCode::OK,
            Json(json!({ "proxyPool": updated, "pool": updated })),
        ),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Proxy pool not found" })),
        ),
    }
}

pub async fn delete_proxy_pool(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if state.store.delete_proxy_pool(&id) {
        (StatusCode::OK, Json(json!({ "deleted": true, "id": id })))
    } else {
        (StatusCode::NOT_FOUND, Json(json!({ "deleted": false })))
    }
}

pub async fn test_proxy_pool_by_id(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Some(pool) = state.store.get_proxy_pool(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "success": false, "error": "Proxy pool not found" })),
        );
    };
    let result = test_proxy_url(&pool.url, None).await;
    let status_label = if result["success"].as_bool().unwrap_or(false) {
        "ok"
    } else {
        "error"
    };
    let _ = state
        .store
        .update_proxy_pool(&id, None, None, None, Some(status_label.to_string()));
    (StatusCode::OK, Json(result))
}

pub async fn test_settings_proxy(Json(payload): Json<Value>) -> impl IntoResponse {
    let url = payload
        .get("url")
        .or_else(|| payload.get("proxyUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let target = payload.get("targetUrl").and_then(|v| v.as_str());
    let result = test_proxy_url(url, target).await;
    (StatusCode::OK, Json(result))
}
