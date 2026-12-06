/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use axum::Json;
use serde_json::{json, Value};

pub fn builtin_combo_presets() -> Vec<Value> {
    vec![
        json!({
            "id": "coding-smart-chain",
            "name": "coding-smart-chain",
            "title": "Coding Smart Chain",
            "description": "High-accuracy coding waterfall across Claude, Codex, and Gemini Pro",
            "strategy": "fallback",
            "kind": "fallback",
            "capabilities": ["Tools", "Reasoning", "Vision"],
            "models": [
                "claude/claude-sonnet-4-6",
                "codex/gpt-5.3-codex",
                "gemini/gemini-2.5-pro",
                "deepseek/deepseek-chat"
            ]
        }),
        json!({
            "id": "fast-fallback",
            "name": "fast-fallback",
            "title": "Fast Fallback",
            "description": "Low-latency interactive chain with automatic failover",
            "strategy": "fallback",
            "kind": "fallback",
            "capabilities": ["Tools", "Vision"],
            "models": [
                "gemini/gemini-2.5-flash",
                "openai/gpt-4o-mini",
                "claude/claude-haiku-4-5-20251001",
                "groq/llama-3.3-70b-versatile"
            ]
        }),
        json!({
            "id": "reasoning-chain",
            "name": "reasoning-chain",
            "title": "Reasoning Chain",
            "description": "Deep reasoning and architecture synthesis chain",
            "strategy": "fallback",
            "kind": "fallback",
            "capabilities": ["Reasoning", "Tools"],
            "models": [
                "claude/claude-opus-4-6",
                "openai/o3",
                "deepseek/deepseek-reasoner",
                "gemini/gemini-2.5-pro"
            ]
        }),
        json!({
            "id": "free-tier-chain",
            "name": "free-tier-chain",
            "title": "Free Tier Chain",
            "description": "Zero-cost round-robin across free and local providers",
            "strategy": "round-robin",
            "kind": "round-robin",
            "capabilities": ["Tools"],
            "models": [
                "gemini-cli/gemini-2.5-flash",
                "antigravity/gemini-2.5-flash",
                "openrouter/meta-llama/llama-3.3-70b-instruct:free",
                "ollama-local/qwen2.5-coder:7b"
            ]
        }),
    ]
}

pub async fn get_combo_presets() -> Json<Value> {
    let presets = builtin_combo_presets();
    Json(json!({
        "presets": presets,
        "count": presets.len()
    }))
}
