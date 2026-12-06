/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::oauth::{
    auto_import_local_credentials, list_oauth_providers, persist_oauth_connection,
    DeviceCodePollResult,
};
use crate::upstream::AppState;
use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct StartOAuthReq {
    pub provider: String,
    #[serde(default = "default_redirect")]
    pub redirect_uri: String,
}

fn default_redirect() -> String {
    "http://127.0.0.1:25128/api/oauth/callback".to_string()
}

#[derive(Debug, Deserialize)]
pub struct CallbackOAuthReq {
    pub state: String,
    pub code: String,
}

#[derive(Debug, Deserialize)]
pub struct RefreshOAuthReq {
    pub provider: String,
    pub refresh_token: String,
    #[serde(default)]
    pub connection_id: Option<String>,
}

pub async fn list_oauth_providers_route() -> impl IntoResponse {
    let providers = list_oauth_providers();
    (
        StatusCode::OK,
        Json(json!({
            "providers": providers,
            "count": providers.len()
        })),
    )
}

pub async fn start_oauth(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<StartOAuthReq>,
) -> impl IntoResponse {
    match state.oauth.start_flow(&payload.provider, &payload.redirect_uri) {
        Ok((url, session)) => (
            StatusCode::OK,
            Json(json!({
                "auth_url": url,
                "session_id": session.session_id,
                "state": session.state,
                "provider": session.provider
            })),
        ),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": err })),
        ),
    }
}

pub async fn oauth_callback_get(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if let Some(err) = params.get("error") {
        let desc = params
            .get("error_description")
            .map(String::as_str)
            .unwrap_or(err.as_str());
        let html = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Dardcor Router OAuth</title></head><body style=\"background:#09090d;color:#e4e4eb;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0\"><div style=\"background:#0f0f16;border:1px solid #3f2233;border-radius:12px;padding:28px 36px;max-width:460px;text-align:center\"><h2 style=\"color:#f87171;margin-bottom:10px\">OAuth Authorization Failed</h2><p style=\"color:#a1a1b5\">{}</p></div></body></html>",
            escape_html(desc)
        );
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            Html(html),
        )
            .into_response();
    }

    let Some(code) = params.get("code").filter(|s| !s.trim().is_empty()) else {
        let html = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Dardcor Router OAuth</title></head><body style=\"background:#09090d;color:#e4e4eb;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0\"><div style=\"background:#0f0f16;border:1px solid #3f2233;border-radius:12px;padding:28px 36px;max-width:460px;text-align:center\"><h2 style=\"color:#f87171;margin-bottom:10px\">Missing OAuth Code</h2><p style=\"color:#a1a1b5\">No authorization code was supplied in the callback query.</p></div></body></html>";
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            Html(html.to_string()),
        )
            .into_response();
    };

    let Some(oauth_state) = params.get("state").filter(|s| !s.trim().is_empty()) else {
        let html = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Dardcor Router OAuth</title></head><body style=\"background:#09090d;color:#e4e4eb;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0\"><div style=\"background:#0f0f16;border:1px solid #3f2233;border-radius:12px;padding:28px 36px;max-width:460px;text-align:center\"><h2 style=\"color:#f87171;margin-bottom:10px\">Missing OAuth State</h2><p style=\"color:#a1a1b5\">No state parameter was supplied in the callback query.</p></div></body></html>";
        return (
            StatusCode::BAD_REQUEST,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            Html(html.to_string()),
        )
            .into_response();
    };

    match state.oauth.exchange_code_with_session(oauth_state, code).await {
        Ok((session, tokens)) => {
            let conn = persist_oauth_connection(&state.store, &session.provider, &tokens, None);
            let html = format!(
                "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Dardcor Router OAuth</title></head><body style=\"background:#09090d;color:#e4e4eb;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0\"><div style=\"background:#0f0f16;border:1px solid #262335;border-radius:12px;padding:28px 36px;max-width:460px;text-align:center\"><h2 style=\"color:#4ade80;margin-bottom:10px\">Connected to Dardcor Router. You may close this tab.</h2><p style=\"color:#a1a1b5\">Provider: {} (Connection {})</p></div></body></html>",
                escape_html(&conn.provider),
                escape_html(&conn.id)
            );
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                Html(html),
            )
                .into_response()
        }
        Err(err) => {
            let html = format!(
                "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Dardcor Router OAuth</title></head><body style=\"background:#09090d;color:#e4e4eb;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0\"><div style=\"background:#0f0f16;border:1px solid #3f2233;border-radius:12px;padding:28px 36px;max-width:460px;text-align:center\"><h2 style=\"color:#f87171;margin-bottom:10px\">OAuth Token Exchange Failed</h2><p style=\"color:#a1a1b5\">{}</p></div></body></html>",
                escape_html(&err)
            );
            (
                StatusCode::BAD_REQUEST,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                Html(html),
            )
                .into_response()
        }
    }
}

