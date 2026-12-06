/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde_json::Value;
use std::collections::HashSet;

pub struct ToolDeduper;

impl ToolDeduper {
    pub fn get_tool_name(tool: &Value) -> &str {
        if let Some(name) = tool.get("name").and_then(|n| n.as_str()) {
            return name;
        }
        if let Some(name) = tool
            .get("function")
            .and_then(|f| f.get("name"))
            .and_then(|n| n.as_str())
        {
            return name;
        }
        ""
    }

    pub fn dedupe_tools(tools: &[Value]) -> (Vec<Value>, Vec<String>) {
        if tools.is_empty() {
            return (Vec::new(), Vec::new());
        }

        let names: Vec<&str> = tools.iter().map(Self::get_tool_name).collect();
        let mut to_strip: HashSet<&str> = HashSet::new();

        let has_exa = names
            .iter()
            .any(|&n| n == "mcp__exa__web_search_exa" || n == "mcp__exa__web_fetch_exa");
        if has_exa {
            for &n in &names {
                if n == "WebSearch" || n == "WebFetch" || n == "mcp__workspace__web_fetch" {
                    to_strip.insert(n);
                }
            }
        }

        let has_tavily = names
            .iter()
            .any(|&n| n == "mcp__tavily__tavily_search" || n == "mcp__tavily__tavily_extract");
        if has_tavily {
            for &n in &names {
                if n == "WebSearch" || n == "WebFetch" || n == "mcp__workspace__web_fetch" {
                    to_strip.insert(n);
                }
            }
        }

        let has_browsermcp = names.iter().any(|&n| n.starts_with("mcp__browsermcp__"));
        if has_browsermcp {
            for &n in &names {
                if n.starts_with("mcp__Claude_in_Chrome__") {
                    to_strip.insert(n);
                }
            }
        }

        let mut seen: HashSet<String> = HashSet::new();
        let mut filtered: Vec<Value> = Vec::with_capacity(tools.len());
        let mut stripped_list: Vec<String> = Vec::new();

        for tool in tools {
            let name = Self::get_tool_name(tool);
            if to_strip.contains(name) {
                if !stripped_list.iter().any(|s| s == name) {
                    stripped_list.push(name.to_string());
                }
                continue;
            }
            if !name.is_empty() && !seen.insert(name.to_string()) {
                stripped_list.push(name.to_string());
                continue;
            }
            filtered.push(tool.clone());
        }

        (filtered, stripped_list)
    }
}
