/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE, COOKIE, ORIGIN, REFERER, USER_AGENT};
use serde::{Deserialize, Serialize};

pub const GEMINI_WEB_BASE: &str = "https://gemini.google.com";
pub const GEMINI_CHAT_API: &str = "https://gemini.google.com/_/BardChatUi/data/assistant.lamda.BardFrontendService/StreamGenerate";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiWebSession {
    pub secure_1psid: String,
    pub snlm0e_token: String,
}

pub struct GeminiWebClient;

impl GeminiWebClient {
    pub fn build_headers(session: &GeminiWebSession) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36"),
        );
        headers.insert(ORIGIN, HeaderValue::from_static(GEMINI_WEB_BASE));
        headers.insert(
            REFERER,
            HeaderValue::from_static("https://gemini.google.com/"),
        );
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded;charset=utf-8"),
        );

        let cookie_str = format!("__Secure-1PSID={}", session.secure_1psid);
        if let Ok(val) = HeaderValue::from_str(&cookie_str) {
            headers.insert(COOKIE, val);
        }

        headers
    }

    pub fn build_envelope(prompt: &str, snlm0e: &str) -> String {
        let inner = serde_json::json!([
            [prompt, 0, null, null, null, null, 0],
            ["en"],
            ["", "", ""],
            null,
            null,
            null,
            [1],
            0,
            [],
            [],
            null,
            null,
            null,
            null,
            []
        ]);

        let f_req = serde_json::json!([null, inner.to_string()]).to_string();
        format!(
            "f.req={}&at={}",
            urlencoding::encode(&f_req),
            urlencoding::encode(snlm0e)
        )
    }

    pub fn parse_batse_response(text: &str) -> Option<String> {
        let lines: Vec<&str> = text.lines().collect();
        for line in lines {
            if line.starts_with("[[\"wsv__\"")
                || line.contains("assistant.lamda.BardFrontendService")
            {
                return Some(line.to_string());
            }
        }
        None
    }
}
