/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::providers::{parse_model_ref, ProviderRegistry};
use crate::store::{ProviderNode, RouterStore};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub provider_id: String,
    pub model: String,
    pub custom_node: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedComboPlan {
    pub strategy: String,
    pub targets: Vec<ResolvedTarget>,
    pub judge: Option<ResolvedTarget>,
    pub combo_name: Option<String>,
}

pub fn strip_model_modifiers(raw: &str) -> (String, Option<String>) {
    let mut s = raw.trim().to_string();
    let mut thinking_override: Option<String> = None;

    if let Some(stripped) = s.strip_suffix("[1m]").or_else(|| s.strip_suffix("[1M]")) {
        s = stripped.trim().to_string();
    }

    if let Some(open) = s.rfind('(') {
        if s.ends_with(')') && open > 0 {
            let suffix = s[open + 1..s.len() - 1].trim().to_ascii_lowercase();
            let valid = matches!(
                suffix.as_str(),
                "none"
                    | "off"
                    | "auto"
                    | "minimal"
                    | "low"
                    | "medium"
                    | "high"
                    | "xhigh"
                    | "max"
                    | "ultra"
            ) || (!suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()));
            if valid {
                thinking_override = Some(suffix);
                s = s[..open].trim().to_string();
            }
        }
    }

    (s, thinking_override)
}

fn infer_provider_from_model_name(model: &str) -> &'static str {
    let lower = model.to_lowercase();
    if lower.starts_with("claude") {
        "anthropic"
    } else if lower == "big-pickle"
        || lower.ends_with("-free")
        || lower.starts_with("tinsel-")
        || lower.starts_with("subq-")
        || lower.starts_with("seaglass-")
    {
        "opencode"
    } else if lower.starts_with("gemini") {
        "gemini"
    } else if lower.starts_with("deepseek") {
        "deepseek"
    } else if lower.starts_with("grok") {
        "xai"
    } else if lower.starts_with("mistral")
        || lower.starts_with("codestral")
        || lower.starts_with("pixtral")
    {
        "mistral"
    } else if lower.starts_with("command-") {
        "cohere"
    } else if lower.starts_with("sonar") {
        "perplexity"
    } else if lower.starts_with("qwen") {
        "alicode-intl"
    } else if lower.starts_with("glm") {
        "glm"
    } else if lower.starts_with("minimax") {
        "minimax"
    } else if lower.starts_with("kimi") || lower.starts_with("moonshot") {
        "kimi"
    } else if lower.contains(':') {
        "ollama-local"
    } else {
        "openai"
    }
}

fn find_custom_node<'a>(nodes: &'a [ProviderNode], prefix: &str) -> Option<&'a ProviderNode> {
    let lower = prefix.to_lowercase();
    nodes.iter().find(|n| {
        n.id.to_lowercase() == lower
            || n.prefix
                .as_deref()
                .map(|p| p.to_lowercase() == lower)
                .unwrap_or(false)
    })
}

pub fn resolve_combo_plan(
    store: &RouterStore,
    registry: &ProviderRegistry,
    raw_model: &str,
) -> ResolvedComboPlan {
    let trimmed = raw_model.trim();
    if let Some(combo) = store.get_combo_by_name(trimmed) {
        let settings = store.get_settings();
        let strategy = combo
            .kind
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&settings.combo_strategy)
            .to_lowercase();

        let mut visited = HashSet::new();
        visited.insert(trimmed.to_lowercase());
        let mut member_targets = Vec::new();
        for member in combo.model_strings() {
            resolve_inner(store, registry, &member, &mut visited, &mut member_targets);
        }

        let judge = if strategy == "fusion" {
            combo.judge_model().and_then(|jm| {
                let mut j_visited = HashSet::new();
                let mut j_out = Vec::new();
                resolve_inner(store, registry, &jm, &mut j_visited, &mut j_out);
                j_out.into_iter().next()
            })
        } else {
            None
        };

        if strategy == "round-robin" && member_targets.len() > 1 {
            let rot = store.next_round_robin_index(
                &format!("combo:{}", combo.name.to_lowercase()),
                member_targets.len(),
                settings.combo_sticky_limit,
            );
            member_targets.rotate_left(rot);
        }

        return ResolvedComboPlan {
            strategy,
            targets: member_targets,
            judge,
            combo_name: Some(combo.name),
        };
    }

    let targets = resolve_targets(store, registry, trimmed);
    ResolvedComboPlan {
        strategy: "fallback".to_string(),
        targets,
        judge: None,
        combo_name: None,
    }
}

