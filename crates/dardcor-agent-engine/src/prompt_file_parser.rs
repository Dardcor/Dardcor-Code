/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct PromptFile {
    pub name: Option<String>,
    pub description: Option<String>,
    pub apply_to: Vec<String>,
    pub model: Option<String>,
    pub tools: Vec<String>,
    pub handoffs: Vec<String>,
    pub argument_hint: Option<String>,
    pub agent: Option<String>,
    pub color: Option<String>,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListTarget {
    Tools,
    Handoffs,
    ApplyTo,
}

pub struct PromptFileParser;

impl PromptFileParser {
    pub fn parse(content: &str) -> PromptFile {
        let trimmed = content.trim_start();
        if !trimmed.starts_with("---") {
            return PromptFile {
                body: content.to_string(),
                ..Default::default()
            };
        }

        let mut lines = content.lines();
        let mut in_fm = false;
        let mut fm_lines = Vec::new();
        let mut body_lines = Vec::new();
        let mut closed = false;

        for line in lines.by_ref() {
            let t = line.trim();
            if !in_fm {
                if t == "---" {
                    in_fm = true;
                }
            } else if t == "---" || t == "..." {
                closed = true;
                break;
            } else {
                fm_lines.push(line);
            }
        }

        for line in lines {
            body_lines.push(line);
        }

        if !closed {
            return PromptFile {
                body: content.to_string(),
                ..Default::default()
            };
        }

        let mut prompt = Self::parse_frontmatter_lines(&fm_lines);
        prompt.body = body_lines.join("\n");
        prompt
    }

    pub fn parse_file<P: AsRef<Path>>(path: P) -> std::io::Result<PromptFile> {
        let content = fs::read_to_string(path)?;
        Ok(Self::parse(&content))
    }

    pub fn is_prompt_or_instruction_file<P: AsRef<Path>>(path: P) -> bool {
        let p = path.as_ref();
        let file_name = match p.file_name().and_then(|s| s.to_str()) {
            Some(name) => name,
            None => return false,
        };

        [".prompt.md", ".instructions.md", ".agent.md"]
            .iter()
            .any(|suffix| {
                file_name.len() >= suffix.len()
                    && file_name[file_name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
            })
    }

    fn parse_frontmatter_lines(lines: &[&str]) -> PromptFile {
        let mut prompt = PromptFile::default();
        let mut current_list: Option<ListTarget> = None;
        let mut current_multiline_key: Option<String> = None;
        let mut multiline_buf = String::new();

        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            let trimmed = line.trim();

            if trimmed.is_empty() {
                i += 1;
                continue;
            }

            if let Some(ref key) = current_multiline_key {
                if line.starts_with("  ") || line.starts_with('\t') {
                    if !multiline_buf.is_empty() {
                        multiline_buf.push('\n');
                    }
                    multiline_buf.push_str(trimmed);
                    i += 1;
                    continue;
                } else {
                    let val = multiline_buf.clone();
                    Self::assign_scalar_field(&mut prompt, key, &val);
                    current_multiline_key = None;
                    multiline_buf.clear();
                }
            }

            if trimmed.starts_with('-')
                && (line.starts_with("  ") || line.starts_with('\t') || current_list.is_some())
            {
                let item = trimmed.trim_start_matches('-').trim();
                let clean_item = Self::clean_quotes(item);
                if !clean_item.is_empty() {
                    match current_list {
                        Some(ListTarget::Tools) => prompt.tools.push(clean_item),
                        Some(ListTarget::Handoffs) => prompt.handoffs.push(clean_item),
                        Some(ListTarget::ApplyTo) => prompt.apply_to.push(clean_item),
                        None => {}
                    }
                }
                i += 1;
                continue;
            }

            current_list = None;

            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                let raw_val = v.trim();

                match key {
                    "tools" => {
                        if raw_val.starts_with('[') && raw_val.ends_with(']') {
                            prompt.tools = Self::parse_bracketed_list(raw_val);
                        } else {
                            current_list = Some(ListTarget::Tools);
                        }
                    }
                    "handoffs" => {
                        if raw_val.starts_with('[') && raw_val.ends_with(']') {
                            prompt.handoffs = Self::parse_bracketed_list(raw_val);
                        } else {
                            current_list = Some(ListTarget::Handoffs);
                        }
                    }
                    "applyTo" | "apply_to" | "apply-to" => {
                        if raw_val.starts_with('[') && raw_val.ends_with(']') {
                            prompt.apply_to = Self::parse_bracketed_list(raw_val);
                        } else if !raw_val.is_empty() {
                            let clean = Self::clean_quotes(raw_val);
                            prompt.apply_to = vec![clean];
                        } else {
                            current_list = Some(ListTarget::ApplyTo);
                        }
                    }
                    "description" => {
                        if raw_val == "|" || raw_val == ">" || raw_val == "|-" || raw_val == ">-" {
                            current_multiline_key = Some("description".to_string());
                            multiline_buf.clear();
                        } else {
                            let clean = Self::clean_quotes(raw_val);
                            prompt.description = Some(clean);
                        }
                    }
                    _ => {
                        Self::assign_scalar_field(&mut prompt, key, raw_val);
                    }
                }
            }

            i += 1;
        }

        if let Some(ref key) = current_multiline_key {
            let val = multiline_buf.clone();
            Self::assign_scalar_field(&mut prompt, key, &val);
        }

        prompt
    }

    fn assign_scalar_field(prompt: &mut PromptFile, key: &str, raw_val: &str) {
        let clean = Self::clean_quotes(raw_val);
        if clean.is_empty() {
            return;
        }

        match key {
            "name" => prompt.name = Some(clean),
            "description" => prompt.description = Some(clean),
            "model" => prompt.model = Some(clean),
            "argument_hint" | "argument-hint" => prompt.argument_hint = Some(clean),
            "agent" => prompt.agent = Some(clean),
            "color" => prompt.color = Some(clean),
            _ => {}
        }
    }

    fn clean_quotes(s: &str) -> String {
        let t = s.trim();
        if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
            || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
        {
            t[1..t.len() - 1].trim().to_string()
        } else {
            t.to_string()
        }
    }

    fn parse_bracketed_list(s: &str) -> Vec<String> {
        let inner = s.trim_start_matches('[').trim_end_matches(']');
        inner
            .split(',')
            .map(|item| Self::clean_quotes(item.trim()))
            .filter(|item| !item.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod malformed_frontmatter_tests {
    use super::*;

    #[test]
    fn unclosed_frontmatter_is_not_discarded() {
        let content = "---\nname: agent\nbody is still frontmatter";
        let parsed = PromptFileParser::parse(content);
        assert_eq!(parsed.name, None);
        assert_eq!(parsed.body, content);
    }

    #[test]
    fn prompt_filename_extension_check_is_case_insensitive() {
        assert!(PromptFileParser::is_prompt_or_instruction_file(
            "agents/Review.AGENT.MD"
        ));
    }
}
