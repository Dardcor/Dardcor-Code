/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use std::fs;
use std::path::Path;

#[derive(Debug, Default, Clone)]
pub struct IgnoreRuleSet {
    patterns: Vec<String>,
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
        }
    }

    pub fn load_from_dir<P: AsRef<Path>>(&mut self, root: P) {
        let dardcor_ignore = root.as_ref().join(".dardcorignore");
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
        let norm = path.replace('\\', "/");
        let segments: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();

        for pat in &self.patterns {
            let pat_norm = pat.replace('\\', "/");
            let clean_pat = pat_norm.trim_end_matches('/');

            if segments.contains(&clean_pat) {
                return true;
            }

            if clean_pat.starts_with("*.") {
                let ext = &clean_pat[1..];
                if norm.ends_with(ext) {
                    return true;
                }
            }

            if norm.contains(clean_pat) {
                return true;
            }
        }

        false
    }

    pub fn filter_paths(&self, paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter(|p| !self.is_ignored(p))
            .cloned()
            .collect()
    }
}
