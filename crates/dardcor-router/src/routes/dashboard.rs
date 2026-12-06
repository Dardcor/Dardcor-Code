/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use axum::body::Body;
use axum::extract::{Path, Request};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use std::fs;
use std::path::{Path as StdPath, PathBuf};

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

const EMBEDDED_DASHBOARD_HTML: &str = include_str!("../../assets/dashboard.html");

fn normalize_provider_icon_id(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_end_matches(".png")
        .trim_end_matches(".svg")
        .to_lowercase();
    match trimmed.as_str() {
        "perplexity-agent" => "perplexity".to_string(),
        "gitlab-duo" => "gitlab".to_string(),
        "vercel-ai-gateway" => "vercel".to_string(),
        "ollama-search" | "ollama-local" | "ollama-cloud" => "ollama".to_string(),
        "minimax-code" | "minimax-code-global" | "minimax-cn" => "minimax".to_string(),
        "opencode-zen" | "opencode-go" => "opencode".to_string(),
        "deepseek-web" => "deepseek".to_string(),
        "muse-web" => "muse".to_string(),
        "gemini-web" | "google" => "gemini".to_string(),
        "chatgpt-web" | "openai-compatible" => "openai".to_string(),
        "claude-code" | "anthropic" | "anthropic-compatible" => "claude".to_string(),
        "github-copilot" | "copilot" => "github".to_string(),
        "vertex-ai" => "vertex".to_string(),
        "azure-openai" => "azure".to_string(),
        "aws-bedrock" => "bedrock".to_string(),
        "together-ai" => "together".to_string(),
        "xai" => "grok".to_string(),
        other => other.to_string(),
    }
}

pub fn lookup_embedded_provider_png(name: &str) -> Option<&'static [u8]> {
    let raw = name.trim().trim_end_matches(".png").to_lowercase();
    if let Ok(idx) = EMBEDDED_PROVIDER_PNGS.binary_search_by_key(&raw.as_str(), |(k, _)| *k) {
        return Some(EMBEDDED_PROVIDER_PNGS[idx].1);
    }
    let aliased = normalize_provider_icon_id(&raw);
    if aliased != raw {
        if let Ok(idx) = EMBEDDED_PROVIDER_PNGS.binary_search_by_key(&aliased.as_str(), |(k, _)| *k)
        {
            return Some(EMBEDDED_PROVIDER_PNGS[idx].1);
        }
    }
    None
}

fn png_response(bytes: &'static [u8]) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "image/png")
        .header(header::CACHE_CONTROL, "public, max-age=86400")
        .body(Body::from(bytes))
        .unwrap()
}

pub fn resolve_router_dir() -> PathBuf {
    if let Ok(val) = std::env::var("DARDCOR_ROUTER_DIR") {
        let p = PathBuf::from(val);
        if p.exists() {
            return p;
        }
    }
    let candidates = [
        PathBuf::from(".dardcor-router"),
        PathBuf::from("../.dardcor-router"),
        PathBuf::from("../../.dardcor-router"),
    ];
    for c in &candidates {
        if c.exists() && c.is_dir() {
            return c.clone();
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let exe_candidates = [
                parent.join(".dardcor-router"),
                parent.join("../.dardcor-router"),
                parent.join("../../.dardcor-router"),
                parent.join("../../../.dardcor-router"),
                parent.join("resources").join("app").join(".dardcor-router"),
            ];
            for c in &exe_candidates {
                if c.exists() && c.is_dir() {
                    return c.clone();
                }
            }
        }
    }
    PathBuf::from(".dardcor-router")
}

pub fn get_mime_type(path: &StdPath) -> &'static str {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "rsc" => "text/x-component",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub async fn serve_static_asset(Path(path): Path<String>) -> impl IntoResponse {
    let router_dir = resolve_router_dir();
    let clean = path.replace("..", "").replace('\\', "/");
    let target = router_dir.join(".next").join("static").join(&clean);
    if target.exists() && target.is_file() {
        if let Ok(bytes) = fs::read(&target) {
            let mime = get_mime_type(&target);
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(
                    header::CACHE_CONTROL,
                    "public, max-age=31536000, immutable",
                )
                .body(Body::from(bytes))
                .unwrap_or_else(|_| {
                    Response::builder()
                        .status(StatusCode::INTERNAL_SERVER_ERROR)
                        .body(Body::empty())
                        .unwrap()
                });
        }
    }
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::from("Asset not found"))
        .unwrap()
}

fn try_serve_file(file_path: &StdPath, mime_override: Option<&'static str>) -> Option<Response> {
    if file_path.exists() && file_path.is_file() {
        if let Ok(bytes) = fs::read(file_path) {
            let mime = mime_override.unwrap_or_else(|| get_mime_type(file_path));
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .body(Body::from(bytes))
                .ok();
        }
    }
    None
}

