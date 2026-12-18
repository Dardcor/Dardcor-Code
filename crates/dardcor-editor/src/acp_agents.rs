/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Pseudo agent id for the built-in (router-backed) chat agent. It stays
/// available until the ACP driver reaches parity; external ACP agents are
/// selected by their own ids.
pub const BUILTIN_AGENT_ID: &str = "builtin";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDef {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub icon_id: String,
    /// Short label shown in the picker, e.g. "ACP native" or "via codex-acp".
    pub transport: String,
    /// Shown when the binary is not detected.
    pub install_hint: String,
}

fn template(
    id: &str,
    name: &str,
    command: &str,
    args: &[&str],
    icon_id: &str,
    transport: &str,
    install_hint: &str,
) -> AgentDef {
    AgentDef {
        id: id.to_string(),
        name: name.to_string(),
        command: command.to_string(),
        args: args.iter().map(|s| s.to_string()).collect(),
        env: HashMap::new(),
        icon_id: icon_id.to_string(),
        transport: transport.to_string(),
        install_hint: install_hint.to_string(),
    }
}

/// Agent templates known up front. Detection is generic: whichever of these
/// binaries (or custom definitions) is found on PATH ever becomes selectable,
/// so no per-agent code is needed to list an agent here.
pub fn builtin_templates() -> Vec<AgentDef> {
    vec![
        template(
            "opencode",
            "OpenCode",
            "opencode",
            &["acp"],
            "opencode",
            "ACP native",
            "Install OpenCode: https://opencode.ai",
        ),
        template(
            "antigravity",
            "Antigravity",
            "agy",
            &["acp"],
            "antigravity",
            "ACP native",
            "Install the Antigravity CLI (agy)",
        ),
        template(
            "codex",
            "Codex",
            "codex-acp",
            &[],
            "codex",
            "via codex-acp",
            "Install the codex-acp adapter (Zed); the codex CLI alone does not speak ACP",
        ),
        template(
            "claude-code",
            "Claude Code",
            "claude-agent-acp",
            &[],
            "claude",
            "via claude-agent-acp",
            "Install the claude-agent-acp adapter (Zed)",
        ),
        template(
            "gemini-cli",
            "Gemini CLI",
            "gemini",
            &["--experimental-acp"],
            "gemini",
            "ACP native",
            "Install the Gemini CLI",
        ),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedAgent {
    pub def: AgentDef,
    pub binary_path: Option<PathBuf>,
}

impl DetectedAgent {
    pub fn installed(&self) -> bool {
        self.binary_path.is_some()
    }
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn resolve_binary_in(command: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let cmd = command.trim();
    if cmd.is_empty() {
        return None;
    }
    if cmd.contains('/') || cmd.contains('\\') {
        let p = PathBuf::from(cmd);
        return is_executable(&p).then_some(p);
    }
    dirs.iter().map(|d| d.join(cmd)).find(|p| is_executable(p))
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

pub fn default_path_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    if let Some(home) = home_dir() {
        for extra in [".local/bin", ".bun/bin", ".cargo/bin"] {
            dirs.push(home.join(extra));
        }
    }
    dirs
}

pub fn detect_agents_in(defs: Vec<AgentDef>, dirs: &[PathBuf]) -> Vec<DetectedAgent> {
    let mut detected: Vec<DetectedAgent> = defs
        .into_iter()
        .map(|def| {
            let binary_path = resolve_binary_in(&def.command, dirs);
            DetectedAgent { def, binary_path }
        })
        .collect();
    detected.sort_by(|a, b| {
        b.installed()
            .cmp(&a.installed())
            .then_with(|| a.def.name.cmp(&b.def.name))
    });
    detected
}

pub fn default_agents_dir() -> PathBuf {
    home_dir()
        .map(|h| h.join(".dardcor"))
        .unwrap_or_else(|| PathBuf::from(".dardcor"))
}

pub fn custom_agents_path(dir: &Path) -> PathBuf {
    dir.join("agents.json")
}

fn parse_agent_value(v: &Value) -> Option<AgentDef> {
    let obj = v.as_object()?;
    let id = obj.get("id")?.as_str()?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let command = obj.get("command")?.as_str()?.trim().to_string();
    if command.is_empty() {
        return None;
    }
    let str_field = |key: &str, fallback: &str| -> String {
        obj.get(key)
            .and_then(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    };
    let args = obj
        .get("args")
        .and_then(|x| x.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let mut env = HashMap::new();
    if let Some(env_obj) = obj.get("env").and_then(|x| x.as_object()) {
        for (k, val) in env_obj {
            if let Some(s) = val.as_str() {
                env.insert(k.clone(), s.to_string());
            }
        }
    }
    Some(AgentDef {
        name: str_field("name", &id),
        icon_id: str_field("icon", &id),
        transport: str_field("transport", "ACP custom"),
        install_hint: str_field("installHint", ""),
        id,
        command,
        args,
        env,
    })
}

pub fn load_custom_agents(path: &Path) -> Vec<AgentDef> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    items
        .iter()
        .filter_map(parse_agent_value)
        .filter(|d| seen.insert(d.id.clone()))
        .collect()
}

// Exercised by tests now; the Agents page form (next phase) is the UI caller.
#[allow(dead_code)]
pub fn save_custom_agents_to(path: &Path, defs: &[AgentDef]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let items: Vec<Value> = defs
        .iter()
        .map(|d| {
            json!({
                "id": d.id,
                "name": d.name,
                "command": d.command,
                "args": d.args,
                "env": d.env,
                "icon": d.icon_id,
                "transport": d.transport,
                "installHint": d.install_hint,
            })
        })
        .collect();
    let body = serde_json::to_string_pretty(&Value::Array(items)).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

// Exercised by tests now; the Agents page form (next phase) is the UI caller.
#[allow(dead_code)]
pub fn add_custom_agent_to(dir: &Path, def: AgentDef) -> Result<AgentDef, String> {
    if def.id.trim().is_empty() {
        return Err("Agent id cannot be empty".to_string());
    }
    if def.command.trim().is_empty() {
        return Err("Agent command cannot be empty".to_string());
    }
    let path = custom_agents_path(dir);
    let mut existing = load_custom_agents(&path);
    if existing.iter().any(|d| d.id == def.id) {
        return Err(format!("Agent id '{}' already exists", def.id));
    }
    existing.push(def.clone());
    save_custom_agents_to(&path, &existing)?;
    Ok(def)
}

/// Merge custom definitions over the builtins: a custom entry with the same
/// id replaces the template in place, new ids append in file order.
pub fn merge_templates(mut base: Vec<AgentDef>, custom: Vec<AgentDef>) -> Vec<AgentDef> {
    for entry in custom {
        if let Some(pos) = base.iter().position(|d| d.id == entry.id) {
            base[pos] = entry;
        } else {
            base.push(entry);
        }
    }
    base
}

pub fn detect_agents() -> Vec<DetectedAgent> {
    let custom = load_custom_agents(&custom_agents_path(&default_agents_dir()));
    let defs = merge_templates(builtin_templates(), custom);
    detect_agents_in(defs, &default_path_dirs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_executable(dir: &Path, name: &str) {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perm = std::fs::metadata(&path).unwrap().permissions();
            perm.set_mode(0o755);
            std::fs::set_permissions(&path, perm).unwrap();
        }
    }

    #[test]
    fn resolve_binary_searches_dirs_and_rejects_non_executables() {
        let dir = tempfile::tempdir().unwrap();
        write_executable(dir.path(), "agy");
        std::fs::write(dir.path().join("plain-file"), "x").unwrap();

        assert_eq!(
            resolve_binary_in("agy", &[dir.path().to_path_buf()]),
            Some(dir.path().join("agy"))
        );
        assert_eq!(resolve_binary_in("plain-file", &[dir.path().to_path_buf()]), None);
        assert_eq!(resolve_binary_in("missing-tool", &[dir.path().to_path_buf()]), None);
        assert_eq!(resolve_binary_in("", &[dir.path().to_path_buf()]), None);
    }

    #[test]
    fn detect_agents_orders_installed_first() {
        let dir = tempfile::tempdir().unwrap();
        write_executable(dir.path(), "agy");
        let detected = detect_agents_in(builtin_templates(), &[dir.path().to_path_buf()]);

        assert!(detected[0].installed());
        assert_eq!(detected[0].def.id, "antigravity");
        assert_eq!(detected.iter().filter(|d| d.installed()).count(), 1);
        assert!(detected.iter().any(|d| d.def.id == "codex" && !d.installed()));
        assert!(detected
            .iter()
            .find(|d| d.def.id == "codex")
            .unwrap()
            .def
            .install_hint
            .contains("codex-acp"));
    }

    #[test]
    fn custom_agents_roundtrip_dedup_and_template_merge() {
        let dir = tempfile::tempdir().unwrap();
        let custom = AgentDef {
            id: "my-agent".to_string(),
            name: "My Agent".to_string(),
            command: "my-agent-bin".to_string(),
            args: vec!["acp".to_string()],
            env: HashMap::from([("FOO".to_string(), "bar".to_string())]),
            icon_id: "my-agent".to_string(),
            transport: "ACP custom".to_string(),
            install_hint: String::new(),
        };
        let saved = add_custom_agent_to(dir.path(), custom.clone()).unwrap();
        assert_eq!(saved.id, "my-agent");
        assert!(add_custom_agent_to(dir.path(), custom.clone()).is_err());

        let loaded = load_custom_agents(&custom_agents_path(dir.path()));
        assert_eq!(loaded, vec![custom]);

        let merged = merge_templates(builtin_templates(), loaded);
        assert_eq!(merged.len(), 6);
        assert_eq!(merged.last().unwrap().id, "my-agent");

        let override_def = AgentDef {
            command: "agy-next".to_string(),
            ..builtin_templates()
                .into_iter()
                .find(|d| d.id == "antigravity")
                .unwrap()
        };
        let merged = merge_templates(builtin_templates(), vec![override_def]);
        assert_eq!(merged.len(), 5);
        assert_eq!(
            merged.iter().find(|d| d.id == "antigravity").unwrap().command,
            "agy-next"
        );
    }
}