pub fn resolve_targets(
    store: &RouterStore,
    registry: &ProviderRegistry,
    raw_model: &str,
) -> Vec<ResolvedTarget> {
    let mut visited = HashSet::new();
    let mut out = Vec::new();
    resolve_inner(store, registry, raw_model.trim(), &mut visited, &mut out);
    out
}

fn resolve_inner(
    store: &RouterStore,
    registry: &ProviderRegistry,
    raw_model: &str,
    visited: &mut HashSet<String>,
    out: &mut Vec<ResolvedTarget>,
) {
    if raw_model.is_empty() || !visited.insert(raw_model.to_lowercase()) {
        return;
    }

    if let Some(combo) = store.get_combo_by_name(raw_model) {
        let settings = store.get_settings();
        let strategy = combo
            .kind
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&settings.combo_strategy)
            .to_lowercase();
        let mut sub_targets = Vec::new();
        for member in combo.model_strings() {
            resolve_inner(store, registry, &member, visited, &mut sub_targets);
        }
        if strategy == "round-robin" && sub_targets.len() > 1 {
            let rot = store.next_round_robin_index(
                &format!("combo:{}", combo.name.to_lowercase()),
                sub_targets.len(),
                settings.combo_sticky_limit,
            );
            sub_targets.rotate_left(rot);
        }
        out.extend(sub_targets);
        return;
    }

    let aliases = store.get_aliases();
    if let Some(target_alias) = aliases.model_aliases.get(raw_model) {
        resolve_inner(store, registry, target_alias, visited, out);
        return;
    }

    let nodes = store.list_nodes();
    let (prefix_opt, model_part) = parse_model_ref(raw_model);

    if let Some(prefix) = prefix_opt {
        if let Some(canonical_id) = registry.resolve_provider_id(&prefix) {
            if !store.is_model_disabled(canonical_id, &model_part) {
                out.push(ResolvedTarget {
                    provider_id: canonical_id.to_string(),
                    model: model_part,
                    custom_node: None,
                });
            }
            return;
        }

        if let Some(node) = find_custom_node(&nodes, &prefix) {
            out.push(ResolvedTarget {
                provider_id: node.id.clone(),
                model: model_part,
                custom_node: Some(node.id.clone()),
            });
            return;
        }

        if prefix.starts_with("openai-compatible-") || prefix.starts_with("anthropic-compatible-") {
            out.push(ResolvedTarget {
                provider_id: prefix.clone(),
                model: model_part,
                custom_node: Some(prefix),
            });
            return;
        }

        out.push(ResolvedTarget {
            provider_id: prefix,
            model: model_part,
            custom_node: None,
        });
        return;
    }

    if let Some(target_alias) = aliases.model_aliases.get(&model_part) {
        resolve_inner(store, registry, target_alias, visited, out);
        return;
    }

    let active_connections = store.list_connections();
    let mut catalog_providers = registry.find_providers_for_model(&model_part);
    if catalog_providers.is_empty() {
        let (stripped, _) = strip_model_modifiers(&model_part);
        if stripped != model_part {
            catalog_providers = registry.find_providers_for_model(&stripped);
        }
    }
    for prov in &catalog_providers {
        let has_conn = active_connections
            .iter()
            .any(|c| c.is_active && c.provider.eq_ignore_ascii_case(&prov.id));
        if has_conn && !store.is_model_disabled(&prov.id, &model_part) {
            out.push(ResolvedTarget {
                provider_id: prov.id.clone(),
                model: model_part.clone(),
                custom_node: None,
            });
        }
    }
    if out.is_empty() {
        for prov in &catalog_providers {
            if prov.no_auth
                && store.is_provider_enabled(&prov.id)
                && !store.is_model_disabled(&prov.id, &model_part)
            {
                out.push(ResolvedTarget {
                    provider_id: prov.id.clone(),
                    model: model_part.clone(),
                    custom_node: None,
                });
            }
        }
    }

    if !out.is_empty() {
        return;
    }

    let inferred = infer_provider_from_model_name(&model_part);
    if !store.is_model_disabled(inferred, &model_part) {
        out.push(ResolvedTarget {
            provider_id: inferred.to_string(),
            model: model_part,
            custom_node: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{ComboRecord, ProviderNode};
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn test_resolve_explicit_provider_and_alias() {
        let store = RouterStore::new_in_memory();
        let reg = ProviderRegistry::global();

        let targets = resolve_targets(&store, reg, "anthropic/claude-sonnet-4-20250514");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].provider_id, "anthropic");
        assert_eq!(targets[0].model, "claude-sonnet-4-20250514");

        store.set_model_alias("smart", "openai/gpt-4o");
        let aliased = resolve_targets(&store, reg, "smart");
        assert_eq!(aliased.len(), 1);
        assert_eq!(aliased[0].provider_id, "openai");
        assert_eq!(aliased[0].model, "gpt-4o");
    }

    #[test]
    fn test_resolve_combo_multi_provider_failover_and_round_robin() {
        let store = RouterStore::new_in_memory();
        let reg = ProviderRegistry::global();

        store.upsert_combo(ComboRecord {
            id: "c1".to_string(),
            name: "coding-combo".to_string(),
            kind: Some("fallback".to_string()),
            models: vec![
                json!("anthropic/claude-sonnet-4-20250514"),
                json!("openai/gpt-4o"),
                json!("deepseek/deepseek-chat"),
            ],
            created_at: None,
            updated_at: None,
        });

        let targets = resolve_targets(&store, reg, "coding-combo");
        assert_eq!(targets.len(), 3);
        assert_eq!(targets[0].provider_id, "anthropic");
        assert_eq!(targets[1].provider_id, "openai");
        assert_eq!(targets[2].provider_id, "deepseek");

        store.update_settings(json!({ "comboStickyLimit": 1 }));
        store.upsert_combo(ComboRecord {
            id: "c2".to_string(),
            name: "rr-combo".to_string(),
            kind: Some("round-robin".to_string()),
            models: vec![json!("openai/gpt-4o"), json!("deepseek/deepseek-chat")],
            created_at: None,
            updated_at: None,
        });
        let first = resolve_combo_plan(&store, reg, "rr-combo");
        let second = resolve_combo_plan(&store, reg, "rr-combo");
        assert_ne!(first.targets[0].provider_id, second.targets[0].provider_id);
    }

    #[test]
    fn test_resolve_custom_openai_compatible_node() {
        let store = RouterStore::new_in_memory();
        let reg = ProviderRegistry::global();

        store.upsert_node(ProviderNode {
            id: "openai-compatible-myvllm".to_string(),
            node_type: "openai-compatible".to_string(),
            name: "My vLLM".to_string(),
            prefix: Some("myvllm".to_string()),
            base_url: Some("http://127.0.0.1:8000/v1".to_string()),
            api_type: Some("chat".to_string()),
            models: vec![],
            extra: HashMap::new(),
        });

        let targets = resolve_targets(&store, reg, "myvllm/qwen2.5-coder-32b");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].provider_id, "openai-compatible-myvllm");
        assert_eq!(targets[0].model, "qwen2.5-coder-32b");
        assert_eq!(
            targets[0].custom_node.as_deref(),
            Some("openai-compatible-myvllm")
        );
    }

    #[test]
    fn test_resolve_unprefixed_free_and_active_antigravity_models() {
        let store = RouterStore::new_in_memory();
        let reg = ProviderRegistry::global();

        let oc1 = resolve_targets(&store, reg, "mimo-v2.6-flash-free");
        assert_eq!(oc1[0].provider_id, "opencode");
        let oc2 = resolve_targets(&store, reg, "tinsel-alpha-free");
        assert_eq!(oc2[0].provider_id, "opencode");
        let oc3 = resolve_targets(&store, reg, "big-pickle");
        assert_eq!(oc3[0].provider_id, "opencode");

        let ag_conn: crate::store::ProviderConnection = serde_json::from_value(json!({
            "id": "ag_active",
            "provider": "antigravity",
            "authType": "oauth",
            "accessToken": "tok",
            "isActive": true
        }))
        .unwrap();
        store.upsert_connection(ag_conn);
        let ag = resolve_targets(&store, reg, "gemini-2.5-flash");
        assert_eq!(ag[0].provider_id, "antigravity");
        let ag3 = resolve_targets(&store, reg, "gemini-3-flash");
        assert_eq!(ag3[0].provider_id, "antigravity");
    }
}
