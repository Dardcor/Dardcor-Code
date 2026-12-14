/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub children: Vec<TreeNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeScannerOptions {
    pub max_depth: usize,
    pub include_files: bool,
    pub custom_ignores: Vec<String>,
}

impl Default for TreeScannerOptions {
    fn default() -> Self {
        Self {
            max_depth: 4,
            include_files: true,
            custom_ignores: vec![
                ".git".to_string(),
                "node_modules".to_string(),
                "target".to_string(),
                ".next".to_string(),
                ".gemini".to_string(),
            ],
        }
    }
}

pub struct DirectoryTreeScanner;

impl DirectoryTreeScanner {
    pub fn scan<P: AsRef<Path>>(
        root: P,
        options: &TreeScannerOptions,
    ) -> Result<TreeNode, std::io::Error> {
        let root_path = root.as_ref();
        let metadata = fs::metadata(root_path)?;
        let name = root_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| root_path.to_string_lossy().to_string());

        let mut root_node = TreeNode {
            name,
            path: root_path.to_string_lossy().to_string(),
            is_dir: metadata.is_dir(),
            size_bytes: metadata.len(),
            children: Vec::new(),
        };

        if metadata.is_dir() {
            Self::scan_recursive(root_path, &mut root_node, 0, options)?;
        }

        Ok(root_node)
    }

    fn scan_recursive(
        dir: &Path,
        parent_node: &mut TreeNode,
        depth: usize,
        options: &TreeScannerOptions,
    ) -> Result<(), std::io::Error> {
        if depth >= options.max_depth {
            return Ok(());
        }

        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return Ok(()),
        };

        let mut child_entries = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();

            if options.custom_ignores.iter().any(|ig| ig == &file_name) {
                continue;
            }

            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };

            let is_dir = meta.is_dir();
            if !is_dir && !options.include_files {
                continue;
            }

            let mut node = TreeNode {
                name: file_name,
                path: path.to_string_lossy().to_string(),
                is_dir,
                size_bytes: meta.len(),
                children: Vec::new(),
            };

            if is_dir {
                let _ = Self::scan_recursive(&path, &mut node, depth + 1, options);
            }

            child_entries.push(node);
        }

        child_entries.sort_by(|a, b| {
            if a.is_dir != b.is_dir {
                b.is_dir.cmp(&a.is_dir)
            } else {
                a.name.cmp(&b.name)
            }
        });

        parent_node.children = child_entries;
        Ok(())
    }

    pub fn format_tree(node: &TreeNode) -> String {
        let mut out = String::new();
        out.push_str(&node.name);
        out.push('\n');
        Self::format_node_children(node, "", &mut out);
        out
    }

    fn format_node_children(node: &TreeNode, prefix: &str, out: &mut String) {
        let count = node.children.len();
        for (idx, child) in node.children.iter().enumerate() {
            let is_last = idx + 1 == count;
            let branch = if is_last { "`-- " } else { "|-- " };
            out.push_str(prefix);
            out.push_str(branch);
            out.push_str(&child.name);
            if child.is_dir {
                out.push('/');
            }
            out.push('\n');

            if child.is_dir && !child.children.is_empty() {
                let next_prefix = format!("{}{}", prefix, if is_last { "    " } else { "|   " });
                Self::format_node_children(child, &next_prefix, out);
            }
        }
    }
}
