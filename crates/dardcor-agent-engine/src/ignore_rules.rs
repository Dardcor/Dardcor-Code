/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use std::fs;
use std::path::Path;

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn negated_rule_reincludes_matching_path() {
        let mut rules = IgnoreRuleSet::new();
        rules.parse_rules("*.log\n!important.log");

        assert!(!rules.is_ignored("important.log"));
        assert!(rules.is_ignored("other.log"));
    }

    #[test]
    fn pattern_matches_path_segment_not_arbitrary_substring() {
        let mut rules = IgnoreRuleSet::new();
        rules.add_pattern("build");

        assert!(rules.is_ignored("src/build/output.rs"));
        assert!(!rules.is_ignored("src/building.rs"));
    }

    #[test]
    fn directory_pattern_matches_nested_descendants() {
        let mut rules = IgnoreRuleSet::new();
        rules.add_pattern("build/");

        assert!(rules.is_ignored("src/build/output.rs"));
        assert!(!rules.is_ignored("src/build"));
    }

    #[test]
    fn directory_only_pattern_does_not_match_file_with_same_name() {
        let mut rules = IgnoreRuleSet::new();
        rules.add_pattern("build/");
        assert!(!rules.is_ignored("src/build"));
    }

    #[test]
    fn directory_only_pattern_excludes_descendants_but_not_sibling() {
        let mut rules = IgnoreRuleSet::new();
        rules.add_pattern("build/");
        assert!(rules.is_ignored("src/build/output.rs"));
        assert!(!rules.is_ignored("src/building/output.rs"));
    }

    #[test]
    fn slash_pattern_matches_nested_directory_from_any_depth() {
        let mut rules = IgnoreRuleSet::new();
        rules.add_pattern("build/output.rs");
        assert!(rules.is_ignored("packages/app/build/output.rs"));
    }

    #[test]
    fn loaded_ignore_rules_are_relative_to_root_and_reload_cleanly() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(".gitignore"), "ignored/\n").unwrap();
        let mut rules = IgnoreRuleSet::new();
        rules.load_from_dir(root.path());
        assert!(rules.is_ignored(&root.path().join("ignored/file.txt").to_string_lossy()));
        assert!(!rules.is_ignored(&root.path().join("not_ignored/file.txt").to_string_lossy()));
    }
}

#[derive(Debug, Default, Clone)]
pub struct IgnoreRuleSet {
    patterns: Vec<String>,
    base_path: Option<String>,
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

impl IgnoreRuleSet {
    pub fn new() -> Self {
        Self {
            patterns: vec![
                ".git".to_string(),
                "node_modules".to_string(),
                "target".to_string(),
                ".next".to_string(),
                ".gemini".to_string(),
            ],
            base_path: None,
        }
    }

    pub fn load_from_dir<P: AsRef<Path>>(&mut self, root: P) {
        self.base_path = Some(
            root.as_ref()
                .to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_owned(),
        );
        let dardcor_ignore = root.as_ref().join(".dardcorignore");
        self.patterns.clear();
        self.patterns.extend(
            [".git", "node_modules", "target", ".next", ".gemini"]
                .into_iter()
                .map(str::to_owned),
        );
        if dardcor_ignore.exists() {
            if let Ok(content) = fs::read_to_string(&dardcor_ignore) {
                self.parse_rules(&content);
            }
        }

        let git_ignore = root.as_ref().join(".gitignore");
        if git_ignore.exists() {
            if let Ok(content) = fs::read_to_string(&git_ignore) {
                self.parse_rules(&content);
            }
        }
    }

    pub fn add_pattern(&mut self, pattern: &str) {
        let trimmed = pattern.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            self.patterns.push(trimmed.to_string());
        }
    }

    pub fn parse_rules(&mut self, content: &str) {
        for line in content.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                self.patterns.push(trimmed.to_string());
            }
        }
    }

    pub fn is_ignored(&self, path: &str) -> bool {
        let mut norm = path.replace('\\', "/");
        if let Some(root) = &self.base_path {
            let root = root.trim_end_matches('/');
            if let Some(relative) = norm.strip_prefix(root) {
                if relative.is_empty() {
                    norm.clear();
                } else if let Some(relative) = relative.strip_prefix('/') {
                    norm = relative.to_owned();
                }
            }
        }
        let is_directory = norm.ends_with('/');
        if is_directory {
            norm.pop();
        }
        let mut ignored = false;
        let segments: Vec<_> = norm
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect();
        for pat in &self.patterns {
            let pat_norm = pat.replace('\\', "/");
            let (negated, pattern) = pat_norm
                .strip_prefix('!')
                .map_or((false, pat_norm.as_str()), |pattern| (true, pattern));
            if pattern.is_empty() {
                continue;
            }

            let anchored = pattern.starts_with('/');
            let directory_only = pattern.ends_with('/');
            let pattern = pattern.trim_matches('/');
            let matches = if directory_only && is_directory {
                let path_segments = norm.split('/').filter(|segment| !segment.is_empty());
                let candidate = path_segments.collect::<Vec<_>>().join("/");
                let pattern_segments = pattern.split('/').count();
                if pattern.contains('/') {
                    candidate
                        .split('/')
                        .collect::<Vec<_>>()
                        .windows(pattern_segments)
                        .any(|window| glob_matches(pattern, &window.join("/")))
                } else {
                    segments
                        .iter()
                        .any(|segment| glob_matches(pattern, segment))
                }
            } else {
                let matches = if pattern.contains('/') || anchored {
                    let pattern_segments = pattern.split('/').count();
                    if anchored {
                        glob_matches(pattern, &norm)
                    } else {
                        (0..segments.len()).any(|start| {
                            glob_matches(pattern, &segments[start..].join("/"))
                                || segments[start..]
                                    .windows(pattern_segments)
                                    .any(|window| glob_matches(pattern, &window.join("/")))
                        })
                    }
                } else {
                    segments
                        .iter()
                        .any(|segment| glob_matches(pattern, segment))
                };
                matches
            };

            let directory_match = directory_only
                && (is_directory
                    || (0..segments.len()).any(|start| {
                        let descendants = &segments[start..];
                        descendants.len() > 1
                            && (glob_matches(
                                pattern,
                                &descendants[..descendants.len() - 1].join("/"),
                            ) || descendants[..descendants.len() - 1]
                                .windows(pattern.split('/').count())
                                .any(|window| glob_matches(pattern, &window.join("/"))))
                    }));
            if matches && (!directory_only || directory_match || is_directory) {
                ignored = !negated;
            }
        }
        ignored
    }

    pub fn filter_paths(&self, paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter(|p| !self.is_ignored(p))
            .cloned()
            .collect()
    }
}
