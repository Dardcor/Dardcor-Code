/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    NotStarted,
    InProgress,
    Completed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TodoItem {
    pub id: String,
    pub step: String,
    pub status: TodoStatus,
    pub explanation: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TodoListManager {
    items: Vec<TodoItem>,
}

impl TodoListManager {
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    pub fn add_item(&mut self, step: &str, explanation: Option<&str>) -> Result<TodoItem, String> {
        let id = format!("task_{}", self.items.len() + 1);
        let item = TodoItem {
            id,
            step: step.to_string(),
            status: TodoStatus::NotStarted,
            explanation: explanation.map(|s| s.to_string()),
        };
        self.items.push(item.clone());
        Ok(item)
    }

    pub fn set_status(&mut self, id: &str, status: TodoStatus) -> Result<(), String> {
        if status == TodoStatus::InProgress {
            for existing in &self.items {
                if existing.id != id && existing.status == TodoStatus::InProgress {
                    return Err(format!(
                        "Cannot set '{}' to in_progress: task '{}' is already in_progress",
                        id, existing.id
                    ));
                }
            }
        }

        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| format!("Task with ID '{}' not found", id))?;

        item.status = status;
        Ok(())
    }

    pub fn list(&self) -> &[TodoItem] {
        &self.items
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("### Execution Plan\n\n");
        for item in &self.items {
            let mark = match item.status {
                TodoStatus::Completed => "[x]",
                TodoStatus::InProgress => "[/]",
                TodoStatus::Cancelled => "[-]",
                TodoStatus::NotStarted => "[ ]",
            };
            out.push_str(&format!("- {} **{}**", mark, item.step));
            if let Some(exp) = &item.explanation {
                out.push_str(&format!(": {}", exp));
            }
            out.push('\n');
        }
        out
    }
}
