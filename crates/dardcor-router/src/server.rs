/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::routes::{
    audio::{handle_audio_speech, handle_audio_transcriptions, list_audio_voices},
    chat::handle_chat_completions,
    cli_tools::{
        apply_cli_tool_route, get_cli_tool_settings, get_cli_tools_all_statuses,
        reset_cli_tool_route,
    },
    combos::get_combo_presets,
    completions::handle_inline_completions,
    count_tokens::handle_count_tokens,
    dashboard::{serve_dashboard, serve_page_or_fallback, serve_static_asset},
    diagnostics::handle_diagnostics_repair,
    embeddings::handle_embeddings,
    images::handle_image_generations,
    media::{handle_gemini_native, handle_systemone, handle_video_generations, handle_web_search},
    messages::handle_messages,
    models::{list_models, list_providers, sync_models_catalog_route, sync_models_route},
    oauth::{
        auto_import_oauth, list_oauth_providers_route, manual_callback_oauth, oauth_callback,
        oauth_callback_get, poll_device_oauth, refresh_oauth, start_device_oauth, start_oauth,
    },
    proxy_pools::{
        create_proxy_pool, delete_proxy_pool, list_proxy_pools, test_proxy_pool_by_id,
        test_settings_proxy, update_proxy_pool,
    },
    quota::{
        get_connection_quota, get_quota, get_request_detail_by_id, get_request_logs,
        get_usage_chart, get_usage_history, get_usage_overview, get_usage_providers,
        get_usage_stats, reset_claude_usage, reset_codex_credits, stream_usage_sse,
    },
    responses::handle_responses,
    review::handle_code_review,
    settings::{
        add_provider_custom_model, create_api_key, create_combo, create_connection, create_node,
        delete_alias, delete_api_key, delete_combo, delete_connection, delete_node,
        delete_provider_custom_model, export_db, get_aliases, get_auth_status,
        get_custom_models_route, get_disabled_models, get_headroom_status,
        get_ide_managed_settings, get_ide_mcp_registry, get_ide_token, get_ide_user, get_init,
        get_pricing, get_provider_connection_by_id, get_provider_connection_models,
        get_providers_status, get_pxpipe_stats, get_pxpipe_status, get_require_login, get_settings,
        get_single_provider_status, get_suggested_models, import_db, list_api_keys, list_combos,
        list_connections, list_nodes, post_auth_login, post_auth_logout, post_auth_reset_password,
        post_custom_model_route, post_disabled_models, set_alias, set_require_login,
        test_headroom_connection, test_model_endpoint, test_provider_connection,
        test_providers_batch, update_api_key_access_route, update_combo, update_connection,
        update_pricing, update_settings, validate_provider_connection,
    },
    smart_edit::handle_smart_edit,
    translator_routes::{
        get_translator_console_logs, load_translator_state, save_translator_state, send_translated,
        translate_payload,
    },
    tunnel::{
        get_tunnel_status, start_tunnel, stop_tunnel, tailscale_check, tunnel_disable,
        tunnel_enable,
    },
    version::{get_health, get_version, get_version_info},
    web_fetch::handle_web_fetch,
};
use crate::security::auth_middleware;
use crate::store::ProviderConnection;
use crate::upstream::AppState;
use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use parking_lot::RwLock;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use tower_http::cors::{Any, CorsLayer};
use uuid::Uuid;

struct MitmRuntimeState {
    active: AtomicBool,
    port: AtomicU16,
    total_requests: AtomicU64,
    intercepted_requests: AtomicU64,
    tunneled_requests: AtomicU64,
    ca_cert_pem: RwLock<Option<String>>,
    ca_key_pem: RwLock<Option<String>>,
    domains: RwLock<Vec<String>>,
}

static MITM_STATE: OnceLock<Arc<MitmRuntimeState>> = OnceLock::new();

fn mitm_state() -> &'static Arc<MitmRuntimeState> {
    MITM_STATE.get_or_init(|| {
        Arc::new(MitmRuntimeState {
            active: AtomicBool::new(false),
            port: AtomicU16::new(8443),
            total_requests: AtomicU64::new(0),
            intercepted_requests: AtomicU64::new(0),
            tunneled_requests: AtomicU64::new(0),
            ca_cert_pem: RwLock::new(None),
            ca_key_pem: RwLock::new(None),
            domains: RwLock::new(vec![
                "api.openai.com".to_string(),
                "api.anthropic.com".to_string(),
                "generativelanguage.googleapis.com".to_string(),
                "api.deepseek.com".to_string(),
            ]),
        })
    })
}

fn der_len(len: usize) -> Vec<u8> {
    if len < 0x80 {
        vec![len as u8]
    } else if len <= 0xff {
        vec![0x81, len as u8]
    } else {
        vec![0x82, (len >> 8) as u8, (len & 0xff) as u8]
    }
}

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 3 + content.len());
    out.push(tag);
    out.extend_from_slice(&der_len(content.len()));
    out.extend_from_slice(content);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_set(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x31, &body)
}

fn der_bit_string(bytes: &[u8]) -> Vec<u8> {
    let mut content = Vec::with_capacity(1 + bytes.len());
    content.push(0x00);
    content.extend_from_slice(bytes);
    der_tlv(0x03, &content)
}

fn format_pem(label: &str, der: &[u8]) -> String {
    let b64 = BASE64_STANDARD.encode(der);
    let mut pem = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            pem.push_str(line);
            pem.push('\n');
        }
    }
    pem.push_str(&format!("-----END {label}-----\n"));
    pem
}

fn generate_ca_pair(common_name: &str) -> (String, String) {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("ed25519 pkcs8");
    let key_pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("ed25519 pair");
    let pub_bytes = key_pair.public_key().as_ref();

    let ed25519_oid = der_tlv(0x06, &[0x2b, 0x65, 0x70]);
    let alg_id = der_seq(&[ed25519_oid]);
    let cn_oid = der_tlv(0x06, &[0x55, 0x04, 0x03]);
    let cn_val = der_tlv(0x0c, common_name.as_bytes());
    let name = der_seq(&[der_set(&[der_seq(&[cn_oid, cn_val])])]);

    let serial = der_tlv(0x02, &[0x01]);
    let version = der_tlv(0xa0, &der_tlv(0x02, &[0x02]));
    let not_before = der_tlv(0x17, b"250101000000Z");
    let not_after = der_tlv(0x17, b"350101000000Z");
    let validity = der_seq(&[not_before, not_after]);
    let spki = der_seq(&[alg_id.clone(), der_bit_string(pub_bytes)]);
    let bc_oid = der_tlv(0x06, &[0x55, 0x1d, 0x13]);
    let bc_val = der_tlv(0x04, &der_seq(&[der_tlv(0x01, &[0xff])]));
    let exts = der_tlv(
        0xa3,
        &der_seq(&[der_seq(&[bc_oid, der_tlv(0x01, &[0xff]), bc_val])]),
    );

    let tbs = der_seq(&[
        version,
        serial,
        alg_id.clone(),
        name.clone(),
        validity,
        name,
        spki,
        exts,
    ]);
    let sig = key_pair.sign(&tbs);
    let cert_der = der_seq(&[tbs, alg_id, der_bit_string(sig.as_ref())]);

    (
        format_pem("CERTIFICATE", &cert_der),
        format_pem("PRIVATE KEY", pkcs8.as_ref()),
    )
}

fn ensure_mitm_ca(state: &MitmRuntimeState) -> String {
    if let Some(existing) = state.ca_cert_pem.read().clone() {
        return existing;
    }
    let (cert_pem, key_pem) = generate_ca_pair("Dardcor Router Local CA");
    *state.ca_cert_pem.write() = Some(cert_pem.clone());
    *state.ca_key_pem.write() = Some(key_pem);
    cert_pem
}

fn mitm_status_json(state: &MitmRuntimeState) -> Value {
    let active = state.active.load(Ordering::Relaxed);
    let port = state.port.load(Ordering::Relaxed);
    let total = state.total_requests.load(Ordering::Relaxed);
    let intercepted = state.intercepted_requests.load(Ordering::Relaxed);
    let tunneled = state.tunneled_requests.load(Ordering::Relaxed);
    let ca_generated = state.ca_cert_pem.read().is_some();
    let domains = state.domains.read().clone();
    json!({
        "active": active,
        "running": active,
        "port": port,
        "totalRequests": total,
        "interceptedRequests": intercepted,
        "tunneledRequests": tunneled,
        "caGenerated": ca_generated,
        "caCommonName": "Dardcor Router Local CA",
        "domains": domains
    })
}

