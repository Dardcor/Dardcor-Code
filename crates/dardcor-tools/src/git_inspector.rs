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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBranch {
    pub name: String,
    pub is_current: bool,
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
                let current_name = line
                    .strip_prefix("<<<<<<<")
                    .unwrap_or("")
                    .trim()
                    .to_string();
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
                        ancestor_name = sub_line
                            .strip_prefix("|||||||")
                            .unwrap_or("")
                            .trim()
                            .to_string();
                    } else if sub_line.starts_with("=======") {
                        in_incoming = true;
                        in_ancestor = false;
                    } else if sub_line.starts_with(">>>>>>>") {
                        incoming_name = sub_line
                            .strip_prefix(">>>>>>>")
                            .unwrap_or("")
                            .trim()
                            .to_string();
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

    pub fn get_file_diff<P: AsRef<Path>>(
        repo_path: P,
        path: &str,
        staged: bool,
    ) -> Result<String, String> {
        let mut cmd = Command::new("git");
        cmd.args(["diff", "--no-color"]);
        if staged {
            cmd.arg("--cached");
        }
        cmd.args(["--", path]).current_dir(repo_path.as_ref());
        let output = cmd.output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub fn list_branches<P: AsRef<Path>>(repo_path: P) -> Result<Vec<GitBranch>, String> {
        let current = Self::get_current_branch(&repo_path)?;
        let output = Command::new("git")
            .args(["branch", "--format=%(refname:short)"])
            .current_dir(repo_path.as_ref())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).to_string());
        }
        let mut branches: Vec<GitBranch> = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| GitBranch {
                name: name.to_string(),
                is_current: name == current,
            })
            .collect();
        branches.sort_by(|a, b| b.is_current.cmp(&a.is_current).then(a.name.cmp(&b.name)));
        Ok(branches)
    }

    fn validate_branch_name(repo_path: &Path, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.starts_with('-') {
            return Err("Branch name is empty or invalid".into());
        }
        let output = Command::new("git")
            .args(["check-ref-format", "--branch", name])
            .current_dir(repo_path)
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!("Invalid branch name '{name}'"));
        }
        Ok(())
    }

    /// Creates a branch and optionally checks it out.
    pub fn create_branch<P: AsRef<Path>>(
        repo_path: P,
        name: &str,
        checkout: bool,
    ) -> Result<(), String> {
        let name = name.trim();
        Self::validate_branch_name(repo_path.as_ref(), name)?;
        let mut cmd = Command::new("git");
        if checkout {
            cmd.args(["checkout", "-b", name]);
        } else {
            cmd.args(["branch", name]);
        }
        let output = cmd
            .current_dir(repo_path.as_ref())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(())
    }

    pub fn checkout_branch<P: AsRef<Path>>(repo_path: P, name: &str) -> Result<(), String> {
        let name = name.trim();
        Self::validate_branch_name(repo_path.as_ref(), name)?;
        let output = Command::new("git")
            .args(["checkout", name])
            .current_dir(repo_path.as_ref())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(())
    }

    pub fn delete_branch<P: AsRef<Path>>(
        repo_path: P,
        name: &str,
        force: bool,
    ) -> Result<(), String> {
        let name = name.trim();
        Self::validate_branch_name(repo_path.as_ref(), name)?;
        if name == Self::get_current_branch(&repo_path)? {
            return Err("Cannot delete the current branch".into());
        }
        let flag = if force { "-D" } else { "-d" };
        let output = Command::new("git")
            .args(["branch", flag, name])
            .current_dir(repo_path.as_ref())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(())
    }

    /// Stages or unstages specific hunks of a tracked file by rewriting the index.
    pub fn apply_file_hunks<P: AsRef<Path>>(
        repo_path: P,
        path: &str,
        indices: &[usize],
        reverse: bool,
    ) -> Result<usize, String> {
        let staged = reverse;
        let diff = Self::get_file_diff(repo_path.as_ref(), path, staged)?;
        if diff.trim().is_empty() {
            return Err(format!(
                "No {} changes for {path}",
                if staged { "staged" } else { "unstaged" }
            ));
        }
        let files = parse_unified_diff(&diff);
        let file = files
            .iter()
            .find(|file| file.path() == path)
            .or_else(|| files.first())
            .ok_or_else(|| format!("No diff found for {path}"))?;
        apply_hunks(repo_path.as_ref(), file, indices, reverse)?;
        Ok(indices.iter().filter(|&&i| i < file.hunks.len()).count())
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
                                if !is_file_target
                                    && Self::is_definition_line(trimmed, &search_token)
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

/// A single unified-diff hunk. The header keeps the original `@@` range so the
/// hunk can be applied on its own against the index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<String>,
}

