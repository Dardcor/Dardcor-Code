/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::store::{
    hash_password, verify_password, ComboRecord, ProviderConnection, ProviderNode, RouterSettings,
};
use crate::translator::WireFormat;
use crate::upstream::{
    build_http_client_for_connection, build_upstream_headers, build_upstream_urls, dispatch_llm,
    AppState, EndpointKind,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use futures_util::future::join_all;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use uuid::Uuid;

fn settings_to_response(s: &RouterSettings) -> Value {
    json!({
        "port": s.port,
        "requireApiKey": s.require_api_key,
        "requireLogin": s.require_login,
        "hasPassword": s.password_hash.is_some(),
        "tunnelDashboardAccess": s.tunnel_dashboard_access,
        "enableRequestLogs": s.enable_observability,
        "enableObservability": s.enable_observability,
        "enableTranslator": s.enable_translator,
        "tokenSaverEnabled": s.token_saver_enabled,
        "promptCacheEnabled": s.prompt_cache_enabled,
        "cavemanMode": s.caveman_mode,
        "ponytailMode": s.ponytail_mode,
        "rtkFilters": s.rtk_filters,
        "identitySanitizerEnabled": s.identity_sanitizer_enabled,
        "fallbackStrategy": s.fallback_strategy,
        "stickyRoundRobinLimit": s.sticky_round_robin_limit,
        "comboStrategy": s.combo_strategy,
        "comboStickyLimit": s.combo_sticky_limit,
        "visionAdapterEnabled": s.vision_adapter_enabled,
        "visionFallbackModels": s.vision_fallback_models,
        "audioAdapterEnabled": s.audio_adapter_enabled,
        "audioFallbackModels": s.audio_fallback_models,
        "outboundProxyEnabled": s.outbound_proxy_enabled,
        "outboundProxyUrl": s.outbound_proxy_url,
        "outboundNoProxy": s.outbound_no_proxy,
        "locale": s.locale,
        "oidcConfigured": false,
        "defaultModel": s.default_model,
        "cloudEnabled": s.cloud_enabled,
        "version": "1.0.1",
        "engine": "rust-native"
    })
}

pub async fn get_settings(State(state): State<Arc<AppState>>) -> Json<Value> {
    let s = state.store.get_settings();
    Json(settings_to_response(&s))
}

pub async fn update_settings(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Json<Value> {
    let updated = state.store.update_settings(payload);
    Json(settings_to_response(&updated))
}

pub async fn list_connections(State(state): State<Arc<AppState>>) -> Json<Value> {
    let conns: Vec<Value> = state
        .store
        .list_connections()
        .into_iter()
        .map(|mut c| {
            if let Some(k) = c.api_key.as_ref() {
                if k.len() > 8 {
                    c.api_key = Some(format!("{}...{}", &k[..4], &k[k.len() - 4..]));
                }
            }
            if c.access_token.is_some() {
                c.access_token = Some("[redacted]".to_string());
            }
            if c.refresh_token.is_some() {
                c.refresh_token = Some("[redacted]".to_string());
            }
            serde_json::to_value(c).unwrap_or(Value::Null)
        })
        .collect();
    Json(json!({ "connections": conns, "count": conns.len() }))
}

pub async fn create_connection(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let Some(provider) = payload
        .get("provider")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing required field 'provider'" })),
        );
    };
    if provider.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Field 'provider' cannot be empty" })),
        );
    }

    let mut provider_specific_data = payload
        .get("providerSpecificData")
        .or_else(|| payload.get("provider_specific_data"))
        .cloned();
    if let Some(proxy_id) = payload
        .get("proxyPoolId")
        .or_else(|| payload.get("proxy_pool_id"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        let mut obj = match provider_specific_data {
            Some(Value::Object(m)) => m,
            _ => serde_json::Map::new(),
        };
        obj.insert(
            "proxyPoolId".to_string(),
            Value::String(proxy_id.to_string()),
        );
        provider_specific_data = Some(Value::Object(obj));
    }

    let conn = ProviderConnection {
        id: payload
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string()),
        provider: provider.to_string(),
        auth_type: payload
            .get("authType")
            .or_else(|| payload.get("auth_type"))
            .and_then(|v| v.as_str())
            .unwrap_or("apikey")
            .to_string(),
        name: payload
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        email: payload
            .get("email")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        api_key: payload
            .get("apiKey")
            .or_else(|| payload.get("api_key"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        access_token: payload
            .get("accessToken")
            .or_else(|| payload.get("access_token"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        refresh_token: payload
            .get("refreshToken")
            .or_else(|| payload.get("refresh_token"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        expires_at: payload
            .get("expiresAt")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        priority: payload
            .get("priority")
            .and_then(|v| v.as_i64())
            .unwrap_or(10) as i32,
        is_active: payload
            .get("isActive")
            .or_else(|| payload.get("is_active"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        provider_specific_data,
        test_status: Some("active".to_string()),
        last_error: None,
        rate_limited_until: None,
        created_at: None,
        updated_at: None,
        extra: HashMap::new(),
    };

    let saved = state.store.upsert_connection(conn);
    let mut safe = saved.clone();
    safe.api_key = None;
    safe.access_token = None;
    safe.refresh_token = None;
    (
        StatusCode::CREATED,
        Json(json!({
            "connection": safe,
            "id": saved.id,
            "provider": saved.provider,
            "status": "saved"
        })),
    )
}

pub async fn get_provider_connection_by_id(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let Some(conn) = state.store.get_connection_by_id(&id) {
        let mut safe = conn;
        safe.api_key = None;
        safe.access_token = None;
        safe.refresh_token = None;
        (StatusCode::OK, Json(json!({ "connection": safe })))
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Connection not found" })),
        )
    }
}

pub async fn update_connection(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let existing = state.store.get_connection_by_id(&id);
    if let Some(mut conn) = existing {
        if let Some(is_active) = payload
            .get("isActive")
            .or_else(|| payload.get("is_active"))
            .and_then(|v| v.as_bool())
        {
            conn.is_active = is_active;
        }
        if let Some(priority) = payload.get("priority").and_then(|v| v.as_i64()) {
            conn.priority = priority as i32;
        }
        let _ = state.store.upsert_connection(conn);

        let name = payload
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        let api_key = payload
            .get("apiKey")
            .or_else(|| payload.get("api_key"))
            .or_else(|| payload.get("accessToken"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        let proxy_pool_id = payload
            .get("proxyPoolId")
            .or_else(|| payload.get("proxy_pool_id"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        let custom_headers = payload
            .get("headers")
            .or_else(|| payload.get("customHeaders"))
            .and_then(|v| v.as_object())
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect::<HashMap<String, String>>()
            });

        let saved = state
            .store
            .update_connection(&id, name, api_key, proxy_pool_id, custom_headers)
            .unwrap();
        let mut safe = saved;
        safe.api_key = None;
        safe.access_token = None;
        safe.refresh_token = None;
        (StatusCode::OK, Json(json!({ "connection": safe })))
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Connection not found" })),
        )
    }
}

pub async fn get_provider_connection_models(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let conn = state.store.get_connection_by_id(&id);
    let prov_id = conn
        .as_ref()
        .map(|c| c.provider.clone())
        .unwrap_or_else(|| id.clone());
    let mut models: Vec<Value> = if let Some(p) = state.registry.get(&prov_id) {
        p.models
            .iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "name": m.name,
                    "context_length": m.context_length,
                    "max_output": m.max_output,
                    "vision": m.vision,
                    "reasoning": m.reasoning,
                    "tools": m.tools
                })
            })
            .collect()
    } else {
        Vec::new()
    };

    for cm in state.store.list_custom_models(Some(&prov_id)) {
        if let Some(mid) = cm.get("id").and_then(|v| v.as_str()) {
            let name = cm.get("name").and_then(|v| v.as_str()).unwrap_or(mid);
            models.push(json!({
                "id": mid,
                "name": name,
                "custom": true
            }));
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "provider": prov_id,
            "connectionId": id,
            "models": models
        })),
    )
}

pub async fn add_provider_custom_model(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let prov_id = state
        .store
        .get_connection_by_id(&id)
        .map(|c| c.provider)
        .unwrap_or(id);
    let model_id = payload
        .get("id")
        .or_else(|| payload.get("model"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if model_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing model 'id'" })),
        );
    }
    let model_name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(model_id);
    let saved = state.store.add_custom_model(&prov_id, model_id, model_name);
    (StatusCode::CREATED, Json(json!({ "model": saved })))
}

pub async fn delete_provider_custom_model(
    State(state): State<Arc<AppState>>,
    Path((id, model_id)): Path<(String, String)>,
) -> impl IntoResponse {
    let prov_id = state
        .store
        .get_connection_by_id(&id)
        .map(|c| c.provider)
        .unwrap_or(id);
    let removed = state.store.remove_custom_model(&prov_id, &model_id);
    (
        if removed {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        },
        Json(json!({ "deleted": removed, "provider": prov_id, "model": model_id })),
    )
}

fn derive_models_probe_url(base_url: &str, format: &str) -> (String, bool) {
    let trimmed = base_url.trim_end_matches('/');
    if format == "claude" {
        if let Some(root) = trimmed.strip_suffix("/messages") {
            return (format!("{}/models", root), false);
        }
        return (format!("{}/models", trimmed), false);
    }
    if format == "gemini" {
        if trimmed.ends_with("/models") {
            return (trimmed.to_string(), false);
        }
        if let Some(idx) = trimmed.find("/models/") {
            return (format!("{}/models", &trimmed[..idx]), false);
        }
        return (format!("{}/models", trimmed), false);
    }
    if format == "ollama" {
        if let Some(root) = trimmed.strip_suffix("/api/chat") {
            return (format!("{}/api/tags", root), false);
        }
        return (format!("{}/api/tags", trimmed), false);
    }
    if let Some(root) = trimmed
        .strip_suffix("/chat/completions")
        .or_else(|| trimmed.strip_suffix("/responses"))
    {
        return (format!("{}/models", root), false);
    }
    if trimmed.ends_with("/models") {
        return (trimmed.to_string(), false);
    }
    (format!("{}/models", trimmed), false)
}

pub async fn probe_connection_http(state: &AppState, conn: &ProviderConnection) -> Value {
    let provider_info = state.registry.get(&conn.provider);
    let has_secret = conn.credential_secret().is_some();
    let allow_anon = provider_info.map(|p| p.no_auth).unwrap_or(false)
        || conn.provider.eq_ignore_ascii_case("ollama-local");

    if !conn.is_active {
        return json!({
            "success": false,
            "connectionId": conn.id,
            "provider": conn.provider,
            "status": 0,
            "latencyMs": 0,
            "endpoint": "",
            "message": "Connection is currently disabled",
            "error": "Connection is disabled"
        });
    }

    if !has_secret && !allow_anon {
        return json!({
            "success": false,
            "connectionId": conn.id,
            "provider": conn.provider,
            "status": 0,
            "latencyMs": 0,
            "endpoint": "",
            "message": "Missing API key or OAuth access token",
            "error": "Missing credentials"
        });
    }

    let nodes = state.store.list_nodes();
    let custom_node = nodes
        .iter()
        .find(|n| n.id.eq_ignore_ascii_case(&conn.provider));
    let sample_model = provider_info
        .and_then(|p| p.models.first().map(|m| m.id.as_str()))
        .unwrap_or("gpt-4o");

    let urls = build_upstream_urls(
        provider_info,
        conn,
        custom_node,
        sample_model,
        false,
        EndpointKind::Chat,
    );
    let Some(chat_url) = urls.first() else {
        return json!({
            "success": false,
            "connectionId": conn.id,
            "provider": conn.provider,
            "status": 0,
            "latencyMs": 0,
            "endpoint": "",
            "message": format!("Unknown endpoint for provider '{}'", conn.provider),
            "error": "Unknown endpoint"
        });
    };

    if !chat_url.starts_with("http://") && !chat_url.starts_with("https://") {
        return json!({
            "success": true,
            "connectionId": conn.id,
            "provider": conn.provider,
            "status": 200,
            "latencyMs": 0,
            "endpoint": chat_url,
            "message": format!("Non-HTTP transport configured ({})", chat_url),
            "error": Value::Null
        });
    }

    let fmt_str = provider_info.map(|p| p.format.as_str()).unwrap_or("openai");
    let target_fmt = WireFormat::from_provider_format(fmt_str);
    let (probe_url, _use_post) = derive_models_probe_url(chat_url, fmt_str);
    let headers = build_upstream_headers(provider_info, conn, target_fmt, false);
    let client = build_http_client_for_connection(state, conn, &probe_url, 8);

    let started = Instant::now();
    let resp_res = client.get(&probe_url).headers(headers.clone()).send().await;
    let latency_ms = started.elapsed().as_millis() as u64;

    match resp_res {
        Ok(resp) => {
            let status = resp.status().as_u16();
            if status == 404 || status == 405 {
                let minimal_body = json!({
                    "model": sample_model,
                    "messages": [{ "role": "user", "content": "ping" }],
                    "max_tokens": 1
                });
                let started2 = Instant::now();
                match client
                    .post(chat_url)
                    .headers(headers)
                    .json(&minimal_body)
                    .send()
                    .await
                {
                    Ok(r2) => {
                        let s2 = r2.status().as_u16();
                        let lat2 = started2.elapsed().as_millis() as u64;
                        let ok = r2.status().is_success();
                        let err_msg = if ok {
                            None
                        } else {
                            let txt = r2.text().await.unwrap_or_default();
                            Some(format!(
                                "HTTP {}: {}",
                                s2,
                                txt.chars().take(240).collect::<String>()
                            ))
                        };
                        return json!({
                            "success": ok,
                            "connectionId": conn.id,
                            "provider": conn.provider,
                            "status": s2,
                            "latencyMs": lat2,
                            "endpoint": chat_url,
                            "message": if ok { format!("HTTP {} OK ({}ms)", s2, lat2) } else { err_msg.clone().unwrap_or_default() },
                            "error": err_msg
                        });
                    }
                    Err(e) => {
                        return json!({
                            "success": false,
                            "connectionId": conn.id,
                            "provider": conn.provider,
                            "status": 0,
                            "latencyMs": latency_ms,
                            "endpoint": chat_url,
                            "message": format!("Network error: {}", e),
                            "error": e.to_string()
                        });
                    }
                }
            }

            let ok = resp.status().is_success();
            let err_msg = if ok {
                None
            } else {
                let txt = resp.text().await.unwrap_or_default();
                Some(format!(
                    "HTTP {}: {}",
                    status,
                    txt.chars().take(240).collect::<String>()
                ))
            };
            json!({
                "success": ok,
                "connectionId": conn.id,
                "provider": conn.provider,
                "status": status,
                "latencyMs": latency_ms,
                "endpoint": probe_url,
                "message": if ok { format!("HTTP {} OK ({}ms)", status, latency_ms) } else { err_msg.clone().unwrap_or_default() },
                "error": err_msg
            })
        }
        Err(e) => json!({
            "success": false,
            "connectionId": conn.id,
            "provider": conn.provider,
            "status": 0,
            "latencyMs": latency_ms,
            "endpoint": probe_url,
            "message": format!("Connection failed: {}", e),
            "error": e.to_string()
        }),
    }
}

pub async fn test_provider_connection(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Some(conn) = state.store.get_connection_by_id(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({
                "success": false,
                "connectionId": id,
                "message": "Connection not found"
            })),
        );
    };
    let result = probe_connection_http(&state, &conn).await;
    let ok = result["success"].as_bool().unwrap_or(false);
    let err_opt = result["error"].as_str().map(str::to_owned);
    state
        .store
        .set_connection_test_result(&conn.id, if ok { "active" } else { "error" }, err_opt);
    state.store.push_log(
        if ok { "OK" } else { "WARN" },
        format!(
            "Test connection {} ({}): {}",
            conn.display_label(),
            conn.provider,
            result["message"].as_str().unwrap_or("")
        ),
    );
    (StatusCode::OK, Json(result))
}

