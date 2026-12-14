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
    pub uri: String,
    pub original_content: String,
    pub current_content: String,
    pub timestamp_ms: u64,
}

#[derive(Debug, Default, Clone)]
pub struct SnapshotTracker {
    snapshots: HashMap<String, FileSnapshot>,
    insertion_order: Vec<String>,
}

impl SnapshotTracker {
    pub fn new() -> Self {
        Self {
            snapshots: HashMap::new(),
            insertion_order: Vec::new(),
        }
    }

    pub fn track(&mut self, path: &str, content: &str) {
        if let Some(snapshot) = self.snapshots.get_mut(path) {
            snapshot.current_content = content.to_string();
            return;
        }
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        self.snapshots.insert(
            path.to_string(),
            FileSnapshot {
                path: path.to_string(),
                uri: path.to_string(),
                original_content: content.to_string(),
                current_content: content.to_string(),
                timestamp_ms,
            },
        );
        self.insertion_order.push(path.to_string());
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
        let mut paths: Vec<_> = self.snapshots.keys().cloned().collect();
        paths.sort();
        paths
    }

    pub fn get_tracked_paths_in_insertion_order(&self) -> Vec<String> {
        self.insertion_order
            .iter()
            .filter(|path| self.snapshots.contains_key(*path))
            .cloned()
            .collect()
    }

    pub fn get_tracked_uris(&self) -> Vec<String> {
        self.insertion_order
            .iter()
            .filter_map(|path| self.snapshots.get(path))
            .map(|snapshot| snapshot.uri.clone())
            .collect()
    }

    pub fn has_modified(&self, path: &str) -> bool {
        self.snapshots
            .get(path)
            .map(|s| s.original_content != s.current_content)
            .unwrap_or(false)
    }

    pub fn all_modified(&self) -> Vec<&FileSnapshot> {
        self.insertion_order
            .iter()
            .filter_map(|path| self.snapshots.get(path))
            .filter(|s| s.original_content != s.current_content)
            .collect()
    }

    pub fn clear(&mut self) {
        self.snapshots.clear();
        self.insertion_order.clear();
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn tracked_paths_are_sorted() {
        let mut tracker = SnapshotTracker::new();
        tracker.track("z.rs", "");
        tracker.track("a.rs", "");
        assert_eq!(tracker.get_tracked_paths(), vec!["a.rs", "z.rs"]);
    }

    #[test]
    fn tracked_paths_equal_tracked_uris_for_path_backed_snapshots() {
        let mut tracker = SnapshotTracker::new();
        tracker.track("src/main.rs", "before");
        tracker.track("src/lib.rs", "before");
        tracker.update("src/main.rs", "after");

        assert_eq!(
            tracker.get_tracked_paths_in_insertion_order(),
            tracker.get_tracked_uris()
        );
        assert_eq!(tracker.all_modified()[0].path, "src/main.rs");
    }

    #[test]
    fn tracked_uris_preserve_insertion_order() {
        let mut tracker = SnapshotTracker::new();
        tracker.track("z.rs", "");
        tracker.track("a.rs", "");
        assert_eq!(
            tracker.get_tracked_uris(),
            vec!["z.rs".to_owned(), "a.rs".to_owned()]
        );
        assert_eq!(
            tracker.get_tracked_paths_in_insertion_order(),
            tracker.get_tracked_uris()
        );
    }

    #[test]
    fn tracking_existing_path_does_not_change_original_content_or_order() {
        let mut tracker = SnapshotTracker::new();
        tracker.track("z.rs", "initial");
        tracker.track("a.rs", "initial");
        tracker.track("z.rs", "changed");

        let snapshot = tracker.get("z.rs").unwrap();
        assert_eq!(snapshot.original_content, "initial");
        assert_eq!(snapshot.current_content, "changed");
        assert_eq!(tracker.get_tracked_uris(), vec!["z.rs", "a.rs"]);
    }
}
