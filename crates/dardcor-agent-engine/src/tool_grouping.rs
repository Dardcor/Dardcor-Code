/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    pub description: String,
    pub category: String,
    pub keywords: Vec<String>,
}

pub struct VirtualToolGrouper;

impl VirtualToolGrouper {
    fn tokenize(text: &str) -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|s| s.len() >= 2)
            .map(|s| s.to_string())
            .collect()
    }

    fn score_tool(tool: &ToolDescriptor, prompt_tokens: &[String]) -> usize {
        let name_lower = tool.name.to_lowercase();
        let cat_lower = tool.category.to_lowercase();
        let desc_lower = tool.description.to_lowercase();
        let kw_lower: Vec<String> = tool.keywords.iter().map(|k| k.to_lowercase()).collect();

        let mut score = 0usize;
        for tok in prompt_tokens {
            if name_lower == *tok || name_lower.contains(tok.as_str()) {
                score += 5;
            }
            if cat_lower == *tok {
                score += 4;
            }
            if kw_lower
                .iter()
                .any(|k| k == tok || k.contains(tok.as_str()))
            {
                score += 3;
            }
            if desc_lower.contains(tok.as_str()) {
                score += 1;
            }
        }
        score
    }

    pub fn select_tools(
        tools: &[ToolDescriptor],
        prompt: &str,
        max_tools: usize,
    ) -> Vec<ToolDescriptor> {
        if max_tools == 0 {
            return Vec::new();
        }
        if tools.len() <= max_tools {
            return tools.to_vec();
        }

        let prompt_tokens = Self::tokenize(prompt);
        let mut scored: Vec<(usize, usize, ToolDescriptor)> = tools
            .iter()
            .enumerate()
            .map(|(idx, tool)| (Self::score_tool(tool, &prompt_tokens), idx, tool.clone()))
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
            .into_iter()
            .take(max_tools)
            .map(|(_, _, tool)| tool)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tools() -> Vec<ToolDescriptor> {
        vec![
            ToolDescriptor {
                name: "git_status".to_string(),
                description: "Inspect git working tree status".to_string(),
                category: "git".to_string(),
                keywords: vec![
                    "branch".to_string(),
                    "diff".to_string(),
                    "commit".to_string(),
                ],
            },
            ToolDescriptor {
                name: "git_commit".to_string(),
                description: "Create a git commit".to_string(),
                category: "git".to_string(),
                keywords: vec!["commit".to_string(), "stage".to_string()],
            },
            ToolDescriptor {
                name: "read_file".to_string(),
                description: "Read contents of a file".to_string(),
                category: "filesystem".to_string(),
                keywords: vec!["file".to_string(), "read".to_string()],
            },
            ToolDescriptor {
                name: "web_fetch".to_string(),
                description: "Fetch an HTTP URL".to_string(),
                category: "network".to_string(),
                keywords: vec!["http".to_string(), "url".to_string()],
            },
        ]
    }

    #[test]
    fn test_select_tools_returns_all_when_within_limit() {
        let tools = sample_tools();
        let selected = VirtualToolGrouper::select_tools(&tools, "anything", 10);
        assert_eq!(selected.len(), 4);
    }

    #[test]
    fn test_select_tools_scores_by_category_and_keywords() {
        let tools = sample_tools();
        let selected = VirtualToolGrouper::select_tools(
            &tools,
            "Please check git branch status and commit changes",
            2,
        );
        assert_eq!(selected.len(), 2);
        let names: Vec<String> = selected.iter().map(|t| t.name.clone()).collect();
        assert!(names.contains(&"git_status".to_string()));
        assert!(names.contains(&"git_commit".to_string()));
    }
}
