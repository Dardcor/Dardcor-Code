/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod chatgpt_web;
pub mod deepseek_web;
pub mod gemini_web;
pub mod grok_web;
pub mod muse_web;
pub mod perplexity_web;

pub use chatgpt_web::{
    build_sentinel_headers, build_sentinel_prepare_token, parse_chatgpt_encoded_item,
    sentinel_hash, solve_sentinel_pow, ChatGptConversationPayload, ChatGptDeltaV1Decoder,
    ChatGptSseFrame, ChatGptWebClient, DeltaIngestResult, CHATGPT_CONVERSATION_URL,
    CHATGPT_SENTINEL_PREPARE_URL, CHATGPT_SENTINEL_REQUIREMENTS_URL, CHATGPT_WEB_BASE,
    SENTINEL_PREPARE_HEADER, SENTINEL_PROOF_HEADER, SENTINEL_REQUIREMENTS_HEADER,
    SENTINEL_TURNSTILE_HEADER,
};
pub use deepseek_web::{
    deepseek_hash_v1, solve_deepseek_pow, solve_deepseek_pow_nonce, DeepSeekCompletionPayload,
    DeepSeekPowChallenge, DeepSeekPowResponse, DeepSeekWebClient, DeepSeekWebResponseChunk,
    DEEPSEEK_COMPLETION_URL, DEEPSEEK_POW_CHALLENGE_URL, DEEPSEEK_WEB_BASE,
};
pub use gemini_web::{GeminiWebClient, GeminiWebSession, GEMINI_CHAT_API, GEMINI_WEB_BASE};
pub use grok_web::{GrokChatPayload, GrokDeviceEnvInfo, GrokWebClient, GROK_CHAT_API};
pub use muse_web::{MuseWebClient, MUSE_NEW_THREAD_URL, MUSE_SESSION_URL, MUSE_WEB_BASE};
pub use perplexity_web::{
    PerplexityModelConfig, PerplexityWebClient, PERPLEXITY_API_VERSION, PERPLEXITY_SSE_ENDPOINT,
    PERPLEXITY_WEB_BASE,
};

use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, COOKIE, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSessionConfig {
    pub provider: String,
    pub session_cookie: String,
    pub user_agent: String,
    pub access_token: Option<String>,
}

pub struct WebCookieManager {
    sessions: Mutex<HashMap<String, WebSessionConfig>>,
    client: reqwest::Client,
}

impl Default for WebCookieManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WebCookieManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            client: reqwest::Client::new(),
        }
    }

    pub fn set_session(&self, config: WebSessionConfig) {
        let mut lock = self.sessions.lock().unwrap();
        lock.insert(config.provider.clone(), config);
    }

    pub fn get_session(&self, provider: &str) -> Option<WebSessionConfig> {
        let lock = self.sessions.lock().unwrap();
        lock.get(provider).cloned()
    }

    pub fn build_headers(&self, provider: &str) -> Option<HeaderMap> {
        let sess = self.get_session(provider)?;
        let mut headers = HeaderMap::new();

        if let Ok(ua) = HeaderValue::from_str(&sess.user_agent) {
            headers.insert(USER_AGENT, ua);
        } else {
            headers.insert(
                USER_AGENT,
                HeaderValue::from_static(
                    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
                ),
            );
        }

        if let Ok(cookie_val) = HeaderValue::from_str(&sess.session_cookie) {
            headers.insert(COOKIE, cookie_val);
        }

        if let Some(token) = &sess.access_token {
            if let Ok(auth_val) = HeaderValue::from_str(&format!("Bearer {}", token)) {
                headers.insert(AUTHORIZATION, auth_val);
            }
        }

        Some(headers)
    }

    pub async fn execute_web_request(
        &self,
        provider: &str,
        url: &str,
        body: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        let headers = self.build_headers(provider).ok_or_else(|| {
            format!(
                "No active web session configured for provider: {}",
                provider
            )
        })?;

        let res = self
            .client
            .post(url)
            .headers(headers)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Web provider request failed: {}", e))?;

        if !res.status().is_success() {
            let status = res.status();
            let text = res.text().await.unwrap_or_default();
            return Err(format!("Web provider HTTP {}: {}", status, text));
        }

        let json_res: serde_json::Value = res
            .json()
            .await
            .map_err(|e| format!("Web provider invalid JSON response: {}", e))?;

        Ok(json_res)
    }
}
