/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::routes::settings::detect_cli_binary;
use crate::upstream::AppState;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path as StdPath, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliToolInfo {
    pub id: String,
    pub name: String,
    pub binary: String,
    pub config_path: String,
    pub config_type: String,
    pub installed: bool,
    pub configured: bool,
    pub binary_path: Option<String>,
    pub active_base_url: Option<String>,
    pub active_model: Option<String>,
    pub supports_auto_config: bool,
}

#[derive(Debug, Clone, Copy)]
struct ToolDef {
    id: &'static str,
    name: &'static str,
    binary: &'static str,
    config_type: &'static str,
    supports_auto_config: bool,
}

const CLI_TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "claude",
        name: "Claude Code",
        binary: "claude",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "codex",
        name: "OpenAI Codex CLI",
        binary: "codex",
        config_type: "toml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "opencode",
        name: "OpenCode",
        binary: "opencode",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "cline",
        name: "Cline",
        binary: "cline",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "kilo",
        name: "Kilo Code",
        binary: "kilo",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "roo",
        name: "Roo Code",
        binary: "roo",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "continue",
        name: "Continue",
        binary: "continue",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "cursor",
        name: "Cursor",
        binary: "cursor",
        config_type: "guide",
        supports_auto_config: false,
    },
    ToolDef {
        id: "copilot",
        name: "GitHub Copilot",
        binary: "github-copilot-cli",
        config_type: "guide",
        supports_auto_config: false,
    },
    ToolDef {
        id: "droid",
        name: "Factory Droid",
        binary: "droid",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "amp",
        name: "Amp Code",
        binary: "amp",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "qwen",
        name: "Qwen Code",
        binary: "qwen",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "deepseek-tui",
        name: "DeepSeek TUI",
        binary: "deepseek-tui",
        config_type: "toml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "openclaw",
        name: "OpenClaw",
        binary: "openclaw",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "hermes",
        name: "Hermes Agent",
        binary: "hermes",
        config_type: "yaml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "cowork",
        name: "Dardcor Cowork",
        binary: "cowork",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "grok-build",
        name: "Grok Build",
        binary: "grok",
        config_type: "toml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "devin",
        name: "Devin CLI",
        binary: "devin",
        config_type: "guide",
        supports_auto_config: false,
    },
    ToolDef {
        id: "jcode",
        name: "JCode",
        binary: "jcode",
        config_type: "toml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "pi",
        name: "Pi Coding Agent",
        binary: "pi",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "omp",
        name: "Oh My Pi",
        binary: "omp",
        config_type: "yaml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "crush",
        name: "Crush",
        binary: "crush",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "forge",
        name: "ForgeCode",
        binary: "forge",
        config_type: "toml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "smelt",
        name: "Smelt",
        binary: "smelt",
        config_type: "json",
        supports_auto_config: true,
    },
    ToolDef {
        id: "codewhale",
        name: "CodeWhale",
        binary: "codewhale",
        config_type: "toml",
        supports_auto_config: true,
    },
    ToolDef {
        id: "opendesign",
        name: "OpenDesign",
        binary: "opendesign",
        config_type: "guide",
        supports_auto_config: false,
    },
];

fn home_dir() -> PathBuf {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."))
}