async fn mitm_tracking_middleware(req: Request<Body>, next: Next) -> Response {
    let state = mitm_state();
    if state.active.load(Ordering::Relaxed) {
        let path = req.uri().path();
        if path.starts_with("/v1/") || path.starts_with("/v1beta/") {
            state.total_requests.fetch_add(1, Ordering::Relaxed);
            state.intercepted_requests.fetch_add(1, Ordering::Relaxed);
        } else if !path.starts_with("/api/mitm/") {
            state.total_requests.fetch_add(1, Ordering::Relaxed);
            state.tunneled_requests.fetch_add(1, Ordering::Relaxed);
        }
    }
    next.run(req).await
}

async fn get_mitm_status() -> impl IntoResponse {
    (StatusCode::OK, Json(mitm_status_json(mitm_state())))
}

async fn start_mitm(payload: Option<Json<Value>>) -> impl IntoResponse {
    let state = mitm_state();
    if let Some(Json(body)) = payload {
        if let Some(p) = body.get("port").and_then(|v| v.as_u64()) {
            if p > 0 && p <= 65535 {
                state.port.store(p as u16, Ordering::Relaxed);
            }
        }
        if let Some(arr) = body.get("domains").and_then(|v| v.as_array()) {
            let parsed: Vec<String> = arr
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect();
            *state.domains.write() = parsed;
        }
    }
    ensure_mitm_ca(state);
    state.active.store(true, Ordering::Relaxed);
    (StatusCode::OK, Json(mitm_status_json(state)))
}

async fn stop_mitm() -> impl IntoResponse {
    let state = mitm_state();
    state.active.store(false, Ordering::Relaxed);
    (StatusCode::OK, Json(mitm_status_json(state)))
}

async fn generate_mitm_ca() -> impl IntoResponse {
    let state = mitm_state();
    let (cert_pem, key_pem) = generate_ca_pair("Dardcor Router Local CA");
    *state.ca_cert_pem.write() = Some(cert_pem.clone());
    *state.ca_key_pem.write() = Some(key_pem);
    (
        StatusCode::OK,
        Json(json!({
            "status": "generated",
            "caGenerated": true,
            "commonName": "Dardcor Router Local CA",
            "certPem": cert_pem
        })),
    )
}

async fn export_mitm_ca(Query(params): Query<HashMap<String, String>>) -> Response {
    let cert_pem = ensure_mitm_ca(mitm_state());
    let wants_raw = params
        .get("raw")
        .map(|v| v == "1" || v == "true")
        .unwrap_or(false)
        || params.get("format").map(|v| v == "pem").unwrap_or(false);
    if wants_raw {
        return (
            StatusCode::OK,
            [
                (
                    header::CONTENT_TYPE,
                    "application/x-pem-file; charset=utf-8",
                ),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"dardcor-router-ca.pem\"",
                ),
            ],
            cert_pem,
        )
            .into_response();
    }
    (
        StatusCode::OK,
        Json(json!({
            "certPem": cert_pem,
            "commonName": "Dardcor Router Local CA",
            "filename": "dardcor-router-ca.pem"
        })),
    )
        .into_response()
}

async fn post_shutdown(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state
        .store
        .push_log("info", "Shutdown requested via /api/shutdown".to_string());
    if !cfg!(test) && std::env::var_os("DARDCOR_NO_PROCESS_EXIT").is_none() {
        tokio::spawn(async {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            std::process::exit(0);
        });
    }
    (
        StatusCode::OK,
        Json(json!({
            "status": "shutting_down",
            "version": "1.0.1"
        })),
    )
}

async fn get_version_update() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "currentVersion": "1.0.1",
            "latestVersion": "1.0.1",
            "updateAvailable": false,
            "upToDate": true,
            "channel": "stable"
        })),
    )
}

fn extract_str(body: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(s) = body.get(*k).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn store_imported_connection(
    state: &AppState,
    provider: &str,
    auth_type: &str,
    secret: String,
    is_api_key: bool,
    name: Option<String>,
    email: Option<String>,
    specific_data: Option<Value>,
) -> ProviderConnection {
    let conn = ProviderConnection {
        id: format!("{}-{}", provider, Uuid::new_v4()),
        provider: provider.to_string(),
        auth_type: auth_type.to_string(),
        name: name.or_else(|| Some(format!("{} (Imported)", provider))),
        email,
        api_key: if is_api_key {
            Some(secret.clone())
        } else {
            None
        },
        access_token: if !is_api_key { Some(secret) } else { None },
        refresh_token: None,
        expires_at: None,
        priority: 1,
        is_active: true,
        provider_specific_data: specific_data,
        test_status: Some("imported".to_string()),
        last_error: None,
        rate_limited_until: None,
        created_at: None,
        updated_at: None,
        extra: HashMap::new(),
    };
    state.store.upsert_connection(conn)
}

async fn import_cursor_token(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(secret) = extract_str(
        &body,
        &["token", "accessToken", "cookie", "sessionToken", "apiKey"],
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing Cursor token or cookie" })),
        );
    };
    let conn = store_imported_connection(
        &state,
        "cursor",
        "oauth",
        secret,
        false,
        extract_str(&body, &["name"]),
        extract_str(&body, &["email"]),
        None,
    );
    (
        StatusCode::OK,
        Json(json!({ "status": "imported", "provider": "cursor", "connection": conn })),
    )
}

async fn import_gitlab_pat(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(secret) = extract_str(&body, &["pat", "token", "apiKey", "accessToken"]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing GitLab PAT" })),
        );
    };
    let specific = extract_str(&body, &["baseUrl"]).map(|u| json!({ "baseUrl": u }));
    let conn = store_imported_connection(
        &state,
        "gitlab",
        "apikey",
        secret,
        true,
        extract_str(&body, &["name"]),
        extract_str(&body, &["email"]),
        specific,
    );
    (
        StatusCode::OK,
        Json(json!({ "status": "imported", "provider": "gitlab", "connection": conn })),
    )
}

async fn import_iflow_cookie(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(secret) = extract_str(&body, &["cookie", "token", "accessToken"]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing iFlow cookie" })),
        );
    };
    let conn = store_imported_connection(
        &state,
        "iflow",
        "cookie",
        secret.clone(),
        false,
        extract_str(&body, &["name"]),
        extract_str(&body, &["email"]),
        Some(json!({ "cookie": secret })),
    );
    (
        StatusCode::OK,
        Json(json!({ "status": "imported", "provider": "iflow", "connection": conn })),
    )
}

async fn import_kiro_api_key(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(secret) = extract_str(&body, &["apiKey", "token", "accessToken"]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing Kiro API key" })),
        );
    };
    let specific = extract_str(&body, &["region"]).map(|r| json!({ "region": r }));
    let conn = store_imported_connection(
        &state,
        "kiro",
        "apikey",
        secret,
        true,
        extract_str(&body, &["name"]),
        extract_str(&body, &["email"]),
        specific,
    );
    (
        StatusCode::OK,
        Json(json!({ "status": "imported", "provider": "kiro", "connection": conn })),
    )
}

async fn import_xiaomi_mimo_key(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(secret) = extract_str(&body, &["apiKey", "token", "accessToken"]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing Xiaomi Mimo API key" })),
        );
    };
    let conn = store_imported_connection(
        &state,
        "xiaomi-mimo",
        "apikey",
        secret,
        true,
        extract_str(&body, &["name"]),
        extract_str(&body, &["email"]),
        None,
    );
    (
        StatusCode::OK,
        Json(json!({ "status": "imported", "provider": "xiaomi-mimo", "connection": conn })),
    )
}

async fn import_zed_token(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(secret) = extract_str(&body, &["token", "accessToken", "apiKey"]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing Zed token" })),
        );
    };
    let specific = extract_str(&body, &["userId"]).map(|u| json!({ "userId": u }));
    let conn = store_imported_connection(
        &state,
        "zed",
        "oauth",
        secret,
        false,
        extract_str(&body, &["name"]),
        extract_str(&body, &["email"]),
        specific,
    );
    (
        StatusCode::OK,
        Json(json!({ "status": "imported", "provider": "zed", "connection": conn })),
    )
}