impl DiffHunk {
    fn range(&self, prefix: char) -> (usize, usize) {
        for token in self.header.split_whitespace() {
            if let Some(rest) = token.strip_prefix(prefix) {
                let mut parts = rest.split(',');
                let start = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let count = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1);
                return (start, count);
            }
        }
        (0, 0)
    }

    pub fn old_start(&self) -> usize {
        self.range('-').0
    }

    pub fn old_line_count(&self) -> usize {
        self.range('-').1
    }

    pub fn new_start(&self) -> usize {
        self.range('+').0
    }

    pub fn new_line_count(&self) -> usize {
        self.range('+').1
    }

    fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.header);
        out.push('\n');
        for line in &self.lines {
            out.push_str(line);
            out.push('\n');
        }
        out
    }
}

/// One file section of a unified diff, split into independently stageable hunks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub old_path: String,
    pub new_path: String,
    pub preamble: Vec<String>,
    pub hunks: Vec<DiffHunk>,
}

impl FileDiff {
    pub fn path(&self) -> &str {
        if self.new_path.is_empty() || self.new_path == "/dev/null" {
            &self.old_path
        } else {
            &self.new_path
        }
    }

    fn render_hunks(&self, indices: &[usize]) -> String {
        let mut out = String::new();
        for line in &self.preamble {
            out.push_str(line);
            out.push('\n');
        }
        for &index in indices {
            if let Some(hunk) = self.hunks.get(index) {
                out.push_str(&hunk.render());
            }
        }
        out
    }
}

/// Splits a `git diff` payload into per-file sections and hunks.
pub fn parse_unified_diff(diff: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut current: Option<FileDiff> = None;
    let mut current_hunk: Option<DiffHunk> = None;

    let flush_hunk = |file: &mut FileDiff, hunk: &mut Option<DiffHunk>| {
        if let Some(hunk) = hunk.take() {
            file.hunks.push(hunk);
        }
    };

    for line in diff.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(mut file) = current.take() {
                flush_hunk(&mut file, &mut current_hunk);
                files.push(file);
            }
            let mut parts = rest.split_whitespace();
            let old_path = strip_diff_prefix(parts.next().unwrap_or_default());
            let new_path = strip_diff_prefix(parts.next().unwrap_or_default());
            current = Some(FileDiff {
                old_path,
                new_path,
                preamble: vec![line.to_string()],
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = current.as_mut() else {
            continue;
        };
        if line.starts_with("@@") {
            flush_hunk(file, &mut current_hunk);
            current_hunk = Some(DiffHunk {
                header: line.to_string(),
                lines: Vec::new(),
            });
            continue;
        }
        if let Some(hunk) = current_hunk.as_mut() {
            if line.is_empty() || line == "\\ No newline at end of file" {
                if !line.is_empty() {
                    hunk.lines.push(line.to_string());
                }
                continue;
            }
            hunk.lines.push(line.to_string());
            continue;
        }
        if let Some(path) = line.strip_prefix("--- ") {
            file.old_path = strip_diff_prefix(path.split('\t').next().unwrap_or(path));
        } else if let Some(path) = line.strip_prefix("+++ ") {
            file.new_path = strip_diff_prefix(path.split('\t').next().unwrap_or(path));
        }
        file.preamble.push(line.to_string());
    }

    if let Some(mut file) = current.take() {
        flush_hunk(&mut file, &mut current_hunk);
        files.push(file);
    }
    files
}

fn strip_diff_prefix(path: &str) -> String {
    let path = path.trim();
    let path = path
        .strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path);
    path.trim_matches('"').to_string()
}