fn config_path_for(tool_id: &str) -> PathBuf {
    let home = home_dir();
    let xdg = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home.join(".config"));
    match tool_id {
        "claude" => home.join(".claude").join("settings.json"),
        "codex" => home.join(".codex").join("config.toml"),
        "opencode" => xdg.join("opencode").join("opencode.json"),
        "cline" => home.join(".cline").join("data").join("globalState.json"),
        "kilo" => home
            .join(".local")
            .join("share")
            .join("kilo")
            .join("auth.json"),
        "roo" => home.join(".roo").join("config.json"),
        "continue" => home.join(".continue").join("config.json"),
        "cursor" => home.join(".cursor").join("settings.json"),
        "copilot" => xdg.join("github-copilot").join("hosts.json"),
        "droid" => home.join(".factory").join("settings.json"),
        "amp" => xdg.join("amp").join("settings.json"),
        "qwen" => home.join(".qwen").join("settings.json"),
        "deepseek-tui" => home.join(".deepseek").join("config.toml"),
        "openclaw" => home.join(".openclaw").join("openclaw.json"),
        "hermes" => home.join(".hermes").join("config.yaml"),
        "cowork" => home.join(".dardcor").join("cowork").join("config.json"),
        "grok-build" => home.join(".grok").join("config.toml"),
        "devin" => home.join(".devin").join("config.json"),
        "jcode" => home.join(".jcode").join("config.toml"),
        "pi" => home.join(".pi").join("agent").join("models.json"),
        "omp" => home.join(".omp").join("agent").join("models.yml"),
        "crush" => xdg.join("crush").join("crush.json"),
        "forge" => home.join(".forge").join("config.toml"),
        "smelt" => home.join(".smelt").join("config.json"),
        "codewhale" => home.join(".codewhale").join("config.toml"),
        "opendesign" => home.join(".opendesign").join("config.json"),
        other => xdg.join(other).join("config.json"),
    }
}

fn contains_dardcor_marker(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("dardcor-router")
        || lower.contains("dardcor router")
        || lower.contains("127.0.0.1:25128")
        || lower.contains("localhost:25128")
}

fn inspect_config_file(tool_id: &str, path: &StdPath) -> (bool, Option<String>, Option<String>) {
    let Ok(content) = fs::read_to_string(path) else {
        return (false, None, None);
    };
    if content.trim().is_empty() {
        return (false, None, None);
    }

    match tool_id {
        "claude" => {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                let base_url = val
                    .get("env")
                    .and_then(|e| e.get("ANTHROPIC_BASE_URL"))
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let model = val
                    .get("env")
                    .and_then(|e| {
                        e.get("ANTHROPIC_MODEL")
                            .or_else(|| e.get("ANTHROPIC_DEFAULT_SONNET_MODEL"))
                    })
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let configured = base_url
                    .as_deref()
                    .map(|u| contains_dardcor_marker(u) || u.contains(":25128"))
                    .unwrap_or(false);
                return (configured, base_url, model);
            }
        }
        "opencode" => {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                let prov = val.get("provider").and_then(|p| p.get("dardcor-router"));
                let base_url = prov
                    .and_then(|p| p.get("options"))
                    .and_then(|o| o.get("baseURL"))
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let model = val
                    .get("model")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim_start_matches("dardcor-router/").to_string());
                return (prov.is_some(), base_url, model);
            }
        }
        "continue" => {
            if let Ok(val) = serde_json::from_str::<Value>(&content) {
                if let Some(models) = val.get("models").and_then(|m| m.as_array()) {
                    for m in models {
                        let base = m.get("apiBase").and_then(|v| v.as_str()).unwrap_or("");
                        let title = m.get("title").and_then(|v| v.as_str()).unwrap_or("");
                        if contains_dardcor_marker(base) || contains_dardcor_marker(title) {
                            return (
                                true,
                                Some(base.to_string()),
                                m.get("model").and_then(|v| v.as_str()).map(str::to_owned),
                            );
                        }
                    }
                }
                return (false, None, None);
            }
        }
        "codex" => {
            let configured = content.contains("model_provider = \"dardcor-router\"")
                || content.contains("[model_providers.dardcor-router]");
            let base_url = extract_toml_str(&content, "base_url");
            let model = extract_toml_str(&content, "model");
            return (configured, base_url, model);
        }
        _ => {
            let configured = contains_dardcor_marker(&content);
            let base_url = if configured {
                extract_any_url(&content)
            } else {
                None
            };
            let model = extract_toml_str(&content, "model").or_else(|| {
                serde_json::from_str::<Value>(&content).ok().and_then(|v| {
                    v.get("model")
                        .or_else(|| v.get("openAiModelId"))
                        .and_then(|m| m.as_str())
                        .map(str::to_owned)
                })
            });
            return (configured, base_url, model);
        }
    }

    (contains_dardcor_marker(&content), None, None)
}