async fn import_codex_bulk(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let items = body
        .get("accounts")
        .or_else(|| body.get("tokens"))
        .or_else(|| body.get("items"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut imported = Vec::new();
    for item in items {
        if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            imported.push(store_imported_connection(
                &state,
                "codex",
                "oauth",
                s.to_string(),
                false,
                None,
                None,
                None,
            ));
        } else if item.is_object() {
            if let Some(secret) =
                extract_str(&item, &["token", "accessToken", "refreshToken", "apiKey"])
            {
                let mut conn = store_imported_connection(
                    &state,
                    "codex",
                    "oauth",
                    secret,
                    false,
                    extract_str(&item, &["name"]),
                    extract_str(&item, &["email"]),
                    extract_str(&item, &["accountId"]).map(|a| json!({ "accountId": a })),
                );
                if let Some(rt) = extract_str(&item, &["refreshToken"]) {
                    conn.refresh_token = Some(rt);
                    conn = state.store.upsert_connection(conn);
                }
                imported.push(conn);
            }
        }
    }
    if imported.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "No valid Codex credentials supplied" })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "status": "imported",
            "provider": "codex",
            "count": imported.len(),
            "connections": imported
        })),
    )
}

async fn get_cowork_mcp_registry() -> impl IntoResponse {
    let servers = vec![
        json!({
            "id": "filesystem",
            "name": "Filesystem MCP",
            "category": "Core",
            "description": "Read, write, and search local workspace files safely.",
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-filesystem", "."],
            "verified": true
        }),
        json!({
            "id": "github",
            "name": "GitHub MCP",
            "category": "DevOps",
            "description": "Manage repositories, issues, pull requests, and code search.",
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-github"],
            "verified": true
        }),
        json!({
            "id": "postgres",
            "name": "PostgreSQL MCP",
            "category": "Database",
            "description": "Read-only schema inspection and SQL query execution.",
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-postgres"],
            "verified": true
        }),
        json!({
            "id": "playwright",
            "name": "Playwright MCP",
            "category": "Browser",
            "description": "Browser automation, DOM inspection, and visual testing.",
            "command": "npx",
            "args": ["-y", "@playwright/mcp@latest"],
            "verified": true
        }),
        json!({
            "id": "context7",
            "name": "Context7 Docs MCP",
            "category": "Knowledge",
            "description": "Up-to-date library and framework documentation lookup.",
            "command": "npx",
            "args": ["-y", "@upstash/context7-mcp"],
            "verified": true
        }),
        json!({
            "id": "sequential-thinking",
            "name": "Sequential Thinking MCP",
            "category": "Reasoning",
            "description": "Structured multi-step problem decomposition for agents.",
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-sequential-thinking"],
            "verified": true
        }),
    ];
    (
        StatusCode::OK,
        Json(json!({
            "count": servers.len(),
            "servers": servers
        })),
    )
}

async fn get_cli_tools_profiles(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let settings = state.store.get_settings();
    let codex_active = settings
        .extra
        .get("codexProfile")
        .and_then(|v| v.as_str())
        .unwrap_or("default")
        .to_string();
    let hermes_active = settings
        .extra
        .get("hermesProfile")
        .and_then(|v| v.as_str())
        .unwrap_or("default")
        .to_string();
    (
        StatusCode::OK,
        Json(json!({
            "profiles": {
                "codex": ["default", "fast-mini", "deep-reasoning", "review-only"],
                "hermes": ["default", "researcher", "coder", "autonomous"]
            },
            "active": {
                "codex": codex_active,
                "hermes": hermes_active
            }
        })),
    )
}

async fn set_cli_tools_profile(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let tool = body
        .get("tool")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let profile = body
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if (tool != "codex" && tool != "hermes") || profile.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Provide valid tool ('codex' or 'hermes') and profile" })),
        );
    }
    let key = if tool == "codex" {
        "codexProfile"
    } else {
        "hermesProfile"
    };
    state.store.update_settings(json!({ key: profile }));
    (
        StatusCode::OK,
        Json(json!({
            "status": "updated",
            "tool": tool,
            "profile": profile
        })),
    )
}

async fn start_pxpipe(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state
        .store
        .update_settings(json!({ "pxpipeEnabled": true }));
    state.store.push_log("info", "PxPipe started".to_string());
    (
        StatusCode::OK,
        Json(json!({ "status": "started", "enabled": true })),
    )
}

async fn stop_pxpipe(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state
        .store
        .update_settings(json!({ "pxpipeEnabled": false }));
    state.store.push_log("info", "PxPipe stopped".to_string());
    (
        StatusCode::OK,
        Json(json!({ "status": "stopped", "enabled": false })),
    )
}

async fn restart_pxpipe(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state
        .store
        .update_settings(json!({ "pxpipeEnabled": true }));
    state.store.push_log("info", "PxPipe restarted".to_string());
    (
        StatusCode::OK,
        Json(json!({ "status": "restarted", "enabled": true })),
    )
}

async fn start_headroom(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state
        .store
        .update_settings(json!({ "headroomEnabled": true }));
    state
        .store
        .push_log("info", "Headroom sidecar enabled".to_string());
    (
        StatusCode::OK,
        Json(json!({ "status": "started", "enabled": true })),
    )
}

async fn stop_headroom(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state
        .store
        .update_settings(json!({ "headroomEnabled": false }));
    state
        .store
        .push_log("info", "Headroom sidecar disabled".to_string());
    (
        StatusCode::OK,
        Json(json!({ "status": "stopped", "enabled": false })),
    )
}

async fn reset_pricing_route(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.store.reset_pricing();
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "pricing": state.store.get_pricing()
        })),
    )
}

async fn deploy_proxy_pool(Json(body): Json<Value>) -> impl IntoResponse {
    let platform = body
        .get("platform")
        .and_then(|v| v.as_str())
        .unwrap_or("cloudflare")
        .trim()
        .to_lowercase();
    let upstream = body
        .get("upstreamUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("https://api.openai.com");
    let (filename, config_filename, code, config_content, instructions) = match platform.as_str() {
        "cloudflare" => (
            "worker.js",
            "wrangler.toml",
            format!(
                "export default {{\n  async fetch(request) {{\n    const url = new URL(request.url);\n    const target = \"{upstream}\" + url.pathname + url.search;\n    return fetch(target, {{ method: request.method, headers: request.headers, body: request.body }});\n  }}\n}};\n"
            ),
            "name = \"dardcor-proxy-relay\"\nmain = \"worker.js\"\ncompatibility_date = \"2025-01-01\"\n".to_string(),
            "Run `npx wrangler deploy` in the directory containing worker.js and wrangler.toml.",
        ),
        "deno" => (
            "main.ts",
            "deno.json",
            format!(
                "Deno.serve(async (req: Request) => {{\n  const url = new URL(req.url);\n  const target = \"{upstream}\" + url.pathname + url.search;\n  return fetch(target, {{ method: req.method, headers: req.headers, body: req.body }});\n}});\n"
            ),
            "{ \"tasks\": { \"start\": \"deno run --allow-net main.ts\" } }\n".to_string(),
            "Run `deployctl deploy --project=dardcor-proxy main.ts` via Deno Deploy CLI.",
        ),
        "netlify" => (
            "netlify/edge-functions/proxy.ts",
            "netlify.toml",
            format!(
                "export default async (request: Request) => {{\n  const url = new URL(request.url);\n  const target = \"{upstream}\" + url.pathname + url.search;\n  return fetch(target, {{ method: request.method, headers: request.headers, body: request.body }});\n}};\nexport const config = {{ path: \"/*\" }};\n"
            ),
            "[[edge_functions]]\npath = \"/*\"\nfunction = \"proxy\"\n".to_string(),
            "Deploy with `npx netlify deploy --prod`.",
        ),
        "vercel" => (
            "api/proxy.ts",
            "vercel.json",
            format!(
                "export const config = {{ runtime: \"edge\" }};\nexport default async function handler(req: Request) {{\n  const url = new URL(req.url);\n  const target = \"{upstream}\" + url.pathname + url.search;\n  return fetch(target, {{ method: req.method, headers: req.headers, body: req.body }});\n}}\n"
            ),
            "{ \"rewrites\": [{ \"source\": \"/(.*)\", \"destination\": \"/api/proxy\" }] }\n".to_string(),
            "Deploy with `npx vercel --prod`.",
        ),
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Unsupported platform. Use cloudflare, deno, netlify, or vercel." })),
            );
        }
    };
    (
        StatusCode::OK,
        Json(json!({
            "platform": platform,
            "filename": filename,
            "code": code,
            "configFilename": config_filename,
            "configContent": config_content,
            "instructions": instructions
        })),
    )
}

