/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionType {
    Add,
    Delete,
    Update,
    Move,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchChunk {
    pub del_lines: Vec<String>,
    pub ins_lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedPatchFile {
    pub file_path: String,
    pub action_type: ActionType,
    pub new_content: Option<String>,
    pub chunks: Vec<PatchChunk>,
    pub move_path: Option<String>,
}

pub struct PatchParser;

impl PatchParser {
    pub fn parse_patch(patch_str: &str) -> Result<Vec<ParsedPatchFile>, String> {
        let lines: Vec<&str> = patch_str.lines().collect();
        let mut results = Vec::new();
        let mut idx = 0;

        while idx < lines.len() {
            let line = lines[idx].trim();
            if line.starts_with("*** Begin Patch")
                || line.starts_with("*** End Patch")
                || line.is_empty()
            {
                idx += 1;
                continue;
            }

            if let Some(path) = line.strip_prefix("*** Update File:") {
                let file_path = path.trim().to_string();
                idx += 1;
                let mut chunks = Vec::new();
                let mut current_del = Vec::new();
                let mut current_ins = Vec::new();
                let mut in_chunk = false;

                while idx < lines.len() {
                    let sub = lines[idx];
                    if sub.starts_with("***") {
                        break;
                    }

                    if sub.starts_with("@@") {
                        if in_chunk && (!current_del.is_empty() || !current_ins.is_empty()) {
                            chunks.push(PatchChunk {
                                del_lines: std::mem::take(&mut current_del),
                                ins_lines: std::mem::take(&mut current_ins),
                            });
                        }
                        in_chunk = true;
                        idx += 1;
                        continue;
                    }

                    if let Some(stripped) = sub.strip_prefix('-') {
                        in_chunk = true;
                        current_del.push(stripped.to_string());
                    } else if let Some(stripped) = sub.strip_prefix('+') {
                        in_chunk = true;
                        current_ins.push(stripped.to_string());
                    } else if sub.starts_with(' ')
                        && in_chunk
                        && (!current_del.is_empty() || !current_ins.is_empty())
                    {
                        chunks.push(PatchChunk {
                            del_lines: std::mem::take(&mut current_del),
                            ins_lines: std::mem::take(&mut current_ins),
                        });
                        in_chunk = false;
                    }
                    idx += 1;
                }

                if !current_del.is_empty() || !current_ins.is_empty() {
                    chunks.push(PatchChunk {
                        del_lines: current_del,
                        ins_lines: current_ins,
                    });
                }

                results.push(ParsedPatchFile {
                    file_path,
                    action_type: ActionType::Update,
                    new_content: None,
                    chunks,
                    move_path: None,
                });
                continue;
            }

            if let Some(path) = line.strip_prefix("*** Add File:") {
                let file_path = path.trim().to_string();
                idx += 1;
                let mut content_lines = Vec::new();

                while idx < lines.len() {
                    let sub = lines[idx];
                    if sub.starts_with("***") {
                        break;
                    }
                    if let Some(ins) = sub.strip_prefix('+') {
                        content_lines.push(ins);
                    } else {
                        content_lines.push(sub);
                    }
                    idx += 1;
                }

                results.push(ParsedPatchFile {
                    file_path,
                    action_type: ActionType::Add,
                    new_content: Some(content_lines.join("\n")),
                    chunks: Vec::new(),
                    move_path: None,
                });
                continue;
            }

            if let Some(path) = line.strip_prefix("*** Delete File:") {
                let file_path = path.trim().to_string();
                idx += 1;
                results.push(ParsedPatchFile {
                    file_path,
                    action_type: ActionType::Delete,
                    new_content: None,
                    chunks: Vec::new(),
                    move_path: None,
                });
                continue;
            }

            idx += 1;
        }

        Ok(results)
    }

    pub fn apply_to_content(
        original_content: &str,
        chunks: &[PatchChunk],
    ) -> Result<String, String> {
        let mut content = original_content.to_string();

        for chunk in chunks {
            let del_block = chunk.del_lines.join("\n");
            let ins_block = chunk.ins_lines.join("\n");

            if del_block.is_empty() {
                content.push('\n');
                content.push_str(&ins_block);
            } else if content.contains(&del_block) {
                content = content.replacen(&del_block, &ins_block, 1);
            } else {
                let norm_content = content.replace("\r\n", "\n");
                let norm_del = del_block.replace("\r\n", "\n");
                let norm_ins = ins_block.replace("\r\n", "\n");

                if norm_content.contains(&norm_del) {
                    content = norm_content.replacen(&norm_del, &norm_ins, 1);
                } else {
                    return Err(format!(
                        "Hunk failed to match context: {:?}",
                        chunk.del_lines
                    ));
                }
            }
        }

        Ok(content)
    }
}