fn extract_toml_str(content: &str, key: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(val) = rest.strip_prefix('=') {
                let cleaned = val.trim().trim_matches('"').trim_matches('\'');
                if !cleaned.is_empty() {
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    None
}

fn extract_any_url(content: &str) -> Option<String> {
    for token in content.split(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',') {
        if (token.starts_with("http://") || token.starts_with("https://"))
            && (token.contains("25128") || token.contains("dardcor"))
        {
            return Some(token.to_string());
        }
    }
    None
}

pub fn inspect_cli_tool(tool_id: &str) -> Option<CliToolInfo> {
    let def = CLI_TOOLS
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(tool_id))?;
    let binary_path = detect_cli_binary(def.binary);
    let cfg_path = config_path_for(def.id);
    let (configured, active_base_url, active_model) = inspect_config_file(def.id, &cfg_path);
    let installed = binary_path.is_some() || cfg_path.exists();
    Some(CliToolInfo {
        id: def.id.to_string(),
        name: def.name.to_string(),
        binary: def.binary.to_string(),
        config_path: cfg_path.to_string_lossy().to_string(),
        config_type: def.config_type.to_string(),
        installed,
        configured,
        binary_path,
        active_base_url,
        active_model,
        supports_auto_config: def.supports_auto_config,
    })
}

pub fn list_all_cli_tools() -> Vec<CliToolInfo> {
    CLI_TOOLS
        .iter()
        .filter_map(|t| inspect_cli_tool(t.id))
        .collect()
}

fn backup_file(path: &StdPath) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let bak = PathBuf::from(format!("{}.bak", path.display()));
    fs::copy(path, &bak)
        .map_err(|e| format!("Failed to create backup {}: {}", bak.display(), e))?;
    Ok(Some(bak))
}

fn write_text_file(path: &StdPath, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create directory {}: {}", parent.display(), e))?;
    }
    fs::write(path, content).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

fn normalize_v1_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        trimmed.to_string()
    } else {
        format!("{}/v1", trimmed)
    }
}

fn normalize_root_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    trimmed.strip_suffix("/v1").unwrap_or(trimmed).to_string()
}

