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
        let read_body = axum::body::to_bytes(read_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let read_val: Value = serde_json::from_slice(&read_body).unwrap();
        assert!(read_val["content"].as_str().unwrap().contains("Dardcor"));

        let traversal_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/file/read")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "path": "../../Windows/win.ini" }).to_string(),
                    ))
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
        let grep_body = axum::body::to_bytes(grep_res.into_body(), usize::MAX)
            .await
            .unwrap();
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
        let spawn_bytes = axum::body::to_bytes(spawn_res.into_body(), usize::MAX)
            .await
            .unwrap();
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
            let out_bytes = axum::body::to_bytes(out_res.into_body(), usize::MAX)
                .await
                .unwrap();
            let out_val: Value = serde_json::from_slice(&out_bytes).unwrap();
            if out_val["output"]
                .as_str()
                .unwrap_or("")
                .contains("IDE_TERM_OK")
            {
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
                    .body(Body::from(
                        json!({ "files": ["src/main.rs"], "diff": "+new fn" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(commit_res.status(), StatusCode::OK);
    }

    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        struct Entry {
            name: String,
            crc: u32,
            size: u32,
            offset: u32,
        }
        let mut body = Vec::new();
        let mut entries = Vec::new();
        for (name, data) in files {
            let offset = body.len() as u32;
            body.extend_from_slice(b"PK\x03\x04");
            body.extend_from_slice(&20u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(&(name.len() as u16).to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(name.as_bytes());
            body.extend_from_slice(data);
            entries.push(Entry {
                name: name.to_string(),
                crc: crc32fast::hash(data),
                size: data.len() as u32,
                offset,
            });
        }
        let cd_offset = body.len() as u32;
        for entry in &entries {
            body.extend_from_slice(b"PK\x01\x02");
            body.extend_from_slice(&20u16.to_le_bytes());
            body.extend_from_slice(&20u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&entry.crc.to_le_bytes());
            body.extend_from_slice(&entry.size.to_le_bytes());
            body.extend_from_slice(&entry.size.to_le_bytes());
            body.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u16.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&entry.offset.to_le_bytes());
            body.extend_from_slice(entry.name.as_bytes());
        }
        let cd_size = body.len() as u32 - cd_offset;
        body.extend_from_slice(b"PK\x05\x06");
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        body.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        body.extend_from_slice(&cd_size.to_le_bytes());
        body.extend_from_slice(&cd_offset.to_le_bytes());
        body.extend_from_slice(&0u16.to_le_bytes());
        body
    }

    #[tokio::test]
    async fn test_workbench_extension_install_list_and_uninstall() {
        let dir = tempdir().unwrap();
        let state = WorkbenchState::in_memory(dir.path().to_path_buf());
        let app = create_unified_app(state);

        let manifest = json!({
            "name": "demo",
            "publisher": "acme",
            "version": "1.0.0",
            "displayName": "Demo",
            "engines": { "vscode": "^1.70.0" },
            "activationEvents": ["onLanguage:rust"],
            "contributes": {
                "commands": [{ "command": "demo.run", "title": "Run Demo" }],
                "languages": [{ "id": "demo", "extensions": [".demo"] }]
            }
        });
        let vsix_path = dir.path().join("demo.vsix");
        std::fs::write(
            &vsix_path,
            stored_zip(&[
                ("extension/package.json", manifest.to_string().as_bytes()),
                ("extension/extension.js", b"exports.activate=()=>{};"),
            ]),
        )
        .unwrap();

        let install_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/extensions/install")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "vsix": vsix_path.to_string_lossy() }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(install_res.status(), StatusCode::OK);

        let list_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ide/api/extensions")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let list_body = axum::body::to_bytes(list_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let list_val: Value = serde_json::from_slice(&list_body).unwrap();
        assert_eq!(list_val["extensions"].as_array().unwrap().len(), 1);
        assert_eq!(list_val["extensions"][0]["id"], "acme.demo");
        assert_eq!(list_val["extensions"][0]["commands"][0]["id"], "demo.run");

        let uninstall_res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/extensions/uninstall")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "id": "acme.demo" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(uninstall_res.status(), StatusCode::OK);
    }

    fn git(repo: &std::path::Path, args: &[&str]) -> bool {
        std::process::Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    }

    #[tokio::test]
    async fn test_workbench_git_branches_and_hunk_staging() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        assert!(git(&repo, &["init", "-q"]));
        assert!(git(&repo, &["config", "user.email", "test@example.com"]));
        assert!(git(&repo, &["config", "user.name", "Test"]));
        let original: String = (1..=30).map(|n| format!("line {n}\n")).collect();
        std::fs::write(repo.join("file.txt"), &original).unwrap();
        assert!(git(&repo, &["add", "."]));
        assert!(git(&repo, &["commit", "-q", "-m", "init"]));
        let initial_branch = std::process::Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(&repo)
            .output()
            .unwrap();
        let initial_branch = String::from_utf8_lossy(&initial_branch.stdout)
            .trim()
            .to_string();

        let app = create_unified_app(WorkbenchState::in_memory(repo.clone()));

        let status_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ide/api/git/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(status_res.status(), StatusCode::OK);

        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/git/branches/create")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "name": "feature/gui" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::OK);

        let checkout_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/git/checkout")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "name": "feature/gui" }).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(checkout_res.status(), StatusCode::OK);

        let branches_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/ide/api/git/branches")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(branches_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let branches: Value = serde_json::from_slice(&body).unwrap();
        assert!(branches["branches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["name"] == "feature/gui" && b["is_current"] == true));

        let mut lines: Vec<String> = (1..=30).map(|n| format!("line {n}\n")).collect();
        lines[1] = "line 2 changed\n".to_string();
        lines[28] = "line 29 changed\n".to_string();
        std::fs::write(repo.join("file.txt"), lines.concat()).unwrap();

        let hunk_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/git/hunks")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "path": "file.txt", "indices": [0] }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(hunk_res.status(), StatusCode::OK);
        let diff = std::process::Command::new("git")
            .args(["diff", "--cached", "--", "file.txt"])
            .current_dir(&repo)
            .output()
            .unwrap();
        let diff = String::from_utf8_lossy(&diff.stdout);
        assert!(diff.contains("line 2 changed"));
        assert!(!diff.contains("line 29 changed"));

        let unstage_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/git/hunks")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "path": "file.txt", "indices": [0], "unstage": true }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unstage_res.status(), StatusCode::OK);

        let delete_res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/ide/api/git/branches/delete")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "name": "feature/gui", "force": true }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(delete_res.status(), StatusCode::BAD_REQUEST);
        assert!(git(&repo, &["checkout", &initial_branch]));
    }
}
