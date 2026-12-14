/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::store::RouterStore;
use crate::upstream::AppState;
use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct AuthenticatedApiKey(pub String);

pub fn extract_key(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get("authorization").and_then(|h| h.to_str().ok()) {
        if let Some(tok) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        {
            let t = tok.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    if let Some(xkey) = headers.get("x-api-key").and_then(|h| h.to_str().ok()) {
        let t = xkey.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(gkey) = headers.get("x-goog-api-key").and_then(|h| h.to_str().ok()) {
        let t = gkey.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    None
}

pub fn check_model_access_for_headers(
    store: &RouterStore,
    headers: &HeaderMap,
    model: &str,
) -> Result<(), Box<Response>> {
    if let Some(key) = extract_key(headers) {
        if !store.is_model_allowed_for_key(&key, model) {
            return Err(Box::new(
                (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "error": {
                            "message": format!("API key is not permitted to access model '{}'", model),
                            "type": "permission_error",
                            "code": 403
                        }
                    })),
                )
                    .into_response(),
            ));
        }
    }
    Ok(())
}

pub async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    if path == "/"
        || path.starts_with("/_next")
        || path.starts_with("/dashboard")
        || path == "/landing"
        || path == "/login"
        || path == "/docs"
        || path.starts_with("/providers")
        || path.starts_with("/icons")
        || path.starts_with("/i18n")
        || path.ends_with(".png")
        || path.ends_with(".ico")
        || path.ends_with(".svg")
        || path.ends_with(".webmanifest")
        || path.ends_with(".js")
        || path.ends_with(".css")
        || path.starts_with("/api/")
        || path == "/v1/user"
        || path == "/v1/token"
        || path == "/v1/mcp_registry"
        || path == "/v1/managed_settings"
        || path.starts_with("/copilot")
    {
        return next.run(request).await;
    }

    let is_internal = headers
        .get("x-dardcor-internal-token")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|tok| tok == state.internal_token.as_str());
    if is_internal {
        return next.run(request).await;
    }

    let provided = extract_key(&headers);
    if let Some(ref k) = provided {
        request
            .extensions_mut()
            .insert(AuthenticatedApiKey(k.clone()));
    }

    if let Ok(env_key) = std::env::var("DARDCORROUTER_KEY") {
        if !env_key.trim().is_empty() {
            if provided.as_deref() != Some(env_key.trim()) {
                return (
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": { "message": "Invalid API key", "type": "authentication_error" } })),
                )
                    .into_response();
            }
            return next.run(request).await;
        }
    }

    if (path.starts_with("/v1/") || path.starts_with("/v1beta/"))
        && state.store.get_settings().require_api_key
    {
        let valid = provided
            .as_deref()
            .map(|k| state.store.validate_api_key(k))
            .unwrap_or(false);
        if !valid {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": { "message": "Missing or invalid API key", "type": "authentication_error" } })),
            )
                .into_response();
        }
    }

    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, routing::get, Router};
    use serde_json::json;
    use tower::ServiceExt;

    #[tokio::test]
    async fn internal_loopback_token_bypasses_api_key_gate_only_when_exact() {
        let state = AppState::in_memory();
        state
            .store
            .update_settings(json!({ "requireApiKey": true }));
        let app = Router::new()
            .route("/v1/models", get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn_with_state(
                Arc::clone(&state),
                auth_middleware,
            ));

        let unauthorized = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/models")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

        let wrong = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/models")
                    .header("x-dardcor-internal-token", "wrong-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

        let ok = app
            .oneshot(
                Request::builder()
                    .uri("/v1/models")
                    .header("x-dardcor-internal-token", state.internal_token.as_str())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
    }
}