pub async fn validate_provider_connection(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let provider = payload
        .get("provider")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if provider.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "valid": false, "error": "Missing field 'provider'" })),
        );
    }

    let api_key = payload
        .get("apiKey")
        .or_else(|| payload.get("api_key"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let access_token = payload
        .get("accessToken")
        .or_else(|| payload.get("access_token"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let base_url = payload
        .get("baseUrl")
        .or_else(|| payload.get("base_url"))
        .and_then(|v| v.as_str());

    let conn = if api_key.is_some() || access_token.is_some() || base_url.is_some() {
        ProviderConnection {
            id: "validate-temp".to_string(),
            provider: provider.to_string(),
            auth_type: if access_token.is_some() {
                "oauth".to_string()
            } else {
                "apikey".to_string()
            },
            name: Some("Validation Probe".to_string()),
            email: None,
            api_key,
            access_token,
            refresh_token: None,
            expires_at: None,
            priority: 1,
            is_active: true,
            provider_specific_data: base_url.map(|u| json!({ "baseUrl": u })),
            test_status: None,
            last_error: None,
            rate_limited_until: None,
            created_at: None,
            updated_at: None,
            extra: HashMap::new(),
        }
    } else if let Some(existing) = state
        .store
        .get_available_connections(provider)
        .into_iter()
        .next()
    {
        existing
    } else {
        return (
            StatusCode::OK,
            Json(json!({
                "valid": false,
                "knownProvider": state.registry.get(provider).is_some(),
                "provider": provider,
                "error": "No credentials provided or configured"
            })),
        );
    };

    let probe = probe_connection_http(&state, &conn).await;
    let valid = probe["success"].as_bool().unwrap_or(false);
    (
        StatusCode::OK,
        Json(json!({
            "valid": valid,
            "success": valid,
            "knownProvider": state.registry.get(provider).is_some(),
            "provider": provider,
            "status": probe["status"],
            "latencyMs": probe["latencyMs"],
            "endpoint": probe["endpoint"],
            "message": probe["message"],
            "error": probe["error"]
        })),
    )
}

pub async fn test_providers_batch(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let requested_ids: Vec<String> = payload
        .get("ids")
        .or_else(|| payload.get("connectionIds"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let conns: Vec<ProviderConnection> = if requested_ids.is_empty() {
        state
            .store
            .list_connections()
            .into_iter()
            .filter(|c| c.is_active)
            .collect()
    } else {
        state
            .store
            .list_connections()
            .into_iter()
            .filter(|c| requested_ids.contains(&c.id))
            .collect()
    };

    let futs: Vec<_> = conns
        .into_iter()
        .map(|conn| {
            let st = Arc::clone(&state);
            async move {
                let res = probe_connection_http(&st, &conn).await;
                let ok = res["success"].as_bool().unwrap_or(false);
                let err_opt = res["error"].as_str().map(str::to_owned);
                st.store.set_connection_test_result(
                    &conn.id,
                    if ok { "active" } else { "error" },
                    err_opt,
                );
                res
            }
        })
        .collect();

    let results = join_all(futs).await;
    let passed = results
        .iter()
        .filter(|r| r["success"].as_bool().unwrap_or(false))
        .count();
    (
        StatusCode::OK,
        Json(json!({
            "results": results,
            "total": results.len(),
            "passed": passed,
            "failed": results.len().saturating_sub(passed)
        })),
    )
}

pub async fn test_model_endpoint(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> Response {
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if model.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "success": false, "error": "Missing required field 'model'" })),
        )
            .into_response();
    }
    let probe_body = json!({
        "model": model,
        "messages": [{ "role": "user", "content": "Reply with OK" }],
        "max_tokens": 8,
        "stream": false
    });
    let started = Instant::now();
    let resp = dispatch_llm(state, WireFormat::OpenAiChat, probe_body, &model, false).await;
    let latency_ms = started.elapsed().as_millis() as u64;
    let status = resp.status().as_u16();
    let ok = resp.status().is_success();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap_or_default();
    let body_json: Value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes).to_string() }));
    (
        StatusCode::OK,
        Json(json!({
            "success": ok,
            "model": model,
            "status": status,
            "latencyMs": latency_ms,
            "response": body_json
        })),
    )
        .into_response()
}

