/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleItem {
    pub name: String,
    pub source_path: PathBuf,
    pub content: String,
    pub always_apply: bool,
    pub globs: Vec<String>,
}

#[derive(Debug, Default)]
pub struct RuleLoader {
    rules: Vec<RuleItem>,
}

impl RuleLoader {
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    pub fn discover<P: AsRef<Path>>(root: P) -> Vec<RuleItem> {
        let mut loader = Self::new();
        loader.discover_from_workspace(root.as_ref());
        loader.rules
    }

    pub fn format_for_prompt(rules: &[RuleItem]) -> String {
        let mut loader = Self::new();
        loader.rules = rules.to_vec();
        loader.format_rules_prompt(None)
    }

    pub fn discover_from_workspace(&mut self, root: &Path) -> usize {
        let mut count = 0;
        let single_file_candidates = [
            root.join(".dardcor").join("rules.md"),
            root.join(".cursorrules"),
            root.join("CLAUDE.md"),
            root.join("AGENTS.md"),
            root.join(".github").join("copilot-instructions.md"),
            root.join(".windsurfrules"),
        ];

        for path in &single_file_candidates {
            if path.exists() && path.is_file() {
                if let Ok(content) = fs::read_to_string(path) {
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("rules")
                        .to_string();
                    let (always_apply, globs, body) = Self::parse_frontmatter(&content);
                    self.rules.push(RuleItem {
                        name,
                        source_path: path.clone(),
                        content: body,
                        always_apply,
                        globs,
                    });
                    count += 1;
                }
            }
        }

        let rules_dir = root.join(".dardcor").join("rules");
        if rules_dir.exists() && rules_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&rules_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        let ext = path
                            .extension()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        if ext == "md" || ext == "txt" {
                            if let Ok(content) = fs::read_to_string(&path) {
                                let name = path
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("rule")
                                    .to_string();
                                let (always_apply, globs, body) = Self::parse_frontmatter(&content);
                                self.rules.push(RuleItem {
                                    name,
                                    source_path: path,
                                    content: body,
                                    always_apply,
                                    globs,
                                });
                                count += 1;
                            }
                        }
                    }
                }
            }
        }

        count
    }

    pub fn add_rule(&mut self, rule: RuleItem) {
        self.rules.push(rule);
    }

    pub fn get_rules(&self) -> &[RuleItem] {
        &self.rules
    }

    pub fn get_applicable_rules(&self, current_file: Option<&str>) -> Vec<&RuleItem> {
        self.rules
            .iter()
            .filter(|r| {
                if r.always_apply {
                    return true;
                }
                if let Some(file) = current_file {
                    if r.globs.is_empty() {
                        return true;
                    }
                    r.globs.iter().any(|g| Self::simple_glob_match(g, file))
                } else {
                    r.globs.is_empty()
                }
            })
            .collect()
    }

    pub fn format_rules_prompt(&self, current_file: Option<&str>) -> String {
        let applicable = self.get_applicable_rules(current_file);
        if applicable.is_empty() {
            return String::new();
        }

        let mut out = String::from("<project_rules>\n");
        for r in applicable {
            out.push_str(&format!("## Rule: {}\n{}\n\n", r.name, r.content.trim()));
        }
        out.push_str("</project_rules>\n");
        out
    }

    fn parse_frontmatter(content: &str) -> (bool, Vec<String>, String) {
        if !content.starts_with("---") {
            return (true, Vec::new(), content.to_string());
        }

        let mut lines = content.lines();
        let _ = lines.next();
        let mut in_fm = true;
        let mut always_apply = true;
        let mut globs = Vec::new();
        let mut body_lines = Vec::new();
        let mut closed = false;

        for line in lines {
            if in_fm {
                if line.trim() == "---" {
                    in_fm = false;
                    closed = true;
                    continue;
                }
                let trimmed = line.trim();
                if let Some(val) = trimmed.strip_prefix("alwaysApply:") {
                    always_apply = val.trim().eq_ignore_ascii_case("true");
                } else if let Some(val) = trimmed.strip_prefix("globs:") {
                    let v = val.trim();
                    if !v.is_empty() {
                        globs.push(v.to_string());
                    }
                }
            } else {
                body_lines.push(line);
            }
        }

        if !closed {
            return (true, Vec::new(), content.to_string());
        }

        (always_apply, globs, body_lines.join("\n"))
    }

    fn simple_glob_match(pattern: &str, path: &str) -> bool {
        let norm_pattern = pattern.replace('\\', "/");
        let norm_path = path.replace('\\', "/");

        let anchored = norm_pattern.starts_with('/');
        let pattern = norm_pattern.trim_start_matches('/');
        if pattern == "*" || pattern == "**/*" {
            return true;
        }

        if pattern.contains('/') || anchored {
            let segments: Vec<_> = norm_path.split('/').collect();
            let starts = if anchored {
                1
            } else if pattern.starts_with("**/") {
                segments.len()
            } else {
                1
            };
            (0..starts).any(|index| glob_matches(pattern, &segments[index..].join("/")))
        } else {
            norm_path
                .split('/')
                .any(|segment| glob_matches(pattern, segment))
        }
    }
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let pattern = pattern.as_bytes();
    let value = value.as_bytes();
    let (mut p, mut v) = (0, 0);
    let (mut star, mut retry) = (None, 0);
    while v < value.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == value[v]) {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            retry = v;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            retry += 1;
            v = retry;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn glob_matches_wildcards_without_substring_false_positives() {
        assert!(RuleLoader::simple_glob_match(
            "src/**/*.rs",
            "src/core/lib.rs"
        ));
        assert!(RuleLoader::simple_glob_match("*.rs", "crates/core/lib.rs"));
        assert!(!RuleLoader::simple_glob_match(
            "*.rs",
            "crates/core/lib.rs.txt"
        ));
        assert!(!RuleLoader::simple_glob_match(
            "src/*.rs",
            "other/src/lib.rs"
        ));
    }

    #[test]
    fn malformed_unclosed_frontmatter_is_preserved_as_rule_body() {
        let content = "---\nglobs: *.rs\nbody without closing delimiter";
        let (_, globs, body) = RuleLoader::parse_frontmatter(content);
        assert!(globs.is_empty());
        assert_eq!(body, content);
    }
}