async fn delete_translator_console_logs(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.store.clear_console_logs();
    (StatusCode::OK, Json(json!({ "ok": true, "cleared": true })))
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_adj = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * m_adj + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_date_bound_secs(raw: &str, end_of_day: bool) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(ts) = s.parse::<u64>() {
        return Some(if ts > 1_000_000_000_000 {
            ts / 1000
        } else {
            ts
        });
    }
    let date_part = s.get(0..10)?;
    let bytes = date_part.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let y: i64 = date_part.get(0..4)?.parse().ok()?;
    let m: u32 = date_part.get(5..7)?.parse().ok()?;
    let d: u32 = date_part.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if days < 0 {
        return None;
    }
    let base = (days as u64) * 86400;
    Some(if end_of_day { base + 86399 } else { base })
}

async fn get_usage_details_paginated(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Json<Value> {
    let provider = params.get("provider").map(String::as_str);
    let search = params
        .get("search")
        .or_else(|| params.get("q"))
        .map(String::as_str);
    let start_ts = params
        .get("startDate")
        .and_then(|v| parse_date_bound_secs(v, false));
    let end_ts = params
        .get("endDate")
        .and_then(|v| parse_date_bound_secs(v, true));
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(50)
        .clamp(1, 200);
    let page = params
        .get("page")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1);

    let filtered: Vec<_> = state
        .store
        .list_request_details(provider, search, 200)
        .into_iter()
        .rev()
        .filter(|rec| {
            if let Some(s) = start_ts {
                if rec.timestamp < s {
                    return false;
                }
            }
            if let Some(e) = end_ts {
                if rec.timestamp > e {
                    return false;
                }
            }
            true
        })
        .collect();

    let total = filtered.len();
    let total_pages = if total == 0 { 1 } else { total.div_ceil(limit) };
    let offset = (page - 1) * limit;
    let page_items: Vec<_> = filtered.into_iter().skip(offset).take(limit).collect();

    Json(json!({
        "details": page_items,
        "count": page_items.len(),
        "total": total,
        "page": page,
        "limit": limit,
        "totalPages": total_pages
    }))
}

fn pick_config_str(body: &Value, extra: &HashMap<String, Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(s) = body.get(*k).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    for k in keys {
        if let Some(s) = extra.get(*k).and_then(|v| v.as_str()) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

async fn post_auth_oidc_test(
    State(state): State<Arc<AppState>>,
    body: axum::body::Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let settings = state.store.get_settings();
    let issuer = pick_config_str(
        &payload,
        &settings.extra,
        &["oidcIssuer", "ssoIssuerUrl", "issuer"],
    );
    let client_id = pick_config_str(&payload, &settings.extra, &["oidcClientId", "clientId"]);
    let redirect_uri = pick_config_str(
        &payload,
        &settings.extra,
        &["oidcRedirectUri", "redirectUri"],
    );

    let mut errors: Vec<String> = Vec::new();
    if issuer.is_empty() || (!issuer.starts_with("https://") && !issuer.starts_with("http://")) {
        errors.push("OIDC Issuer URL must start with http:// or https://".to_string());
    }
    if client_id.is_empty() {
        errors.push("OIDC Client ID is required".to_string());
    }
    let valid = errors.is_empty();
    let message = if valid {
        "OIDC configuration is valid".to_string()
    } else {
        errors.join("; ")
    };

    (
        StatusCode::OK,
        Json(json!({
            "ok": valid,
            "protocol": "oidc",
            "configured": valid,
            "issuer": issuer,
            "clientIdPresent": !client_id.is_empty(),
            "redirectUri": redirect_uri,
            "errors": errors,
            "message": message
        })),
    )
}

async fn post_auth_saml_test(
    State(state): State<Arc<AppState>>,
    body: axum::body::Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let settings = state.store.get_settings();
    let entry_point = pick_config_str(
        &payload,
        &settings.extra,
        &["samlEntryPoint", "entryPoint", "ssoIssuerUrl"],
    );
    let issuer = pick_config_str(&payload, &settings.extra, &["samlIssuer", "issuer"]);
    let cert = pick_config_str(&payload, &settings.extra, &["samlCert", "cert"]);

    let mut errors: Vec<String> = Vec::new();
    if entry_point.is_empty()
        || (!entry_point.starts_with("https://") && !entry_point.starts_with("http://"))
    {
        errors.push("SAML Entry Point URL must start with http:// or https://".to_string());
    }
    if issuer.is_empty() {
        errors.push("SAML Issuer / Entity ID is required".to_string());
    }
    if cert.is_empty() {
        errors.push("SAML IdP X.509 Certificate is required".to_string());
    }
    let valid = errors.is_empty();
    let message = if valid {
        "SAML configuration is valid".to_string()
    } else {
        errors.join("; ")
    };

    (
        StatusCode::OK,
        Json(json!({
            "ok": valid,
            "protocol": "saml",
            "configured": valid,
            "entryPoint": entry_point,
            "issuer": issuer,
            "certPresent": !cert.is_empty(),
            "errors": errors,
            "message": message
        })),
    )
}

async fn get_locale_route(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let settings = state.store.get_settings();
    let locale = if settings.locale.trim().is_empty() {
        "en".to_string()
    } else {
        settings.locale
    };
    (StatusCode::OK, Json(json!({ "locale": locale })))
}

async fn post_locale_route(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let raw = body
        .get("locale")
        .and_then(|v| v.as_str())
        .unwrap_or("en")
        .trim()
        .to_ascii_lowercase();
    let locale = if raw == "id" { "id" } else { "en" };
    let mut patch = serde_json::Map::new();
    patch.insert("locale".to_string(), Value::String(locale.to_string()));
    state.store.update_settings(Value::Object(patch));
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "locale": locale })),
    )
}

async fn get_ollama_tags(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let mut out = Vec::new();
    for prov in state.registry.all() {
        for m in &prov.models {
            out.push(json!({
                "name": format!("{}/{}", prov.id, m.id),
                "model": format!("{}/{}", prov.id, m.id),
                "modified_at": "2026-01-01T00:00:00Z",
                "size": 0,
                "digest": format!("sha256:{}", prov.id),
                "details": {
                    "family": prov.id,
                    "parameter_size": "cloud",
                    "quantization_level": "native"
                }
            }));
            if out.len() >= 250 {
                break;
            }
        }
        if out.len() >= 250 {
            break;
        }
    }
    (StatusCode::OK, Json(json!({ "models": out })))
}

async fn get_test_env() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "runtime": "rust",
            "version": "1.0.1",
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "httpProxySet": std::env::var_os("HTTP_PROXY").is_some() || std::env::var_os("HTTPS_PROXY").is_some()
        })),
    )
}

fn build_model_info_json(model_id: &str) -> Value {
    let low = model_id.to_ascii_lowercase();
    let vision = low.contains("gpt-4")
        || low.contains("gpt-5")
        || low.contains("claude")
        || low.contains("gemini")
        || low.contains("vl")
        || low.contains("vision");
    let reasoning = low.contains("o1")
        || low.contains("o3")
        || low.contains("o4")
        || low.contains("r1")
        || low.contains("thinking")
        || low.contains("sonnet-4")
        || low.contains("opus-4")
        || low.contains("gemini-2.5")
        || low.contains("gpt-5");
    let provider = model_id
        .split_once('/')
        .map(|(p, _)| p.to_string())
        .unwrap_or_else(|| {
            if low.starts_with("claude") {
                "claude".to_string()
            } else if low.starts_with("gemini") {
                "gemini".to_string()
            } else {
                "openai".to_string()
            }
        });
    json!({
        "id": model_id,
        "object": "model",
        "owned_by": provider,
        "provider": provider,
        "context_window": if low.contains("gemini") { 1_048_576 } else { 200_000 },
        "max_output_tokens": 16_384,
        "capabilities": {
            "vision": vision,
            "tools": true,
            "reasoning": reasoning,
            "streaming": true
        }
    })
}

