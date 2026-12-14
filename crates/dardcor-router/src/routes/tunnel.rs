/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::tunnel::{check_tailscale_status, TunnelType};
use crate::upstream::AppState;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct StartTunnelReq {
    #[serde(rename = "type", default = "default_tunnel_type")]
    pub tunnel_type: String,
    pub token: Option<String>,
}

fn default_tunnel_type() -> String {
    "cloudflare".to_string()
}

pub async fn get_tunnel_status(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let status = state.tunnel.get_status();
    let is_active = status.active;
    let is_cf = is_active && status.tunnel_type == Some(TunnelType::Cloudflare);
    let is_ts = is_active && status.tunnel_type == Some(TunnelType::Tailscale);
    let pub_url = status.public_url.clone().unwrap_or_default();
    (
        StatusCode::OK,
        Json(json!({
            "active": is_active,
            "tunnel_type": status.tunnel_type,
            "public_url": status.public_url,
            "local_port": status.local_port,
            "pid": status.pid,
            "tunnel": {
                "enabled": is_cf,
                "settingsEnabled": is_cf,
                "tunnelUrl": if is_cf { pub_url.as_str() } else { "" },
                "publicUrl": if is_cf { pub_url.as_str() } else { "" }
            },
            "tailscale": {
                "enabled": is_ts,
                "settingsEnabled": is_ts,
                "tunnelUrl": if is_ts { pub_url.as_str() } else { "" }
            }
        })),
    )
}

pub async fn start_tunnel(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<StartTunnelReq>,
) -> impl IntoResponse {
    if payload.tunnel_type.eq_ignore_ascii_case("tailscale") {
        match state.tunnel.start_tailscale_serve().await {
            Ok(st) => (StatusCode::OK, Json(json!(st))),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e })),
            ),
        }
    } else {
        match state
            .tunnel
            .start_cloudflare_tunnel(payload.token.as_deref())
            .await
        {
            Ok(st) => (StatusCode::OK, Json(json!(st))),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e })),
            ),
        }
    }
}

pub async fn stop_tunnel(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.tunnel.stop_active();
    (StatusCode::OK, Json(json!({ "status": "stopped" })))
}

pub async fn tailscale_check() -> impl IntoResponse {
    let report = tokio::task::spawn_blocking(check_tailscale_status)
        .await
        .unwrap_or_else(|_| json!({ "installed": false, "loggedIn": false }));
    (StatusCode::OK, Json(report))
}

pub async fn tunnel_enable(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    match state.tunnel.start_cloudflare_tunnel(None).await {
        Ok(st) => (
            StatusCode::OK,
            Json(json!({
                "enabled": true,
                "tunnelUrl": st.public_url.unwrap_or_default(),
                "pid": st.pid
            })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e })),
        ),
    }
}

pub async fn tunnel_disable(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    state.tunnel.stop_active();
    (StatusCode::OK, Json(json!({ "enabled": false })))
}