pub async fn get_providers_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let conns = state.store.list_connections();
    let mut grouped: HashMap<String, (usize, usize, Option<String>)> = HashMap::new();
    for c in conns {
        let entry = grouped.entry(c.provider.clone()).or_insert((0, 0, None));
        entry.0 += 1;
        if c.is_active && c.credential_secret().is_some() {
            entry.1 += 1;
        }
        if entry.2.is_none() && c.last_error.is_some() {
            entry.2 = c.last_error.clone();
        }
    }
    let mut statuses = serde_json::Map::new();
    for (prov, (total, active, last_err)) in grouped {
        statuses.insert(
            prov,
            json!({
                "total": total,
                "active": active,
                "status": if active > 0 { "online" } else { "offline" },
                "healthy": active > 0 && last_err.is_none(),
                "lastError": last_err
            }),
        );
    }
    (
        StatusCode::OK,
        Json(json!({ "statuses": Value::Object(statuses) })),
    )
}

pub async fn get_single_provider_status(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let conns: Vec<_> = state
        .store
        .list_connections()
        .into_iter()
        .filter(|c| c.provider.eq_ignore_ascii_case(&id))
        .collect();
    let total = conns.len();
    let active = conns
        .iter()
        .filter(|c| c.is_active && c.credential_secret().is_some())
        .count();
    let last_err = conns.iter().find_map(|c| c.last_error.clone());
    (
        StatusCode::OK,
        Json(json!({
            "provider": id,
            "total": total,
            "active": active,
            "status": if active > 0 { "online" } else { "offline" },
            "healthy": active > 0 && last_err.is_none(),
            "lastError": last_err
        })),
    )
}