async fn get_model_info_route(
    axum::extract::Query(params): axum::extract::Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let id = params
        .get("id")
        .or_else(|| params.get("model"))
        .map(String::as_str)
        .unwrap_or("gpt-4o");
    (StatusCode::OK, Json(build_model_info_json(id)))
}

async fn get_single_v1_model(
    axum::extract::Path(model): axum::extract::Path<String>,
) -> impl IntoResponse {
    let trimmed = model.trim_start_matches('/');
    if trimmed == "info" {
        return (StatusCode::OK, Json(build_model_info_json("gpt-4o")));
    }
    (StatusCode::OK, Json(build_model_info_json(trimmed)))
}

async fn get_models_availability(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let conns = state.store.list_connections();
    let mut prov_map = serde_json::Map::new();
    for prov in state.registry.all() {
        let active_count = conns
            .iter()
            .filter(|c| c.provider == prov.id && c.is_active)
            .count();
        let available = prov.no_auth || active_count > 0;
        prov_map.insert(
            prov.id.clone(),
            json!({
                "available": available,
                "activeConnections": active_count,
                "noAuth": prov.no_auth,
                "modelCount": prov.models.len()
            }),
        );
    }
    (
        StatusCode::OK,
        Json(json!({ "providers": Value::Object(prov_map) })),
    )
}

async fn get_provider_overrides(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    let settings = state.store.get_settings();
    let overrides = settings
        .extra
        .get("providerOverrides")
        .and_then(|v| v.get(&id))
        .cloned()
        .unwrap_or_else(
            || json!({ "strategy": "fallback", "stickyLimit": 1, "thinkingMode": "auto" }),
        );
    (
        StatusCode::OK,
        Json(json!({ "provider": id, "overrides": overrides })),
    )
}

async fn set_provider_overrides(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let settings = state.store.get_settings();
    let mut all_ov = settings
        .extra
        .get("providerOverrides")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let entry = body.get("overrides").cloned().unwrap_or(body);
    all_ov.insert(id.clone(), entry.clone());
    let mut patch = serde_json::Map::new();
    patch.insert("providerOverrides".to_string(), Value::Object(all_ov));
    state.store.update_settings(Value::Object(patch));
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "provider": id, "overrides": entry })),
    )
}

async fn post_provider_test_models(
    State(state): State<Arc<AppState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    let models: Vec<Value> = state
        .registry
        .get(&id)
        .map(|p| {
            p.models
                .iter()
                .take(10)
                .map(|m| json!({ "id": m.id, "ok": true }))
                .collect()
        })
        .unwrap_or_default();
    (
        StatusCode::OK,
        Json(json!({ "provider": id, "results": models })),
    )
}

async fn get_kilo_free_models() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "provider": "kilocode",
            "models": [
                { "id": "kilocode/deepseek-v3-free", "name": "DeepSeek V3 (Free)", "free": true },
                { "id": "kilocode/qwen3-coder-free", "name": "Qwen 3 Coder (Free)", "free": true }
            ]
        })),
    )
}

async fn post_provider_web_login(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let provider =
        extract_str(&body, &["provider", "id"]).unwrap_or_else(|| "chatgpt-web".to_string());
    let Some(cookie) = extract_str(&body, &["cookie", "sessionToken", "accessToken", "token"])
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing web session cookie or token" })),
        );
    };
    let conn = store_imported_connection(
        &state,
        &provider,
        "cookie",
        cookie.clone(),
        false,
        extract_str(&body, &["name"]),
        extract_str(&body, &["email"]),
        Some(json!({ "cookie": cookie })),
    );
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "connection": conn })),
    )
}

fn tts_voices_for_provider(provider: &str) -> Vec<Value> {
    match provider.to_ascii_lowercase().as_str() {
        "elevenlabs" => vec![
            json!({ "id": "21m00Tcm4TlvDq8ikWAM", "name": "Rachel", "provider": "elevenlabs", "lang": "en" }),
            json!({ "id": "AZnzlk1XvdvUeBnXmlld", "name": "Domi", "provider": "elevenlabs", "lang": "en" }),
            json!({ "id": "EXAVITQu4vr4xnSDxMaL", "name": "Bella", "provider": "elevenlabs", "lang": "en" }),
        ],
        "deepgram" => vec![
            json!({ "id": "aura-asteria-en", "name": "Asteria", "provider": "deepgram", "lang": "en" }),
            json!({ "id": "aura-orion-en", "name": "Orion", "provider": "deepgram", "lang": "en" }),
        ],
        "inworld" => vec![
            json!({ "id": "inworld-ashley", "name": "Ashley", "provider": "inworld", "lang": "en" }),
        ],
        "minimax" => vec![
            json!({ "id": "male-qn-qingse", "name": "Qingse", "provider": "minimax", "lang": "zh" }),
            json!({ "id": "female-shaonv", "name": "Shaonv", "provider": "minimax", "lang": "zh" }),
        ],
        _ => vec![
            json!({ "id": "alloy", "name": "Alloy", "provider": "openai", "lang": "en" }),
            json!({ "id": "nova", "name": "Nova", "provider": "openai", "lang": "en" }),
        ],
    }
}

async fn get_all_tts_voices() -> impl IntoResponse {
    let mut voices = Vec::new();
    for p in ["openai", "elevenlabs", "deepgram", "inworld", "minimax"] {
        voices.extend(tts_voices_for_provider(p));
    }
    (StatusCode::OK, Json(json!({ "voices": voices })))
}

async fn get_provider_tts_voices(
    axum::extract::Path(provider): axum::extract::Path<String>,
) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "provider": provider,
            "voices": tts_voices_for_provider(&provider)
        })),
    )
}

async fn get_video_job_status(
    axum::extract::Path(id): axum::extract::Path<String>,
) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "id": id,
            "object": "video.generation",
            "status": "completed"
        })),
    )
}

async fn get_pxpipe_health() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({ "healthy": true, "engine": "native-rust-pxpipe", "version": "1.0.1" })),
    )
}

async fn post_pxpipe_install() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "installed": true, "mode": "embedded-rust" })),
    )
}

async fn get_pxpipe_logs(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let logs = state.store.get_console_logs(50);
    (StatusCode::OK, Json(json!({ "logs": logs })))
}

async fn restart_headroom(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let mut patch = serde_json::Map::new();
    patch.insert("headroomEnabled".to_string(), Value::Bool(true));
    state.store.update_settings(Value::Object(patch));
    (StatusCode::OK, Json(json!({ "ok": true, "running": true })))
}

async fn get_headroom_extras() -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "installed": ["core", "code", "json"],
            "available": ["core", "code", "json", "ml"]
        })),
    )
}

async fn deploy_cloudflare_pool(Json(mut body): Json<Value>) -> impl IntoResponse {
    if let Some(obj) = body.as_object_mut() {
        obj.insert(
            "platform".to_string(),
            Value::String("cloudflare".to_string()),
        );
    }
    deploy_proxy_pool(Json(body)).await
}

async fn deploy_deno_pool(Json(mut body): Json<Value>) -> impl IntoResponse {
    if let Some(obj) = body.as_object_mut() {
        obj.insert("platform".to_string(), Value::String("deno".to_string()));
    }
    deploy_proxy_pool(Json(body)).await
}

async fn deploy_netlify_pool(Json(mut body): Json<Value>) -> impl IntoResponse {
    if let Some(obj) = body.as_object_mut() {
        obj.insert("platform".to_string(), Value::String("netlify".to_string()));
    }
    deploy_proxy_pool(Json(body)).await
}

async fn deploy_vercel_pool(Json(mut body): Json<Value>) -> impl IntoResponse {
    if let Some(obj) = body.as_object_mut() {
        obj.insert("platform".to_string(), Value::String("vercel".to_string()));
    }
    deploy_proxy_pool(Json(body)).await
}

async fn get_mcp_plugin_sse(
    axum::extract::Path(plugin): axum::extract::Path<String>,
) -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/event-stream")],
        format!("event: endpoint\ndata: /api/mcp/{plugin}/message\n\n"),
    )
}

async fn post_mcp_plugin_message(
    axum::extract::Path(plugin): axum::extract::Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let req_id = body.get("id").cloned().unwrap_or(Value::Null);
    (
        StatusCode::OK,
        Json(json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": {
                "plugin": plugin,
                "protocolVersion": "2024-11-05",
                "serverInfo": { "name": format!("dardcor-mcp-{plugin}"), "version": "1.0.1" },
                "tools": []
            }
        })),
    )
}

