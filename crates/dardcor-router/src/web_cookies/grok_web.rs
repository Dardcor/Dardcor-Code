/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE, COOKIE, ORIGIN, REFERER, USER_AGENT};
use serde::{Deserialize, Serialize};

pub const GROK_CHAT_API: &str = "https://grok.com/rest/app-chat/conversations/new";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrokDeviceEnvInfo {
    pub dark_mode_enabled: bool,
    pub device_pixel_ratio: u32,
    pub screen_width: u32,
    pub screen_height: u32,
    pub viewport_width: u32,
    pub viewport_height: u32,
}

impl Default for GrokDeviceEnvInfo {
    fn default() -> Self {
        Self {
            dark_mode_enabled: false,
            device_pixel_ratio: 2,
            screen_width: 1920,
            screen_height: 1080,
            viewport_width: 1920,
            viewport_height: 980,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrokChatPayload {
    pub temporary: bool,
    #[serde(rename = "modelName")]
    pub model_name: String,
    #[serde(rename = "modelMode")]
    pub model_mode: String,
    pub message: String,
    #[serde(rename = "disableSearch")]
    pub disable_search: bool,
    #[serde(rename = "enableImageGeneration")]
    pub enable_image_generation: bool,
    #[serde(rename = "deviceEnvInfo")]
    pub device_env_info: GrokDeviceEnvInfo,
}

pub struct GrokWebClient;

impl GrokWebClient {
    pub fn resolve_model(model: &str) -> (&'static str, &'static str, bool) {
        match model {
            "grok-3" => ("grok-3", "MODEL_MODE_GROK_3", false),
            "grok-3-mini" => ("grok-3", "MODEL_MODE_GROK_3_MINI_THINKING", true),
            "grok-3-thinking" => ("grok-3", "MODEL_MODE_GROK_3_THINKING", true),
            "grok-4" => ("grok-4", "MODEL_MODE_GROK_4", false),
            "grok-4-mini" => ("grok-4-mini", "MODEL_MODE_GROK_4_MINI_THINKING", true),
            "grok-4-thinking" => ("grok-4", "MODEL_MODE_GROK_4_THINKING", true),
            "grok-4.1-mini" => (
                "grok-4-1-thinking-1129",
                "MODEL_MODE_GROK_4_1_MINI_THINKING",
                true,
            ),
            "grok-4.1-fast" => ("grok-4-1-thinking-1129", "MODEL_MODE_FAST", false),
            "grok-4.1-expert" => ("grok-4-1-thinking-1129", "MODEL_MODE_EXPERT", true),
            "grok-4.1-thinking" => (
                "grok-4-1-thinking-1129",
                "MODEL_MODE_GROK_4_1_THINKING",
                true,
            ),
            _ => ("grok-4-1-thinking-1129", "MODEL_MODE_FAST", false),
        }
    }

    pub fn build_headers(sso_cookie: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36"),
        );
        headers.insert(ORIGIN, HeaderValue::from_static("https://grok.com"));
        headers.insert(REFERER, HeaderValue::from_static("https://grok.com/"));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));

        let cookie_str = if sso_cookie.starts_with("sso=") {
            sso_cookie.to_string()
        } else {
            format!("sso={}", sso_cookie)
        };

        if let Ok(val) = HeaderValue::from_str(&cookie_str) {
            headers.insert(COOKIE, val);
        }

        headers
    }

    pub fn build_payload(model: &str, prompt: &str) -> GrokChatPayload {
        let (model_name, model_mode, _) = Self::resolve_model(model);
        GrokChatPayload {
            temporary: true,
            model_name: model_name.to_string(),
            model_mode: model_mode.to_string(),
            message: prompt.to_string(),
            disable_search: false,
            enable_image_generation: false,
            device_env_info: GrokDeviceEnvInfo::default(),
        }
    }

    pub fn parse_ndjson_line(line: &str) -> Option<String> {
        let val: serde_json::Value = serde_json::from_str(line).ok()?;
        let resp = val.get("result")?.get("response")?;
        let token = resp.get("token")?.as_str()?;
        Some(token.to_string())
    }
}
