/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, ORIGIN, REFERER, USER_AGENT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PERPLEXITY_WEB_BASE: &str = "https://www.perplexity.ai";
pub const PERPLEXITY_SSE_ENDPOINT: &str = "https://www.perplexity.ai/rest/sse/perplexity_ask";
pub const PERPLEXITY_API_VERSION: &str = "2.18";
const PPLX_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PerplexityModelConfig {
    pub mode: String,
    pub model_preference: String,
}

pub struct PerplexityWebClient;

impl PerplexityWebClient {
    pub fn resolve_model(model: &str, thinking: bool) -> PerplexityModelConfig {
        let low = model.to_ascii_lowercase();
        let (mode, base_pref) = match low.as_str() {
            "pplx-auto" => ("concise", "pplx_pro"),
            "pplx-sonar" => ("copilot", "experimental"),
            "pplx-gpt" => ("copilot", "gpt54"),
            "pplx-gemini" => ("copilot", "gemini31pro_high"),
            "pplx-sonnet" => ("copilot", "claude46sonnet"),
            "pplx-opus" => ("copilot", "claude46opus"),
            "pplx-nemotron" => ("copilot", "nv_nemotron_3_super"),
            _ => ("concise", "pplx_pro"),
        };
        let pref = if thinking {
            match low.as_str() {
                "pplx-gpt" => "gpt54_thinking",
                "pplx-sonnet" => "claude46sonnetthinking",
                "pplx-opus" => "claude46opusthinking",
                _ => base_pref,
            }
        } else {
            base_pref
        };
        PerplexityModelConfig {
            mode: mode.to_string(),
            model_preference: pref.to_string(),
        }
    }

    pub fn build_headers(session_cookie: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(PPLX_USER_AGENT));
        headers.insert(ORIGIN, HeaderValue::from_static(PERPLEXITY_WEB_BASE));
        headers.insert(
            REFERER,
            HeaderValue::from_static("https://www.perplexity.ai/"),
        );
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
        if !session_cookie.is_empty() {
            if let Ok(val) = HeaderValue::from_str(session_cookie) {
                headers.insert(COOKIE, val);
            }
        }
        headers
    }

    pub fn build_payload(
        model: &str,
        prompt: &str,
        backend_uuid: Option<&str>,
        thinking: bool,
    ) -> Value {
        let cfg = Self::resolve_model(model, thinking);
        let mut params = json!({
            "attachments": [],
            "language": "en-US",
            "timezone": "UTC",
            "search_focus": "internet",
            "sources": ["web"],
            "mode": cfg.mode,
            "model_preference": cfg.model_preference,
            "is_incognito": true,
            "version": PERPLEXITY_API_VERSION
        });
        if let Some(uuid) = backend_uuid.filter(|s| !s.is_empty()) {
            if let Some(obj) = params.as_object_mut() {
                obj.insert(
                    "last_backend_uuid".to_string(),
                    Value::String(uuid.to_string()),
                );
            }
        }
        json!({
            "params": params,
            "query_str": prompt
        })
    }

    pub fn parse_sse_line(line: &str) -> Option<String> {
        let trimmed = line.trim();
        let json_str = trimmed.strip_prefix("data:")?.trim();
        if json_str == "[DONE]" || json_str.is_empty() {
            return None;
        }
        let val: Value = serde_json::from_str(json_str).ok()?;
        if let Some(text) = val.get("answer").and_then(|v| v.as_str()) {
            return Some(text.to_string());
        }
        if let Some(blocks) = val.get("blocks").and_then(|v| v.as_array()) {
            for b in blocks {
                if let Some(s) = b
                    .get("markdown_block")
                    .and_then(|m| m.get("answer"))
                    .and_then(|v| v.as_str())
                {
                    return Some(s.to_string());
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_perplexity_model_headers_and_payload() {
        let cfg = PerplexityWebClient::resolve_model("pplx-sonnet", true);
        assert_eq!(cfg.mode, "copilot");
        assert_eq!(cfg.model_preference, "claude46sonnetthinking");

        let headers = PerplexityWebClient::build_headers("__Secure-next-auth.session-token=abc");
        assert!(headers.contains_key("cookie"));
        assert_eq!(
            headers.get("origin").and_then(|v| v.to_str().ok()),
            Some(PERPLEXITY_WEB_BASE)
        );

        let payload =
            PerplexityWebClient::build_payload("pplx-auto", "What is Rust?", Some("uuid-1"), false);
        assert_eq!(payload["query_str"], "What is Rust?");
        assert_eq!(payload["params"]["mode"], "concise");
        assert_eq!(payload["params"]["model_preference"], "pplx_pro");
        assert_eq!(payload["params"]["last_backend_uuid"], "uuid-1");

        let parsed =
            PerplexityWebClient::parse_sse_line("data: {\"answer\":\"Rust is fast\"}").unwrap();
        assert_eq!(parsed, "Rust is fast");
    }
}
