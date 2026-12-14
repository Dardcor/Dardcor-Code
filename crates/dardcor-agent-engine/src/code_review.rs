/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReviewSeverity {
    Info,
    Warning,
    Error,
    Critical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewFinding {
    pub file_path: String,
    pub line_number: usize,
    pub severity: ReviewSeverity,
    pub rule_id: String,
    pub message: String,
    pub suggested_patch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffHunk {
    pub old_start: usize,
    pub old_lines: usize,
    pub new_start: usize,
    pub new_lines: usize,
    pub header: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDiff {
    pub old_path: String,
    pub new_path: String,
    pub is_new: bool,
    pub is_deleted: bool,
    pub hunks: Vec<DiffHunk>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewReport {
    pub total_files_analyzed: usize,
    pub findings: Vec<ReviewFinding>,
    pub summary: String,
    pub passed: bool,
}

pub struct CodeReviewEngine;

impl CodeReviewEngine {
    pub fn parse_unified_diff(raw_diff: &str) -> Vec<FileDiff> {
        let mut files = Vec::new();
        let mut current_file: Option<FileDiff> = None;
        let mut current_hunk: Option<DiffHunk> = None;

        for line in raw_diff.lines() {
            if line.starts_with("diff --git ") {
                if let Some(h) = current_hunk.take() {
                    if let Some(f) = current_file.as_mut() {
                        f.hunks.push(h);
                    }
                }
                if let Some(f) = current_file.take() {
                    files.push(f);
                }

                let parts: Vec<&str> = line.split_whitespace().collect();
                let old_p = parts
                    .get(2)
                    .unwrap_or(&"a/unknown")
                    .trim_start_matches("a/");
                let new_p = parts
                    .get(3)
                    .unwrap_or(&"b/unknown")
                    .trim_start_matches("b/");

                current_file = Some(FileDiff {
                    old_path: old_p.to_string(),
                    new_path: new_p.to_string(),
                    is_new: false,
                    is_deleted: false,
                    hunks: Vec::new(),
                });
            } else if line.starts_with("--- ") {
                if line.contains("/dev/null") {
                    if let Some(f) = current_file.as_mut() {
                        f.is_new = true;
                    }
                }
            } else if line.starts_with("+++ ") {
                if line.contains("/dev/null") {
                    if let Some(f) = current_file.as_mut() {
                        f.is_deleted = true;
                    }
                }
            } else if line.starts_with("@@ ") {
                if let Some(h) = current_hunk.take() {
                    if let Some(f) = current_file.as_mut() {
                        f.hunks.push(h);
                    }
                }

                let (old_start, old_lines, new_start, new_lines) = Self::parse_hunk_header(line);
                current_hunk = Some(DiffHunk {
                    old_start,
                    old_lines,
                    new_start,
                    new_lines,
                    header: line.to_string(),
                    lines: Vec::new(),
                });
            } else if let Some(h) = current_hunk.as_mut() {
                if line.starts_with('+') || line.starts_with('-') || line.starts_with(' ') {
                    h.lines.push(line.to_string());
                }
            }
        }

        if let Some(h) = current_hunk.take() {
            if let Some(f) = current_file.as_mut() {
                f.hunks.push(h);
            }
        }
        if let Some(f) = current_file.take() {
            files.push(f);
        }

        files
    }

    fn parse_hunk_header(header: &str) -> (usize, usize, usize, usize) {
        let mut old_start = 1;
        let mut old_lines = 1;
        let mut new_start = 1;
        let mut new_lines = 1;

        if let Some(mid) = header.strip_prefix("@@ -") {
            if let Some(end) = mid.find(" @@") {
                let spec = &mid[..end];
                let parts: Vec<&str> = spec.split(" +").collect();
                if let Some(old_spec) = parts.first() {
                    let nums: Vec<&str> = old_spec.split(',').collect();
                    old_start = nums.first().and_then(|s| s.parse().ok()).unwrap_or(1);
                    old_lines = nums.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
                }
                if let Some(new_spec) = parts.get(1) {
                    let nums: Vec<&str> = new_spec.split(',').collect();
                    new_start = nums.first().and_then(|s| s.parse().ok()).unwrap_or(1);
                    new_lines = nums.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
                }
            }
        }

        (old_start, old_lines, new_start, new_lines)
    }

    pub fn analyze_diff(raw_diff: &str) -> ReviewReport {
        let diffs = Self::parse_unified_diff(raw_diff);
        let mut findings = Vec::new();

        for file in &diffs {
            for hunk in &file.hunks {
                let mut current_new_line = hunk.new_start;
                for line in &hunk.lines {
                    if let Some(added) = line.strip_prefix('+') {
                        let lower = added.to_lowercase();

                        if lower.contains("api_key = \"")
                            || lower.contains("secret = \"")
                            || lower.contains("password = \"")
                            || lower.contains("token = \"")
                        {
                            findings.push(ReviewFinding {
                                file_path: file.new_path.clone(),
                                line_number: current_new_line,
                                severity: ReviewSeverity::Critical,
                                rule_id: "SEC001".to_string(),
                                message: "Possible hardcoded secret or credential detected in source code".to_string(),
                                suggested_patch: Some("Use environment variable or secure vault instead".to_string()),
                            });
                        }

                        if lower.contains("eval(") || lower.contains("exec(") {
                            findings.push(ReviewFinding {
                                file_path: file.new_path.clone(),
                                line_number: current_new_line,
                                severity: ReviewSeverity::Critical,
                                rule_id: "SEC002".to_string(),
                                message: "Use of dynamic code evaluation (eval/exec) poses severe code injection risks".to_string(),
                                suggested_patch: None,
                            });
                        }

                        if added.contains(".unwrap()") && !file.new_path.contains("test") {
                            findings.push(ReviewFinding {
                                file_path: file.new_path.clone(),
                                line_number: current_new_line,
                                severity: ReviewSeverity::Warning,
                                rule_id: "RUST001".to_string(),
                                message: "Direct unwrap() in production code may cause unhandled panics; prefer '?' or match".to_string(),
                                suggested_patch: None,
                            });
                        }

                        if lower.contains("todo:") || lower.contains("fixme:") {
                            findings.push(ReviewFinding {
                                file_path: file.new_path.clone(),
                                line_number: current_new_line,
                                severity: ReviewSeverity::Info,
                                rule_id: "CODE001".to_string(),
                                message: format!("Unresolved marker: {}", added.trim()),
                                suggested_patch: None,
                            });
                        }

                        current_new_line += 1;
                    } else if line.starts_with(' ') {
                        current_new_line += 1;
                    }
                }
            }
        }

        let passed = !findings
            .iter()
            .any(|f| f.severity == ReviewSeverity::Critical);
        let summary = format!(
            "Analyzed {} files, found {} issues ({} critical, {} warning, {} info). Result: {}",
            diffs.len(),
            findings.len(),
            findings
                .iter()
                .filter(|f| f.severity == ReviewSeverity::Critical)
                .count(),
            findings
                .iter()
                .filter(|f| f.severity == ReviewSeverity::Warning)
                .count(),
            findings
                .iter()
                .filter(|f| f.severity == ReviewSeverity::Info)
                .count(),
            if passed { "PASSED" } else { "FAILED" }
        );

        ReviewReport {
            total_files_analyzed: diffs.len(),
            findings,
            summary,
            passed,
        }
    }
}
