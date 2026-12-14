/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticLevel {
    Error,
    Warning,
    Note,
    Help,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticItem {
    pub file_path: String,
    pub line: usize,
    pub column: usize,
    pub code: Option<String>,
    pub level: DiagnosticLevel,
    pub message: String,
    pub source_line: Option<String>,
}

pub struct DiagnosticEngine;

impl DiagnosticEngine {
    pub fn parse_compiler_output(output: &str) -> Vec<DiagnosticItem> {
        let mut items = Vec::new();

        for line in output.lines() {
            let trimmed = line.trim();

            if trimmed.starts_with("error[")
                || trimmed.starts_with("warning[")
                || trimmed.starts_with("error:")
                || trimmed.starts_with("warning:")
            {
                let is_error = trimmed.starts_with("error");
                let code = trimmed.find('[').and_then(|start| {
                    trimmed
                        .find(']')
                        .map(|end| trimmed[start + 1..end].to_string())
                });

                let msg = trimmed
                    .split(':')
                    .skip(1)
                    .collect::<Vec<&str>>()
                    .join(":")
                    .trim()
                    .to_string();

                items.push(DiagnosticItem {
                    file_path: String::new(),
                    line: 1,
                    column: 1,
                    code,
                    level: if is_error {
                        DiagnosticLevel::Error
                    } else {
                        DiagnosticLevel::Warning
                    },
                    message: if msg.is_empty() {
                        trimmed.to_string()
                    } else {
                        msg
                    },
                    source_line: None,
                });
            } else if trimmed.starts_with("--> ") {
                let loc = trimmed.trim_start_matches("--> ").trim();
                let parts: Vec<&str> = loc.split(':').collect();
                if parts.len() >= 3 {
                    if let Some(last) = items.last_mut() {
                        last.file_path = parts[0].to_string();
                        last.line = parts[1].parse().unwrap_or(1);
                        last.column = parts[2].parse().unwrap_or(1);
                    }
                }
            } else if trimmed.contains("error TS") || trimmed.contains("warning TS") {
                let parts: Vec<&str> = trimmed.split(": ").collect();
                if parts.len() >= 2 {
                    let loc_part = parts[0];
                    let msg_part = parts[1..].join(": ");

                    let loc_split: Vec<&str> = loc_part.split('(').collect();
                    let file_p = loc_split.first().unwrap_or(&"").trim().to_string();
                    let mut line_num = 1;
                    let mut col_num = 1;

                    if loc_split.len() >= 2 {
                        let nums = loc_split[1].trim_end_matches(')');
                        let num_parts: Vec<&str> = nums.split(',').collect();
                        line_num = num_parts.first().and_then(|s| s.parse().ok()).unwrap_or(1);
                        col_num = num_parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
                    }

                    items.push(DiagnosticItem {
                        file_path: file_p,
                        line: line_num,
                        column: col_num,
                        code: Some("TS".to_string()),
                        level: if trimmed.contains("error TS") {
                            DiagnosticLevel::Error
                        } else {
                            DiagnosticLevel::Warning
                        },
                        message: msg_part,
                        source_line: None,
                    });
                }
            }
        }

        items
    }

    pub fn build_repair_prompt(
        diagnostics: &[DiagnosticItem],
        file_content: Option<&str>,
    ) -> String {
        let mut prompt = String::from("The following diagnostic errors were detected:\n\n");

        for (i, d) in diagnostics.iter().enumerate() {
            prompt.push_str(&format!(
                "{}. [{:?}] {}:{}:{} - {}{}\n",
                i + 1,
                d.level,
                d.file_path,
                d.line,
                d.column,
                d.code.as_deref().unwrap_or(""),
                d.message
            ));
        }

        if let Some(code) = file_content {
            prompt.push_str("\nContext file content:\n```\n");
            prompt.push_str(code);
            prompt.push_str("\n```\n");
        }

        prompt.push_str("\nPlease generate a minimal, targeted patch to resolve these errors without breaking existing functionality.");
        prompt
    }
}