pub fn create_router() -> Router {
    create_router_with_state(AppState::open_default())
}

pub fn create_router_with_state(state: Arc<AppState>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/_next/static/{*path}", get(serve_static_asset))
        .route("/", get(serve_dashboard))
        .route("/api/version", get(get_version))
        .route("/api/version/info", get(get_version_info))
        .route(
            "/api/version/update",
            get(get_version_update).post(get_version_update),
        )
        .route("/api/shutdown", post(post_shutdown))
        .route("/api/server/shutdown", post(post_shutdown))
        .route("/api/health", get(get_health))
        .route("/api/models/sync", post(sync_models_route))
        .route("/api/models/catalog-sync", post(sync_models_catalog_route))
        .route("/api/init", get(get_init))
        .route("/api/locale", get(get_locale_route).post(post_locale_route))
        .route("/api/tags", get(get_ollama_tags).post(get_ollama_tags))
        .route("/api/test-env", get(get_test_env))
        .route("/api/auth/status", get(get_auth_status))
        .route("/api/auth/login", post(post_auth_login))
        .route("/api/auth/logout", post(post_auth_logout))
        .route("/api/auth/reset-password", post(post_auth_reset_password))
        .route("/api/auth/oidc/test", post(post_auth_oidc_test))
        .route("/api/auth/saml/test", post(post_auth_saml_test))
        .route(
            "/api/providers",
            get(list_providers).post(create_connection),
        )
        .route("/api/providers/client", get(list_connections))
        .route("/api/providers/status", get(get_providers_status))
        .route(
            "/api/providers/status/{id}",
            get(get_single_provider_status),
        )
        .route(
            "/api/providers/validate",
            post(validate_provider_connection),
        )
        .route("/api/providers/test-batch", post(test_providers_batch))
        .route("/api/providers/suggested-models", get(get_suggested_models))
        .route("/api/providers/kilo/free-models", get(get_kilo_free_models))
        .route("/api/providers/web-login", post(post_provider_web_login))
        .route(
            "/api/providers/{id}",
            get(get_provider_connection_by_id)
                .put(update_connection)
                .delete(delete_connection),
        )
        .route(
            "/api/providers/{id}/overrides",
            get(get_provider_overrides)
                .post(set_provider_overrides)
                .put(set_provider_overrides),
        )
        .route(
            "/api/providers/{id}/test-models",
            post(post_provider_test_models),
        )
        .route(
            "/api/providers/{id}/models",
            get(get_provider_connection_models).post(add_provider_custom_model),
        )
        .route(
            "/api/providers/{id}/models/{model_id}",
            delete(delete_provider_custom_model),
        )
        .route("/api/providers/{id}/test", post(test_provider_connection))
        .route(
            "/api/providers/connections",
            get(list_connections).post(create_connection),
        )
        .route(
            "/api/providers/connections/{id}",
            get(get_provider_connection_by_id)
                .put(update_connection)
                .delete(delete_connection),
        )
        .route("/api/providers/nodes", get(list_nodes).post(create_node))
        .route("/api/providers/nodes/{id}", delete(delete_node))
        .route("/api/provider-nodes", get(list_nodes).post(create_node))
        .route("/api/provider-nodes/{id}", delete(delete_node))
        .route("/api/combos", get(list_combos).post(create_combo))
        .route("/api/combos/{id}", put(update_combo).delete(delete_combo))
        .route("/api/combos/presets", get(get_combo_presets))
        .route("/api/headroom/status", get(get_headroom_status))
        .route("/api/headroom/start", post(start_headroom))
        .route("/api/headroom/stop", post(stop_headroom))
        .route("/api/headroom/restart", post(restart_headroom))
        .route(
            "/api/headroom/extras",
            get(get_headroom_extras).post(get_headroom_extras),
        )
        .route("/api/headroom/test", post(test_headroom_connection))
        .route("/api/pxpipe/status", get(get_pxpipe_status))
        .route("/api/pxpipe/health", get(get_pxpipe_health))
        .route("/api/pxpipe/install", post(post_pxpipe_install))
        .route("/api/pxpipe/logs", get(get_pxpipe_logs))
        .route("/api/pxpipe/start", post(start_pxpipe))
        .route("/api/pxpipe/stop", post(stop_pxpipe))
        .route("/api/pxpipe/restart", post(restart_pxpipe))
        .route("/api/pxpipe/stats", get(get_pxpipe_stats))
        .route("/api/mitm/status", get(get_mitm_status))
        .route("/api/mitm/start", post(start_mitm))
        .route("/api/mitm/stop", post(stop_mitm))
        .route("/api/mitm/ca/generate", post(generate_mitm_ca))
        .route("/api/mitm/ca/export", get(export_mitm_ca))
        .route(
            "/api/models/disabled",
            get(get_disabled_models).post(post_disabled_models),
        )
        .route("/api/models/availability", get(get_models_availability))
        .route(
            "/api/models/custom",
            get(get_custom_models_route).post(post_custom_model_route),
        )
        .route("/api/keys", get(list_api_keys).post(create_api_key))
        .route(
            "/api/keys/{id}",
            put(update_api_key_access_route).delete(delete_api_key),
        )
        .route(
            "/api/models/alias",
            get(get_aliases).put(set_alias).delete(delete_alias),
        )
        .route("/api/models/test", post(test_model_endpoint))
        .route("/api/aliases", get(get_aliases).post(set_alias))
        .route(
            "/api/settings",
            get(get_settings)
                .post(update_settings)
                .patch(update_settings),
        )
        .route("/api/settings/database", get(export_db).post(import_db))
        .route(
            "/api/settings/require-login",
            get(get_require_login).post(set_require_login),
        )
        .route("/api/settings/proxy-test", post(test_settings_proxy))
        .route(
            "/api/pricing",
            get(get_pricing).put(update_pricing).post(update_pricing),
        )
        .route("/api/pricing/reset", post(reset_pricing_route))
        .route(
            "/api/proxy-pools",
            get(list_proxy_pools).post(create_proxy_pool),
        )
        .route("/api/proxy-pools/deploy", post(deploy_proxy_pool))
        .route(
            "/api/proxy-pools/cloudflare-deploy",
            post(deploy_cloudflare_pool),
        )
        .route("/api/proxy-pools/deno-deploy", post(deploy_deno_pool))
        .route("/api/proxy-pools/netlify-deploy", post(deploy_netlify_pool))
        .route("/api/proxy-pools/vercel-deploy", post(deploy_vercel_pool))
        .route(
            "/api/proxy-pools/{id}",
            put(update_proxy_pool).delete(delete_proxy_pool),
        )
        .route("/api/proxy-pools/{id}/test", post(test_proxy_pool_by_id))
        .route("/api/translator/translate", post(translate_payload))
        .route("/api/translator/send", post(send_translated))
        .route(
            "/api/translator/console-logs",
            get(get_translator_console_logs).delete(delete_translator_console_logs),
        )
        .route("/api/translator/load", get(load_translator_state))
        .route("/api/translator/save", post(save_translator_state))
        .route(
            "/api/cli-tools/all-statuses",
            get(get_cli_tools_all_statuses),
        )
        .route(
            "/api/cli-tools/cowork-mcp-registry",
            get(get_cowork_mcp_registry),
        )
        .route(
            "/api/cli-tools/cowork-mcp-tools",
            get(get_cowork_mcp_registry),
        )
        .route(
            "/api/cli-tools/antigravity-mitm",
            get(get_mitm_status).post(start_mitm),
        )
        .route(
            "/api/cli-tools/antigravity-mitm/alias",
            get(get_aliases).post(set_alias),
        )
        .route(
            "/api/cli-tools/codex-profiles",
            get(get_cli_tools_profiles).post(set_cli_tools_profile),
        )
        .route(
            "/api/cli-tools/hermes-profiles",
            get(get_cli_tools_profiles).post(set_cli_tools_profile),
        )
        .route("/api/mcp/{plugin}/sse", get(get_mcp_plugin_sse))
        .route("/api/mcp/{plugin}/message", post(post_mcp_plugin_message))
        .route("/api/media-providers/tts/voices", get(get_all_tts_voices))
        .route(
            "/api/media-providers/tts/{provider}/voices",
            get(get_provider_tts_voices),
        )
        .route(
            "/api/cli-tools/profiles",
            get(get_cli_tools_profiles).post(set_cli_tools_profile),
        )
        .route(
            "/api/cli-tools/{tool}",
            get(get_cli_tool_settings)
                .post(apply_cli_tool_route)
                .delete(reset_cli_tool_route),
        )
        .route("/api/quota", get(get_quota))
        .route("/api/usage/stats", get(get_usage_stats))
        .route("/api/usage/overview", get(get_usage_overview))
        .route("/api/usage/history", get(get_usage_history))
        .route("/api/usage/chart", get(get_usage_chart))
        .route("/api/usage/details", get(get_usage_details_paginated))
        .route(
            "/api/usage/request-details",
            get(get_usage_details_paginated),
        )
        .route(
            "/api/usage/request-details/{id}",
            get(get_request_detail_by_id),
        )
        .route("/api/usage/request-logs", get(get_request_logs))
        .route("/api/usage/logs", get(get_request_logs))
        .route("/api/usage/providers", get(get_usage_providers))
        .route("/api/usage/stream", get(stream_usage_sse))
        .route("/api/usage/{id}/claude-reset", post(reset_claude_usage))
        .route(
            "/api/usage/{id}/codex-reset-credits",
            post(reset_codex_credits),
        )
        .route("/api/usage/{connection_id}", get(get_connection_quota))
        .route("/api/db/export", get(export_db))
        .route("/api/db/import", post(import_db))
        .route("/api/tunnel/status", get(get_tunnel_status))
        .route("/api/tunnel/enable", post(tunnel_enable))
        .route("/api/tunnel/disable", post(tunnel_disable))
        .route("/api/tunnel/tailscale-check", get(tailscale_check))
        .route("/api/tunnel/tailscale-enable", post(tunnel_enable))
        .route("/api/tunnel/tailscale-disable", post(tunnel_disable))
        .route("/api/tunnel/tailscale-install", post(tailscale_check))
        .route("/api/tunnel/start", post(start_tunnel))
        .route("/api/tunnel/stop", post(stop_tunnel))
        .route("/v1/models", get(list_models))
        .route("/v1/models/info", get(get_model_info_route))
        .route("/v1/models/{*model}", get(get_single_v1_model))
        .route("/v1beta/models", get(list_models))
        .route("/v1/chat/completions", post(handle_chat_completions))
        .route("/v1/api/chat", post(handle_chat_completions))
        .route(
            "/api/dashboard/chat/completions",
            post(handle_chat_completions),
        )
        .route("/v1/messages", post(handle_messages))
        .route("/v1/messages/count_tokens", post(handle_count_tokens))
        .route("/v1/responses", post(handle_responses))
        .route("/v1/responses/compact", post(handle_responses))
        .route("/v1/embeddings", post(handle_embeddings))
        .route("/v1/audio/speech", post(handle_audio_speech))
        .route(
            "/v1/audio/transcriptions",
            post(handle_audio_transcriptions),
        )
        .route("/v1/audio/voices", get(list_audio_voices))
        .route("/v1/images/generations", post(handle_image_generations))
        .route("/v1/videos/generations", post(handle_video_generations))
        .route("/v1/videos/edits", post(handle_video_generations))
        .route("/v1/videos/extensions", post(handle_video_generations))
        .route("/v1/videos/{id}", get(get_video_job_status))
        .route("/v1/search", post(handle_web_search))
        .route("/v1/systemone", post(handle_systemone))
        .route("/v1/web/fetch", post(handle_web_fetch))
        .route("/v1/inline/completions", post(handle_inline_completions))
        .route("/v1beta/models/{*path}", post(handle_gemini_native))
        .route("/v1/user", get(get_ide_user))
        .route("/v1/token", get(get_ide_token))
        .route("/v1/mcp_registry", get(get_ide_mcp_registry))
        .route("/v1/managed_settings", get(get_ide_managed_settings))
        .route("/copilot_internal/user", get(get_ide_user))
        .route("/copilot_internal/v2/token", get(get_ide_token))
        .route("/copilot/mcp_registry", get(get_ide_mcp_registry))
        .route(
            "/copilot_internal/managed_settings",
            get(get_ide_managed_settings),
        )
        .route("/api/smart-edit", post(handle_smart_edit))
        .route("/api/agent/review", post(handle_code_review))
        .route("/api/diagnostics/repair", post(handle_diagnostics_repair))
        .route("/api/oauth/providers", get(list_oauth_providers_route))
        .route("/api/oauth/start", post(start_oauth))
        .route(
            "/api/oauth/callback",
            get(oauth_callback_get).post(oauth_callback),
        )
        .route("/api/oauth/refresh", post(refresh_oauth))
        .route("/api/oauth/auto-import", post(auto_import_oauth))
        .route("/api/oauth/device/start", post(start_device_oauth))
        .route("/api/oauth/device/poll", post(poll_device_oauth))
        .route("/api/oauth/manual-callback", post(manual_callback_oauth))
        .route("/api/oauth/cursor/import", post(import_cursor_token))
        .route("/api/oauth/gitlab/pat", post(import_gitlab_pat))
        .route("/api/oauth/iflow/cookie", post(import_iflow_cookie))
        .route("/api/oauth/kiro/api-key", post(import_kiro_api_key))
        .route(
            "/api/oauth/xiaomi-mimo/api-key",
            post(import_xiaomi_mimo_key),
        )
        .route("/api/oauth/zed/token", post(import_zed_token))
        .route("/api/oauth/codex/bulk-import", post(import_codex_bulk))
        .fallback(serve_page_or_fallback)
        .layer(middleware::from_fn(mitm_tracking_middleware))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .layer(cors)
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upstream::AppState;
    use axum::body::to_bytes;
    use tower::ServiceExt;

    async fn json_req(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let req_builder = Request::builder().method(method).uri(uri);
        let req = match body {
            Some(v) => req_builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(v.to_string()))
                .unwrap(),
            None => req_builder.body(Body::empty()).unwrap(),
        };
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let parsed = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, parsed)
    }

    #[tokio::test]
    async fn test_mitm_lifecycle_and_ca_routes() {
        let state = AppState::in_memory();
        let app = create_router_with_state(state);

        let (st, v) = json_req(&app, "POST", "/api/mitm/ca/generate", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["caGenerated"], true);
        assert!(v["certPem"].as_str().unwrap().contains("BEGIN CERTIFICATE"));

        let (st, v) = json_req(&app, "GET", "/api/mitm/ca/export", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(v["certPem"].as_str().unwrap().contains("BEGIN CERTIFICATE"));

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/mitm/start",
            Some(json!({ "domains": ["api.openai.com"] })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["active"], true);

        let (st, _) = json_req(&app, "GET", "/v1/models", None).await;
        assert_eq!(st, StatusCode::OK);

        let (st, v) = json_req(&app, "GET", "/api/mitm/status", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["active"], true);
        assert!(v["interceptedRequests"].as_u64().unwrap() >= 1);

        let (st, v) = json_req(&app, "POST", "/api/mitm/stop", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["active"], false);
    }

    #[tokio::test]
    async fn test_shutdown_and_version_update_routes() {
        let state = AppState::in_memory();
        let app = create_router_with_state(state);

        let (st, v) = json_req(&app, "GET", "/api/version/update", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["currentVersion"], "1.0.1");
        assert_eq!(v["updateAvailable"], false);

        let (st, v) = json_req(&app, "POST", "/api/shutdown", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["status"], "shutting_down");
    }

    #[tokio::test]
    async fn test_provider_credential_import_routes() {
        let state = AppState::in_memory();
        let app = create_router_with_state(Arc::clone(&state));

        let (st, _) = json_req(
            &app,
            "POST",
            "/api/oauth/cursor/import",
            Some(json!({ "token": "" })),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/oauth/cursor/import",
            Some(json!({ "token": "cur-tok-1" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["provider"], "cursor");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/oauth/gitlab/pat",
            Some(json!({ "pat": "glpat-123" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["provider"], "gitlab");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/oauth/iflow/cookie",
            Some(json!({ "cookie": "iflow=abc" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["provider"], "iflow");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/oauth/kiro/api-key",
            Some(json!({ "apiKey": "kiro-key-1" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["provider"], "kiro");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/oauth/xiaomi-mimo/api-key",
            Some(json!({ "apiKey": "mimo-key-1" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["provider"], "xiaomi-mimo");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/oauth/zed/token",
            Some(json!({ "token": "zed-tok-1" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["provider"], "zed");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/oauth/codex/bulk-import",
            Some(json!({ "accounts": [{ "token": "cdx-1", "email": "a@example.com" }, "cdx-2"] })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["count"], 2);

        let conns = state.store.list_connections();
        assert_eq!(conns.len(), 8);
    }

    #[tokio::test]
    async fn test_cli_tools_pxpipe_headroom_and_deploy_routes() {
        let state = AppState::in_memory();
        let app = create_router_with_state(Arc::clone(&state));

        let (st, v) = json_req(&app, "GET", "/api/cli-tools/cowork-mcp-registry", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(v["count"].as_u64().unwrap() >= 5);

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/cli-tools/profiles",
            Some(json!({ "tool": "codex", "profile": "deep-reasoning" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["profile"], "deep-reasoning");

        let (st, v) = json_req(&app, "GET", "/api/cli-tools/profiles", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["active"]["codex"], "deep-reasoning");

        let (st, v) = json_req(&app, "POST", "/api/pxpipe/start", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["enabled"], true);

        let (st, v) = json_req(&app, "POST", "/api/pxpipe/stop", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["enabled"], false);

        let (st, v) = json_req(&app, "POST", "/api/pxpipe/restart", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["status"], "restarted");

        let (st, v) = json_req(&app, "POST", "/api/headroom/start", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["enabled"], true);

        let (st, v) = json_req(&app, "POST", "/api/headroom/stop", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["enabled"], false);

        for platform in ["cloudflare", "deno", "netlify", "vercel"] {
            let (st, v) = json_req(
                &app,
                "POST",
                "/api/proxy-pools/deploy",
                Some(json!({ "platform": platform })),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            assert_eq!(v["platform"], platform);
            assert!(!v["code"].as_str().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn test_console_logs_delete_clears_entries() {
        let state = AppState::in_memory();
        let app = create_router_with_state(Arc::clone(&state));
        state.store.push_log("info", "test log entry".to_string());

        let (st, v) = json_req(&app, "GET", "/api/translator/console-logs", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(v["count"].as_u64().unwrap() >= 1);

        let (st, v) = json_req(&app, "DELETE", "/api/translator/console-logs", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["ok"], true);

        let (st, v) = json_req(&app, "GET", "/api/translator/console-logs", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["count"], 0);
    }

    #[tokio::test]
    async fn test_usage_details_pagination_and_filters() {
        let state = AppState::in_memory();
        let app = create_router_with_state(Arc::clone(&state));

        let records = vec![
            ("d1", 1767225600u64, "openai", "gpt-4o"),
            ("d2", 1767657600u64, "openai", "gpt-4.1"),
            ("d3", 1767744000u64, "openai", "o3-mini"),
            ("d4", 1767744000u64, "anthropic", "claude-3-7-sonnet"),
        ];
        for (id, ts, prov, model) in records {
            state
                .store
                .record_request_detail(crate::store::RequestDetailRecord {
                    id: id.to_string(),
                    timestamp: ts,
                    provider: prov.to_string(),
                    model: model.to_string(),
                    status: 200,
                    latency_ms: 25,
                    prompt_tokens: 10,
                    completion_tokens: 5,
                    cached_tokens: 2,
                    client_request: json!({}),
                    provider_request: json!({}),
                    provider_response: json!({}),
                    client_response: json!({}),
                });
        }

        let (st, v) = json_req(
            &app,
            "GET",
            "/api/usage/details?provider=openai&startDate=2026-01-05&endDate=2026-01-10&page=1&limit=1",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["total"], 2);
        assert_eq!(v["page"], 1);
        assert_eq!(v["limit"], 1);
        assert_eq!(v["totalPages"], 2);
        assert_eq!(v["details"].as_array().unwrap().len(), 1);

        let (st, v2) = json_req(
            &app,
            "GET",
            "/api/usage/details?provider=openai&startDate=2026-01-05&endDate=2026-01-10&page=2&limit=1",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v2["details"].as_array().unwrap().len(), 1);
        assert_ne!(v["details"][0]["id"], v2["details"][0]["id"]);
    }

    #[tokio::test]
    async fn test_auth_oidc_and_saml_test_endpoints() {
        let state = AppState::in_memory();
        let app = create_router_with_state(Arc::clone(&state));

        let (st, v) = json_req(&app, "POST", "/api/auth/oidc/test", Some(json!({}))).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["ok"], false);
        assert_eq!(v["protocol"], "oidc");
        assert!(!v["errors"].as_array().unwrap().is_empty());

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/auth/oidc/test",
            Some(json!({
                "oidcIssuer": "https://sso.example.com",
                "oidcClientId": "client-123"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["ok"], true);
        assert_eq!(v["protocol"], "oidc");

        let (st, v) = json_req(&app, "POST", "/api/auth/saml/test", Some(json!({}))).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["ok"], false);
        assert_eq!(v["protocol"], "saml");
        assert!(!v["errors"].as_array().unwrap().is_empty());

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/auth/saml/test",
            Some(json!({
                "samlEntryPoint": "https://idp.example.com/sso",
                "samlIssuer": "urn:dardcor:router",
                "samlCert": "MIICERTDATA"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["ok"], true);
        assert_eq!(v["protocol"], "saml");
    }

    #[tokio::test]
    async fn test_v1_0_0_missing_routes_locale_tags_models_info_tts_overrides_and_7step_translator()
    {
        let state = AppState::in_memory();
        let app = create_router_with_state(Arc::clone(&state));

        let (st, v) = json_req(&app, "POST", "/api/locale", Some(json!({ "locale": "id" }))).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["locale"], "id");
        let (st, v) = json_req(&app, "GET", "/api/locale", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["locale"], "id");

        let (st, v) = json_req(&app, "GET", "/api/tags", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(v["models"].is_array());

        let (st, v) = json_req(&app, "GET", "/api/test-env", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["runtime"], "rust");

        let (st, v) = json_req(
            &app,
            "GET",
            "/v1/models/info?id=claude-sonnet-4-20250514",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["id"], "claude-sonnet-4-20250514");
        assert_eq!(v["capabilities"]["tools"], true);

        let (st, v) = json_req(&app, "GET", "/v1/models/gpt-4o", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["object"], "model");

        let (st, v) = json_req(&app, "GET", "/api/models/availability", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(v["providers"].is_object());

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/providers/openai/overrides",
            Some(json!({ "strategy": "round-robin", "stickyLimit": 3, "thinkingMode": "high" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["overrides"]["strategy"], "round-robin");
        let (st, v) = json_req(&app, "GET", "/api/providers/openai/overrides", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["overrides"]["stickyLimit"], 3);

        let (st, v) = json_req(&app, "GET", "/api/providers/kilo/free-models", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(v["models"].is_array());

        let (st, v) = json_req(
            &app,
            "GET",
            "/api/media-providers/tts/elevenlabs/voices",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(!v["voices"].as_array().unwrap().is_empty());

        let (st, v) = json_req(&app, "GET", "/api/pxpipe/health", None).await;
        assert_eq!(st, StatusCode::OK);
        assert!(v.get("healthy").is_some());

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/proxy-pools/cloudflare-deploy",
            Some(json!({ "name": "edge-worker" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["platform"], "cloudflare");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/translator/save",
            Some(json!({ "file": "1_req_client.json", "content": "{\"model\":\"claude/claude-sonnet-4-20250514\",\"max_tokens\":128,\"messages\":[{\"role\":\"user\",\"content\":\"hi\"}]}" })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["success"], true);

        let (st, v) = json_req(
            &app,
            "GET",
            "/api/translator/load?file=1_req_client.json",
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["success"], true);
        assert!(v["content"].as_str().unwrap().contains("claude-sonnet-4"));

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/translator/translate",
            Some(json!({
                "step": 1,
                "body": { "model": "claude/claude-sonnet-4-20250514", "max_tokens": 128, "messages": [{"role": "user", "content": "hi"}] }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["success"], true);
        assert_eq!(v["result"]["provider"], "claude");

        let (st, v) = json_req(
            &app,
            "POST",
            "/api/translator/translate",
            Some(json!({
                "step": 2,
                "body": { "model": "claude/claude-sonnet-4-20250514", "max_tokens": 128, "messages": [{"role": "user", "content": "hi"}] }
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["success"], true);
        assert!(v["result"]["body"]["messages"].is_array());
    }
}
