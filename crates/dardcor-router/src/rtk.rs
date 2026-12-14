/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::store::RouterSettings;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct RtkStats {
    pub compressed_calls: AtomicU64,
    pub chars_saved: AtomicU64,
    pub tokens_saved: AtomicU64,
    pub pxpipe_intercepted: AtomicU64,
    pub headroom_calls: AtomicU64,
    pub raw_chars_total: AtomicU64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RtkStatsSnapshot {
    pub compressed_calls: u64,
    pub chars_saved: u64,
    pub tokens_saved: u64,
    pub pxpipe_intercepted: u64,
    pub headroom_calls: u64,
    pub raw_chars_total: u64,
    pub savings_ratio_pct: f64,
}

impl RtkStats {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_rtk_savings(&self, raw_chars: usize, out_chars: usize) {
        if raw_chars > out_chars {
            let saved = (raw_chars - out_chars) as u64;
            let tokens = saved.div_ceil(4);
            self.compressed_calls.fetch_add(1, Ordering::Relaxed);
            self.chars_saved.fetch_add(saved, Ordering::Relaxed);
            self.tokens_saved.fetch_add(tokens, Ordering::Relaxed);
            self.raw_chars_total
                .fetch_add(raw_chars as u64, Ordering::Relaxed);
        }
    }

    pub fn record_pxpipe(&self, raw_chars: usize, out_chars: usize) {
        self.pxpipe_intercepted.fetch_add(1, Ordering::Relaxed);
        let saved = raw_chars.saturating_sub(out_chars) as u64;
        if saved > 0 {
            let tokens = saved.div_ceil(4);
            self.compressed_calls.fetch_add(1, Ordering::Relaxed);
            self.chars_saved.fetch_add(saved, Ordering::Relaxed);
            self.tokens_saved.fetch_add(tokens, Ordering::Relaxed);
            self.raw_chars_total
                .fetch_add(raw_chars as u64, Ordering::Relaxed);
        }
    }

    pub fn record_headroom(&self, raw_chars: usize, out_chars: usize) {
        self.headroom_calls.fetch_add(1, Ordering::Relaxed);
        let saved = raw_chars.saturating_sub(out_chars) as u64;
        if saved > 0 {
            let tokens = saved.div_ceil(4);
            self.compressed_calls.fetch_add(1, Ordering::Relaxed);
            self.chars_saved.fetch_add(saved, Ordering::Relaxed);
            self.tokens_saved.fetch_add(tokens, Ordering::Relaxed);
            self.raw_chars_total
                .fetch_add(raw_chars as u64, Ordering::Relaxed);
        }
    }

    pub fn snapshot(&self) -> RtkStatsSnapshot {
        let compressed_calls = self.compressed_calls.load(Ordering::Relaxed);
        let chars_saved = self.chars_saved.load(Ordering::Relaxed);
        let tokens_saved = self.tokens_saved.load(Ordering::Relaxed);
        let pxpipe_intercepted = self.pxpipe_intercepted.load(Ordering::Relaxed);
        let headroom_calls = self.headroom_calls.load(Ordering::Relaxed);
        let raw_chars_total = self.raw_chars_total.load(Ordering::Relaxed);
        let savings_ratio_pct = if raw_chars_total > 0 {
            ((chars_saved as f64 / raw_chars_total as f64) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        RtkStatsSnapshot {
            compressed_calls,
            chars_saved,
            tokens_saved,
            pxpipe_intercepted,
            headroom_calls,
            raw_chars_total,
            savings_ratio_pct,
        }
    }

    pub fn reset(&self) {
        self.compressed_calls.store(0, Ordering::Relaxed);
        self.chars_saved.store(0, Ordering::Relaxed);
        self.tokens_saved.store(0, Ordering::Relaxed);
        self.pxpipe_intercepted.store(0, Ordering::Relaxed);
        self.headroom_calls.store(0, Ordering::Relaxed);
        self.raw_chars_total.store(0, Ordering::Relaxed);
    }
}

const CAVEMAN_SHARED: &str = "Code blocks, file paths, commands, errors, URLs: keep exact. Security warnings, irreversible action confirmations, multi-step ordered sequences: write normal. Resume terse style after. Preserve the user's dominant language. No self-reference. No decorative emoji. No filler phrases.";

const PONYTAIL_SHARED: &str = "You are a pragmatic senior developer. Before writing code, stop at the first rung that holds: 1) Does this need to exist? (YAGNI) 2) Stdlib covers it? Use it. 3) Native platform feature covers it? Use it. 4) Installed dependency solves it? Use it. 5) Can it be one line? One line. 6) Only then: minimum clean code that works. Never simplify away input validation at trust boundaries, error handling preventing data loss, security, or accessibility.";

fn ansi_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\x1b\[[0-9;]*[a-zA-Z]").unwrap())
}

pub fn caveman_prompt_for_mode(mode: &str) -> Option<String> {
    match mode.trim().to_lowercase().as_str() {
        "lite" => Some(format!(
            "Respond tersely. Keep grammar and full sentences but drop filler, hedging, and pleasantries. Pattern: state the thing, the action, the reason, then next step. {}",
            CAVEMAN_SHARED
        )),
        "full" => Some(format!(
            "Respond like terse caveman. Keep all technical substance exact, drop articles, filler, pleasantries, and hedging. Fragments OK. Short synonyms. Pattern: [thing] [action] [reason]. [next step]. {}",
            CAVEMAN_SHARED
        )),
        "ultra" => Some(format!(
            "Respond ultra-terse. Maximum compression. Telegraphic. Strip conjunctions. One word when one word enough. Pattern: [thing] [action] [reason]. [next step]. {}",
            CAVEMAN_SHARED
        )),
        "wenyan-lite" => Some(format!(
            "Respond semi-classical. Drop filler and hedging while keeping classical concision. Keep English for code identifiers, commands, and errors. {}",
            CAVEMAN_SHARED
        )),
        "wenyan" | "wenyan-full" => Some(format!(
            "Respond in concise classical Chinese prose. Maximum classical terseness while keeping code, commands, function names, and error strings verbatim in English. {}",
            CAVEMAN_SHARED
        )),
        "wenyan-ultra" => Some(format!(
            "Respond in extreme classical Chinese compression. One classical particle per clause. Keep code, commands, and error strings verbatim. {}",
            CAVEMAN_SHARED
        )),
        _ => None,
    }
}

pub fn ponytail_prompt_for_mode(mode: &str) -> Option<String> {
    match mode.trim().to_lowercase().as_str() {
        "light" | "lite" => Some(format!(
            "{} Light mode: build what is requested and note the simpler alternative in one short line.",
            PONYTAIL_SHARED
        )),
        "balanced" | "full" => Some(format!(
            "{} Balanced mode: enforce the simplicity ladder. Stdlib and native features first. Shortest working diff and brief explanation.",
            PONYTAIL_SHARED
        )),
        "aggressive" | "ultra" => Some(format!(
            "{} Aggressive mode: strict YAGNI. Deletion before addition. Ship the minimal one-liner or smallest diff and challenge unnecessary complexity.",
            PONYTAIL_SHARED
        )),
        _ => None,
    }
}

fn filter_enabled(enabled_filters: &[String], name: &str) -> bool {
    if enabled_filters.is_empty() {
        return true;
    }
    let norm = name.replace('-', "_");
    enabled_filters
        .iter()
        .any(|f| f.eq_ignore_ascii_case("all") || f.replace('-', "_").eq_ignore_ascii_case(&norm))
}

pub fn compress_tool_output(raw: &str, enabled_filters: &[String]) -> String {
    if raw.len() < 400 {
        return raw.to_string();
    }

    let mut text = ansi_regex().replace_all(raw, "").to_string();

    if filter_enabled(enabled_filters, "git_diff") && text.contains("diff --git ") {
        text = compress_git_diff(&text);
    } else if filter_enabled(enabled_filters, "git_status")
        && (text.contains("On branch ")
            && (text.contains("Changes not staged") || text.contains("Untracked files")))
    {
        text = compress_git_status(&text);
    } else if filter_enabled(enabled_filters, "git_log")
        && text.starts_with("commit ")
        && text.contains("\nAuthor:")
    {
        text = compress_git_log(&text);
    } else if filter_enabled(enabled_filters, "build_output") && looks_like_build_output(&text) {
        text = compress_build_output(&text);
    } else if filter_enabled(enabled_filters, "grep") && looks_like_grep_output(&text) {
        text = compress_grep_output(&text);
    } else if filter_enabled(enabled_filters, "find") && looks_like_find_output(&text) {
        text = compress_find_output(&text);
    } else if filter_enabled(enabled_filters, "tree") && looks_like_tree_output(&text) {
        text = compress_tree_output(&text);
    } else if filter_enabled(enabled_filters, "ls") && looks_like_ls_output(&text) {
        text = compress_ls_output(&text);
    } else if filter_enabled(enabled_filters, "search_list") && looks_like_search_list(&text) {
        text = compress_search_list(&text);
    } else if filter_enabled(enabled_filters, "read_numbered") && looks_like_read_numbered(&text) {
        text = compress_read_numbered(&text);
    }

    if filter_enabled(enabled_filters, "dedup_log") {
        text = dedup_repeated_lines(&text);
    }

    if filter_enabled(enabled_filters, "smart_truncate") && text.len() > 12_000 {
        text = smart_truncate(&text, 5500, 4500);
    }

    text
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1}M", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1}K", bytes as f64 / 1024.0)
    } else {
        format!("{}B", bytes)
    }
}

