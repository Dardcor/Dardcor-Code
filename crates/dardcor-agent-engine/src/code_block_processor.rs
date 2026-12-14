/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedCodeBlock {
    pub index: usize,
    pub language: String,
    pub file_path: Option<String>,
    pub code: String,
    pub markdown_before: String,
    pub vulnerabilities: Vec<String>,
}

pub struct CodeBlockProcessor;

impl CodeBlockProcessor {
    pub fn extract_blocks(markdown: &str) -> Vec<ExtractedCodeBlock> {
        let lines: Vec<&str> = markdown.lines().collect();
        let mut blocks = Vec::new();
        let mut idx = 0;
        let mut current_markdown_before = Vec::new();
        let mut block_index = 0;

        let fence_re = Regex::new(r"^(```+|~~~+)([\w\-+.]*)\s*(.*)$").unwrap();
        let filepath_re =
            Regex::new(r"(?i)(?:^|[\s#/*;<!-])(?:filepath|file|path):\s*([^\s*`'<>]+)").unwrap();

        while idx < lines.len() {
            let line = lines[idx];
            if let Some(caps) = fence_re.captures(line) {
                let fence = caps.get(1).map(|m| m.as_str()).unwrap_or("```");
                let language = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
                let fence_rest = caps.get(3).map(|m| m.as_str()).unwrap_or("");

                let mut file_path = None;
                if let Some(fp_cap) = filepath_re.captures(fence_rest) {
                    file_path = Some(fp_cap[1].to_string());
                }

                let mut code_lines = Vec::new();
                idx += 1;

                while idx < lines.len() {
                    let code_line = lines[idx];
                    if code_line.trim_end().starts_with(fence)
                        && code_line.trim_end().len() >= fence.len()
                    {
                        break;
                    }

                    if code_lines.is_empty() && file_path.is_none() {
                        if let Some(fp_cap) = filepath_re.captures(code_line) {
                            file_path = Some(fp_cap[1].to_string());
                        }
                    }

                    code_lines.push(code_line);
                    idx += 1;
                }

                let code_content = code_lines.join("\n");
                let vulns = Self::scan_vulnerabilities(&code_content);

                blocks.push(ExtractedCodeBlock {
                    index: block_index,
                    language,
                    file_path,
                    code: code_content,
                    markdown_before: current_markdown_before.join("\n"),
                    vulnerabilities: vulns,
                });

                block_index += 1;
                current_markdown_before.clear();
            } else {
                current_markdown_before.push(line);
            }
            idx += 1;
        }

        blocks
    }

    fn scan_vulnerabilities(code: &str) -> Vec<String> {
        let mut vulns = Vec::new();

        let secret_re = Regex::new(
            r#"(?i)(?:api_key|secret|token|password)\s*[:=]\s*["']([A-Za-z0-9_\-]{16,})["']"#,
        )
        .unwrap();
        if secret_re.is_match(code) {
            vulns.push("Potential hardcoded API key or credential secret detected".to_string());
        }

        let eval_re = Regex::new(r"\b(?:eval|exec)\s*\(").unwrap();
        if eval_re.is_match(code) {
            vulns.push("Use of eval() or exec() with potentially untrusted execution".to_string());
        }

        let ssrf_re = Regex::new(r"(?i)\bhttp://169\.254\.169\.254\b").unwrap();
        if ssrf_re.is_match(code) {
            vulns.push("Cloud metadata endpoint access detected (SSRF risk)".to_string());
        }

        vulns
    }
}
