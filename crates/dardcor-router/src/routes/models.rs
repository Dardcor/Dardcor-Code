/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::providers::ModelCatalogEntry;
use crate::upstream::AppState;
use axum::{
    extract::State,
    http::HeaderMap,
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

pub async fn list_models(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let connected_only = headers
        .get("x-dardcor-connected-only")
        .and_then(|v| v.to_str().ok())
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let connections = state.store.list_connections();
    let active_providers: HashSet<String> = connections
        .iter()
        .filter(|c| c.is_active)
        .map(|c| c.provider.to_lowercase())
        .collect();

    let mut data: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for combo in state.store.list_combos() {
        if seen.insert(combo.name.clone()) {
            data.push(json!({
                "id": combo.name,
                "object": "model",
                "created": now,
                "owned_by": "combo",
                "name": combo.name,
                "capabilities": { "tools": true, "vision": true }
            }));
        }
    }

    for prov in state.registry.all() {
        let is_connected = active_providers.contains(&prov.id.to_lowercase());
        if connected_only && !is_connected && !prov.no_auth {
            continue;
        }
        for m in state.effective_provider_models(&prov.id) {
            if state.store.is_model_disabled(&prov.id, &m.id) {
                continue;
            }
            let full_id = format!("{}/{}", prov.id, m.id);
            if !seen.insert(full_id.clone()) {
                continue;
            }
            data.push(json!({
                "id": full_id,
                "object": "model",
                "created": now,
                "owned_by": prov.id,
                "vendor": prov.name,
                "name": m.name,
                "context_length": m.context_length,
                "max_completion_tokens": m.max_output,
                "capabilities": {
                    "contextWindow": m.context_length,
                    "maxOutput": m.max_output,
                    "tools": m.tools,
                    "vision": m.vision,
                    "reasoning": m.reasoning
                }
            }));
        }
    }

    for node in state.store.list_nodes() {
        let prefix = node.prefix.as_deref().unwrap_or(&node.id);
        for m in &node.models {
            if let Some(mid) = m
                .as_str()
                .or_else(|| m.get("id").and_then(|v| v.as_str()))
            {
                let full_id = format!("{}/{}", prefix, mid);
                if seen.insert(full_id.clone()) {
                    data.push(json!({
                        "id": full_id,
                        "object": "model",
                        "created": now,
                        "owned_by": node.id,
                        "name": mid,
                        "capabilities": { "tools": true }
                    }));
                }
            }
        }
    }

    Json(json!({
        "object": "list",
        "data": data
    }))
}

pub async fn list_providers(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let connections = state.store.list_connections();
    let safe_connections: Vec<Value> = connections
        .iter()
        .map(|c| {
            let mut val = serde_json::to_value(c).unwrap_or(Value::Null);
            if let Some(obj) = val.as_object_mut() {
                obj.remove("api_key");
                obj.remove("access_token");
                obj.remove("refresh_token");
            }
            val
        })
        .collect();
    let providers: Vec<Value> = state
        .registry
        .all()
        .iter()
        .map(|p| {
            let active_count = connections
                .iter()
                .filter(|c| c.is_active && c.provider.eq_ignore_ascii_case(&p.id))
                .count();
            json!({
                "id": p.id,
                "name": p.name,
                "category": p.category,
                "format": p.format,
                "base_url": p.base_url,
                "aliases": p.aliases,
                "service_kinds": p.service_kinds,
                "model_count": state.effective_provider_models(&p.id).len(),
                "active_connections": active_count
            })
        })
        .collect();

    Json(json!({
        "connections": safe_connections,
        "providers": providers,
        "count": providers.len(),
        "total_models": state.registry.total_model_count()
    }))
}

pub async fn sync_models_route(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    crate::upstream::sync_live_models_once(Arc::clone(&state)).await;
    Json(json!({
        "ok": true,
        "opencodeModels": state.effective_provider_models("opencode").len(),
        "antigravityModels": state.effective_provider_models("antigravity").len()
    }))
}

pub fn parse_models_dev_catalog(val: &Value) -> HashMap<String, Vec<ModelCatalogEntry>> {
    let mut out: HashMap<String, Vec<ModelCatalogEntry>> = HashMap::new();
    let Some(root) = val.as_object() else {
        return out;
    };
    for (prov_id, prov_val) in root {
        let Some(models_obj) = prov_val.get("models").and_then(|m| m.as_object()) else {
            continue;
        };
        let mut entries = Vec::new();
        for (model_id, m_val) in models_obj {
            let name = m_val
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(model_id)
                .to_string();
            let context_length = m_val
                .get("limit")
                .and_then(|l| l.get("context"))
                .and_then(|v| v.as_u64());
            let max_output = m_val
                .get("limit")
                .and_then(|l| l.get("output"))
                .and_then(|v| v.as_u64());
            let vision = m_val
                .get("modalities")
                .and_then(|m| m.get("input"))
                .and_then(|a| a.as_array())
                .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some("image")));
            let reasoning = m_val
                .get("reasoning")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let tools = m_val
                .get("tool_call")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            entries.push(ModelCatalogEntry {
                id: model_id.clone(),
                name,
                upstream_model_id: None,
                context_length,
                max_output,
                vision,
                reasoning,
                tools,
            });
        }
        if !entries.is_empty() {
            out.insert(prov_id.to_lowercase(), entries);
        }
    }
    out
}

pub async fn sync_models_catalog_route(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    crate::upstream::sync_live_models_once(Arc::clone(&state)).await;
    let mut models_dev_synced = false;
    let mut synced_providers = 0usize;

    if let Ok(resp) = state
        .http
        .get("https://models.dev/api.json")
        .timeout(Duration::from_secs(8))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<Value>().await {
                let parsed = parse_models_dev_catalog(&val);
                models_dev_synced = !parsed.is_empty();
                for (prov_id, entries) in parsed {
                    if state.registry.get(&prov_id).is_some()
                        && !state.live_models_cache.read().contains_key(&prov_id)
                    {
                        state.set_live_provider_models(&prov_id, entries, None);
                        synced_providers += 1;
                    }
                }
            }
        }
    }

    Json(json!({
        "ok": true,
        "modelsDevSynced": models_dev_synced,
        "syncedProviders": synced_providers,
        "opencodeModels": state.effective_provider_models("opencode").len(),
        "antigravityModels": state.effective_provider_models("antigravity").len()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_models_dev_catalog() {
        let sample = json!({
            "openai": {
                "models": {
                    "gpt-4o": {
                        "name": "GPT-4o",
                        "limit": { "context": 128000, "output": 16384 },
                        "modalities": { "input": ["text", "image"] },
                        "reasoning": false,
                        "tool_call": true
                    }
                }
            }
        });
        let parsed = parse_models_dev_catalog(&sample);
        let openai = parsed.get("openai").unwrap();
        assert_eq!(openai.len(), 1);
        assert_eq!(openai[0].id, "gpt-4o");
        assert!(openai[0].vision);
        assert_eq!(openai[0].context_length, Some(128000));
    }
}
