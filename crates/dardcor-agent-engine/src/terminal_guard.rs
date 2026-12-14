/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Safe,
    Caution,
    Dangerous,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandSecurityAnalysis {
    pub command: String,
    pub risk_level: RiskLevel,
    pub requires_approval: bool,
    pub reasons: Vec<String>,
}

pub struct TerminalSecurityGuard;

impl TerminalSecurityGuard {
    pub fn analyze_command(command: &str, workspace_root: Option<&str>) -> CommandSecurityAnalysis {
        let trimmed = command.trim();
        let mut reasons = Vec::new();
        let mut risk_level = RiskLevel::Safe;

        let critical_patterns = [
            r"(?i)\brm\s+-[a-z]*r[a-z]*f\s+[/\\]",
            r"(?i)\bdel\s+(?:/[a-z]\s+)*[c-z]:[/\\]",
            r"(?i)\bformat\s+[c-z]:",
            r"(?i)\bmkfs\b",
            r"(?i)\bdd\s+if=.*of=/dev/(?:sd|hd|nvme)",
            r"(?i)\b(?:reg\s+delete|regedit)\b",
            r"(?i)\bgit\s+reset\s+--hard\b",
            r"(?i)\bgit\s+push\s+(?:.*--force|-f\b)",
            r"(?i)\b(?:shutdown|reboot|init\s+0)\b",
            r"(?i)\bchmod\s+-R\s+777\s+[/\\]",
            r"(?i)\bdrop\s+database\b",
        ];

        for pat in critical_patterns {
            if let Ok(re) = Regex::new(pat) {
                if re.is_match(trimmed) {
                    risk_level = RiskLevel::Dangerous;
                    reasons.push(format!(
                        "Command matches critical destructive pattern: {}",
                        pat
                    ));
                    break;
                }
            }
        }

        if risk_level != RiskLevel::Dangerous {
            let caution_patterns = [
                r"(?i)\bgit\s+clean\s+-[a-z]*f",
                r"(?i)\bnpm\s+publish\b",
                r"(?i)\bdocker\s+(?:system\s+prune|rm\s+-f)\b",
                r"(?i)\bkill(?:all)?\s+-9\b",
                r"(?i)\b(?:curl|wget)\b.*\|\s*(?:bash|sh|powershell|cmd)\b",
            ];

            for pat in caution_patterns {
                if let Ok(re) = Regex::new(pat) {
                    if re.is_match(trimmed) {
                        risk_level = RiskLevel::Caution;
                        reasons.push(format!("Command requires caution: matches pattern {}", pat));
                        break;
                    }
                }
            }
        }

        if workspace_root.is_some()
            && risk_level == RiskLevel::Safe
            && (trimmed.contains("../../../") || trimmed.contains(r"..\..\..\"))
        {
            risk_level = RiskLevel::Caution;
            reasons.push(
                "Command contains deep parent directory traversal outside workspace".to_string(),
            );
        }

        let requires_approval = risk_level == RiskLevel::Dangerous;

        CommandSecurityAnalysis {
            command: trimmed.to_string(),
            risk_level,
            requires_approval,
            reasons,
        }
    }
}
