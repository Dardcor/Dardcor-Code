/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSnapshot {
    pub path: String,
    pub original_content: String,
    pub current_content: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Default, Clone)]
pub struct SnapshotTracker {
    snapshots: HashMap<String, FileSnapshot>,
}

impl SnapshotTracker {
    pub fn new() -> Self {
        Self {
            snapshots: HashMap::new(),
        }
    }

    pub fn track(&mut self, path: &str, content: &str) {
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        self.snapshots
            .entry(path.to_string())
            .and_modify(|s| s.current_content = content.to_string())
            .or_insert_with(|| FileSnapshot {
                path: path.to_string(),
                original_content: content.to_string(),
                current_content: content.to_string(),
                timestamp_ms,
            });
    }

    pub fn update(&mut self, path: &str, content: &str) {
        if let Some(existing) = self.snapshots.get_mut(path) {
            existing.current_content = content.to_string();
        } else {
            self.track(path, content);
        }
    }

    pub fn has(&self, path: &str) -> bool {
        self.snapshots.contains_key(path)
    }

    pub fn get(&self, path: &str) -> Option<&FileSnapshot> {
        self.snapshots.get(path)
    }

    pub fn get_tracked_paths(&self) -> Vec<String> {
        self.snapshots.keys().cloned().collect()
    }

    pub fn has_modified(&self, path: &str) -> bool {
        self.snapshots
            .get(path)
            .map(|s| s.original_content != s.current_content)
            .unwrap_or(false)
    }

    pub fn all_modified(&self) -> Vec<&FileSnapshot> {
        self.snapshots
            .values()
            .filter(|s| s.original_content != s.current_content)
            .collect()
    }

    pub fn clear(&mut self) {
        self.snapshots.clear();
    }
}
