/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::upstream::AppState;
use axum::{extract::State, response::IntoResponse, Json};
use serde_json::json;
use std::sync::Arc;

pub async fn get_version() -> impl IntoResponse {
    Json(json!({
        "version": "1.0.1",
        "status": "ok",
        "service": "dardcor-router",
        "arch": std::env::consts::ARCH,
        "os": std::env::consts::OS
    }))
}

pub async fn get_version_info(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let settings = state.store.get_settings();
    Json(json!({
        "version": "1.0.1",
        "latestVersion": "1.0.1",
        "updateAvailable": false,
        "engine": "rust-native",
        "service": "dardcor-router",
        "port": settings.port,
        "providersRegistered": state.registry.len(),
        "modelsRegistered": state.registry.total_model_count(),
        "arch": std::env::consts::ARCH,
        "os": std::env::consts::OS
    }))
}

pub async fn get_health(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let active_requests = state.active_requests_snapshot();
    let total_in_flight = state.total_in_flight_count();
    Json(json!({
        "status": "healthy",
        "version": "1.0.1",
        "activeRequests": active_requests,
        "totalInFlight": total_in_flight,
        "timestamp": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    }))
}
