/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookCellSummary {
    pub index: usize,
    pub cell_type: String,
    pub source_preview: String,
    pub line_count: usize,
    pub execution_count: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookSummary {
    pub nbformat: u32,
    pub nbformat_minor: u32,
    pub kernel_name: Option<String>,
    pub language: Option<String>,
    pub cell_count: usize,
    pub cells: Vec<NotebookCellSummary>,
}

pub struct NotebookTools;

impl NotebookTools {
    fn extract_cell_source(cell: &Value) -> String {
        match cell.get("source") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<&str>>()
                .join(""),
            _ => String::new(),
        }
    }

    fn split_source_lines(source: &str) -> Vec<Value> {
        let lines: Vec<&str> = source.split('\n').collect();
        let last_idx = lines.len().saturating_sub(1);
        lines
            .iter()
            .enumerate()
            .map(|(idx, line)| {
                if idx < last_idx {
                    Value::String(format!("{}\n", line))
                } else {
                    Value::String((*line).to_string())
                }
            })
            .collect()
    }

    fn build_cell_value(cell_type: &str, source: &str) -> Value {
        let source_lines = Self::split_source_lines(source);
        if cell_type == "code" {
            json!({
                "cell_type": "code",
                "execution_count": Value::Null,
                "metadata": {},
                "outputs": [],
                "source": source_lines
            })
        } else {
            json!({
                "cell_type": cell_type,
                "metadata": {},
                "source": source_lines
            })
        }
    }

    pub fn get_notebook_summary<P: AsRef<Path>>(path: P) -> Result<NotebookSummary, String> {
        let raw = fs::read_to_string(path.as_ref()).map_err(|e| e.to_string())?;
        let root: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;

        let nbformat = root.get("nbformat").and_then(|v| v.as_u64()).unwrap_or(4) as u32;
        let nbformat_minor = root
            .get("nbformat_minor")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32;

        let kernel_name = root
            .get("metadata")
            .and_then(|m| m.get("kernelspec"))
            .and_then(|k| k.get("name"))
            .and_then(|n| n.as_str())
            .map(|s| s.to_string());

        let language = root
            .get("metadata")
            .and_then(|m| m.get("language_info"))
            .and_then(|l| l.get("name"))
            .and_then(|n| n.as_str())
            .map(|s| s.to_string());

        let raw_cells = root
            .get("cells")
            .and_then(|c| c.as_array())
            .ok_or_else(|| "Invalid notebook: missing cells array".to_string())?;

        let mut cells = Vec::with_capacity(raw_cells.len());
        for (index, cell) in raw_cells.iter().enumerate() {
            let cell_type = cell
                .get("cell_type")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let source = Self::extract_cell_source(cell);
            let line_count = if source.is_empty() {
                0
            } else {
                source.lines().count()
            };
            let source_preview: String = source.chars().take(160).collect();
            let execution_count = cell.get("execution_count").and_then(|v| v.as_u64());

            cells.push(NotebookCellSummary {
                index,
                cell_type,
                source_preview,
                line_count,
                execution_count,
            });
        }

        Ok(NotebookSummary {
            nbformat,
            nbformat_minor,
            kernel_name,
            language,
            cell_count: cells.len(),
            cells,
        })
    }

    pub fn edit_notebook_cell<P: AsRef<Path>>(
        path: P,
        cell_index: usize,
        new_source: &str,
        cell_type: Option<&str>,
    ) -> Result<(), String> {
        let path_ref = path.as_ref();
        let raw = fs::read_to_string(path_ref).map_err(|e| e.to_string())?;
        let mut root: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;

        let cells = root
            .get_mut("cells")
            .and_then(|c| c.as_array_mut())
            .ok_or_else(|| "Invalid notebook: missing cells array".to_string())?;

        if cell_index >= cells.len() {
            return Err(format!(
                "Cell index {} out of bounds (notebook has {} cells)",
                cell_index,
                cells.len()
            ));
        }

        let target = &mut cells[cell_index];
        let obj = target
            .as_object_mut()
            .ok_or_else(|| "Invalid cell object".to_string())?;

        obj.insert(
            "source".to_string(),
            Value::Array(Self::split_source_lines(new_source)),
        );

        if let Some(new_type) = cell_type {
            obj.insert("cell_type".to_string(), Value::String(new_type.to_string()));
            if new_type == "code" {
                obj.entry("execution_count".to_string())
                    .or_insert(Value::Null);
                obj.entry("outputs".to_string())
                    .or_insert_with(|| Value::Array(Vec::new()));
            } else {
                obj.remove("execution_count");
                obj.remove("outputs");
            }
        }

        let serialized = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
        fs::write(path_ref, serialized).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn create_notebook<P: AsRef<Path>>(
        path: P,
        kernel_name: Option<&str>,
        language: Option<&str>,
        initial_cells: &[(&str, &str)],
    ) -> Result<(), String> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }

        let cells: Vec<Value> = initial_cells
            .iter()
            .map(|(ctype, src)| Self::build_cell_value(ctype, src))
            .collect();

        let mut metadata = serde_json::Map::new();
        if let Some(k) = kernel_name {
            metadata.insert(
                "kernelspec".to_string(),
                json!({
                    "display_name": k,
                    "language": language.unwrap_or("python"),
                    "name": k
                }),
            );
        }
        if let Some(lang) = language {
            metadata.insert(
                "language_info".to_string(),
                json!({
                    "name": lang
                }),
            );
        }

        let nb = json!({
            "cells": cells,
            "metadata": Value::Object(metadata),
            "nbformat": 4,
            "nbformat_minor": 5
        });

        let serialized = serde_json::to_string_pretty(&nb).map_err(|e| e.to_string())?;
        fs::write(path_ref, serialized).map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_create_and_summarize_notebook() {
        let dir = tempdir().unwrap();
        let nb_path = dir.path().join("analysis.ipynb");

        NotebookTools::create_notebook(
            &nb_path,
            Some("python3"),
            Some("python"),
            &[
                ("markdown", "# Title\nIntro"),
                ("code", "import math\nprint(math.pi)"),
            ],
        )
        .unwrap();

        let summary = NotebookTools::get_notebook_summary(&nb_path).unwrap();
        assert_eq!(summary.nbformat, 4);
        assert_eq!(summary.cell_count, 2);
        assert_eq!(summary.kernel_name.as_deref(), Some("python3"));
        assert_eq!(summary.language.as_deref(), Some("python"));
        assert_eq!(summary.cells[0].cell_type, "markdown");
        assert_eq!(summary.cells[1].cell_type, "code");
        assert_eq!(summary.cells[1].line_count, 2);
        assert!(summary.cells[1].source_preview.contains("import math"));
    }

    #[test]
    fn test_edit_notebook_cell_updates_source_and_type() {
        let dir = tempdir().unwrap();
        let nb_path = dir.path().join("edit.ipynb");

        NotebookTools::create_notebook(
            &nb_path,
            None,
            None,
            &[("code", "x = 1"), ("markdown", "old note")],
        )
        .unwrap();

        NotebookTools::edit_notebook_cell(&nb_path, 1, "x = 42\ny = 99", Some("code")).unwrap();
        let summary = NotebookTools::get_notebook_summary(&nb_path).unwrap();
        assert_eq!(summary.cells[1].cell_type, "code");
        assert_eq!(summary.cells[1].line_count, 2);
        assert!(summary.cells[1].source_preview.contains("x = 42"));
    }

    #[test]
    fn test_edit_notebook_cell_out_of_bounds_errors() {
        let dir = tempdir().unwrap();
        let nb_path = dir.path().join("oob.ipynb");
        NotebookTools::create_notebook(&nb_path, None, None, &[("code", "pass")]).unwrap();
        let res = NotebookTools::edit_notebook_cell(&nb_path, 5, "fail", None);
        assert!(res.is_err());
    }
}