fn ls_date_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\s+(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)\s+\d{1,2}\s+(\d{4}|\d{2}:\d{2})\s+").unwrap()
    })
}

fn ls_row_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[-dlbcps][rwx-]{9}").unwrap())
}

fn looks_like_ls_output(input: &str) -> bool {
    let mut rows = 0usize;
    for line in input.lines().take(30) {
        if line.starts_with("total ") && line[6..].trim().chars().all(|c| c.is_ascii_digit()) {
            return true;
        }
        if ls_row_regex().is_match(line) {
            rows += 1;
            if rows >= 3 {
                return true;
            }
        }
    }
    false
}

fn compress_ls_output(input: &str) -> String {
    const NOISE_DIRS: &[&str] = &[
        "node_modules",
        ".git",
        "target",
        "__pycache__",
        ".next",
        "dist",
        "build",
        ".cache",
        ".turbo",
        ".vercel",
        ".pytest_cache",
        ".mypy_cache",
        ".tox",
        ".venv",
        "venv",
        "env",
        "coverage",
        ".nyc_output",
        ".DS_Store",
        "Thumbs.db",
        ".idea",
        ".vscode",
        ".vs",
        ".eggs",
    ];
    let date_re = ls_date_regex();
    let mut dirs: Vec<String> = Vec::new();
    let mut files: Vec<(String, String)> = Vec::new();
    let mut by_ext: BTreeMap<String, usize> = BTreeMap::new();

    for line in input.lines() {
        if line.starts_with("total ") || line.is_empty() {
            continue;
        }
        let Some(m) = date_re.find(line) else {
            continue;
        };
        let name = line[m.end()..].trim();
        if name.is_empty() || name == "." || name == ".." || NOISE_DIRS.contains(&name) {
            continue;
        }
        let before = &line[..m.start()];
        let parts: Vec<&str> = before.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        let file_type = parts[0].chars().next().unwrap_or('-');
        let size = parts
            .iter()
            .rev()
            .find_map(|p| p.parse::<u64>().ok())
            .unwrap_or(0);
        if file_type == 'd' {
            dirs.push(name.to_string());
        } else if file_type == '-' || file_type == 'l' {
            let ext = match name.rfind('.') {
                Some(dot) if dot > 0 => name[dot..].to_string(),
                _ => "no ext".to_string(),
            };
            *by_ext.entry(ext).or_insert(0) += 1;
            files.push((name.to_string(), human_size(size)));
        }
    }

    if dirs.is_empty() && files.is_empty() {
        return input.to_string();
    }

    let mut out = String::new();
    for d in &dirs {
        out.push_str(&format!("{}/\n", d));
    }
    for (name, sz) in &files {
        out.push_str(&format!("{}  {}\n", name, sz));
    }
    out.push_str(&format!(
        "\nSummary: {} files, {} dirs",
        files.len(),
        dirs.len()
    ));
    if !by_ext.is_empty() {
        let mut exts: Vec<(String, usize)> = by_ext.into_iter().collect();
        exts.sort_by_key(|a| std::cmp::Reverse(a.1));
        let top: Vec<String> = exts
            .iter()
            .take(5)
            .map(|(e, c)| format!("{} {}", c, e))
            .collect();
        out.push_str(&format!(" ({}", top.join(", ")));
        if exts.len() > 5 {
            out.push_str(&format!(", +{} more", exts.len() - 5));
        }
        out.push(')');
    }
    out
}