pub async fn get_suggested_models(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let conns = state.store.list_connections();
    let mut models = Vec::new();
    for c in conns.iter().filter(|c| c.is_active) {
        if let Some(p) = state.registry.get(&c.provider) {
            for m in p.models.iter().take(2) {
                let full = format!("{}/{}", p.id, m.id);
                if !models.contains(&full) {
                    models.push(full);
                }
            }
        }
        if models.len() >= 12 {
            break;
        }
    }
    (StatusCode::OK, Json(json!({ "models": models })))
}

pub async fn delete_connection(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if state.store.delete_connection(&id) {
        (StatusCode::OK, Json(json!({ "deleted": true, "id": id })))
    } else {
        (StatusCode::NOT_FOUND, Json(json!({ "deleted": false })))
    }
}

pub async fn list_combos(State(state): State<Arc<AppState>>) -> Json<Value> {
    let combos = state.store.list_combos();
    Json(json!({ "combos": combos, "count": combos.len() }))
}

pub async fn create_combo(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let Some(name) = payload
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing field 'name'" })),
        );
    };
    let models = payload
        .get("models")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let combo = ComboRecord {
        id: payload
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::new_v4().to_string()),
        name: name.to_string(),
        kind: payload
            .get("kind")
            .or_else(|| payload.get("strategy"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        models,
        created_at: None,
        updated_at: None,
    };
    let saved = state.store.upsert_combo(combo);
    (StatusCode::CREATED, Json(json!({ "combo": saved })))
}