pub fn apply_cli_tool_config(
    tool_id: &str,
    base_url: &str,
    api_key: &str,
    model: &str,
) -> Result<Value, String> {
    let def = CLI_TOOLS
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(tool_id))
        .ok_or_else(|| format!("Unknown CLI tool: {}", tool_id))?;

    let path = config_path_for(def.id);
    let v1_url = normalize_v1_url(base_url);
    let root_url = normalize_root_url(base_url);
    let effective_key = if api_key.trim().is_empty() {
        "sk-dardcor-local"
    } else {
        api_key.trim()
    };
    let effective_model = if model.trim().is_empty() {
        "openai/gpt-4o"
    } else {
        model.trim()
    };

    if !def.supports_auto_config {
        return Ok(json!({
            "applied": false,
            "tool": def.id,
            "configPath": path.to_string_lossy().to_string(),
            "guide": {
                "baseUrl": v1_url,
                "apiKey": effective_key,
                "model": effective_model,
                "message": format!("Configure {} manually using OpenAI-compatible Base URL {}", def.name, v1_url)
            }
        }));
    }

    let backup_path = backup_file(&path)?;

    match def.id {
        "claude" => {
            let mut root: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({}));
            if !root.is_object() {
                root = json!({});
            }
            let env_obj = root
                .as_object_mut()
                .unwrap()
                .entry("env".to_string())
                .or_insert_with(|| json!({}));
            if let Some(env_map) = env_obj.as_object_mut() {
                env_map.insert("ANTHROPIC_BASE_URL".to_string(), json!(root_url));
                env_map.insert("ANTHROPIC_AUTH_TOKEN".to_string(), json!(effective_key));
                env_map.insert("ANTHROPIC_MODEL".to_string(), json!(effective_model));
                env_map.insert(
                    "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
                    json!(effective_model),
                );
                env_map.insert(
                    "ANTHROPIC_DEFAULT_OPUS_MODEL".to_string(),
                    json!(effective_model),
                );
                env_map.insert(
                    "ANTHROPIC_DEFAULT_HAIKU_MODEL".to_string(),
                    json!(effective_model),
                );
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            write_text_file(&path, &out)?;
        }
        "codex" => {
            let existing = fs::read_to_string(&path).unwrap_or_default();
            let cleaned =
                strip_managed_block(&existing, "# BEGIN DARDCOR-ROUTER", "# END DARDCOR-ROUTER");
            let mut body = String::new();
            body.push_str("# BEGIN DARDCOR-ROUTER\n");
            body.push_str(&format!("model = \"{}\"\n", effective_model));
            body.push_str("model_provider = \"dardcor-router\"\n\n");
            body.push_str("[model_providers.dardcor-router]\n");
            body.push_str("name = \"Dardcor Router\"\n");
            body.push_str(&format!("base_url = \"{}\"\n", v1_url));
            body.push_str("wire_api = \"responses\"\n");
            body.push_str(&format!(
                "http_headers = {{ Authorization = \"Bearer {}\" }}\n",
                effective_key
            ));
            body.push_str("# END DARDCOR-ROUTER\n");
            if !cleaned.trim().is_empty() {
                body.push('\n');
                body.push_str(cleaned.trim());
                body.push('\n');
            }
            write_text_file(&path, &body)?;
            let auth_path = home_dir().join(".codex").join("auth.json");
            let mut auth_val: Value = fs::read_to_string(&auth_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({}));
            if let Some(m) = auth_val.as_object_mut() {
                m.insert("OPENAI_API_KEY".to_string(), json!(effective_key));
            }
            if let Ok(s) = serde_json::to_string_pretty(&auth_val) {
                let _ = write_text_file(&auth_path, &s);
            }
        }
        "opencode" => {
            let mut root: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({}));
            if !root.is_object() {
                root = json!({});
            }
            let obj = root.as_object_mut().unwrap();
            obj.insert(
                "model".to_string(),
                json!(format!("dardcor-router/{}", effective_model)),
            );
            let providers = obj
                .entry("provider".to_string())
                .or_insert_with(|| json!({}));
            if let Some(pm) = providers.as_object_mut() {
                pm.insert(
                    "dardcor-router".to_string(),
                    json!({
                        "npm": "@ai-sdk/openai-compatible",
                        "name": "Dardcor Router",
                        "options": {
                            "baseURL": v1_url,
                            "apiKey": effective_key
                        },
                        "models": {
                            effective_model: { "name": effective_model }
                        }
                    }),
                );
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            write_text_file(&path, &out)?;
        }
        "continue" => {
            let mut root: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({ "models": [] }));
            if !root.is_object() {
                root = json!({ "models": [] });
            }
            let models_arr = root
                .as_object_mut()
                .unwrap()
                .entry("models".to_string())
                .or_insert_with(|| json!([]));
            if let Some(arr) = models_arr.as_array_mut() {
                arr.retain(|m| {
                    m.get("title")
                        .and_then(|v| v.as_str())
                        .map(|t| !t.contains("Dardcor Router"))
                        .unwrap_or(true)
                });
                arr.insert(
                    0,
                    json!({
                        "title": format!("Dardcor Router ({})", effective_model),
                        "provider": "openai",
                        "model": effective_model,
                        "apiBase": v1_url,
                        "apiKey": effective_key
                    }),
                );
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            write_text_file(&path, &out)?;
        }
        "cline" => {
            let mut root: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({}));
            if let Some(m) = root.as_object_mut() {
                m.insert("apiProvider".to_string(), json!("openai"));
                m.insert("openAiBaseUrl".to_string(), json!(v1_url));
                m.insert("openAiModelId".to_string(), json!(effective_model));
                m.insert("_managedBy".to_string(), json!("dardcor-router"));
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            write_text_file(&path, &out)?;
        }
        "pi" => {
            let mut root: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({ "providers": {} }));
            if let Some(obj) = root.as_object_mut() {
                let providers = obj
                    .entry("providers".to_string())
                    .or_insert_with(|| json!({}));
                if let Some(pm) = providers.as_object_mut() {
                    pm.insert(
                        "dardcor-router".to_string(),
                        json!({
                            "baseUrl": v1_url,
                            "apiKey": effective_key,
                            "api": "openai-completions",
                            "models": [{ "id": effective_model, "name": effective_model }]
                        }),
                    );
                }
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            write_text_file(&path, &out)?;
        }
        "crush" => {
            let mut root: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({ "providers": {} }));
            if let Some(obj) = root.as_object_mut() {
                let providers = obj
                    .entry("providers".to_string())
                    .or_insert_with(|| json!({}));
                if let Some(pm) = providers.as_object_mut() {
                    pm.insert(
                        "dardcor-router".to_string(),
                        json!({
                            "type": "openai-compat",
                            "base_url": v1_url,
                            "api_key": effective_key,
                            "models": [{ "id": effective_model, "name": effective_model }]
                        }),
                    );
                }
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            write_text_file(&path, &out)?;
        }
        "droid" | "openclaw" | "smelt" | "kilo" | "roo" | "amp" | "qwen" | "cowork" => {
            let mut root: Value = fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| json!({}));
            if let Some(m) = root.as_object_mut() {
                m.insert("_managedBy".to_string(), json!("dardcor-router"));
                m.insert("provider".to_string(), json!("dardcor-router"));
                m.insert("baseUrl".to_string(), json!(v1_url));
                m.insert("apiKey".to_string(), json!(effective_key));
                m.insert("model".to_string(), json!(effective_model));
            }
            let out = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
            write_text_file(&path, &out)?;
        }
        "deepseek-tui" | "forge" | "codewhale" | "jcode" | "grok-build" => {
            let existing = fs::read_to_string(&path).unwrap_or_default();
            let cleaned =
                strip_managed_block(&existing, "# BEGIN DARDCOR-ROUTER", "# END DARDCOR-ROUTER");
            let mut body = String::new();
            body.push_str("# BEGIN DARDCOR-ROUTER\n");
            body.push_str("# managed by Dardcor Router\n");
            body.push_str("[openai]\n");
            body.push_str(&format!("base_url = \"{}\"\n", v1_url));
            body.push_str(&format!("api_key = \"{}\"\n", effective_key));
            body.push_str(&format!("model = \"{}\"\n", effective_model));
            body.push_str("# END DARDCOR-ROUTER\n");
            if !cleaned.trim().is_empty() {
                body.push('\n');
                body.push_str(cleaned.trim());
                body.push('\n');
            }
            write_text_file(&path, &body)?;
        }
        "hermes" | "omp" => {
            let existing = fs::read_to_string(&path).unwrap_or_default();
            let cleaned =
                strip_managed_block(&existing, "# BEGIN DARDCOR-ROUTER", "# END DARDCOR-ROUTER");
            let mut body = String::new();
            body.push_str("# BEGIN DARDCOR-ROUTER\n");
            body.push_str("provider: dardcor-router\n");
            body.push_str(&format!("base_url: \"{}\"\n", v1_url));
            body.push_str(&format!("api_key: \"{}\"\n", effective_key));
            body.push_str(&format!("model: \"{}\"\n", effective_model));
            body.push_str("# END DARDCOR-ROUTER\n");
            if !cleaned.trim().is_empty() {
                body.push('\n');
                body.push_str(cleaned.trim());
                body.push('\n');
            }
            write_text_file(&path, &body)?;
        }
        _ => {}
    }

    Ok(json!({
        "applied": true,
        "tool": def.id,
        "configPath": path.to_string_lossy().to_string(),
        "backupPath": backup_path.map(|p| p.to_string_lossy().to_string()),
        "baseUrl": v1_url,
        "model": effective_model
    }))
}