fn looks_like_tree_output(input: &str) -> bool {
    let head = if input.len() > 1024 {
        &input[..1024]
    } else {
        input
    };
    head.contains("├──") || head.contains("└──") || head.contains("│  ")
}

fn compress_tree_output(input: &str) -> String {
    const TREE_MAX_LINES: usize = 200;
    let mut filtered: Vec<&str> = Vec::new();
    for line in input.lines() {
        if line.contains("director") && line.contains("file") {
            continue;
        }
        if line.trim().is_empty() && filtered.is_empty() {
            continue;
        }
        filtered.push(line);
    }
    while filtered.last().is_some_and(|l| l.trim().is_empty()) {
        filtered.pop();
    }
    if filtered.len() > TREE_MAX_LINES {
        let cut = filtered.len() - TREE_MAX_LINES;
        let mut out = filtered[..TREE_MAX_LINES].join("\n");
        out.push_str(&format!("\n... +{} more lines", cut));
        return out;
    }
    filtered.join("\n")
}

fn is_path_like(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    let bytes = t.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    if t.contains(':') {
        return false;
    }
    t.starts_with('.') || t.starts_with('/') || t.contains('/')
}

fn looks_like_find_output(input: &str) -> bool {
    let non_empty: Vec<&str> = input
        .lines()
        .take(30)
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    non_empty.len() >= 3 && non_empty.iter().all(|l| is_path_like(l))
}