pub async fn update_combo(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let kind = payload
        .get("kind")
        .or_else(|| payload.get("strategy"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let models = payload.get("models").and_then(|v| v.as_array()).cloned();
    match state.store.update_combo(&id, name, kind, models) {
        Some(updated) => (StatusCode::OK, Json(json!({ "combo": updated }))),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "Combo not found" })),
        ),
    }
}

pub async fn delete_combo(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if state.store.delete_combo(&id) {
        (StatusCode::OK, Json(json!({ "deleted": true, "id": id })))
    } else {
        (StatusCode::NOT_FOUND, Json(json!({ "deleted": false })))
    }
}

pub async fn list_api_keys(State(state): State<Arc<AppState>>) -> Json<Value> {
    let keys = state.store.list_api_keys();
    Json(json!({ "keys": keys, "count": keys.len() }))
}

pub async fn create_api_key(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("Dardcor API Key");
    let mut rec = state.store.create_api_key(name);
    let restrict = payload
        .get("restrictAccess")
        .or_else(|| payload.get("restrict_access"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let allowed: Vec<String> = payload
        .get("allowedModels")
        .or_else(|| payload.get("allowed_models"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    if restrict || !allowed.is_empty() {
        if let Some(updated) = state
            .store
            .update_api_key_access(&rec.id, restrict, allowed)
        {
            rec = updated;
        }
    }
    let key_str = rec.key.clone();
    (
        StatusCode::CREATED,
        Json(json!({
            "key": key_str,
            "apiKey": rec,
            "record": {
                "id": rec.id,
                "name": rec.name,
                "restrictAccess": rec.restrict_access,
                "allowedModels": rec.allowed_models,
                "created_at": rec.created_at
            }
        })),
    )
}

pub async fn update_api_key_access_route(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let restrict = payload
        .get("restrictAccess")
        .or_else(|| payload.get("restrict_access"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let allowed: Vec<String> = payload
        .get("allowedModels")
        .or_else(|| payload.get("allowed_models"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    match state.store.update_api_key_access(&id, restrict, allowed) {
        Some(updated) => (StatusCode::OK, Json(json!({ "apiKey": updated }))),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "API key not found" })),
        ),
    }
}

pub async fn delete_api_key(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if state.store.delete_api_key(&id) {
        (StatusCode::OK, Json(json!({ "deleted": true, "id": id })))
    } else {
        (StatusCode::NOT_FOUND, Json(json!({ "deleted": false })))
    }
}

pub async fn list_nodes(State(state): State<Arc<AppState>>) -> Json<Value> {
    let nodes = state.store.list_nodes();
    Json(json!({ "nodes": nodes, "count": nodes.len() }))
}

pub async fn create_node(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<ProviderNode>,
) -> impl IntoResponse {
    let saved = state.store.upsert_node(payload);
    (StatusCode::CREATED, Json(json!({ "node": saved })))
}

pub async fn delete_node(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if state.store.delete_node(&id) {
        (StatusCode::OK, Json(json!({ "deleted": true, "id": id })))
    } else {
        (StatusCode::NOT_FOUND, Json(json!({ "deleted": false })))
    }
}

pub async fn get_aliases(State(state): State<Arc<AppState>>) -> Json<Value> {
    let aliases = state.store.get_aliases();
    Json(json!({ "aliases": aliases.model_aliases }))
}

pub async fn set_alias(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let Some(alias) = payload.get("alias").and_then(|v| v.as_str()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing 'alias'" })),
        );
    };
    let target = payload
        .get("model")
        .or_else(|| payload.get("target"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if target.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing target model" })),
        );
    }
    state.store.set_model_alias(alias, target);
    (
        StatusCode::OK,
        Json(json!({ "success": true, "alias": alias, "model": target })),
    )
}

pub async fn delete_alias(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if let Some(alias) = params.get("alias") {
        let ok = state.store.delete_model_alias(alias);
        (StatusCode::OK, Json(json!({ "success": ok })))
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing query parameter 'alias'" })),
        )
    }
}

pub async fn get_pricing(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(state.store.get_pricing())
}

pub async fn update_pricing(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if model.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing required field 'model'" })),
        );
    }
    let input = payload
        .get("input")
        .or_else(|| payload.get("inputPer1M"))
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0);
    let output = payload
        .get("output")
        .or_else(|| payload.get("outputPer1M"))
        .and_then(|v| v.as_f64())
        .unwrap_or(4.0);
    let cached = payload
        .get("cached")
        .or_else(|| payload.get("cachedPer1M"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.2);
    let saved = state.store.update_pricing(model, input, output, cached);
    (
        StatusCode::OK,
        Json(json!({ "success": true, "model": model, "pricing": saved })),
    )
}

