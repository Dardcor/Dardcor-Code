/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE, COOKIE, ORIGIN, REFERER, USER_AGENT};
use serde_json::{json, Value};

pub const MUSE_WEB_BASE: &str = "https://muse.ai";
pub const MUSE_SESSION_URL: &str = "https://muse.ai/api/session";
pub const MUSE_NEW_THREAD_URL: &str = "https://muse.ai/hatch/new";
const MUSE_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";

pub struct MuseWebClient;

impl MuseWebClient {
    pub fn parse_cookie_pairs(raw: &str) -> Vec<(String, String)> {
        raw.split(';')
            .filter_map(|part| {
                let trimmed = part.trim();
                let (k, v) = trimmed.split_once('=')?;
                let key = k.trim();
                let val = v.trim();
                if key.is_empty() {
                    None
                } else {
                    Some((key.to_string(), val.to_string()))
                }
            })
            .collect()
    }

    pub fn build_headers(cookie_header: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(MUSE_USER_AGENT));
        headers.insert(ORIGIN, HeaderValue::from_static(MUSE_WEB_BASE));
        headers.insert(REFERER, HeaderValue::from_static("https://muse.ai/"));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        if !cookie_header.is_empty() {
            if let Ok(val) = HeaderValue::from_str(cookie_header) {
                headers.insert(COOKIE, val);
            }
        }
        headers
    }

    pub fn build_chat_payload(prompt: &str, model: &str) -> Value {
        let resolved_model = if model.trim().is_empty() {
            "muse-chat"
        } else {
            model
        };
        json!({
            "model": resolved_model,
            "prompt": prompt,
            "stream": true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_muse_cookie_headers_and_payload() {
        let pairs = MuseWebClient::parse_cookie_pairs("hatch_sess=s1; hatch_gw=g2");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0], ("hatch_sess".to_string(), "s1".to_string()));

        let headers = MuseWebClient::build_headers("hatch_sess=s1; hatch_gw=g2");
        assert!(headers.contains_key("cookie"));
        assert_eq!(
            headers.get("origin").and_then(|v| v.to_str().ok()),
            Some(MUSE_WEB_BASE)
        );

        let payload = MuseWebClient::build_chat_payload("Draw a cat", "");
        assert_eq!(payload["model"], "muse-chat");
        assert_eq!(payload["prompt"], "Draw a cat");
        assert_eq!(payload["stream"], true);
    }
}