fn compress_find_output(input: &str) -> String {
    const FIND_PER_DIR_MAX: usize = 10;
    const FIND_TOTAL_DIR_MAX: usize = 20;
    let lines: Vec<&str> = input.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return input.to_string();
    }
    let mut by_dir: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in &lines {
        let last_sep = path.rfind(['/', '\\']);
        let (dir, base) = match last_sep {
            None => (".".to_string(), (*path).to_string()),
            Some(idx) => {
                let d = if idx == 0 {
                    "/".to_string()
                } else {
                    path[..idx].replace('\\', "/")
                };
                (d, path[idx + 1..].to_string())
            }
        };
        by_dir.entry(dir).or_default().push(base);
    }

    let total_dirs = by_dir.len();
    let mut out = format!("{} files in {} dirs:\n\n", lines.len(), total_dirs);
    for (dir, files) in by_dir.iter().take(FIND_TOTAL_DIR_MAX) {
        out.push_str(&format!("{}/  ({})\n", dir, files.len()));
        for f in files.iter().take(FIND_PER_DIR_MAX) {
            out.push_str(&format!("  {}\n", f));
        }
        if files.len() > FIND_PER_DIR_MAX {
            out.push_str(&format!("  +{}\n", files.len() - FIND_PER_DIR_MAX));
        }
    }
    if total_dirs > FIND_TOTAL_DIR_MAX {
        out.push_str(&format!(
            "\n+{} more dirs\n",
            total_dirs - FIND_TOTAL_DIR_MAX
        ));
    }
    out
}

fn read_numbered_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*\d+\|").unwrap())
}

fn looks_like_read_numbered(input: &str) -> bool {
    let lines: Vec<&str> = input.lines().collect();
    if lines.len() < 250 {
        return false;
    }
    let re = read_numbered_regex();
    let mut hits = 0usize;
    let mut non_empty = 0usize;
    for l in lines.iter().take(100) {
        if l.is_empty() {
            continue;
        }
        non_empty += 1;
        if re.is_match(l) {
            hits += 1;
        }
    }
    non_empty >= 5 && (hits as f64 / non_empty as f64) >= 0.7
}

fn compress_read_numbered(input: &str) -> String {
    const HEAD: usize = 120;
    const TAIL: usize = 60;
    const MIN_LINES: usize = 250;
    let lines: Vec<&str> = input.lines().collect();
    if lines.len() < MIN_LINES {
        return input.to_string();
    }
    let cut = lines.len() - HEAD - TAIL;
    let mut out = Vec::with_capacity(HEAD + 1 + TAIL);
    out.extend_from_slice(&lines[..HEAD]);
    let marker = format!("... +{} lines truncated (file continues)", cut);
    out.push(marker.as_str());
    out.extend_from_slice(&lines[lines.len() - TAIL..]);
    out.join("\n")
}

fn search_list_header_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^Result of search in '[^']*' \(total \d+ files?\):").unwrap())
}

fn looks_like_search_list(input: &str) -> bool {
    let first = input.lines().next().unwrap_or("");
    search_list_header_regex().is_match(first)
}

fn compress_search_list(input: &str) -> String {
    const PER_DIR_MAX: usize = 10;
    const TOTAL_DIR_MAX: usize = 20;
    let mut lines = input.lines();
    let header = lines.next().unwrap_or("");
    let mut paths: Vec<&str> = Vec::new();
    for raw in lines {
        let t = raw.trim();
        if let Some(rest) = t.strip_prefix("- ") {
            paths.push(rest);
        }
    }
    if paths.is_empty() {
        return input.to_string();
    }
    let mut by_dir: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for p in &paths {
        let (dir, name) = match p.rfind('/') {
            None => (".".to_string(), *p),
            Some(0) => ("/".to_string(), &p[1..]),
            Some(idx) => (p[..idx].to_string(), &p[idx + 1..]),
        };
        by_dir.entry(dir).or_default().push(name);
    }
    let total_dirs = by_dir.len();
    let mut out = format!(
        "{}\n{} files in {} dirs:\n\n",
        header,
        paths.len(),
        total_dirs
    );
    for (dir, names) in by_dir.iter().take(TOTAL_DIR_MAX) {
        out.push_str(&format!("{}/ ({}):\n", dir, names.len()));
        for n in names.iter().take(PER_DIR_MAX) {
            out.push_str(&format!("  {}\n", n));
        }
        if names.len() > PER_DIR_MAX {
            out.push_str(&format!("  +{}\n", names.len() - PER_DIR_MAX));
        }
        out.push('\n');
    }
    if total_dirs > TOTAL_DIR_MAX {
        out.push_str(&format!("+{} more dirs\n", total_dirs - TOTAL_DIR_MAX));
    }
    out.trim_end_matches('\n').to_string()
}