pub async fn get_require_login(State(state): State<Arc<AppState>>) -> Json<Value> {
    let s = state.store.get_settings();
    Json(json!({
        "requireLogin": s.require_login,
        "hasPassword": s.password_hash.is_some()
    }))
}

pub async fn set_require_login(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let require_login = payload
        .get("requireLogin")
        .or_else(|| payload.get("require_login"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut patch = json!({ "requireLogin": require_login });
    if let Some(pw) = payload
        .get("password")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        patch["passwordHash"] = Value::String(hash_password(pw));
    }
    let updated = state.store.update_settings(patch);
    (
        StatusCode::OK,
        Json(json!({
            "requireLogin": updated.require_login,
            "hasPassword": updated.password_hash.is_some()
        })),
    )
}

pub async fn get_auth_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let s = state.store.get_settings();
    let has_pw = s.password_hash.is_some();
    (
        StatusCode::OK,
        Json(json!({
            "requireLogin": s.require_login,
            "authMode": "password",
            "ssoType": "oidc",
            "oidcConfigured": false,
            "oidcLoginLabel": "Sign in with OIDC",
            "samlConfigured": false,
            "samlLoginLabel": "Sign in with SAML SSO",
            "hasPassword": has_pw,
            "displayName": "Admin",
            "loginMethod": "Password",
            "authenticated": !s.require_login,
            "oidcName": Value::Null,
            "oidcEmail": Value::Null,
            "oidcLogin": false,
            "samlName": Value::Null,
            "samlEmail": Value::Null,
            "samlLogin": false
        })),
    )
}