pub async fn oauth_callback(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<CallbackOAuthReq>,
) -> impl IntoResponse {
    match state
        .oauth
        .exchange_code_with_session(&payload.state, &payload.code)
        .await
    {
        Ok((session, tokens)) => {
            let conn = persist_oauth_connection(&state.store, &session.provider, &tokens, None);
            (
                StatusCode::OK,
                Json(json!({
                    "access_token": tokens.access_token,
                    "token_type": tokens.token_type,
                    "expires_in": tokens.expires_in,
                    "refresh_token": tokens.refresh_token,
                    "scope": tokens.scope,
                    "connection_id": conn.id,
                    "provider": conn.provider
                })),
            )
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": err })),
        ),
    }
}

pub async fn refresh_oauth(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<RefreshOAuthReq>,
) -> impl IntoResponse {
    match state
        .oauth
        .refresh_token(&payload.provider, &payload.refresh_token)
        .await
    {
        Ok(tokens) => {
            if let Some(conn_id) = payload.connection_id.as_deref() {
                let expires_at = tokens.expires_in.map(|secs| {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    (now + secs).to_string()
                });
                let _ = state.store.update_connection_tokens(
                    conn_id,
                    tokens.access_token.clone(),
                    tokens.refresh_token.clone(),
                    expires_at,
                );
            }
            (StatusCode::OK, Json(json!(tokens)))
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": err })),
        ),
    }
}

pub async fn auto_import_oauth(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let imported = auto_import_local_credentials(&state.store);
    (
        StatusCode::OK,
        Json(json!({
            "imported": imported,
            "count": imported.len()
        })),
    )
}

#[derive(Debug, Deserialize)]
pub struct StartDeviceOAuthReq {
    pub provider: String,
}

#[derive(Debug, Deserialize)]
pub struct PollDeviceOAuthReq {
    pub session_id: String,
}

#[derive(Debug, Deserialize)]
pub struct ManualCallbackOAuthReq {
    pub callback_url: String,
}

pub async fn start_device_oauth(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<StartDeviceOAuthReq>,
) -> impl IntoResponse {
    match state.oauth.start_device_code_flow(&payload.provider).await {
        Ok(session) => (
            StatusCode::OK,
            Json(json!({
                "session_id": session.session_id,
                "provider": session.provider,
                "user_code": session.user_code,
                "verification_uri": session.verification_uri,
                "verification_uri_complete": session.verification_uri_complete,
                "expires_in": session.expires_in,
                "interval": session.interval
            })),
        ),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

pub async fn poll_device_oauth(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<PollDeviceOAuthReq>,
) -> impl IntoResponse {
    match state.oauth.poll_device_code_flow(&payload.session_id).await {
        Ok(DeviceCodePollResult::Pending { interval }) => (
            StatusCode::OK,
            Json(json!({ "status": "pending", "interval": interval })),
        ),
        Ok(DeviceCodePollResult::SlowDown { interval }) => (
            StatusCode::OK,
            Json(json!({ "status": "slow_down", "interval": interval })),
        ),
        Ok(DeviceCodePollResult::Expired(reason)) => (
            StatusCode::GONE,
            Json(json!({ "status": "expired", "error": reason })),
        ),
        Ok(DeviceCodePollResult::Authorized { provider, tokens }) => {
            let conn = persist_oauth_connection(&state.store, &provider, &tokens, None);
            (
                StatusCode::OK,
                Json(json!({
                    "status": "authorized",
                    "connection_id": conn.id,
                    "provider": conn.provider
                })),
            )
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

pub async fn manual_callback_oauth(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<ManualCallbackOAuthReq>,
) -> impl IntoResponse {
    match state
        .oauth
        .complete_manual_callback_url(&payload.callback_url)
        .await
    {
        Ok((session, tokens)) => {
            let conn = persist_oauth_connection(&state.store, &session.provider, &tokens, None);
            (
                StatusCode::OK,
                Json(json!({
                    "status": "connected",
                    "connection_id": conn.id,
                    "provider": conn.provider
                })),
            )
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))),
    }
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