fn compress_git_diff(input: &str) -> String {
    let mut out = Vec::new();
    let mut context_run = 0usize;
    for line in input.lines() {
        if line.starts_with("index ")
            || line.starts_with("old mode ")
            || line.starts_with("new mode ")
            || line.starts_with("similarity index ")
        {
            continue;
        }
        if line.starts_with("diff --git ")
            || line.starts_with("+++ ")
            || line.starts_with("--- ")
            || line.starts_with("@@ ")
            || line.starts_with('+')
            || line.starts_with('-')
        {
            if context_run > 2 {
                out.push(format!("  ... ({} context lines omitted)", context_run - 2));
            }
            context_run = 0;
            out.push(line.to_string());
        } else {
            context_run += 1;
            if context_run <= 2 {
                out.push(line.to_string());
            }
        }
    }
    out.join("\n")
}

fn compress_git_status(input: &str) -> String {
    let mut out = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("(use \"git ")
            || trimmed.starts_with("no changes added to commit")
        {
            continue;
        }
        out.push(line.to_string());
    }
    out.join("\n")
}

fn compress_git_log(input: &str) -> String {
    let mut out = Vec::new();
    let mut current_hash = String::new();
    for line in input.lines() {
        if let Some(rest) = line.strip_prefix("commit ") {
            current_hash = rest.chars().take(10).collect();
        } else if line.starts_with("Author:")
            || line.starts_with("Date:")
            || line.starts_with("Merge:")
        {
            continue;
        } else {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                if !current_hash.is_empty() {
                    out.push(format!("{} {}", current_hash, trimmed));
                    current_hash.clear();
                } else {
                    out.push(format!("  {}", trimmed));
                }
            }
        }
    }
    out.join("\n")
}

fn looks_like_grep_output(input: &str) -> bool {
    let mut matched = 0usize;
    for line in input.lines().take(20) {
        let parts: Vec<&str> = line.splitn(3, ':').collect();
        if parts.len() == 3 && parts[1].trim().parse::<u32>().is_ok() {
            matched += 1;
        }
    }
    matched >= 5
}

fn compress_grep_output(input: &str) -> String {
    let mut grouped: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut other = Vec::new();
    for line in input.lines() {
        let parts: Vec<&str> = line.splitn(3, ':').collect();
        if parts.len() == 3 && parts[1].trim().parse::<u32>().is_ok() {
            grouped
                .entry(parts[0].to_string())
                .or_default()
                .push(format!("L{}: {}", parts[1].trim(), parts[2].trim()));
        } else if !line.trim().is_empty() {
            other.push(line.to_string());
        }
    }
    let mut out = Vec::new();
    for (file, lines) in grouped {
        out.push(format!("{}:", file));
        for item in lines.iter().take(30) {
            out.push(format!("  {}", item));
        }
        if lines.len() > 30 {
            out.push(format!("  ... ({} more matches)", lines.len() - 30));
        }
    }
    out.extend(other);
    out.join("\n")
}

fn looks_like_build_output(input: &str) -> bool {
    input.contains("Compiling ")
        || input.contains("Checking ")
        || input.contains("Downloading ")
        || input.contains("webpack")
        || input.contains("npm WARN")
}

fn compress_build_output(input: &str) -> String {
    let mut out = Vec::new();
    let mut skipped = 0usize;
    for line in input.lines() {
        let t = line.trim();
        if t.starts_with("Compiling ")
            || t.starts_with("Downloading ")
            || t.starts_with("Downloaded ")
            || t.starts_with("Fresh ")
            || t.starts_with("Checking ")
        {
            skipped += 1;
            continue;
        }
        if skipped > 0 {
            out.push(format!("[rtk: {} build progress lines collapsed]", skipped));
            skipped = 0;
        }
        out.push(line.to_string());
    }
    if skipped > 0 {
        out.push(format!("[rtk: {} build progress lines collapsed]", skipped));
    }
    out.join("\n")
}

fn dedup_repeated_lines(input: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut prev: Option<&str> = None;
    let mut repeat_count: usize = 0;

    for line in input.lines() {
        if prev == Some(line) {
            repeat_count += 1;
        } else {
            if repeat_count > 1 {
                out.push(format!(
                    "... (previous line repeated {} times)",
                    repeat_count
                ));
            }
            out.push(line.to_string());
            prev = Some(line);
            repeat_count = 0;
        }
    }
    if repeat_count > 1 {
        out.push(format!(
            "... (previous line repeated {} times)",
            repeat_count
        ));
    }
    out.join("\n")
}

fn smart_truncate(input: &str, head_chars: usize, tail_chars: usize) -> String {
    let total_chars = input.chars().count();
    if total_chars <= head_chars + tail_chars + 64 {
        return input.to_string();
    }
    let head: String = input.chars().take(head_chars).collect();
    let tail: String = input
        .chars()
        .skip(total_chars.saturating_sub(tail_chars))
        .collect();
    let omitted = total_chars.saturating_sub(head_chars + tail_chars);
    format!(
        "{}\n\n... [rtk smart_truncate: {} chars omitted] ...\n\n{}",
        head, omitted, tail
    )
}