pub async fn post_auth_login(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let settings = state.store.get_settings();
    if !settings.require_login {
        return (
            StatusCode::OK,
            Json(json!({ "success": true, "authenticated": true })),
        );
    }
    let provided = payload
        .get("password")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    match settings.password_hash.as_deref() {
        Some(stored) if verify_password(provided, stored) => (
            StatusCode::OK,
            Json(json!({ "success": true, "authenticated": true })),
        ),
        None => {
            if provided.is_empty() {
                (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "success": false, "error": "Password required" })),
                )
            } else {
                let hashed = hash_password(provided);
                state
                    .store
                    .update_settings(json!({ "passwordHash": hashed }));
                (
                    StatusCode::OK,
                    Json(json!({ "success": true, "authenticated": true, "initialized": true })),
                )
            }
        }
        Some(_) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "success": false, "error": "Invalid password" })),
        ),
    }
}

pub async fn post_auth_reset_password(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let settings = state.store.get_settings();
    let current = payload
        .get("currentPassword")
        .or_else(|| payload.get("current_password"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let new_pw = payload
        .get("newPassword")
        .or_else(|| payload.get("new_password"))
        .or_else(|| payload.get("password"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    if new_pw.len() < 4 {
        return (
            StatusCode::BAD_REQUEST,
            Json(
                json!({ "success": false, "error": "New password must be at least 4 characters" }),
            ),
        );
    }

    if let Some(stored) = settings.password_hash.as_deref() {
        if !current.is_empty() && !verify_password(current, stored) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "success": false, "error": "Current password is incorrect" })),
            );
        }
    }

    let hashed = hash_password(new_pw);
    state
        .store
        .update_settings(json!({ "passwordHash": hashed }));
    (StatusCode::OK, Json(json!({ "success": true })))
}

pub async fn post_auth_logout() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "success": true })))
}

pub async fn get_init() -> impl IntoResponse {
    (StatusCode::OK, "Initialized")
}

pub fn detect_cli_binary(binary_name: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    for dir in std::env::split_paths(&path_var) {
        for ext in exts {
            let candidate = dir.join(format!("{}{}", binary_name, ext));
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    None
}

pub async fn get_cli_tools_all_statuses() -> impl IntoResponse {
    crate::routes::cli_tools::get_cli_tools_all_statuses().await
}

pub async fn get_cli_tool_settings(path: Path<String>) -> impl IntoResponse {
    crate::routes::cli_tools::get_cli_tool_settings(path).await
}

pub async fn get_ide_user() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "access_type_sku": "copilot_enterprise_seat",
            "chat_enabled": true,
            "assigned_date": "2024-01-01T00:00:00Z",
            "can_signup_for_limited": false,
            "copilot_plan": "enterprise",
            "organization_login_list": ["dardcor"],
            "analytics_tracking_id": "dardcor-analytics-id",
            "cloud_session_storage_enabled": true
        })),
    )
}

pub async fn get_ide_token() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "token": "agent_mode=1;editor_preview_features=1;mcp=1;sn=dev;fcv1=dev:devsignature"
        })),
    )
}

pub async fn get_ide_mcp_registry() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "mcp_registries": [] })))
}

pub async fn get_ide_managed_settings() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({})))
}

pub async fn export_db(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(state.store.export_db())
}

pub async fn import_db(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    match state.store.import_db(payload) {
        Ok(()) => (StatusCode::OK, Json(json!({ "status": "imported" }))),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))),
    }
}

