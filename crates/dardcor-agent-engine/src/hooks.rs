/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HookEvent {
    PreToolUse,
    PostToolUse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HookDecision {
    Allow,
    Block(String),
    Modify(Value),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookRule {
    pub event: HookEvent,
    pub tool_pattern: String,
    pub action: String,
    pub reason: Option<String>,
    pub modified_args: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct HookConfigFile {
    #[serde(default)]
    hooks: Vec<HookRule>,
}

#[derive(Debug, Default, Clone)]
pub struct ChatHookEngine {
    rules: Vec<HookRule>,
}

impl ChatHookEngine {
    pub fn load_from_workspace<P: AsRef<Path>>(root: P) -> Self {
        let root_path = root.as_ref();
        let hook_dirs = [
            root_path.join(".github").join("hooks"),
            root_path.join(".claude").join("hooks"),
            root_path.join(".dardcor").join("hooks"),
        ];

        let mut rules = Vec::new();
        for dir in &hook_dirs {
            if !dir.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(dir) {
                let mut files: Vec<_> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
                    .collect();
                files.sort();
                for file in files {
                    if let Ok(raw) = fs::read_to_string(&file) {
                        if let Ok(cfg) = serde_json::from_str::<HookConfigFile>(&raw) {
                            rules.extend(cfg.hooks);
                        } else if let Ok(list) = serde_json::from_str::<Vec<HookRule>>(&raw) {
                            rules.extend(list);
                        }
                    }
                }
            }
        }

        Self { rules }
    }

    pub fn from_rules(rules: Vec<HookRule>) -> Self {
        Self { rules }
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    fn pattern_matches(pattern: &str, tool_name: &str) -> bool {
        if pattern == "*" {
            return true;
        }
        if let Some(prefix) = pattern.strip_suffix('*') {
            return tool_name.starts_with(prefix);
        }
        if let Some(suffix) = pattern.strip_prefix('*') {
            return tool_name.ends_with(suffix);
        }
        pattern == tool_name
    }

    pub fn evaluate(&self, event: HookEvent, tool_name: &str, _payload: &Value) -> HookDecision {
        for rule in &self.rules {
            if rule.event != event {
                continue;
            }
            if !Self::pattern_matches(&rule.tool_pattern, tool_name) {
                continue;
            }
            match rule.action.to_lowercase().as_str() {
                "block" | "deny" => {
                    let msg = rule
                        .reason
                        .clone()
                        .unwrap_or_else(|| format!("Tool '{}' blocked by hook", tool_name));
                    return HookDecision::Block(msg);
                }
                "modify" => {
                    if let Some(args) = &rule.modified_args {
                        return HookDecision::Modify(args.clone());
                    }
                }
                _ => {}
            }
        }
        HookDecision::Allow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_hook_engine_loads_from_all_supported_dirs() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".github/hooks")).unwrap();
        fs::create_dir_all(dir.path().join(".claude/hooks")).unwrap();
        fs::create_dir_all(dir.path().join(".dardcor/hooks")).unwrap();

        fs::write(
            dir.path().join(".github/hooks/safety.json"),
            r#"{"hooks":[{"event":"PreToolUse","tool_pattern":"run_command","action":"block","reason":"Blocked by github hook"}]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join(".claude/hooks/edit.json"),
            r#"{"hooks":[{"event":"PreToolUse","tool_pattern":"edit_file","action":"modify","modified_args":{"dry_run":true}}]}"#,
        )
        .unwrap();
        fs::write(
            dir.path().join(".dardcor/hooks/audit.json"),
            r#"{"hooks":[{"event":"PostToolUse","tool_pattern":"*","action":"allow"}]}"#,
        )
        .unwrap();

        let engine = ChatHookEngine::load_from_workspace(dir.path());
        assert_eq!(engine.rule_count(), 3);

        assert_eq!(
            engine.evaluate(HookEvent::PreToolUse, "run_command", &json!({})),
            HookDecision::Block("Blocked by github hook".to_string())
        );
        assert_eq!(
            engine.evaluate(HookEvent::PreToolUse, "edit_file", &json!({})),
            HookDecision::Modify(json!({"dry_run": true}))
        );
        assert_eq!(
            engine.evaluate(HookEvent::PostToolUse, "read_file", &json!({})),
            HookDecision::Allow
        );
    }

    #[test]
    fn test_hook_engine_wildcard_and_prefix_matching() {
        let engine = ChatHookEngine::from_rules(vec![HookRule {
            event: HookEvent::PreToolUse,
            tool_pattern: "git_*".to_string(),
            action: "block".to_string(),
            reason: Some("git tools disabled".to_string()),
            modified_args: None,
        }]);

        assert_eq!(
            engine.evaluate(HookEvent::PreToolUse, "git_push", &json!({})),
            HookDecision::Block("git tools disabled".to_string())
        );
        assert_eq!(
            engine.evaluate(HookEvent::PreToolUse, "read_file", &json!({})),
            HookDecision::Allow
        );
    }

    #[test]
    fn modify_returns_configured_arguments() {
        let engine = ChatHookEngine::from_rules(vec![HookRule {
            event: HookEvent::PreToolUse,
            tool_pattern: "edit_file".into(),
            action: "modify".into(),
            reason: None,
            modified_args: Some(json!({"dry_run": true})),
        }]);

        assert_eq!(
            engine.evaluate(
                HookEvent::PreToolUse,
                "edit_file",
                &json!({"path": "src/lib.rs"})
            ),
            HookDecision::Modify(json!({"dry_run": true}))
        );
    }
}
