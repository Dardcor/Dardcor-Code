/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeConflictRegion {
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeConflict {
    pub start_line: usize,
    pub end_line: usize,
    pub current: MergeConflictRegion,
    pub incoming: MergeConflictRegion,
    pub common_ancestor: Option<MergeConflictRegion>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusFile {
    pub path: String,
    pub status_code: String,
    pub is_staged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitLogEntry {
    pub hash: String,
    pub author: String,
    pub date: String,
    pub message: String,
}

pub struct GitInspector;

impl GitInspector {
    pub fn contains_merge_conflict(content: &str) -> bool {
        content.contains("<<<<<<<") && content.contains(">>>>>>>")
    }

    pub fn scan_merge_conflicts(content: &str) -> Vec<MergeConflict> {
        let lines: Vec<&str> = content.lines().collect();
        let mut conflicts = Vec::new();
        let mut idx = 0;

        while idx < lines.len() {
            let line = lines[idx];
            if line.starts_with("<<<<<<<") {
                let start_line = idx + 1;
                let current_name = line.strip_prefix("<<<<<<<").unwrap_or("").trim().to_string();
                let mut current_lines = Vec::new();
                let mut ancestor_lines = Vec::new();
                let mut incoming_lines = Vec::new();
                let mut ancestor_name = String::new();
                let mut incoming_name = String::new();

                let mut in_ancestor = false;
                let mut in_incoming = false;
                let mut conflict_found = false;

                idx += 1;
                while idx < lines.len() {
                    let sub_line = lines[idx];
                    if sub_line.starts_with("|||||||") {
                        in_ancestor = true;
                        ancestor_name = sub_line.strip_prefix("|||||||").unwrap_or("").trim().to_string();
                    } else if sub_line.starts_with("=======") {
                        in_incoming = true;
                        in_ancestor = false;
                    } else if sub_line.starts_with(">>>>>>>") {
                        incoming_name = sub_line.strip_prefix(">>>>>>>").unwrap_or("").trim().to_string();
                        conflict_found = true;
                        break;
                    } else if in_incoming {
                        incoming_lines.push(sub_line);
                    } else if in_ancestor {
                        ancestor_lines.push(sub_line);
                    } else {
                        current_lines.push(sub_line);
                    }
                    idx += 1;
                }

                if conflict_found {
                    let end_line = idx + 1;
                    let current_region = MergeConflictRegion {
                        name: current_name,
                        start_line: start_line + 1,
                        end_line: start_line + current_lines.len(),
                        content: current_lines.join("\n"),
                    };
                    let incoming_region = MergeConflictRegion {
                        name: incoming_name,
                        start_line: end_line - incoming_lines.len(),
                        end_line: end_line - 1,
                        content: incoming_lines.join("\n"),
                    };
                    let common_ancestor = if !ancestor_lines.is_empty() {
                        Some(MergeConflictRegion {
                            name: ancestor_name,
                            start_line: start_line + current_lines.len() + 1,
                            end_line: start_line + current_lines.len() + ancestor_lines.len(),
                            content: ancestor_lines.join("\n"),
                        })
                    } else {
                        None
                    };

                    conflicts.push(MergeConflict {
                        start_line,
                        end_line,
                        current: current_region,
                        incoming: incoming_region,
                        common_ancestor,
                    });
                }
            }
            idx += 1;
        }

        conflicts
    }

    pub fn get_status<P: AsRef<Path>>(repo_path: P) -> Result<Vec<GitStatusFile>, String> {
        let mut cmd = Command::new("git");
        cmd.env("GIT_OPTIONAL_LOCKS", "0")
            .args(["-c", "core.quotepath=false", "status", "-z", "-uall"])
            .current_dir(repo_path.as_ref());
        let output = cmd.output().map_err(|e| e.to_string())?;

        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }

        let mut status_files = Vec::new();
        let mut iter = output.stdout.split(|&b| b == 0);
        while let Some(rec) = iter.next() {
            if rec.len() < 4 {
                continue;
            }
            let x = rec[0] as char;
            let y = rec[1] as char;
            let path = String::from_utf8_lossy(&rec[3..]).replace('\\', "/");
            if x == 'R' || x == 'C' || y == 'R' || y == 'C' {
                let _ = iter.next();
            }
            if path.is_empty() || path.ends_with('/') || (x == '!' && y == '!') {
                continue;
            }
            let is_conflict = matches!(
                (x, y),
                ('D', 'D')
                    | ('A', 'U')
                    | ('U', 'D')
                    | ('U', 'A')
                    | ('D', 'U')
                    | ('A', 'A')
                    | ('U', 'U')
            );
            if is_conflict {
                status_files.push(GitStatusFile {
                    path,
                    status_code: "!".to_string(),
                    is_staged: false,
                });
                continue;
            }
            if x == '?' && y == '?' {
                status_files.push(GitStatusFile {
                    path,
                    status_code: "U".to_string(),
                    is_staged: false,
                });
                continue;
            }
            if x != ' ' && x != '?' {
                status_files.push(GitStatusFile {
                    path: path.clone(),
                    status_code: x.to_string(),
                    is_staged: true,
                });
            }
            if y != ' ' && y != '?' {
                status_files.push(GitStatusFile {
                    path,
                    status_code: y.to_string(),
                    is_staged: false,
                });
            }
        }

        Ok(status_files)
    }

    pub fn get_current_branch<P: AsRef<Path>>(repo_path: P) -> Result<String, String> {
        let output = Command::new("git")
            .args(["rev-parse", "--abbrev-ref", "HEAD"])
            .current_dir(repo_path.as_ref())
            .output()
            .map_err(|e| e.to_string())?;

        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }

        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub fn get_diff<P: AsRef<Path>>(repo_path: P, staged: bool) -> Result<String, String> {
        let mut cmd = Command::new("git");
        cmd.arg("diff");
        if staged {
            cmd.arg("--cached");
        }
        cmd.current_dir(repo_path.as_ref());

        let output = cmd.output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub fn get_log<P: AsRef<Path>>(repo_path: P, count: usize) -> Result<Vec<GitLogEntry>, String> {
        let count_arg = format!("-n{}", count);
        let output = Command::new("git")
            .args(["log", &count_arg, "--pretty=format:%H|%an|%ad|%s"])
            .current_dir(repo_path.as_ref())
            .output()
            .map_err(|e| e.to_string())?;

        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut entries = Vec::new();

        for line in stdout.lines() {
            let parts: Vec<&str> = line.splitn(4, '|').collect();
            if parts.len() == 4 {
                entries.push(GitLogEntry {
                    hash: parts[0].to_string(),
                    author: parts[1].to_string(),
                    date: parts[2].to_string(),
                    message: parts[3].to_string(),
                });
            }
        }

        Ok(entries)
    }

    pub fn create_shadow_worktree<P: AsRef<Path>, Q: AsRef<Path>>(
        repo_path: P,
        worktree_path: Q,
        branch_name: Option<&str>,
    ) -> Result<String, String> {
        let wt_str = worktree_path.as_ref().to_string_lossy().to_string();
        let mut cmd = Command::new("git");
        cmd.arg("worktree").arg("add");
        if let Some(branch) = branch_name {
            cmd.args(["-b", branch, &wt_str]);
        } else {
            cmd.args(["--detach", &wt_str]);
        }
        cmd.current_dir(repo_path.as_ref());

        let output = cmd.output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }

        Ok(wt_str)
    }

    pub fn remove_shadow_worktree<P: AsRef<Path>, Q: AsRef<Path>>(
        repo_path: P,
        worktree_path: Q,
        force: bool,
    ) -> Result<(), String> {
        let wt_str = worktree_path.as_ref().to_string_lossy().to_string();
        let mut cmd = Command::new("git");
        cmd.args(["worktree", "remove"]);
        if force {
            cmd.arg("--force");
        }
        cmd.arg(&wt_str).current_dir(repo_path.as_ref());

        let output = cmd.output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }

        let _ = Command::new("git")
            .args(["worktree", "prune"])
            .current_dir(repo_path.as_ref())
            .output();

        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReverseDependent {
    pub file_path: String,
    pub line_number: usize,
    pub line_content: String,
    pub kind: String,
}

pub struct DependencyXRay;

impl DependencyXRay {
    fn is_definition_line(trimmed: &str, symbol: &str) -> bool {
        let prefixes = [
            "fn ",
            "pub fn ",
            "pub(crate) fn ",
            "async fn ",
            "pub async fn ",
            "struct ",
            "pub struct ",
            "enum ",
            "pub enum ",
            "trait ",
            "pub trait ",
            "type ",
            "pub type ",
            "const ",
            "pub const ",
            "static ",
            "pub static ",
            "def ",
            "class ",
            "function ",
            "export function ",
            "export class ",
        ];
        prefixes
            .iter()
            .any(|p| trimmed.starts_with(&format!("{}{}", p, symbol)))
    }

    fn classify_line(trimmed: &str, needle: &str) -> &'static str {
        if trimmed.starts_with("use ")
            || trimmed.starts_with("import ")
            || trimmed.starts_with("from ")
            || trimmed.starts_with("mod ")
            || trimmed.contains("require(")
        {
            "import"
        } else if trimmed.contains(&format!("{}(", needle)) {
            "call"
        } else {
            "reference"
        }
    }

    pub fn find_reverse_dependents<P: AsRef<Path>>(
        root: P,
        symbol_or_file: &str,
    ) -> Result<Vec<ReverseDependent>, std::io::Error> {
        let root_path = root.as_ref();
        let mut rules = dardcor_agent_engine::IgnoreRuleSet::new();
        rules.load_from_dir(root_path);

        let norm_target = symbol_or_file.replace('\\', "/");
        let is_file_target = norm_target.contains('/') || norm_target.contains('.');
        let search_token = if is_file_target {
            Path::new(&norm_target)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(symbol_or_file)
                .to_string()
        } else {
            symbol_or_file.to_string()
        };

        if search_token.is_empty() {
            return Ok(Vec::new());
        }

        let mut results = Vec::new();
        let mut stack = vec![root_path.to_path_buf()];

        while let Some(dir) = stack.pop() {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let rel = p.strip_prefix(root_path).unwrap_or(&p);
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    if !rel_str.is_empty() && rules.is_ignored(&rel_str) {
                        continue;
                    }
                    if p.is_dir() {
                        stack.push(p);
                    } else if p.is_file() {
                        if is_file_target && rel_str.ends_with(&norm_target) {
                            continue;
                        }
                        if let Ok(content) = std::fs::read_to_string(&p) {
                            for (idx, line) in content.lines().enumerate() {
                                if !line.contains(&search_token) {
                                    continue;
                                }
                                let trimmed = line.trim();
                                if !is_file_target && Self::is_definition_line(trimmed, &search_token)
                                {
                                    continue;
                                }
                                results.push(ReverseDependent {
                                    file_path: p.to_string_lossy().to_string(),
                                    line_number: idx + 1,
                                    line_content: line.to_string(),
                                    kind: Self::classify_line(trimmed, &search_token).to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }

        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_shadow_worktree_lifecycle() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        let wt = dir.path().join("shadow_wt");
        fs::create_dir_all(&repo).unwrap();

        let init = Command::new("git")
            .args(["init"])
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(init.status.success());

        Command::new("git")
            .args(["config", "user.email", "test@example.com"])
            .current_dir(&repo)
            .output()
            .unwrap();
        Command::new("git")
            .args(["config", "user.name", "Test User"])
            .current_dir(&repo)
            .output()
            .unwrap();

        fs::write(repo.join("README.md"), "hello\n").unwrap();
        Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .output()
            .unwrap();
        let commit = Command::new("git")
            .args(["commit", "-m", "init"])
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(commit.status.success());

        let created = GitInspector::create_shadow_worktree(&repo, &wt, Some("shadow-test")).unwrap();
        assert!(Path::new(&created).exists());
        assert!(wt.join("README.md").exists());

        GitInspector::remove_shadow_worktree(&repo, &wt, true).unwrap();
        assert!(!wt.exists());
    }

    #[test]
    fn test_dependency_xray_find_reverse_dependents() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("src")).unwrap();
        fs::write(
            dir.path().join("src/auth.rs"),
            "pub fn verify_token(t: &str) -> bool { !t.is_empty() }\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("src/handler.rs"),
            "use crate::auth::verify_token;\npub fn handle() { verify_token(\"abc\"); }\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("src/other.rs"),
            "pub fn unrelated() {}\n",
        )
        .unwrap();

        let deps = DependencyXRay::find_reverse_dependents(dir.path(), "verify_token").unwrap();
        assert_eq!(deps.len(), 2);
        assert!(deps.iter().any(|d| d.kind == "import" && d.file_path.ends_with("handler.rs")));
        assert!(deps.iter().any(|d| d.kind == "call" && d.file_path.ends_with("handler.rs")));

        let file_deps = DependencyXRay::find_reverse_dependents(dir.path(), "src/auth.rs").unwrap();
        assert_eq!(file_deps.len(), 1);
        assert!(file_deps[0].file_path.ends_with("handler.rs"));
    }
}
