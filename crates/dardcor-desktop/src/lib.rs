/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod app;
pub mod window;
pub mod workbench;
pub use dardcor_editor::run as run_native;

pub use app::DardcorApp;
pub use window::WindowConfig;
pub use workbench::{create_unified_app, WorkbenchState};

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use serde_json::{json, Value};
    use tempfile::tempdir;
    use tower::ServiceExt;

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_default_window_config() {
        let config = WindowConfig::default();
        assert_eq!(config.title, "Dardcor Code v1.0.1");
        assert_eq!(config.width, 1280);
        assert_eq!(config.height, 800);
        assert_eq!(config.target_url, "http://127.0.0.1:25128");
    }

    #[tokio::test]
    async fn test_app_lifecycle() {
        let config = WindowConfig::default();
        let app = DardcorApp::new(config, 0);
        let bound = app.start_background_router().await;
        assert!(bound.is_ok());
    }

    #[tokio::test]
    async fn test_workbench_file_ops_grep_diff_and_traversal_block() {
        let dir = tempdir().unwrap();
        let state = WorkbenchState::in_memory(dir.path().to_path_buf());
        let app = create_unified_app(state);

        let write_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/file/write")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "path": "hello.rs", "content": "fn main() {\n    println!(\"Dardcor\");\n}\n" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(write_res.status(), StatusCode::OK);

        let read_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/file/read")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "path": "hello.rs" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(read_res.status(), StatusCode::OK);
        let read_body = axum::body::to_bytes(read_res.into_body(), usize::MAX).await.unwrap();
        let read_val: Value = serde_json::from_slice(&read_body).unwrap();
        assert!(read_val["content"].as_str().unwrap().contains("Dardcor"));

        let traversal_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/file/read")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "path": "../../Windows/win.ini" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(traversal_res.status(), StatusCode::FORBIDDEN);

        let grep_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/search/grep")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "pattern": "Dardcor" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(grep_res.status(), StatusCode::OK);
        let grep_body = axum::body::to_bytes(grep_res.into_body(), usize::MAX).await.unwrap();
        let grep_val: Value = serde_json::from_slice(&grep_body).unwrap();
        assert_eq!(grep_val["matches"].as_array().unwrap().len(), 1);

        let ide_page = app
            .oneshot(Request::builder().uri("/ide").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(ide_page.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_workbench_real_terminal_spawn_input_output() {
        let dir = tempdir().unwrap();
        let state = WorkbenchState::in_memory(dir.path().to_path_buf());
        let app = create_unified_app(state);

        let spawn_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/terminal/spawn")
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(spawn_res.status(), StatusCode::OK);
        let spawn_bytes = axum::body::to_bytes(spawn_res.into_body(), usize::MAX).await.unwrap();
        let spawn_val: Value = serde_json::from_slice(&spawn_bytes).unwrap();
        let tid = spawn_val["id"].as_str().unwrap().to_string();

        let cmd = if cfg!(windows) {
            "echo IDE_TERM_OK\r\nexit\r\n"
        } else {
            "echo IDE_TERM_OK\nexit\n"
        };
        let in_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/ide/api/terminal/{}/input", tid))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "data": cmd }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(in_res.status(), StatusCode::OK);

        let mut found = false;
        for _ in 0..20 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            let out_res = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!("/ide/api/terminal/{}/output", tid))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let out_bytes = axum::body::to_bytes(out_res.into_body(), usize::MAX).await.unwrap();
            let out_val: Value = serde_json::from_slice(&out_bytes).unwrap();
            if out_val["output"].as_str().unwrap_or("").contains("IDE_TERM_OK") {
                found = true;
                break;
            }
        }
        assert!(found, "Expected real terminal output IDE_TERM_OK");

        let close_res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/ide/api/terminal/{}/close", tid))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(close_res.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_workbench_review_and_commit_proposal() {
        let dir = tempdir().unwrap();
        let state = WorkbenchState::in_memory(dir.path().to_path_buf());
        let app = create_unified_app(state);

        let review_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/review/diff")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "diff": "diff --git a/src/main.rs b/src/main.rs\n@@ -1,1 +1,1 @@\n-old\n+new\n" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(review_res.status(), StatusCode::OK);

        let commit_res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/git/commit-proposal")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "files": ["src/main.rs"], "diff": "+new fn" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(commit_res.status(), StatusCode::OK);
    }
}
