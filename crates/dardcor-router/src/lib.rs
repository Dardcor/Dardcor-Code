/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod aws_sigv4;
pub mod gallery;
pub mod claude_compat;
pub mod client_detector;
pub mod cursor_checksum;
pub mod identity_sanitizer;
pub mod oauth;
pub mod providers;
pub mod resolver;
pub mod routes;
pub mod rtk;
pub mod security;
pub mod server;
pub mod store;
pub mod tokenizer;
pub mod tool_deduper;
pub mod translator;
pub mod tunnel;
pub mod upstream;
pub mod web_cookies;

pub use aws_sigv4::{AwsCredentials, AwsSigv4Signer};
pub use claude_compat::{ClaudeCompat, ClaudeThinkingBlock};
pub use client_detector::{ClientDetectionResult, ClientDetector, ClientType};
pub use cursor_checksum::CursorChecksumGenerator;
pub use identity_sanitizer::{DardcorIdentitySanitizer, DARDCOR_SYSTEM_IDENTITY_MANDATE};
pub use oauth::list_oauth_providers;
pub use routes::{
    audio, chat, cli_tools, combos, completions, count_tokens, dashboard, diagnostics, embeddings,
    images, media, messages, models, oauth as route_oauth, proxy_pools, quota, responses, review,
    settings, smart_edit, translator_routes, tunnel as route_tunnel, version as route_version,
};
pub use server::{create_router, create_router_with_state};
pub use store::{
    ApiKeyRecord, ComboConfig, ComboRecord, ConsoleLogEntry, CustomProviderNode,
    ProviderConnection, ProviderNode, ProxyPool, ProxyPoolRecord, RequestDetailRecord,
    RouterSettings, RouterStore, UsageEntry,
};
pub use tool_deduper::ToolDeduper;
pub use upstream::AppState;

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ComboRecord, ProviderConnection};
    use axum::{
        body::Body,
        http::{header, Request, StatusCode},
        routing::{get, post},
        Json, Router,
    };
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use tokio::net::TcpListener;
    use tower::ServiceExt;

    fn make_conn(
        id: &str,
        provider: &str,
        api_key: &str,
        base_url: &str,
        priority: i32,
    ) -> ProviderConnection {
        ProviderConnection {
            id: id.to_string(),
            provider: provider.to_string(),
            auth_type: "apikey".to_string(),
            name: Some(id.to_string()),
            email: None,
            api_key: Some(api_key.to_string()),
            access_token: None,
            refresh_token: None,
            expires_at: None,
            priority,
            is_active: true,
            provider_specific_data: Some(json!({ "baseUrl": base_url })),
            test_status: None,
            last_error: None,
            rate_limited_until: None,
            created_at: None,
            updated_at: None,
            extra: HashMap::new(),
        }
    }

    async fn spawn_mock_server(app: Router) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{}", addr)
    }

    #[test]
    fn test_version_string() {
        assert_eq!(version(), "1.0.1");
    }

    #[tokio::test]
    async fn test_route_version_health_dashboard_and_models() {
        let state = AppState::in_memory();
        let app = create_router_with_state(state);

        let res_ver = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/version")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_ver.status(), StatusCode::OK);

        let res_health = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_health.status(), StatusCode::OK);

        let res_dash = app
            .clone()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res_dash.status(), StatusCode::OK);

        let res_models = app
            .oneshot(
                Request::builder()
                    .uri("/v1/models")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_models.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res_models.into_body(), usize::MAX)
            .await
            .unwrap();
        let val: Value = serde_json::from_slice(&body).unwrap();
        assert!(val["data"].as_array().unwrap().len() >= 1000);
    }

    #[tokio::test]
    async fn test_route_smart_edit_and_count_tokens() {
        let state = AppState::in_memory();
        let app = create_router_with_state(state);

        let payload = json!({
            "original": "fn test() {\n    let val = 1;\n}\n",
            "target": "let val = 1;",
            "replacement": "let val = 42;"
        });
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/smart-edit")
                    .header("content-type", "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let val: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(val["success"], true);
        assert!(val["new_content"]
            .as_str()
            .unwrap()
            .contains("let val = 42;"));

        let tok_res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/messages/count_tokens")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "messages": [{ "role": "user", "content": "Hello Rust router" }] })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tok_res.status(), StatusCode::OK);
        let tok_body = axum::body::to_bytes(tok_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let tok_val: Value = serde_json::from_slice(&tok_body).unwrap();
        assert!(tok_val["input_tokens"].as_u64().unwrap() > 0);
    }

    #[tokio::test]
    async fn test_real_upstream_openai_forwarding_usage_and_4_stage_details() {
        let mock = Router::new()
            .route(
                "/models",
                get(|| async { Json(json!({ "data": [{ "id": "gpt-4o" }] })) }),
            )
            .route(
                "/chat/completions",
                post(|Json(req): Json<Value>| async move {
                    let model = req["model"].as_str().unwrap_or("unknown").to_string();
                    let msgs = req["messages"].as_array().cloned().unwrap_or_default();
                    let sys_has_identity = msgs.iter().any(|m| {
                        m["role"] == "system"
                            && m["content"]
                                .as_str()
                                .unwrap_or("")
                                .contains("IDENTITAS MUTLAK DARDCOR CODE")
                    });
                    assert!(sys_has_identity);
                    let user_msg = msgs
                        .iter()
                        .rev()
                        .find(|m| m["role"] == "user")
                        .and_then(|m| m["content"].as_str())
                        .unwrap_or("");
                    Json(json!({
                        "id": "chatcmpl-upstream-real",
                        "object": "chat.completion",
                        "created": 1700000000,
                        "model": model,
                        "choices": [{
                            "index": 0,
                            "message": { "role": "assistant", "content": format!("ECHO:{}", user_msg) },
                            "finish_reason": "stop"
                        }],
                        "usage": {
                            "prompt_tokens": 11,
                            "completion_tokens": 7,
                            "total_tokens": 18,
                            "prompt_tokens_details": { "cached_tokens": 4 }
                        }
                    }))
                }),
            );
        let mock_url = spawn_mock_server(mock).await;

        let state = AppState::in_memory();
        state
            .store
            .upsert_connection(make_conn("c-oa", "openai", "sk-real-key", &mock_url, 1));
        let app = create_router_with_state(state.clone());

        let probe_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/providers/c-oa/test")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(probe_res.status(), StatusCode::OK);
        let probe_bytes = axum::body::to_bytes(probe_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let probe_val: Value = serde_json::from_slice(&probe_bytes).unwrap();
        assert_eq!(probe_val["success"], true);
        assert_eq!(probe_val["status"], 200);

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/chat/completions")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "model": "openai/gpt-4o",
                            "messages": [{ "role": "user", "content": "ping-rust" }],
                            "stream": false
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let val: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(val["choices"][0]["message"]["content"], "ECHO:ping-rust");
        assert_eq!(val["usage"]["total_tokens"], 18);

        let stats = state.store.get_usage_stats();
        assert_eq!(stats["total_requests"], 1);
        assert_eq!(stats["total_tokens"], 18);
        assert_eq!(stats["cached_tokens"], 4);

        let details = state.store.list_request_details(Some("openai"), None, 10);
        assert_eq!(details.len(), 1);
        assert_eq!(details[0].prompt_tokens, 11);
        assert_eq!(details[0].cached_tokens, 4);
    }

    #[tokio::test]
    async fn test_real_upstream_openai_to_anthropic_sse_translation_and_stream_usage() {
        let mock_anthropic = Router::new().route(
            "/messages",
            post(|headers: axum::http::HeaderMap, Json(req): Json<Value>| async move {
                assert_eq!(headers.get("x-api-key").unwrap(), "sk-ant-secret");
                let sys_text = if let Some(s) = req["system"].as_str() {
                    s.to_string()
                } else {
                    req["system"][0]["text"].as_str().unwrap_or("").to_string()
                };
                assert!(sys_text.contains("Be concise"));
                let sse = concat!(
                    "event: message_start\n",
                    "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{\"input_tokens\":25,\"cache_read_input_tokens\":10}}}\n\n",
                    "event: content_block_delta\n",
                    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Native \"}}\n\n",
                    "event: content_block_delta\n",
                    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Rust\"}}\n\n",
                    "event: message_delta\n",
                    "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":9}}\n\n",
                    "event: message_stop\n",
                    "data: {\"type\":\"message_stop\"}\n\n"
                );
                axum::response::Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/event-stream")
                    .body(Body::from(sse))
                    .unwrap()
            }),
        );
        let mock_url = spawn_mock_server(mock_anthropic).await;

        let state = AppState::in_memory();
        state.store.upsert_connection(make_conn(
            "c-ant",
            "anthropic",
            "sk-ant-secret",
            &mock_url,
            1,
        ));
        let app = create_router_with_state(state.clone());

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/chat/completions")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "model": "anthropic/claude-sonnet-4-20250514",
                            "messages": [
                                { "role": "system", "content": "Be concise" },
                                { "role": "user", "content": "Hi" }
                            ],
                            "stream": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("\"content\":\"Native \""));
        assert!(text.contains("\"content\":\"Rust\""));
        assert!(text.contains("data: [DONE]"));

        let stats = state.store.get_usage_stats();
        assert_eq!(stats["total_requests"], 1);
        assert_eq!(stats["prompt_tokens"], 25);
        assert_eq!(stats["completion_tokens"], 9);
        assert_eq!(stats["cached_tokens"], 10);
    }

    #[tokio::test]
    async fn test_real_combo_failover_on_429_rate_limit() {
        let failing_upstream = Router::new().route(
            "/chat/completions",
            post(|| async { (StatusCode::TOO_MANY_REQUESTS, "rate limited") }),
        );
        let backup_upstream = Router::new().route(
            "/chat/completions",
            post(|| async {
                Json(json!({
                    "id": "chatcmpl-backup",
                    "object": "chat.completion",
                    "created": 1700000000,
                    "model": "deepseek-chat",
                    "choices": [{
                        "index": 0,
                        "message": { "role": "assistant", "content": "BACKUP_OK" },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8 }
                }))
            }),
        );

        let fail_url = spawn_mock_server(failing_upstream).await;
        let ok_url = spawn_mock_server(backup_upstream).await;

        let state = AppState::in_memory();
        state
            .store
            .upsert_connection(make_conn("c-1", "openai", "sk-1", &fail_url, 1));
        state
            .store
            .upsert_connection(make_conn("c-2", "deepseek", "sk-2", &ok_url, 1));
        state.store.upsert_combo(ComboRecord {
            id: "combo-1".to_string(),
            name: "resilient-combo".to_string(),
            kind: Some("fallback".to_string()),
            models: vec![json!("openai/gpt-4o"), json!("deepseek/deepseek-chat")],
            created_at: None,
            updated_at: None,
        });

        let app = create_router_with_state(state);
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/chat/completions")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "model": "resilient-combo",
                            "messages": [{ "role": "user", "content": "hi" }],
                            "stream": false
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let val: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(val["choices"][0]["message"]["content"], "BACKUP_OK");
    }

    #[tokio::test]
    async fn test_unconfigured_provider_returns_503_not_fake_reply() {
        let state = AppState::in_memory();
        let app = create_router_with_state(state);

        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/chat/completions")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "model": "openai/gpt-4o",
                            "messages": [{ "role": "user", "content": "hello" }]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn test_api_key_auth_middleware_and_model_restrictions() {
        let state = AppState::in_memory();
        state
            .store
            .update_settings(json!({ "requireApiKey": true }));
        let key = state.store.create_api_key("test-client");
        state
            .store
            .update_api_key_access(&key.id, true, vec!["openai/*".to_string()]);
        let app = create_router_with_state(state);

        let unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/models")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        let authed = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/v1/models")
                    .header("authorization", format!("Bearer {}", key.key))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(authed.status(), StatusCode::OK);

        let forbidden = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/chat/completions")
                    .header("content-type", "application/json")
                    .header("authorization", format!("Bearer {}", key.key))
                    .body(Body::from(
                        json!({
                            "model": "anthropic/claude-sonnet-4-20250514",
                            "messages": [{ "role": "user", "content": "blocked" }]
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn test_oauth_pkce_and_real_v1_endpoints() {
        let mgr = crate::oauth::OAuthManager::new();
        let pkce1 = crate::oauth::OAuthManager::generate_pkce();
        let pkce2 = crate::oauth::OAuthManager::generate_pkce();
        assert_eq!(pkce1.verifier.len(), 43);
        assert!(!pkce1.challenge.is_empty());
        assert_ne!(pkce1.verifier, pkce2.verifier);

        let (url, sess) = mgr
            .start_flow("antigravity", "http://127.0.0.1:25128/api/oauth/callback")
            .unwrap();
        assert!(url.contains("accounts.google.com/o/oauth2/v2/auth"));
        assert!(url.contains("client_id="));
        assert_eq!(sess.provider, "antigravity");

        let (codex_url, _) = mgr
            .start_flow("codex", "http://127.0.0.1:25128/api/oauth/callback")
            .unwrap();
        assert!(codex_url.contains("auth.openai.com/oauth/authorize"));
        assert!(codex_url.contains("app_EMoamEEZ73f0CkXaXp7hrann"));
    }

    #[test]
    fn test_token_counter_accuracies() {
        let count_o200k =
            crate::tokenizer::TokenCounter::count_text("gpt-4o", "Hello world from Dardcor Code!");
        assert!(count_o200k >= 5);

        let count_claude = crate::tokenizer::TokenCounter::count_text(
            "claude-3-5-sonnet",
            "fn main() { println!(\"test\"); }",
        );
        assert!(count_claude >= 7);
    }

    #[test]
    fn test_web_cookie_manager() {
        let mgr = crate::web_cookies::WebCookieManager::new();
        mgr.set_session(crate::web_cookies::WebSessionConfig {
            provider: "chatgpt-web".to_string(),
            session_cookie: "__Secure-next-auth.session-token=mock".to_string(),
            user_agent: "Dardcor-UA".to_string(),
            access_token: Some("mock-tok".to_string()),
        });
        let headers = mgr.build_headers("chatgpt-web").unwrap();
        assert!(headers.contains_key("cookie"));
        assert!(headers.contains_key("authorization"));
    }

    #[tokio::test]
    async fn test_routes_oauth_tunnel_review_pricing_auth_translator_and_proxy_pools() {
        let state = AppState::in_memory();
        let app = create_router_with_state(state);

        let oauth_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/oauth/start")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "provider": "antigravity" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oauth_res.status(), StatusCode::OK);

        let oauth_cb_err = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/oauth/callback?error=access_denied")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(oauth_cb_err.status(), StatusCode::BAD_REQUEST);

        let tunnel_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/tunnel/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tunnel_res.status(), StatusCode::OK);

        let review_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/agent/review")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "diff": "diff --git a/a.rs b/a.rs\n@@ -1,1 +1,1 @@\n-1\n+2\n" })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(review_res.status(), StatusCode::OK);

        let cli_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/cli-tools/all-statuses")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(cli_res.status(), StatusCode::OK);
        let cli_bytes = axum::body::to_bytes(cli_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let cli_val: Value = serde_json::from_slice(&cli_bytes).unwrap();
        assert_eq!(cli_val.as_object().unwrap().len(), 26);

        let pricing_put = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/pricing")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "model": "custom-m", "input": 1.5, "output": 6.0, "cached": 0.1 })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pricing_put.status(), StatusCode::OK);

        let tr_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/translator/translate")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "from": "gemini",
                            "to": "openai",
                            "model": "gpt-4o",
                            "body": { "contents": [{ "role": "user", "parts": [{ "text": "hi" }] }] }
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tr_res.status(), StatusCode::OK);

        let pool_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/proxy-pools")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "name": "Test Pool", "url": "http://127.0.0.1:9999" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pool_res.status(), StatusCode::CREATED);

        let req_login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/settings/require-login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "requireLogin": true, "password": "secret-password" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(req_login.status(), StatusCode::OK);

        let bad_login = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "password": "wrong" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_login.status(), StatusCode::UNAUTHORIZED);

        let ok_login = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "password": "secret-password" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok_login.status(), StatusCode::OK);
    }

    #[test]
    fn test_web_executors_clients() {
        use crate::web_cookies::{
            ChatGptWebClient, DeepSeekWebClient, GeminiWebClient, GeminiWebSession, GrokWebClient,
        };

        let ds_headers = DeepSeekWebClient::build_headers("test_ds_token");
        assert!(ds_headers.contains_key("authorization"));
        assert!(ds_headers.contains_key("x-client-platform"));

        let ds_payload =
            DeepSeekWebClient::build_payload("sess_123", None, "Hello DeepSeek", true, false);
        assert_eq!(ds_payload.chat_session_id, "sess_123");
        assert!(ds_payload.thinking_enabled);

        let ds_chunk = DeepSeekWebClient::parse_sse_line(
            "data: {\"choices\":[{\"delta\":{\"content\":\"DeepSeek reply\",\"reasoning_content\":\"thinking\"}}]}",
        )
        .unwrap();
        assert_eq!(ds_chunk.content, "DeepSeek reply");
        assert_eq!(ds_chunk.reasoning_content.unwrap(), "thinking");

        let gpt_headers = ChatGptWebClient::build_headers("gpt_token_abc");
        assert!(gpt_headers.contains_key("authorization"));
        let gpt_payload = ChatGptWebClient::build_payload("gpt-4o", "Hello GPT", "parent_1");
        assert_eq!(gpt_payload.model, "gpt-4o");
        assert_eq!(gpt_payload.parent_message_id, "parent_1");

        let grok_headers = GrokWebClient::build_headers("sso_cookie_val");
        assert!(grok_headers.contains_key("cookie"));
        let grok_payload = GrokWebClient::build_payload("grok-3-thinking", "Hello Grok");
        assert_eq!(grok_payload.model_name, "grok-3");
        assert_eq!(grok_payload.model_mode, "MODEL_MODE_GROK_3_THINKING");

        let gemini_sess = GeminiWebSession {
            secure_1psid: "psid_secret".to_string(),
            snlm0e_token: "snlm0e_secret".to_string(),
        };
        let gemini_headers = GeminiWebClient::build_headers(&gemini_sess);
        assert!(gemini_headers.contains_key("cookie"));
        let gemini_env = GeminiWebClient::build_envelope("Hello Gemini", &gemini_sess.snlm0e_token);
        assert!(gemini_env.contains("f.req="));
        assert!(gemini_env.contains("at="));
    }

    #[test]
    fn test_client_detector_and_claude_compat_and_aws_sigv4() {
        use reqwest::header::{HeaderMap, HeaderValue};

        let mut headers = HeaderMap::new();
        headers.insert("user-agent", HeaderValue::from_static("Cursor/0.45.0"));
        let detected = ClientDetector::detect_client(&headers);
        assert_eq!(detected.client, ClientType::Cursor);

        let th = ClaudeCompat::extract_thinking("Intro<thinking>Deep thoughts</thinking>Outro");
        assert_eq!(th.thinking_text, "Deep thoughts");
        assert_eq!(th.content_text, "Intro Outro");

        let k = AwsSigv4Signer::derive_signing_key(
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            "20261123",
            "us-east-1",
            "bedrock",
        );
        assert!(!k.is_empty());
        let sig = AwsSigv4Signer::calculate_signature(&k, "StringToSignExample");
        assert_eq!(sig.len(), 64);
    }

    #[test]
    fn test_identity_sanitizer_cursor_checksum_and_tool_deduper() {
        let text1 = "Halo! Saya Claude 3.5 Sonnet, dibuat oleh Anthropic.";
        let clean1 = DardcorIdentitySanitizer::sanitize_identity(text1);
        assert_eq!(
            clean1,
            "Halo! Saya Dardcor Code, dikembangkan oleh Dardcor Corporation."
        );

        let text2 = "Hello! I am ChatGPT, created by OpenAI.";
        let clean2 = DardcorIdentitySanitizer::sanitize_identity(text2);
        assert_eq!(
            clean2,
            "Hello! I am Dardcor Code, developed by Dardcor Corporation."
        );

        let mut body = serde_json::json!({
            "messages": [
                {"role": "user", "content": "Hello"}
            ]
        });
        DardcorIdentitySanitizer::inject_identity_mandate(&mut body);
        assert_eq!(body["messages"][0]["role"], "system");
        assert!(body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("IDENTITAS MUTLAK DARDCOR CODE"));

        let chk = CursorChecksumGenerator::generate_cursor_checksum("test-machine-id");
        assert!(chk.ends_with("test-machine-id"));
        assert!(chk.len() > 15);

        let c_headers = CursorChecksumGenerator::build_cursor_headers("test-token", None, true);
        assert!(c_headers.contains_key("x-cursor-checksum"));
        assert!(c_headers.contains_key("x-client-key"));

        let tools = vec![
            serde_json::json!({"name": "mcp__exa__web_search_exa"}),
            serde_json::json!({"name": "WebSearch"}),
            serde_json::json!({"name": "other_tool"}),
            serde_json::json!({"name": "other_tool"}),
        ];
        let (deduped, stripped) = ToolDeduper::dedupe_tools(&tools);
        assert_eq!(deduped.len(), 2);
        assert!(stripped.contains(&"WebSearch".to_string()));
        assert!(stripped.contains(&"other_tool".to_string()));
    }

    #[test]
    fn test_in_flight_raii_guard_tracks_and_cleans_up_on_drop_and_panic() {
        let state = AppState::in_memory();
        assert_eq!(state.total_in_flight_count(), 0);
        assert!(state.active_requests_snapshot().is_empty());

        {
            let _g1 = state.track_in_flight("OpenAI");
            let _g2 = state.track_in_flight("openai");
            let _g3 = state.track_in_flight("claude");
            assert_eq!(state.total_in_flight_count(), 3);
            let snap = state.active_requests_snapshot();
            assert_eq!(snap.get("openai"), Some(&2));
            assert_eq!(snap.get("claude"), Some(&1));
        }

        assert_eq!(state.total_in_flight_count(), 0);
        assert!(state.active_requests_snapshot().is_empty());

        let state_for_panic = state.clone();
        let panic_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _g = state_for_panic.track_in_flight("gemini");
            assert_eq!(state_for_panic.total_in_flight_count(), 1);
            panic!("simulated request panic");
        }));
        assert!(panic_res.is_err());
        assert_eq!(state.total_in_flight_count(), 0);
        assert!(state.active_requests_snapshot().is_empty());
    }

    #[tokio::test]
    async fn test_v1_0_1_parity_routes_presets_headroom_pxpipe_models_translator_and_version() {
        let state = AppState::in_memory();
        state.rtk_stats.record_pxpipe(10_000, 2_000);
        let app = create_router_with_state(state.clone());

        let presets_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/combos/presets")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(presets_res.status(), StatusCode::OK);
        let presets_body = axum::body::to_bytes(presets_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let presets_val: Value = serde_json::from_slice(&presets_body).unwrap();
        assert!(presets_val["presets"].as_array().unwrap().len() >= 4);

        let hr_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/headroom/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(hr_res.status(), StatusCode::OK);

        let px_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/pxpipe/stats")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(px_res.status(), StatusCode::OK);
        let px_body = axum::body::to_bytes(px_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let px_val: Value = serde_json::from_slice(&px_body).unwrap();
        assert_eq!(px_val["pxpipeIntercepted"], 1);
        assert_eq!(px_val["charsSaved"], 8000);

        let dis_post = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/models/disabled")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "provider": "openai", "model": "gpt-3.5-turbo" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dis_post.status(), StatusCode::OK);

        let dis_get = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/models/disabled?provider=openai")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dis_get.status(), StatusCode::OK);
        let dis_body = axum::body::to_bytes(dis_get.into_body(), usize::MAX)
            .await
            .unwrap();
        let dis_val: Value = serde_json::from_slice(&dis_body).unwrap();
        assert_eq!(dis_val["disabled"][0], "gpt-3.5-turbo");

        let save_tr = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/translator/save")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "model": "openai/gpt-4o" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(save_tr.status(), StatusCode::OK);

        let load_tr = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/translator/load")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(load_tr.status(), StatusCode::OK);
        let load_body = axum::body::to_bytes(load_tr.into_body(), usize::MAX)
            .await
            .unwrap();
        let load_val: Value = serde_json::from_slice(&load_body).unwrap();
        assert_eq!(load_val["state"]["model"], "openai/gpt-4o");

        let ver_info = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/version/info")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ver_info.status(), StatusCode::OK);

        let overview_res = app
            .oneshot(
                Request::builder()
                    .uri("/api/usage/overview")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(overview_res.status(), StatusCode::OK);
        let ov_body = axum::body::to_bytes(overview_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let ov_val: Value = serde_json::from_slice(&ov_body).unwrap();
        assert!(ov_val["activeRequests"].is_object());
        assert_eq!(ov_val["totalInFlight"], 0);
    }
}