pub async fn serve_page_or_fallback(
    uri: Uri,
    headers: HeaderMap,
    _req: Request,
) -> Response {
    let path_str = uri.path().trim_start_matches('/').to_string();

    if matches!(
        path_str.as_str(),
        "apple-icon.png" | "favicon.ico" | "favicon.png" | "code-192.png" | "icon-192.png"
    ) && !EMBEDDED_APPLE_ICON.is_empty()
    {
        return png_response(EMBEDDED_APPLE_ICON);
    }

    if let Some(rest) = path_str.strip_prefix("providers/") {
        if !rest.contains("..") && !rest.contains('/') {
            if let Some(bytes) = lookup_embedded_provider_png(rest) {
                return png_response(bytes);
            }
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Body::from("Provider icon not found"))
                .unwrap();
        }
    }

    let router_dir = resolve_router_dir();
    let query_str = uri.query().unwrap_or("");

    let is_rsc = headers
        .get("rsc")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == "1")
        .unwrap_or(false)
        || query_str.contains("_rsc=");

    if !path_str.is_empty() {
        let public_target = router_dir.join("public").join(&path_str);
        if let Some(resp) = try_serve_file(&public_target, None) {
            return resp;
        }

        let app_file_target = router_dir
            .join(".next")
            .join("server")
            .join("app")
            .join(&path_str);
        if let Some(resp) = try_serve_file(&app_file_target, None) {
            return resp;
        }

        let standalone_pub = router_dir
            .join(".next")
            .join("standalone")
            .join("public")
            .join(&path_str);
        if let Some(resp) = try_serve_file(&standalone_pub, None) {
            return resp;
        }
    }

    let target_base = if path_str.is_empty() || path_str == "index" || path_str == "dashboard" {
        "dashboard".to_string()
    } else {
        path_str.clone()
    };

    let server_app = router_dir.join(".next").join("server").join("app");

    if is_rsc {
        let rsc_direct = server_app.join(format!("{}.rsc", target_base));
        if let Some(resp) = try_serve_file(&rsc_direct, Some("text/x-component")) {
            return resp;
        }
        if target_base.starts_with("dashboard/cli-tools") {
            let rsc_cli = server_app.join("dashboard").join("cli-tools.rsc");
            if let Some(resp) = try_serve_file(&rsc_cli, Some("text/x-component")) {
                return resp;
            }
        }
        if target_base.starts_with("dashboard/providers") {
            let rsc_prov = server_app.join("dashboard").join("providers.rsc");
            if let Some(resp) = try_serve_file(&rsc_prov, Some("text/x-component")) {
                return resp;
            }
        }
        let rsc_dash = server_app.join("dashboard.rsc");
        if let Some(resp) = try_serve_file(&rsc_dash, Some("text/x-component")) {
            return resp;
        }
    }

    let html_direct = server_app.join(format!("{}.html", target_base));
    if let Some(resp) = try_serve_file(&html_direct, Some("text/html; charset=utf-8")) {
        return resp;
    }

    if target_base.starts_with("dashboard/cli-tools") {
        let html_cli = server_app.join("dashboard").join("cli-tools.html");
        if let Some(resp) = try_serve_file(&html_cli, Some("text/html; charset=utf-8")) {
            return resp;
        }
    }

    if target_base.starts_with("dashboard/providers") {
        let html_prov = server_app.join("dashboard").join("providers.html");
        if let Some(resp) = try_serve_file(&html_prov, Some("text/html; charset=utf-8")) {
            return resp;
        }
    }

    let html_dash = server_app.join("dashboard.html");
    if let Some(resp) = try_serve_file(&html_dash, Some("text/html; charset=utf-8")) {
        return resp;
    }

    let html_index = server_app.join("index.html");
    if let Some(resp) = try_serve_file(&html_index, Some("text/html; charset=utf-8")) {
        return resp;
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(EMBEDDED_DASHBOARD_HTML))
        .unwrap()
}

pub async fn serve_dashboard(uri: Uri, headers: HeaderMap, req: Request) -> Response {
    serve_page_or_fallback(uri, headers, req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_web_assets_and_dashboard_html() {
        assert!(!EMBEDDED_APPLE_ICON.is_empty());
        assert_eq!(&EMBEDDED_APPLE_ICON[..4], &[0x89, b'P', b'N', b'G']);
        assert!(EMBEDDED_PROVIDER_PNGS.len() >= 150);
        assert!(lookup_embedded_provider_png("antigravity.png").is_some());
        assert!(lookup_embedded_provider_png("chatgpt-web.png").is_some());
        assert!(lookup_embedded_provider_png("claude.png").is_some());
        assert!(lookup_embedded_provider_png("ollama-local.png").is_some());
        assert!(EMBEDDED_DASHBOARD_HTML.contains("Dardcor Router"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/providers"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/combos"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/usage"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/quota"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/token-saver"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/cli-tools"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/proxy-pools"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/translator"));
        assert!(EMBEDDED_DASHBOARD_HTML.contains("/dashboard/profile"));
        assert!(!EMBEDDED_DASHBOARD_HTML.contains('\u{2014}'));
    }

    #[test]
    fn test_dashboard_html_v1_0_0_parity_elements() {
        let html = EMBEDDED_DASHBOARD_HTML;
        for needle in [
            "zoom: 0.8",
            "fade-in",
            "slide-in-right",
            "pulseRing",
            "max-width: 480px",
            "globalSearch",
            "langToggleBtn",
            "quickActionsMenu",
            "Changelog",
            "Logout",
            "Shutdown",
            "donateModal",
            "editKeyAccessModal",
            "Check Tailscale Status",
            "openai-sdk",
            "cursor",
            "Avg Latency",
            "Top Models",
            "By Model",
            "By Provider",
            "topoZoomIn",
            "quotaSearch",
            "quotaProviderFilter",
            "quotaStatusFilter",
            "quotaCompactBtn",
            "editPoolModal",
            "testAllPoolsBtn",
            "clearLogsBtn",
            "autoScrollLogsBtn",
            "transStream",
            "transCopyCurlBtn",
        ] {
            assert!(
                html.contains(needle),
                "EMBEDDED_DASHBOARD_HTML missing required v1.0.0 parity element: {needle}"
            );
        }
        assert!(!html.contains('\u{2014}'));
    }
}
