/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitProposal {
    pub commit_type: String,
    pub scope: Option<String>,
    pub summary: String,
    pub body_bullets: Vec<String>,
    pub breaking_changes: Vec<String>,
}

impl CommitProposal {
    pub fn to_formatted_message(&self) -> String {
        let mut msg = if let Some(s) = &self.scope {
            format!("{}({}): {}", self.commit_type, s, self.summary)
        } else {
            format!("{}: {}", self.commit_type, self.summary)
        };

        if !self.body_bullets.is_empty() {
            msg.push_str("\n\n");
            for b in &self.body_bullets {
                msg.push_str(&format!("- {}\n", b));
            }
        }

        if !self.breaking_changes.is_empty() {
            msg.push_str("\nBREAKING CHANGE:\n");
            for bc in &self.breaking_changes {
                msg.push_str(&format!("- {}\n", bc));
            }
        }

        msg
    }
}

pub struct CommitGenEngine;

impl CommitGenEngine {
    pub fn deduce_from_changed_files(
        changed_files: &[String],
        diff_snippet: &str,
    ) -> CommitProposal {
        let mut commit_type = "chore";
        let mut scope = None;

        let has_rust = changed_files.iter().any(|f| f.ends_with(".rs"));
        let has_tests = changed_files
            .iter()
            .any(|f| f.contains("test") || f.contains("spec"));
        let has_docs = changed_files
            .iter()
            .any(|f| f.ends_with(".md") || f.ends_with(".txt"));
        let has_crates = changed_files.iter().any(|f| f.contains("crates/"));

        if has_crates {
            for f in changed_files {
                if let Some(pos) = f.find("crates/") {
                    let sub = &f[pos + 7..];
                    if let Some(slash) = sub.find('/') {
                        let crate_name = &sub[..slash];
                        scope = Some(crate_name.replace("dardcor-", ""));
                        break;
                    }
                }
            }
        }

        let lower_diff = diff_snippet.to_lowercase();

        if lower_diff.contains("fix") || lower_diff.contains("bug") || lower_diff.contains("error")
        {
            commit_type = "fix";
        } else if has_tests && changed_files.len() == 1 {
            commit_type = "test";
        } else if has_docs && !has_rust {
            commit_type = "docs";
        } else if lower_diff.contains("refactor") {
            commit_type = "refactor";
        } else if lower_diff.contains("feat")
            || lower_diff.contains("pub fn")
            || lower_diff.contains("impl")
        {
            commit_type = "feat";
        }

        let summary = if let Some(s) = &scope {
            format!("update {} engine implementation and capabilities", s)
        } else if !changed_files.is_empty() {
            format!("update {} files across workspace", changed_files.len())
        } else {
            "apply workspace changes".to_string()
        };

        let mut bullets = Vec::new();
        for f in changed_files.iter().take(5) {
            bullets.push(format!("Modified {}", f));
        }
        if changed_files.len() > 5 {
            bullets.push(format!(
                "... and {} additional files",
                changed_files.len() - 5
            ));
        }

        CommitProposal {
            commit_type: commit_type.to_string(),
            scope,
            summary,
            body_bullets: bullets,
            breaking_changes: Vec::new(),
        }
    }
}