pub async fn get_headroom_status(State(state): State<Arc<AppState>>) -> Json<Value> {
    let settings = state.store.get_settings();
    let enabled = settings
        .extra
        .get("headroomEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let url = settings
        .extra
        .get("headroomUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("http://127.0.0.1:8787")
        .to_string();
    let timeout_ms = settings
        .extra
        .get("headroomTimeoutMs")
        .and_then(|v| v.as_u64())
        .unwrap_or(5000);
    let code_aware = settings
        .extra
        .get("headroomCodeAware")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let kompress = settings
        .extra
        .get("headroomKompress")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let stats = state.rtk_stats.snapshot();
    Json(json!({
        "enabled": enabled,
        "url": url,
        "timeoutMs": timeout_ms,
        "codeAware": code_aware,
        "kompress": kompress,
        "calls": stats.headroom_calls,
        "stats": stats
    }))
}

pub async fn test_headroom_connection(
    State(state): State<Arc<AppState>>,
    payload: Option<Json<Value>>,
) -> Json<Value> {
    let settings = state.store.get_settings();
    let body = payload.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    let url = body
        .get("url")
        .or_else(|| body.get("headroomUrl"))
        .and_then(|v| v.as_str())
        .or_else(|| settings.extra.get("headroomUrl").and_then(|v| v.as_str()))
        .unwrap_or("http://127.0.0.1:8787");
    let timeout_ms = body
        .get("timeoutMs")
        .or_else(|| body.get("headroomTimeoutMs"))
        .and_then(|v| v.as_u64())
        .or_else(|| {
            settings
                .extra
                .get("headroomTimeoutMs")
                .and_then(|v| v.as_u64())
        })
        .unwrap_or(3000);
    let probe = crate::rtk::probe_headroom_status(&state.http, url, timeout_ms).await;
    Json(probe)
}

pub async fn get_pxpipe_status(State(state): State<Arc<AppState>>) -> Json<Value> {
    let settings = state.store.get_settings();
    let enabled = settings
        .extra
        .get("pxpipeEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let min_chars = settings
        .extra
        .get("pxpipeMinChars")
        .and_then(|v| v.as_u64())
        .unwrap_or(4000);
    let stats = state.rtk_stats.snapshot();
    Json(json!({
        "enabled": enabled,
        "minChars": min_chars,
        "intercepted": stats.pxpipe_intercepted,
        "charsSaved": stats.chars_saved,
        "tokensSaved": stats.tokens_saved,
        "savingsRatioPct": stats.savings_ratio_pct
    }))
}

pub async fn get_pxpipe_stats(State(state): State<Arc<AppState>>) -> Json<Value> {
    let snap = state.rtk_stats.snapshot();
    Json(json!({
        "stats": snap,
        "compressedCalls": snap.compressed_calls,
        "charsSaved": snap.chars_saved,
        "tokensSaved": snap.tokens_saved,
        "pxpipeIntercepted": snap.pxpipe_intercepted,
        "headroomCalls": snap.headroom_calls,
        "savingsRatioPct": snap.savings_ratio_pct
    }))
}

pub async fn get_disabled_models(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    if let Some(provider) = params.get("provider").filter(|s| !s.trim().is_empty()) {
        let list = state.store.list_disabled_models(provider);
        return Json(json!({
            "provider": provider,
            "disabled": list,
            "count": list.len()
        }));
    }
    let all = state.store.list_all_disabled_models();
    Json(json!({
        "disabled": all
    }))
}

pub async fn post_disabled_models(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let Some(provider) = payload
        .get("provider")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing field 'provider'" })),
        );
    };

    if let Some(model) = payload
        .get("model")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let disabled = state.store.toggle_disabled_model(provider, model);
        return (
            StatusCode::OK,
            Json(json!({
                "provider": provider,
                "model": model,
                "disabled": disabled,
                "models": state.store.list_disabled_models(provider)
            })),
        );
    }

    if let Some(arr) = payload
        .get("models")
        .or_else(|| payload.get("disabled"))
        .and_then(|v| v.as_array())
    {
        let models: Vec<String> = arr
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        state.store.set_disabled_models(provider, models.clone());
        return (
            StatusCode::OK,
            Json(json!({
                "provider": provider,
                "disabled": models
            })),
        );
    }

    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": "Provide 'model' or 'models'" })),
    )
}

pub async fn get_custom_models_route(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let provider = params.get("provider").map(String::as_str);
    let models = state.store.list_custom_models(provider);
    Json(json!({
        "models": models,
        "count": models.len()
    }))
}

pub async fn post_custom_model_route(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let provider = payload
        .get("provider")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let model_id = payload
        .get("id")
        .or_else(|| payload.get("model"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if provider.is_empty() || model_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing required fields 'provider' and 'id'" })),
        );
    }
    let name = payload
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(model_id);
    let added = state.store.add_custom_model(provider, model_id, name);
    (StatusCode::CREATED, Json(json!({ "model": added })))
}