/// Stages (or, when `reverse` is set, unstages) the selected hunks of a file.
pub fn apply_hunks<P: AsRef<Path>>(
    repo_path: P,
    file: &FileDiff,
    indices: &[usize],
    reverse: bool,
) -> Result<(), String> {
    let indices: Vec<usize> = indices
        .iter()
        .copied()
        .filter(|&index| index < file.hunks.len())
        .collect();
    if indices.is_empty() {
        return Err("No diff hunks selected".into());
    }
    let patch = file.render_hunks(&indices);
    let mut cmd = Command::new("git");
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .args(["apply", "--cached", "--whitespace=nowarn"]);
    if reverse {
        cmd.arg("--reverse");
    }
    cmd.arg("-").current_dir(repo_path.as_ref());
    let mut child = cmd
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    {
        use std::io::Write;
        let stdin = child.stdin.as_mut().ok_or("Cannot open git apply stdin")?;
        stdin
            .write_all(patch.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(())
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

        let created =
            GitInspector::create_shadow_worktree(&repo, &wt, Some("shadow-test")).unwrap();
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
        fs::write(dir.path().join("src/other.rs"), "pub fn unrelated() {}\n").unwrap();

        let deps = DependencyXRay::find_reverse_dependents(dir.path(), "verify_token").unwrap();
        assert_eq!(deps.len(), 2);
        assert!(deps
            .iter()
            .any(|d| d.kind == "import" && d.file_path.ends_with("handler.rs")));
        assert!(deps
            .iter()
            .any(|d| d.kind == "call" && d.file_path.ends_with("handler.rs")));

        let file_deps = DependencyXRay::find_reverse_dependents(dir.path(), "src/auth.rs").unwrap();
        assert_eq!(file_deps.len(), 1);
        assert!(file_deps[0].file_path.ends_with("handler.rs"));
    }

    fn init_repo(repo: &Path) {
        fs::create_dir_all(repo).unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["config", "user.email", "test@example.com"],
            vec!["config", "user.name", "Test User"],
        ] {
            assert!(Command::new("git")
                .args(&args)
                .current_dir(repo)
                .output()
                .unwrap()
                .status
                .success());
        }
    }

    #[test]
    fn test_parse_unified_diff_splits_files_and_hunks() {
        let diff = "diff --git a/src/lib.rs b/src/lib.rs\n\
index 1111111..2222222 100644\n\
--- a/src/lib.rs\n\
+++ b/src/lib.rs\n\
@@ -1,3 +1,3 @@\n\
 line one\n\
-old\n\
+new\n\
 line three\n\
@@ -20,2 +20,2 @@ fn later()\n\
 keep\n\
-older\n\
+newer\n";
        let files = parse_unified_diff(diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path(), "src/lib.rs");
        assert_eq!(files[0].hunks.len(), 2);
        assert_eq!(files[0].hunks[0].old_start(), 1);
        assert_eq!(files[0].hunks[0].old_line_count(), 3);
        assert_eq!(files[0].hunks[1].new_start(), 20);
        assert_eq!(files[0].hunks[1].lines.len(), 3);
    }

    #[test]
    fn test_stage_and_unstage_a_single_hunk() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        init_repo(&repo);
        let path = repo.join("file.txt");
        let original: String = (1..=30).map(|n| format!("line {n}\n")).collect();
        fs::write(&path, &original).unwrap();
        assert!(Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .output()
            .unwrap()
            .status
            .success());
        assert!(Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&repo)
            .output()
            .unwrap()
            .status
            .success());

        let mut lines: Vec<String> = (1..=30).map(|n| format!("line {n}\n")).collect();
        lines[1] = "line 2 changed\n".to_string();
        lines[28] = "line 29 changed\n".to_string();
        fs::write(&path, lines.concat()).unwrap();

        let diff = GitInspector::get_diff(&repo, false).unwrap();
        let files = parse_unified_diff(&diff);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].hunks.len(), 2);

        apply_hunks(&repo, &files[0], &[0], false).unwrap();
        let staged = GitInspector::get_diff(&repo, true).unwrap();
        let unstaged = GitInspector::get_diff(&repo, false).unwrap();
        assert!(staged.contains("line 2 changed"));
        assert!(!staged.contains("line 29 changed"));
        assert!(unstaged.contains("line 29 changed"));
        assert!(!unstaged.contains("line 2 changed"));

        apply_hunks(&repo, &files[0], &[0], true).unwrap();
        assert!(GitInspector::get_diff(&repo, true).unwrap().is_empty());
        assert!(GitInspector::get_diff(&repo, false)
            .unwrap()
            .contains("line 2 changed"));

        assert!(apply_hunks(&repo, &files[0], &[], false).is_err());
    }

    #[test]
    fn test_branch_create_list_checkout_and_delete() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        init_repo(&repo);
        fs::write(repo.join("README.md"), "hello\n").unwrap();
        assert!(Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .output()
            .unwrap()
            .status
            .success());
        assert!(Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&repo)
            .output()
            .unwrap()
            .status
            .success());

        GitInspector::create_branch(&repo, "feature/x", false).unwrap();
        let branches = GitInspector::list_branches(&repo).unwrap();
        assert!(branches
            .iter()
            .any(|b| b.name == "feature/x" && !b.is_current));

        GitInspector::checkout_branch(&repo, "feature/x").unwrap();
        let branches = GitInspector::list_branches(&repo).unwrap();
        assert!(branches
            .iter()
            .any(|b| b.name == "feature/x" && b.is_current));

        assert!(GitInspector::delete_branch(&repo, "feature/x", false).is_err());
        GitInspector::create_branch(&repo, "temp", true).unwrap();
        GitInspector::checkout_branch(&repo, "main")
            .or_else(|_| GitInspector::checkout_branch(&repo, "master"))
            .unwrap();
        GitInspector::delete_branch(&repo, "temp", false).unwrap();
        assert!(!GitInspector::list_branches(&repo)
            .unwrap()
            .iter()
            .any(|b| b.name == "temp"));
        assert!(GitInspector::create_branch(&repo, "-bad", false).is_err());
    }

    #[test]
    fn test_apply_file_hunks_stages_and_unstages_by_path() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        init_repo(&repo);
        let path = repo.join("file.txt");
        let original: String = (1..=30).map(|n| format!("line {n}\n")).collect();
        fs::write(&path, &original).unwrap();
        assert!(Command::new("git")
            .args(["add", "."])
            .current_dir(&repo)
            .output()
            .unwrap()
            .status
            .success());
        assert!(Command::new("git")
            .args(["commit", "-q", "-m", "init"])
            .current_dir(&repo)
            .output()
            .unwrap()
            .status
            .success());

        let mut lines: Vec<String> = (1..=30).map(|n| format!("line {n}\n")).collect();
        lines[1] = "line 2 changed\n".to_string();
        lines[28] = "line 29 changed\n".to_string();
        fs::write(&path, lines.concat()).unwrap();

        let staged = GitInspector::apply_file_hunks(&repo, "file.txt", &[1], false).unwrap();
        assert_eq!(staged, 1);
        let index_diff = GitInspector::get_file_diff(&repo, "file.txt", true).unwrap();
        assert!(index_diff.contains("line 29 changed"));
        assert!(!index_diff.contains("line 2 changed"));

        GitInspector::apply_file_hunks(&repo, "file.txt", &[0], true).unwrap();
        assert!(GitInspector::get_file_diff(&repo, "file.txt", true)
            .unwrap()
            .is_empty());
        assert!(GitInspector::apply_file_hunks(&repo, "missing.txt", &[0], false).is_err());
    }
}