fn inject_system_directive(body: &mut Value, directive: &str) {
    if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
        if let Some(sys) = messages
            .iter_mut()
            .find(|m| m.get("role").and_then(|r| r.as_str()) == Some("system"))
        {
            if let Some(existing) = sys.get("content").and_then(|c| c.as_str()) {
                if !existing.contains(directive) {
                    sys["content"] = Value::String(format!("{}\n\n{}", existing, directive));
                }
            }
        } else {
            messages.insert(
                0,
                json!({
                    "role": "system",
                    "content": directive
                }),
            );
        }
    } else if let Some(system_val) = body.get_mut("system") {
        if let Some(existing) = system_val.as_str() {
            if !existing.contains(directive) {
                *system_val = Value::String(format!("{}\n\n{}", existing, directive));
            }
        } else if let Some(arr) = system_val.as_array_mut() {
            arr.push(json!({ "type": "text", "text": directive }));
        }
    }
}

pub fn compress_pxpipe_output(raw: &str, min_chars: usize, enabled_filters: &[String]) -> String {
    let raw_len = raw.len();
    if raw_len < min_chars {
        return raw.to_string();
    }
    let stage1 = compress_tool_output(raw, enabled_filters);
    let lines: Vec<&str> = stage1.lines().collect();
    if stage1.len() <= min_chars / 2 && lines.len() <= 60 {
        let saved = raw_len.saturating_sub(stage1.len());
        return format!(
            "{}\n[pxpipe: compressed {} -> {} chars (~{} tokens saved)]",
            stage1,
            raw_len,
            stage1.len(),
            saved.div_ceil(4)
        );
    }

    let head_count = 16.min(lines.len());
    let tail_count = 16.min(lines.len().saturating_sub(head_count));
    let middle_end = lines.len().saturating_sub(tail_count);
    let mut highlights: Vec<&str> = Vec::new();
    for line in &lines[head_count..middle_end] {
        let lower = line.to_lowercase();
        if lower.contains("error")
            || lower.contains("failed")
            || lower.contains("panic")
            || lower.contains("warning:")
            || lower.contains("exception")
            || lower.contains("traceback")
        {
            highlights.push(line);
            if highlights.len() >= 12 {
                break;
            }
        }
    }

    let mut out = Vec::new();
    for l in &lines[..head_count] {
        out.push((*l).to_string());
    }
    let omitted = middle_end.saturating_sub(head_count);
    if !highlights.is_empty() {
        out.push(format!(
            "... [pxpipe: {} lines summarized, key diagnostics preserved] ...",
            omitted
        ));
        for h in highlights {
            out.push(h.to_string());
        }
    } else if omitted > 0 {
        out.push(format!(
            "... [pxpipe: {} middle lines omitted] ...",
            omitted
        ));
    }
    for l in &lines[middle_end..] {
        out.push((*l).to_string());
    }
    let body_text = out.join("\n");
    let final_len = body_text.len();
    let saved = raw_len.saturating_sub(final_len);
    format!(
        "{}\n[pxpipe: intercepted {} -> {} chars (~{} tokens saved)]",
        body_text,
        raw_len,
        final_len,
        saved.div_ceil(4)
    )
}

pub fn apply_token_saver(body: &mut Value, settings: &RouterSettings) {
    apply_token_saver_with_stats(body, settings, None);
}

