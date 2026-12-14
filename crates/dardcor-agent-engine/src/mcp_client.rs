/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolDefinition {
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpResourceDefinition {
    pub uri: String,
    pub name: String,
    pub description: Option<String>,
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: u64,
    pub method: String,
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: u64,
    pub result: Option<Value>,
    pub error: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerMetadata {
    pub name: String,
    pub version: String,
    pub capabilities: HashMap<String, Value>,
}

pub struct McpProtocolCodec;

impl McpProtocolCodec {
    pub fn encode_request(req: &JsonRpcRequest) -> Result<String, serde_json::Error> {
        if req.jsonrpc != "2.0" {
            return Err(<serde_json::Error as serde::de::Error>::custom(
                "JSON-RPC request version must be 2.0",
            ));
        }
        serde_json::to_string(req)
    }

    pub fn decode_response(json_str: &str) -> Result<JsonRpcResponse, serde_json::Error> {
        let response: JsonRpcResponse = serde_json::from_str(json_str)?;
        if response.jsonrpc != "2.0" {
            return Err(<serde_json::Error as serde::de::Error>::custom(
                "JSON-RPC response version must be 2.0",
            ));
        }
        Ok(response)
    }

    pub fn build_initialize_request(
        id: u64,
        client_name: &str,
        client_version: &str,
    ) -> JsonRpcRequest {
        JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "initialize".to_string(),
            params: Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {},
                    "resources": {},
                    "prompts": {}
                },
                "clientInfo": {
                    "name": client_name,
                    "version": client_version
                }
            })),
        }
    }

    pub fn build_list_tools_request(id: u64) -> JsonRpcRequest {
        JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "tools/list".to_string(),
            params: Some(json!({})),
        }
    }

    pub fn build_call_tool_request(id: u64, tool_name: &str, arguments: Value) -> JsonRpcRequest {
        JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": tool_name,
                "arguments": arguments
            })),
        }
    }

    pub fn build_list_resources_request(id: u64) -> JsonRpcRequest {
        JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "resources/list".to_string(),
            params: Some(json!({})),
        }
    }

    pub fn build_read_resource_request(id: u64, uri: &str) -> JsonRpcRequest {
        JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "resources/read".to_string(),
            params: Some(json!({
                "uri": uri
            })),
        }
    }

    pub fn parse_tools_response(resp: &JsonRpcResponse) -> Result<Vec<McpToolDefinition>, String> {
        if resp.jsonrpc != "2.0" {
            return Err(format!("Unsupported JSON-RPC version: {}", resp.jsonrpc));
        }
        if let Some(err) = &resp.error {
            return Err(err.to_string());
        }

        let Some(res) = &resp.result else {
            return Ok(Vec::new());
        };

        let Some(tools_arr) = res.get("tools").and_then(|v| v.as_array()) else {
            return Ok(Vec::new());
        };

        let mut out = Vec::new();
        for item in tools_arr {
            let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let description = item
                .get("description")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let input_schema = item
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({}));
            out.push(McpToolDefinition {
                name: name.to_string(),
                description,
                input_schema,
            });
        }
        Ok(out)
    }

    pub fn parse_tool_call_result(resp: &JsonRpcResponse) -> Result<String, String> {
        if resp.jsonrpc != "2.0" {
            return Err(format!("Unsupported JSON-RPC version: {}", resp.jsonrpc));
        }
        if let Some(err) = &resp.error {
            return Err(err.to_string());
        }

        let Some(res) = &resp.result else {
            return Ok(String::new());
        };

        if let Some(content) = res.get("content").and_then(|v| v.as_array()) {
            let mut parts = Vec::new();
            for c in content {
                if c.get("type").and_then(|v| v.as_str()) == Some("image") {
                    continue;
                }
                if let Some(text) = c.get("text").and_then(|v| v.as_str()) {
                    parts.push(text.to_string());
                }
            }
            return Ok(parts.join("\n"));
        }

        Ok(res.to_string())
    }
}