pub fn reset_cli_tool_config(tool_id: &str) -> Result<Value, String> {
    let def = CLI_TOOLS
        .iter()
        .find(|t| t.id.eq_ignore_ascii_case(tool_id))
        .ok_or_else(|| format!("Unknown CLI tool: {}", tool_id))?;

    let path = config_path_for(def.id);
    let bak = PathBuf::from(format!("{}.bak", path.display()));
    if bak.exists() {
        fs::copy(&bak, &path)
            .map_err(|e| format!("Failed to restore backup {}: {}", bak.display(), e))?;
        let _ = fs::remove_file(&bak);
        return Ok(json!({
            "reset": true,
            "restoredFromBackup": true,
            "tool": def.id,
            "configPath": path.to_string_lossy().to_string()
        }));
    }

    if !path.exists() {
        return Ok(json!({
            "reset": true,
            "restoredFromBackup": false,
            "tool": def.id,
            "configPath": path.to_string_lossy().to_string()
        }));
    }

    match def.id {
        "claude" => {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(mut val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(env_map) = val.get_mut("env").and_then(|e| e.as_object_mut()) {
                        for k in [
                            "ANTHROPIC_BASE_URL",
                            "ANTHROPIC_AUTH_TOKEN",
                            "ANTHROPIC_MODEL",
                            "ANTHROPIC_DEFAULT_SONNET_MODEL",
                            "ANTHROPIC_DEFAULT_OPUS_MODEL",
                            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
                        ] {
                            env_map.remove(k);
                        }
                    }
                    if let Ok(s) = serde_json::to_string_pretty(&val) {
                        write_text_file(&path, &s)?;
                    }
                }
            }
        }
        "opencode" | "pi" | "crush" => {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(mut val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(pm) = val.get_mut("provider").and_then(|p| p.as_object_mut()) {
                        pm.remove("dardcor-router");
                    }
                    if let Some(pm) = val.get_mut("providers").and_then(|p| p.as_object_mut()) {
                        pm.remove("dardcor-router");
                    }
                    if val
                        .get("model")
                        .and_then(|v| v.as_str())
                        .map(|m| m.starts_with("dardcor-router/"))
                        .unwrap_or(false)
                    {
                        if let Some(obj) = val.as_object_mut() {
                            obj.remove("model");
                        }
                    }
                    if let Ok(s) = serde_json::to_string_pretty(&val) {
                        write_text_file(&path, &s)?;
                    }
                }
            }
        }
        "continue" => {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(mut val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(arr) = val.get_mut("models").and_then(|m| m.as_array_mut()) {
                        arr.retain(|m| {
                            m.get("title")
                                .and_then(|v| v.as_str())
                                .map(|t| !t.contains("Dardcor Router"))
                                .unwrap_or(true)
                        });
                    }
                    if let Ok(s) = serde_json::to_string_pretty(&val) {
                        write_text_file(&path, &s)?;
                    }
                }
            }
        }
        "codex" | "deepseek-tui" | "forge" | "codewhale" | "jcode" | "grok-build" | "hermes"
        | "omp" => {
            if let Ok(raw) = fs::read_to_string(&path) {
                let cleaned =
                    strip_managed_block(&raw, "# BEGIN DARDCOR-ROUTER", "# END DARDCOR-ROUTER");
                write_text_file(&path, &cleaned)?;
            }
        }
        _ => {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(mut val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(m) = val.as_object_mut() {
                        m.remove("_managedBy");
                        if m.get("provider").and_then(|v| v.as_str()) == Some("dardcor-router") {
                            m.remove("provider");
                        }
                        if m.get("baseUrl")
                            .and_then(|v| v.as_str())
                            .map(contains_dardcor_marker)
                            .unwrap_or(false)
                        {
                            m.remove("baseUrl");
                        }
                        if m.get("openAiBaseUrl")
                            .and_then(|v| v.as_str())
                            .map(contains_dardcor_marker)
                            .unwrap_or(false)
                        {
                            m.remove("openAiBaseUrl");
                        }
                    }
                    if let Ok(s) = serde_json::to_string_pretty(&val) {
                        write_text_file(&path, &s)?;
                    }
                }
            }
        }
    }

    Ok(json!({
        "reset": true,
        "restoredFromBackup": false,
        "tool": def.id,
        "configPath": path.to_string_lossy().to_string()
    }))
}

