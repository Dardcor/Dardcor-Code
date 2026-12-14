/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use dardcor_agent_engine::{IgnoreRuleSet, SmartEditOptions, SmartEditor};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadFileResult {
    pub content: String,
    pub total_lines: usize,
    pub bytes_read: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirEntryInfo {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrepMatch {
    pub file_path: String,
    pub line_number: usize,
    pub line_content: String,
}

pub struct FsTools;

impl FsTools {
    pub fn read_file<P: AsRef<Path>>(
        path: P,
        start_line: Option<usize>,
        end_line: Option<usize>,
        max_bytes: Option<usize>,
    ) -> Result<ReadFileResult, std::io::Error> {
        let content = fs::read_to_string(path)?;
        let has_trailing_newline = content.ends_with('\n');
        let mut lines: Vec<&str> = content.split('\n').collect();
        if has_trailing_newline {
            lines.pop();
        }
        let total_lines = lines.len();

        let s_idx = start_line.unwrap_or(1).saturating_sub(1);
        let e_idx = end_line.unwrap_or(total_lines).min(total_lines).max(s_idx);

        let selected_content = if s_idx < total_lines {
            lines[s_idx..e_idx].join("\n")
        } else {
            String::new()
        };
        let limit = max_bytes.unwrap_or(46080);
        let truncated = selected_content.len() > limit;
        let final_content = if truncated {
            let mut boundary = limit.min(selected_content.len());
            while boundary > 0 && !selected_content.is_char_boundary(boundary) {
                boundary -= 1;
            }
            selected_content[..boundary].to_string()
        } else {
            selected_content
        };

        let bytes_read = final_content.len();

        Ok(ReadFileResult {
            content: final_content,
            total_lines,
            bytes_read,
            truncated,
        })
    }

    pub fn write_file<P: AsRef<Path>>(
        path: P,
        content: &str,
        overwrite: bool,
        append: bool,
    ) -> Result<(), std::io::Error> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        if path.exists() && !overwrite && !append {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "File already exists and neither overwrite nor append was set",
            ));
        }

        if append {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?;
            file.write_all(content.as_bytes())?;
        } else {
            fs::write(path, content)?;
        }

        Ok(())
    }

    pub fn edit_file<P: AsRef<Path>>(
        path: P,
        target: &str,
        replacement: &str,
    ) -> Result<(), std::io::Error> {
        let path = path.as_ref();
        let content = fs::read_to_string(path)?;
        let options = SmartEditOptions::default();

        let res = SmartEditor::replace(&content, target, replacement, &options)
            .map_err(|e| std::io::Error::other(e.to_string()))?;

        fs::write(path, res.new_content)?;
        Ok(())
    }

    pub fn list_directory<P: AsRef<Path>>(
        dir: P,
        recursive: bool,
        max_depth: usize,
    ) -> Result<Vec<DirEntryInfo>, std::io::Error> {
        let mut results = Vec::new();
        Self::list_dir_inner(dir.as_ref(), recursive, 0, max_depth, &mut results)?;
        Ok(results)
    }

    fn list_dir_inner(
        current: &Path,
        recursive: bool,
        curr_depth: usize,
        max_depth: usize,
        results: &mut Vec<DirEntryInfo>,
    ) -> Result<(), std::io::Error> {
        if curr_depth > max_depth {
            return Ok(());
        }

        for entry in fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let metadata = entry.metadata()?;
            let is_dir = metadata.is_dir();

            results.push(DirEntryInfo {
                name,
                path: path.to_string_lossy().to_string(),
                is_dir,
                size_bytes: metadata.len(),
            });

            if is_dir && recursive && curr_depth < max_depth {
                let _ = Self::list_dir_inner(&path, recursive, curr_depth + 1, max_depth, results);
            }
        }

        Ok(())
    }

    pub fn grep_search<P: AsRef<Path>>(
        root: P,
        pattern: &str,
        max_results: usize,
    ) -> Result<Vec<GrepMatch>, std::io::Error> {
        let regex = Regex::new(pattern)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;

        let mut matches = Vec::new();
        let mut files_to_scan = Vec::new();
        let mut stack = vec![root.as_ref().to_path_buf()];

        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        let fname = p.file_name().unwrap_or_default().to_string_lossy();
                        if fname != ".git" && fname != "node_modules" && fname != "target" {
                            stack.push(p);
                        }
                    } else if p.is_file() {
                        files_to_scan.push(p);
                    }
                }
            }
        }

        for file_path in files_to_scan {
            if let Ok(content) = fs::read_to_string(&file_path) {
                for (idx, line) in content.lines().enumerate() {
                    if regex.is_match(line) {
                        matches.push(GrepMatch {
                            file_path: file_path.to_string_lossy().to_string(),
                            line_number: idx + 1,
                            line_content: line.to_string(),
                        });
                        if matches.len() >= max_results {
                            return Ok(matches);
                        }
                    }
                }
            }
        }

        Ok(matches)
    }

    pub fn file_search<P: AsRef<Path>>(
        root: P,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<PathBuf>, std::io::Error> {
        let mut matches = Vec::new();
        let mut stack = vec![root.as_ref().to_path_buf()];
        let q_lower = query.to_lowercase();

        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        let fname = p.file_name().unwrap_or_default().to_string_lossy();
                        if fname != ".git" && fname != "node_modules" && fname != "target" {
                            stack.push(p);
                        }
                    } else if p.is_file() {
                        let fname = p
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase();
                        if fname.contains(&q_lower) {
                            matches.push(p);
                            if matches.len() >= max_results {
                                return Ok(matches);
                            }
                        }
                    }
                }
            }
        }

        Ok(matches)
    }

    pub fn load_ignore_rules<P: AsRef<Path>>(root: P) -> IgnoreRuleSet {
        let mut rules = IgnoreRuleSet::new();
        rules.load_from_dir(root);
        rules
    }

    fn is_path_ignored(root: &Path, target: &Path, rules: &IgnoreRuleSet) -> bool {
        let rel = target.strip_prefix(root).unwrap_or(target);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str.is_empty() {
            return false;
        }
        rules.is_ignored(&rel_str)
    }

    pub fn filter_ignored_paths<P: AsRef<Path>>(root: P, paths: &[String]) -> Vec<String> {
        let rules = Self::load_ignore_rules(root);
        rules.filter_paths(paths)
    }

    pub fn read_file_filtered<P: AsRef<Path>, Q: AsRef<Path>>(
        root: P,
        path: Q,
        start_line: Option<usize>,
        end_line: Option<usize>,
        max_bytes: Option<usize>,
    ) -> Result<ReadFileResult, std::io::Error> {
        let rules = Self::load_ignore_rules(root.as_ref());
        if Self::is_path_ignored(root.as_ref(), path.as_ref(), &rules) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "Path is excluded by ignore rules",
            ));
        }
        Self::read_file(path, start_line, end_line, max_bytes)
    }

    pub fn list_directory_filtered<P: AsRef<Path>>(
        dir: P,
        recursive: bool,
        max_depth: usize,
    ) -> Result<Vec<DirEntryInfo>, std::io::Error> {
        let root = dir.as_ref();
        let rules = Self::load_ignore_rules(root);
        let mut results = Vec::new();
        Self::list_dir_filtered_inner(root, root, recursive, 0, max_depth, &rules, &mut results)?;
        Ok(results)
    }

    fn list_dir_filtered_inner(
        root: &Path,
        current: &Path,
        recursive: bool,
        curr_depth: usize,
        max_depth: usize,
        rules: &IgnoreRuleSet,
        results: &mut Vec<DirEntryInfo>,
    ) -> Result<(), std::io::Error> {
        if curr_depth > max_depth {
            return Ok(());
        }

        for entry in fs::read_dir(current)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = entry.metadata()?;
            let is_dir = metadata.is_dir();
            let ignored_path = if is_dir {
                format!(
                    "{}/",
                    path.strip_prefix(root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/")
                )
            } else {
                path.strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/")
            };
            if rules.is_ignored(&ignored_path) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();

            results.push(DirEntryInfo {
                name,
                path: path.to_string_lossy().to_string(),
                is_dir,
                size_bytes: metadata.len(),
            });

            if is_dir && recursive && curr_depth < max_depth {
                let _ = Self::list_dir_filtered_inner(
                    root,
                    &path,
                    recursive,
                    curr_depth + 1,
                    max_depth,
                    rules,
                    results,
                );
            }
        }

        Ok(())
    }

    pub fn search_respecting_ignore<P: AsRef<Path>>(
        root: P,
        pattern: &str,
        max_results: usize,
    ) -> Result<Vec<GrepMatch>, std::io::Error> {
        let root_path = root.as_ref();
        let rules = Self::load_ignore_rules(root_path);
        let regex = Regex::new(pattern)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;

        let mut matches = Vec::new();
        let mut files_to_scan = Vec::new();
        let mut stack = vec![root_path.to_path_buf()];

        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if Self::is_path_ignored(root_path, &p, &rules) {
                        continue;
                    }
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.is_file() {
                        files_to_scan.push(p);
                    }
                }
            }
        }

        for file_path in files_to_scan {
            if let Ok(content) = fs::read_to_string(&file_path) {
                for (idx, line) in content.lines().enumerate() {
                    if regex.is_match(line) {
                        matches.push(GrepMatch {
                            file_path: file_path.to_string_lossy().to_string(),
                            line_number: idx + 1,
                            line_content: line.to_string(),
                        });
                        if matches.len() >= max_results {
                            return Ok(matches);
                        }
                    }
                }
            }
        }

        Ok(matches)
    }

    pub fn file_search_filtered<P: AsRef<Path>>(
        root: P,
        query: &str,
        max_results: usize,
    ) -> Result<Vec<PathBuf>, std::io::Error> {
        let root_path = root.as_ref();
        let rules = Self::load_ignore_rules(root_path);
        let mut matches = Vec::new();
        let mut stack = vec![root_path.to_path_buf()];
        let q_lower = query.to_lowercase();

        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if Self::is_path_ignored(root_path, &p, &rules) {
                        continue;
                    }
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.is_file() {
                        let fname = p
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase();
                        if fname.contains(&q_lower) {
                            matches.push(p);
                            if matches.len() >= max_results {
                                return Ok(matches);
                            }
                        }
                    }
                }
            }
        }

        Ok(matches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_filter_ignored_paths_respects_ignore_files() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join(".gitignore"), "*.log\nsecret_dir/\n").unwrap();
        fs::write(dir.path().join(".dardcorignore"), "private.txt\n").unwrap();

        let paths = vec![
            "src/main.rs".to_string(),
            "debug.log".to_string(),
            "secret_dir/key.pem".to_string(),
            "private.txt".to_string(),
        ];

        let filtered = FsTools::filter_ignored_paths(dir.path(), &paths);
        assert_eq!(filtered, vec!["src/main.rs".to_string()]);
    }

    #[test]
    fn test_list_directory_filtered_skips_ignored() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join(".dardcorignore"), "ignored_dir/\n*.tmp\n").unwrap();
        fs::create_dir_all(dir.path().join("ignored_dir")).unwrap();
        fs::create_dir_all(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("ignored_dir/hidden.txt"), "x").unwrap();
        fs::write(dir.path().join("cache.tmp"), "y").unwrap();
        fs::write(dir.path().join("src/lib.rs"), "pub fn ok() {}").unwrap();

        let entries = FsTools::list_directory_filtered(dir.path(), true, 3).unwrap();
        let names: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
        assert!(names.contains(&"lib.rs".to_string()));
        assert!(!names.contains(&"hidden.txt".to_string()));
        assert!(!names.contains(&"cache.tmp".to_string()));
        assert!(!names.contains(&"ignored_dir".to_string()));
    }

    #[test]
    fn test_search_respecting_ignore_skips_ignored() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join(".gitignore"), "*.log\n").unwrap();
        fs::write(dir.path().join("app.log"), "needle_token").unwrap();
        fs::write(dir.path().join("main.rs"), "needle_token").unwrap();

        let matches = FsTools::search_respecting_ignore(dir.path(), "needle_token", 10).unwrap();
        assert_eq!(matches.len(), 1);
        assert!(matches[0].file_path.ends_with("main.rs"));
    }

    #[test]
    fn test_read_file_filtered_blocks_ignored() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join(".dardcorignore"), "secrets.env\n").unwrap();
        let secret = dir.path().join("secrets.env");
        let public = dir.path().join("readme.md");
        fs::write(&secret, "API_KEY=123").unwrap();
        fs::write(&public, "hello").unwrap();

        assert!(FsTools::read_file_filtered(dir.path(), &secret, None, None, None).is_err());
        let ok = FsTools::read_file_filtered(dir.path(), &public, None, None, None).unwrap();
        assert_eq!(ok.content, "hello");
    }
}
