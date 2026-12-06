/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientType {
    Copilot,
    Cursor,
    Windsurf,
    Cline,
    Devin,
    Aider,
    OpenCode,
    Antigravity,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientDetectionResult {
    pub client: ClientType,
    pub user_agent: String,
    pub client_version: Option<String>,
}

pub struct ClientDetector;

impl ClientDetector {
    pub fn detect_client(headers: &HeaderMap) -> ClientDetectionResult {
        let ua = headers
            .get("user-agent")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        let ua_lower = ua.to_lowercase();

        let client = if ua_lower.contains("cursor") || headers.contains_key("x-cursor-checksum") {
            ClientType::Cursor
        } else if ua_lower.contains("copilot") || ua_lower.contains("github-copilot") {
            ClientType::Copilot
        } else if ua_lower.contains("windsurf") || ua_lower.contains("codeium") {
            ClientType::Windsurf
        } else if ua_lower.contains("cline") {
            ClientType::Cline
        } else if ua_lower.contains("devin") {
            ClientType::Devin
        } else if ua_lower.contains("aider") {
            ClientType::Aider
        } else if ua_lower.contains("opencode") {
            ClientType::OpenCode
        } else if ua_lower.contains("antigravity") || ua_lower.contains("dardcor") {
            ClientType::Antigravity
        } else {
            ClientType::Unknown
        };

        let client_version = headers
            .get("x-client-version")
            .or_else(|| headers.get("editor-version"))
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        ClientDetectionResult {
            client,
            user_agent: ua,
            client_version,
        }
    }
}
