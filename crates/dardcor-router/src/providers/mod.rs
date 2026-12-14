/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

const REGISTRY_JSON: &str = include_str!("registry.json");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub upstream_model_id: Option<String>,
    #[serde(default)]
    pub context_length: Option<u64>,
    #[serde(default)]
    pub max_output: Option<u64>,
    #[serde(default)]
    pub vision: bool,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default = "default_true")]
    pub tools: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub id: String,
    pub name: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default = "default_priority")]
    pub priority: i32,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default = "default_format")]
    pub format: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub base_urls: Vec<String>,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub no_auth: bool,
    #[serde(default)]
    pub force_stream: bool,
    #[serde(default)]
    pub service_kinds: Vec<String>,
    #[serde(default)]
    pub embedding_base_url: Option<String>,
    #[serde(default)]
    pub image_base_url: Option<String>,
    #[serde(default)]
    pub tts_base_url: Option<String>,
    #[serde(default)]
    pub stt_base_url: Option<String>,
    #[serde(default)]
    pub oauth_token_url: Option<String>,
    #[serde(default)]
    pub oauth_client_id: Option<String>,
    #[serde(default)]
    pub oauth_client_secret: Option<String>,
    #[serde(default)]
    pub models: Vec<ModelCatalogEntry>,
}

fn default_category() -> String {
    "apikey".to_string()
}

fn default_priority() -> i32 {
    100
}

fn default_format() -> String {
    "openai".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub object: String,
    pub created: u64,
    pub owned_by: String,
}

pub struct ProviderRegistry {
    providers: Vec<ProviderInfo>,
    by_id: HashMap<String, usize>,
    alias_to_id: HashMap<String, String>,
}

static GLOBAL_REGISTRY: OnceLock<ProviderRegistry> = OnceLock::new();

impl ProviderRegistry {
    pub fn global() -> &'static Self {
        GLOBAL_REGISTRY.get_or_init(Self::load_embedded)
    }

    fn load_embedded() -> Self {
        let providers: Vec<ProviderInfo> =
            serde_json::from_str(REGISTRY_JSON).expect("Failed to parse embedded registry.json");
        let mut by_id = HashMap::with_capacity(providers.len());
        let mut alias_to_id = HashMap::with_capacity(providers.len() * 2);

        alias_to_id.insert("xmtp".to_string(), "xiaomi-tokenplan".to_string());
        alias_to_id.insert("google".to_string(), "gemini".to_string());
        alias_to_id.insert("azure-openai".to_string(), "azure".to_string());
        alias_to_id.insert("github-models".to_string(), "github".to_string());
        alias_to_id.insert(
            "cloudflare-workers-ai".to_string(),
            "cloudflare-ai".to_string(),
        );

        for (idx, p) in providers.iter().enumerate() {
            let id_lower = p.id.to_lowercase();
            by_id.insert(id_lower.clone(), idx);
            alias_to_id.insert(id_lower, p.id.clone());
            for alias in &p.aliases {
                alias_to_id.insert(alias.to_lowercase(), p.id.clone());
            }
        }

        Self {
            providers,
            by_id,
            alias_to_id,
        }
    }

    pub fn all(&self) -> &[ProviderInfo] {
        &self.providers
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }

    pub fn resolve_provider_id(&self, alias_or_id: &str) -> Option<&str> {
        let key = alias_or_id.trim().to_lowercase();
        self.alias_to_id.get(&key).map(|s| s.as_str())
    }

    pub fn get(&self, alias_or_id: &str) -> Option<&ProviderInfo> {
        let canonical = self.resolve_provider_id(alias_or_id)?;
        let idx = *self.by_id.get(&canonical.to_lowercase())?;
        self.providers.get(idx)
    }

    pub fn is_reserved_prefix(&self, prefix: &str) -> bool {
        self.alias_to_id.contains_key(&prefix.trim().to_lowercase())
    }

    pub fn find_providers_for_model(&self, model_id: &str) -> Vec<&ProviderInfo> {
        let target = model_id.trim().to_lowercase();
        let mut matched: Vec<&ProviderInfo> = self
            .providers
            .iter()
            .filter(|p| p.models.iter().any(|m| m.id.to_lowercase() == target))
            .collect();
        matched.sort_by_key(|p| p.priority);
        matched
    }

    pub fn total_model_count(&self) -> usize {
        self.providers.iter().map(|p| p.models.len()).sum()
    }
}

pub fn parse_model_ref(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let Some((prefix, rest)) = trimmed.split_once('/') {
        let p = prefix.trim();
        let m = rest.trim();
        if !p.is_empty() && !m.is_empty() {
            return (Some(p.to_string()), m.to_string());
        }
    }
    (None, trimmed.to_string())
}

pub fn get_all_providers() -> Vec<ProviderInfo> {
    ProviderRegistry::global().all().to_vec()
}

pub fn get_default_models() -> Vec<ModelInfo> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let registry = ProviderRegistry::global();
    let mut out = Vec::new();
    for p in registry.all() {
        for m in &p.models {
            out.push(ModelInfo {
                id: format!("{}/{}", p.id, m.id),
                object: "model".to_string(),
                created: now,
                owned_by: p.id.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_registry_loads_all_providers_and_models() {
        let reg = ProviderRegistry::global();
        assert_eq!(reg.len(), 148, "expected 148 providers, got {}", reg.len());
        assert!(reg.get("devin-cli").is_some());
        assert!(reg.get("sensenova-intl").is_some());
        assert!(reg.get("synthetic").is_some());
        assert!(reg.get("trae").is_some());
        assert!(reg.get("windsurf").is_some());
        assert!(
            reg.total_model_count() >= 1000,
            "expected >= 1000 models, got {}",
            reg.total_model_count()
        );
    }

    #[test]
    fn test_registry_lookup_canonical_and_alias() {
        let reg = ProviderRegistry::global();
        let openai = reg.get("openai").unwrap();
        assert_eq!(openai.format, "openai");
        assert!(openai.base_url.contains("api.openai.com"));

        let anthropic = reg.get("anthropic").unwrap();
        assert_eq!(anthropic.format, "claude");
        assert!(anthropic.base_url.contains("api.anthropic.com"));

        let gemini = reg.get("google").unwrap();
        assert_eq!(gemini.id, "gemini");
    }

    #[test]
    fn test_parse_model_ref() {
        assert_eq!(
            parse_model_ref("openai/gpt-4o"),
            (Some("openai".to_string()), "gpt-4o".to_string())
        );
        assert_eq!(
            parse_model_ref("openrouter/anthropic/claude-3.5-sonnet"),
            (
                Some("openrouter".to_string()),
                "anthropic/claude-3.5-sonnet".to_string()
            )
        );
        assert_eq!(parse_model_ref("gpt-4o"), (None, "gpt-4o".to_string()));
    }
}