pub fn apply_token_saver_with_stats(
    body: &mut Value,
    settings: &RouterSettings,
    stats: Option<&RtkStats>,
) {
    let pxpipe_enabled = settings
        .extra
        .get("pxpipeEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let pxpipe_min_chars = settings
        .extra
        .get("pxpipeMinChars")
        .and_then(|v| v.as_u64())
        .unwrap_or(4000)
        .max(256) as usize;

    if settings.token_saver_enabled || pxpipe_enabled {
        if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
            for msg in messages {
                let role = msg
                    .get("role")
                    .and_then(|r| r.as_str())
                    .unwrap_or("")
                    .to_string();
                if role == "tool" {
                    if let Some(content) = msg.get("content").and_then(|c| c.as_str()) {
                        let raw_len = content.len();
                        let transformed = if pxpipe_enabled && raw_len >= pxpipe_min_chars {
                            let res = compress_pxpipe_output(
                                content,
                                pxpipe_min_chars,
                                &settings.rtk_filters,
                            );
                            if let Some(st) = stats {
                                st.record_pxpipe(raw_len, res.len());
                            }
                            res
                        } else if settings.token_saver_enabled {
                            let res = compress_tool_output(content, &settings.rtk_filters);
                            if let Some(st) = stats {
                                st.record_rtk_savings(raw_len, res.len());
                            }
                            res
                        } else {
                            content.to_string()
                        };
                        msg["content"] = Value::String(transformed);
                    }
                } else if let Some(arr) = msg.get_mut("content").and_then(|c| c.as_array_mut()) {
                    for block in arr {
                        if block.get("type").and_then(|t| t.as_str()) == Some("tool_result") {
                            if let Some(content) = block.get("content").and_then(|c| c.as_str()) {
                                let raw_len = content.len();
                                let transformed = if pxpipe_enabled && raw_len >= pxpipe_min_chars {
                                    let res = compress_pxpipe_output(
                                        content,
                                        pxpipe_min_chars,
                                        &settings.rtk_filters,
                                    );
                                    if let Some(st) = stats {
                                        st.record_pxpipe(raw_len, res.len());
                                    }
                                    res
                                } else if settings.token_saver_enabled {
                                    let res = compress_tool_output(content, &settings.rtk_filters);
                                    if let Some(st) = stats {
                                        st.record_rtk_savings(raw_len, res.len());
                                    }
                                    res
                                } else {
                                    content.to_string()
                                };
                                block["content"] = Value::String(transformed);
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(caveman) = caveman_prompt_for_mode(&settings.caveman_mode) {
        inject_system_directive(body, &caveman);
    }

    if let Some(ponytail) = ponytail_prompt_for_mode(&settings.ponytail_mode) {
        inject_system_directive(body, &ponytail);
    }

    let custom_enabled = settings
        .extra
        .get("rtkCustomPromptEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if custom_enabled {
        if let Some(custom) = settings
            .extra
            .get("rtkCustomPrompt")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            inject_system_directive(body, custom);
        }
    }
}

pub async fn probe_headroom_status(
    http: &reqwest::Client,
    base_url: &str,
    timeout_ms: u64,
) -> Value {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return json!({
            "reachable": false,
            "url": trimmed,
            "status": 0,
            "latencyMs": 0,
            "error": "Headroom URL is empty"
        });
    }
    let health_url = format!("{}/health", trimmed);
    let timeout = Duration::from_millis(timeout_ms.clamp(300, 15_000));
    let started = Instant::now();
    match http.get(&health_url).timeout(timeout).send().await {
        Ok(resp) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            let status = resp.status().as_u16();
            let reachable = resp.status().is_success();
            let version = resp
                .json::<Value>()
                .await
                .ok()
                .and_then(|v| v.get("version").and_then(|s| s.as_str()).map(str::to_owned));
            json!({
                "reachable": reachable,
                "url": trimmed,
                "status": status,
                "latencyMs": latency_ms,
                "version": version,
                "error": if reachable { Value::Null } else { json!(format!("HTTP {}", status)) }
            })
        }
        Err(e) => {
            let latency_ms = started.elapsed().as_millis() as u64;
            json!({
                "reachable": false,
                "url": trimmed,
                "status": 0,
                "latencyMs": latency_ms,
                "error": e.to_string()
            })
        }
    }
}

pub async fn apply_headroom_compression(
    http: &reqwest::Client,
    body: &mut Value,
    settings: &RouterSettings,
    stats: Option<&RtkStats>,
) -> bool {
    let enabled = settings
        .extra
        .get("headroomEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !enabled {
        return false;
    }
    let Some(messages) = body.get("messages").and_then(|m| m.as_array()) else {
        return false;
    };
    if messages.is_empty() {
        return false;
    }
    let base_url = settings
        .extra
        .get("headroomUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("http://127.0.0.1:8787")
        .trim()
        .trim_end_matches('/');
    if base_url.is_empty() {
        return false;
    }
    let timeout_ms = settings
        .extra
        .get("headroomTimeoutMs")
        .and_then(|v| v.as_u64())
        .unwrap_or(5000)
        .clamp(300, 30_000);
    let code_aware = settings
        .extra
        .get("headroomCodeAware")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let kompress = settings
        .extra
        .get("headroomKompress")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let raw_len = serde_json::to_string(messages)
        .map(|s| s.len())
        .unwrap_or(0);
    let compress_url = format!("{}/v1/compress", base_url);
    let payload = json!({
        "messages": messages,
        "codeAware": code_aware,
        "kompress": kompress
    });

    let Ok(resp) = http
        .post(&compress_url)
        .timeout(Duration::from_millis(timeout_ms))
        .json(&payload)
        .send()
        .await
    else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(val) = resp.json::<Value>().await else {
        return false;
    };
    let Some(new_msgs) = val.get("messages").and_then(|m| m.as_array()) else {
        return false;
    };
    let out_len = serde_json::to_string(new_msgs)
        .map(|s| s.len())
        .unwrap_or(raw_len);
    body["messages"] = Value::Array(new_msgs.clone());
    if let Some(st) = stats {
        st.record_headroom(raw_len, out_len);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rtk_compresses_build_and_dedup_logs() {
        let mut raw = String::new();
        for i in 0..30 {
            raw.push_str(&format!("   Compiling crate-{} v0.1.0\n", i));
        }
        for _ in 0..10 {
            raw.push_str("warning: unused variable x\n");
        }
        let out = compress_tool_output(&raw, &[]);
        assert!(out.contains("build progress lines collapsed"));
        assert!(out.contains("repeated"));
        assert!(out.len() < raw.len());
    }

    #[test]
    fn test_caveman_and_ponytail_injection() {
        let mut body = json!({
            "messages": [{ "role": "user", "content": "Fix bug" }]
        });
        let settings = RouterSettings {
            caveman_mode: "full".to_string(),
            ponytail_mode: "balanced".to_string(),
            ..Default::default()
        };
        apply_token_saver(&mut body, &settings);
        let sys = body["messages"][0]["content"].as_str().unwrap();
        assert!(sys.contains("terse caveman"));
        assert!(sys.contains("Balanced mode"));
    }

    #[test]
    fn test_pxpipe_intercepts_large_tool_output_and_records_stats() {
        let mut big = String::new();
        for i in 0..150 {
            if i == 75 {
                big.push_str("error[E0308]: mismatched types in src/main.rs:42\n");
            } else {
                big.push_str(&format!(
                    "line {} verbose diagnostic output payload data here\n",
                    i
                ));
            }
        }
        let mut body = json!({
            "messages": [
                { "role": "user", "content": "Run build" },
                { "role": "tool", "tool_call_id": "t1", "content": big }
            ]
        });
        let mut settings = RouterSettings::default();
        settings
            .extra
            .insert("pxpipeEnabled".to_string(), json!(true));
        settings
            .extra
            .insert("pxpipeMinChars".to_string(), json!(1000));
        let stats = RtkStats::new();
        apply_token_saver_with_stats(&mut body, &settings, Some(&stats));

        let out = body["messages"][1]["content"].as_str().unwrap();
        assert!(out.contains("pxpipe:"));
        assert!(out.contains("error[E0308]"));
        assert!(out.len() < big.len());

        let snap = stats.snapshot();
        assert_eq!(snap.pxpipe_intercepted, 1);
        assert!(snap.chars_saved > 0);
        assert!(snap.tokens_saved > 0);
        assert!(snap.savings_ratio_pct > 0.0);
    }

    #[test]
    fn test_rtk_v1_0_0_filters_ls_tree_find_read_numbered_search_list_and_custom_prompt() {
        let mut ls_raw = String::from("total 64\ndrwxr-xr-x 2 user group 4096 Jan 12 10:00 node_modules\ndrwxr-xr-x 2 user group 4096 Jan 12 10:00 src\n");
        for i in 0..12 {
            ls_raw.push_str(&format!(
                "-rw-r--r-- 1 user group 2048 Jan 12 10:00 file_{}.rs\n",
                i
            ));
        }
        let ls_out = compress_tool_output(&ls_raw, &["ls".to_string()]);
        assert!(!ls_out.contains("node_modules"));
        assert!(ls_out.contains("src/"));
        assert!(ls_out.contains("Summary: 12 files, 1 dirs"));

        let mut tree_raw = String::from(".\n");
        for i in 0..220 {
            tree_raw.push_str(&format!("├── file_{}.rs\n", i));
        }
        tree_raw.push_str("1 directory, 220 files\n");
        let tree_out = compress_tool_output(&tree_raw, &["tree".to_string()]);
        assert!(tree_out.contains("... +"));
        assert!(!tree_out.contains("1 directory, 220 files"));

        let mut find_raw = String::new();
        for i in 0..20 {
            find_raw.push_str(&format!("src/module_{}/item_{}.rs\n", i % 2, i));
        }
        let find_out = compress_tool_output(&find_raw, &["find".to_string()]);
        assert!(find_out.contains("20 files in 2 dirs:"));
        assert!(find_out.contains("src/module_0/  (10)"));

        let mut read_raw = String::new();
        for i in 1..=260 {
            read_raw.push_str(&format!("{:>4}| let line_{} = {};\n", i, i, i));
        }
        let read_out = compress_tool_output(&read_raw, &["read_numbered".to_string()]);
        assert!(read_out.contains("... +80 lines truncated (file continues)"));

        let mut search_raw = String::from("Result of search in 'src' (total 20 files):\n");
        for i in 0..20 {
            search_raw.push_str(&format!("- src/pkg/file_{}.rs\n", i));
        }
        let search_out = compress_tool_output(&search_raw, &["search_list".to_string()]);
        assert!(search_out.contains("20 files in 1 dirs:"));
        assert!(search_out.contains("src/pkg/ (20):"));

        let mut body = json!({
            "messages": [{ "role": "user", "content": "Hello" }]
        });
        let mut settings = RouterSettings::default();
        settings.extra.insert(
            "rtkCustomPrompt".to_string(),
            json!("Always answer in Haiku."),
        );
        apply_token_saver(&mut body, &settings);
        let sys = body["messages"][0]["content"].as_str().unwrap();
        assert!(sys.contains("Always answer in Haiku."));
    }
}