fn strip_managed_block(content: &str, start_marker: &str, end_marker: &str) -> String {
    let mut out = Vec::new();
    let mut skipping = false;
    for line in content.lines() {
        if line.trim() == start_marker {
            skipping = true;
            continue;
        }
        if line.trim() == end_marker {
            skipping = false;
            continue;
        }
        if !skipping {
            out.push(line);
        }
    }
    out.join("\n")
}

pub async fn get_cli_tools_all_statuses() -> impl IntoResponse {
    let tools = list_all_cli_tools();
    let mut map = serde_json::Map::new();
    for t in &tools {
        map.insert(
            t.id.clone(),
            json!({
                "id": t.id,
                "name": t.name,
                "binary": t.binary,
                "configPath": t.config_path,
                "configType": t.config_type,
                "installed": t.installed,
                "configured": t.configured,
                "path": t.binary_path,
                "activeBaseUrl": t.active_base_url,
                "activeModel": t.active_model,
                "supportsAutoConfig": t.supports_auto_config
            }),
        );
    }
    (StatusCode::OK, Json(Value::Object(map)))
}

pub async fn get_cli_tool_settings(Path(tool): Path<String>) -> impl IntoResponse {
    let clean_tool = tool.trim_end_matches("-settings");
    if let Some(info) = inspect_cli_tool(clean_tool) {
        (StatusCode::OK, Json(json!(info)))
    } else {
        let found = detect_cli_binary(clean_tool);
        (
            StatusCode::OK,
            Json(json!({
                "id": clean_tool,
                "installed": found.is_some(),
                "configured": false,
                "path": found
            })),
        )
    }
}

