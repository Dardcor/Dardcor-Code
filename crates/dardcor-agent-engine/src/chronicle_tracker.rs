/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackedRefType {
    Pr,
    Issue,
    Commit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedRef {
    pub ref_type: TrackedRefType,
    pub ref_value: String,
}

pub struct ChronicleTracker;

impl ChronicleTracker {
    pub fn truncate_for_store(value: &str, max_length: usize) -> String {
        if value.len() <= max_length {
            return value.to_string();
        }
        let ellipsis = "...";
        if max_length <= ellipsis.len() {
            return ellipsis[..max_length].to_string();
        }
        let cut = max_length - ellipsis.len();
        let trimmed = value[..cut].trim_end();
        format!("{}{}", trimmed, ellipsis)
    }

    pub fn extract_file_path_from_tool(
        tool_name: &str,
        args: &serde_json::Value,
    ) -> Option<String> {
        let recognized_tools = [
            "replace_string_in_file",
            "multi_replace_string_in_file",
            "insert_edit_into_file",
            "create_file",
            "create_directory",
            "edit_notebook_file",
            "apply_patch",
            "read_file",
            "edit_file",
            "write_file",
            "list_dir",
        ];

        if !recognized_tools.contains(&tool_name) {
            return None;
        }

        if let Some(fp) = args
            .get("filePath")
            .or_else(|| args.get("file_path"))
            .or_else(|| args.get("path"))
            .and_then(|v| v.as_str())
        {
            return Some(fp.to_string());
        }

        if tool_name == "apply_patch" {
            if let Some(patch_text) = args
                .get("input")
                .or_else(|| args.get("patch"))
                .and_then(|v| v.as_str())
            {
                let re = Regex::new(r"(?m)^\*\*\*\s+(?:Update|Add|Delete)\s+File:\s*(.+)$").ok()?;
                if let Some(caps) = re.captures(patch_text) {
                    return Some(caps[1].trim().to_string());
                }
            }
        }

        None
    }

    pub fn extract_refs_from_command(command: &str, output: &str) -> Vec<TrackedRef> {
        let mut refs = Vec::new();

        let pr_re = Regex::new(r"https://github\.com/[^/]+/[^/]+/pull/(\d+)").unwrap();
        if command.contains("gh pr") {
            for caps in pr_re.captures_iter(output) {
                refs.push(TrackedRef {
                    ref_type: TrackedRefType::Pr,
                    ref_value: caps[1].to_string(),
                });
            }
        }

        let issue_re = Regex::new(r"https://github\.com/[^/]+/[^/]+/issues/(\d+)").unwrap();
        if command.contains("gh issue") {
            for caps in issue_re.captures_iter(output) {
                refs.push(TrackedRef {
                    ref_type: TrackedRefType::Issue,
                    ref_value: caps[1].to_string(),
                });
            }
        }

        let commit_re = Regex::new(r"\[[\w/.-]+\s+([0-9a-f]{7,40})\]").unwrap();
        if command.contains("git commit") {
            for caps in commit_re.captures_iter(output) {
                refs.push(TrackedRef {
                    ref_type: TrackedRefType::Commit,
                    ref_value: caps[1].to_string(),
                });
            }
        }

        refs
    }

    pub fn extract_assistant_text(raw_response: &str) -> Option<String> {
        let trimmed = raw_response.trim();
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
            if let Some(arr) = val.as_array() {
                for item in arr {
                    if item.get("role").and_then(|r| r.as_str()) == Some("assistant") {
                        if let Some(text) = item.get("content").and_then(|c| c.as_str()) {
                            return Some(text.to_string());
                        }
                    }
                }
            }
            if let Some(obj) = val.as_object() {
                if let Some(choices) = obj.get("choices").and_then(|c| c.as_array()) {
                    if let Some(first) = choices.first() {
                        if let Some(content) = first
                            .get("message")
                            .and_then(|m| m.get("content"))
                            .and_then(|c| c.as_str())
                        {
                            return Some(content.to_string());
                        }
                    }
                }
            }
        }

        if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
            return Some(trimmed.to_string());
        }

        None
    }
}