pub async fn apply_cli_tool_route(
    State(state): State<Arc<AppState>>,
    Path(tool): Path<String>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    let clean_tool = tool.trim_end_matches("-settings");
    let settings = state.store.get_settings();
    let default_base = format!("http://127.0.0.1:{}", settings.port);
    let base_url = payload
        .get("baseUrl")
        .or_else(|| payload.get("base_url"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&default_base);
    let api_key = payload
        .get("apiKey")
        .or_else(|| payload.get("api_key"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let default_model = settings
        .default_model
        .unwrap_or_else(|| "openai/gpt-4o".to_string());
    let model = payload
        .get("model")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&default_model);

    match apply_cli_tool_config(clean_tool, base_url, api_key, model) {
        Ok(val) => {
            state.store.push_log(
                "OK",
                format!("Applied Dardcor Router config to CLI tool '{}'", clean_tool),
            );
            (StatusCode::OK, Json(val))
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))),
    }
}

pub async fn reset_cli_tool_route(
    State(state): State<Arc<AppState>>,
    Path(tool): Path<String>,
) -> impl IntoResponse {
    let clean_tool = tool.trim_end_matches("-settings");
    match reset_cli_tool_config(clean_tool) {
        Ok(val) => {
            state.store.push_log(
                "INFO",
                format!("Reset CLI tool '{}' configuration", clean_tool),
            );
            (StatusCode::OK, Json(val))
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_26_cli_tools_registered() {
        let all = list_all_cli_tools();
        assert_eq!(all.len(), 26);
        assert!(all.iter().any(|t| t.id == "claude"));
        assert!(all.iter().any(|t| t.id == "codex"));
        assert!(all.iter().any(|t| t.id == "opencode"));
        assert!(all.iter().any(|t| t.id == "opendesign"));
    }
}
