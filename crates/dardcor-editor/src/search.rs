/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use grep_regex::RegexMatcherBuilder;
use grep_searcher::{sinks::UTF8, BinaryDetection, SearcherBuilder};
use ignore::WalkBuilder;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
pub struct Hit {
    pub path: PathBuf,
    pub line: u64,
    pub preview: String,
}

#[derive(Clone, Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub preserve_case: bool,
    pub include_filter: String,
    pub exclude_filter: String,
}

fn glob_to_regex(glob: &str) -> String {
    let trimmed = glob.trim().replace('\\', "/");
    let normalized = if !trimmed.contains('/') && !trimmed.contains('*') && !trimmed.contains('?') {
        if trimmed.starts_with('.') {
            format!("**/*{trimmed}")
        } else {
            format!("**/*{trimmed}*")
        }
    } else if !trimmed.contains('/') && trimmed.starts_with('*') {
        format!("**/{trimmed}")
    } else {
        trimmed
    };
    let chars: Vec<char> = normalized.chars().collect();
    let mut out = String::from("^");
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '*' {
            if i + 1 < chars.len() && chars[i + 1] == '*' {
                if i + 2 < chars.len() && chars[i + 2] == '/' {
                    out.push_str("(?:.*/)?");
                    i += 3;
                } else {
                    out.push_str(".*");
                    i += 2;
                }
            } else {
                out.push_str("[^/]*");
                i += 1;
            }
        } else if ch == '?' {
            out.push_str("[^/]");
            i += 1;
        } else if ch == '{' {
            out.push_str("(?:");
            i += 1;
        } else if ch == '}' {
            out.push(')');
            i += 1;
        } else if ch == ',' {
            out.push('|');
            i += 1;
        } else {
            if matches!(
                ch,
                '\\' | '.' | '+' | '(' | ')' | '|' | '[' | ']' | '^' | '$'
            ) {
                out.push('\\');
            }
            out.push(ch);
            i += 1;
        }
    }
    out.push('$');
    out
}

pub fn path_matches_glob_filter(rel: &str, filter: &str) -> bool {
    let norm = rel.replace('\\', "/");
    let mut positives = Vec::new();
    let mut negatives = Vec::new();
    let mut depth = 0usize;
    let mut cur = String::new();
    for ch in filter.chars() {
        match ch {
            '{' => {
                depth += 1;
                cur.push(ch);
            }
            '}' => {
                depth = depth.saturating_sub(1);
                cur.push(ch);
            }
            ',' if depth == 0 => {
                let s = cur.trim().to_string();
                if !s.is_empty() {
                    if let Some(neg) = s.strip_prefix('!') {
                        negatives.push(neg.trim().to_string());
                    } else {
                        positives.push(s);
                    }
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let last = cur.trim().to_string();
    if !last.is_empty() {
        if let Some(neg) = last.strip_prefix('!') {
            negatives.push(neg.trim().to_string());
        } else {
            positives.push(last);
        }
    }

    let match_single = |pat: &str| -> bool {
        let re = glob_to_regex(pat);
        if let Ok(m) = RegexMatcherBuilder::new().case_insensitive(true).build(&re) {
            grep_matcher::Matcher::is_match(&m, norm.as_bytes()).unwrap_or(false)
        } else {
            norm.to_ascii_lowercase()
                .contains(&pat.trim_matches('*').to_ascii_lowercase())
        }
    };

    if negatives.iter().any(|p| match_single(p)) {
        return false;
    }
    if positives.is_empty() {
        return true;
    }
    positives.iter().any(|p| match_single(p))
}

pub fn build_regex_pattern(pattern: &str, opts: &SearchOptions) -> String {
    let base = if opts.use_regex {
        pattern.to_string()
    } else {
        escape_regex(pattern)
    };
    if opts.whole_word {
        format!(r"\b(?:{base})\b")
    } else {
        base
    }
}

fn escape_regex(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub fn apply_preserve_case(matched: &str, replacement: &str) -> String {
    if matched.is_empty() || replacement.is_empty() {
        return replacement.to_string();
    }
    let has_alpha = matched.chars().any(char::is_alphabetic);
    if !has_alpha {
        return replacement.to_string();
    }
    if matched
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(char::is_uppercase)
    {
        return replacement.to_uppercase();
    }
    if matched
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(char::is_lowercase)
    {
        return replacement.to_lowercase();
    }
    let mut m_chars = matched.chars();
    let first_upper = m_chars.next().is_some_and(char::is_uppercase);
    let rest_lower = m_chars
        .filter(|c| c.is_alphabetic())
        .all(char::is_lowercase);
    if first_upper && rest_lower {
        let mut r_chars = replacement.chars();
        if let Some(first) = r_chars.next() {
            let mut out = first.to_uppercase().to_string();
            out.push_str(&r_chars.as_str().to_lowercase());
            return out;
        }
    }
    replacement.to_string()
}

pub fn find_preview_match_ranges(
    preview: &str,
    query: &str,
    opts: &SearchOptions,
) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    if query.is_empty() || preview.is_empty() {
        return ranges;
    }
    let expr = build_regex_pattern(query, opts);
    let Ok(matcher) = RegexMatcherBuilder::new()
        .case_insensitive(!opts.case_sensitive)
        .build(&expr)
    else {
        return ranges;
    };
    let _ = grep_matcher::Matcher::find_iter(&matcher, preview.as_bytes(), |m| {
        if m.start() < m.end()
            && preview.is_char_boundary(m.start())
            && preview.is_char_boundary(m.end())
        {
            ranges.push((m.start(), m.end()));
        }
        ranges.len() < 16
    });
    ranges
}

pub fn replace_text_with_options(
    content: &str,
    find: &str,
    replacement: &str,
    opts: &SearchOptions,
) -> Result<(String, usize), String> {
    replace_in_range(content, find, replacement, opts, 0..content.len())
}

pub fn replace_in_range(
    content: &str,
    find: &str,
    replacement: &str,
    opts: &SearchOptions,
    scope: std::ops::Range<usize>,
) -> Result<(String, usize), String> {
    if find.is_empty() {
        return Ok((content.to_string(), 0));
    }
    let expr = build_regex_pattern(find, opts);
    let matcher = RegexMatcherBuilder::new()
        .case_insensitive(!opts.case_sensitive)
        .build(&expr)
        .map_err(|e| e.to_string())?;
    let mut caps = grep_matcher::Matcher::new_captures(&matcher).map_err(|e| e.to_string())?;
    let mut out = String::with_capacity(content.len());
    let mut last_end = 0usize;
    let mut count = 0usize;
    let bytes = content.as_bytes();
    while last_end <= bytes.len() {
        let found = grep_matcher::Matcher::captures_at(&matcher, bytes, last_end, &mut caps)
            .map_err(|e| e.to_string())?;
        if !found {
            break;
        }
        let Some(whole) = grep_matcher::Captures::get(&caps, 0) else {
            break;
        };
        let start = whole.start();
        let end = whole.end();
        if !content.is_char_boundary(start) || !content.is_char_boundary(end) {
            return Err("Invalid UTF-8 match boundary".into());
        }
        out.push_str(&content[last_end..start]);
        let matched_str = &content[start..end];
        if start >= scope.start && end <= scope.end && !scope.is_empty() {
            let expanded = if opts.use_regex {
                expand_capture_groups(replacement, content, &caps)
            } else {
                replacement.to_string()
            };
            if opts.preserve_case {
                out.push_str(&apply_preserve_case(matched_str, &expanded));
            } else {
                out.push_str(&expanded);
            }
            count += 1;
        } else {
            out.push_str(matched_str);
        }
        last_end = end;
        if start == end {
            let Some(ch) = content[end..].chars().next() else {
                break;
            };
            out.push(ch);
            last_end += ch.len_utf8();
        }
    }
    if last_end <= bytes.len() {
        out.push_str(&content[last_end..]);
    }
    Ok((out, count))
}

fn expand_capture_groups(
    template: &str,
    source: &str,
    caps: &impl grep_matcher::Captures,
) -> String {
    let mut out = String::with_capacity(template.len());
    let chars: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '$' && i + 1 < chars.len() {
            if chars[i + 1] == '$' {
                out.push('$');
                i += 2;
                continue;
            }
            if chars[i + 1].is_ascii_digit() {
                let idx = (chars[i + 1] as u8 - b'0') as usize;
                if let Some(m) = caps.get(idx) {
                    out.push_str(&source[m.start()..m.end()]);
                }
                i += 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
pub fn search(
    root: &Path,
    pattern: &str,
    limit: usize,
    cancel: &AtomicBool,
) -> Result<Vec<Hit>, String> {
    search_with_options(
        root,
        pattern,
        &SearchOptions {
            case_sensitive: true,
            whole_word: false,
            use_regex: true,
            preserve_case: false,
            include_filter: String::new(),
            exclude_filter: String::new(),
        },
        limit,
        cancel,
    )
}

pub fn search_with_options(
    root: &Path,
    pattern: &str,
    opts: &SearchOptions,
    limit: usize,
    cancel: &AtomicBool,
) -> Result<Vec<Hit>, String> {
    search_sources(root, pattern, opts, limit, cancel, true, None)
}

pub fn search_sources(
    root: &Path,
    pattern: &str,
    opts: &SearchOptions,
    limit: usize,
    cancel: &AtomicBool,
    respect_ignores: bool,
    open: Option<&[(PathBuf, String)]>,
) -> Result<Vec<Hit>, String> {
    if pattern.is_empty() {
        return Ok(Vec::new());
    }
    let expr = build_regex_pattern(pattern, opts);
    let matcher = RegexMatcherBuilder::new()
        .case_insensitive(!opts.case_sensitive)
        .build(&expr)
        .map_err(|e| e.to_string())?;
    let mut scanner = SearcherBuilder::new()
        .line_number(true)
        .binary_detection(BinaryDetection::quit(0))
        .build();
    let mut hits = Vec::new();
    if let Some(docs) = open {
        for (path, text) in docs {
            let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
            if (!opts.include_filter.trim().is_empty()
                && !path_matches_glob_filter(&rel, &opts.include_filter))
                || (!opts.exclude_filter.trim().is_empty()
                    && path_matches_glob_filter(&rel, &opts.exclude_filter))
            {
                continue;
            }
            for (n, line) in text.lines().enumerate() {
                if cancel.load(Ordering::Relaxed) || hits.len() >= limit {
                    return Ok(hits);
                }
                if grep_matcher::Matcher::is_match(&matcher, line.as_bytes())
                    .map_err(|e| e.to_string())?
                {
                    hits.push(Hit {
                        path: path.clone(),
                        line: n as u64 + 1,
                        preview: line.trim().chars().take(180).collect(),
                    });
                }
            }
        }
        return Ok(hits);
    }
    let walker = WalkBuilder::new(root)
        .standard_filters(respect_ignores)
        .max_filesize(Some(super::document::MAX_FILE_BYTES))
        .filter_entry(move |entry| {
            let name = entry.file_name().to_str();
            name != Some(".git")
                && !(respect_ignores && matches!(name, Some("target" | "node_modules")))
        })
        .build();
    let has_inc = !opts.include_filter.trim().is_empty();
    let has_exc = !opts.exclude_filter.trim().is_empty();

    for entry in walker {
        if cancel.load(Ordering::Relaxed) || hits.len() >= limit {
            break;
        }
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
        if has_inc && !path_matches_glob_filter(&rel, &opts.include_filter) {
            continue;
        }
        if has_exc && path_matches_glob_filter(&rel, &opts.exclude_filter) {
            continue;
        }
        scanner
            .search_path(
                &matcher,
                path,
                UTF8(|line, text| {
                    hits.push(Hit {
                        path: path.into(),
                        line,
                        preview: text.trim().chars().take(180).collect(),
                    });
                    Ok(hits.len() < limit && !cancel.load(Ordering::Relaxed))
                }),
            )
            .or_else(|e: std::io::Error| match e.kind() {
                std::io::ErrorKind::InvalidData
                | std::io::ErrorKind::PermissionDenied
                | std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(e),
            })
            .map_err(|e| e.to_string())?;
    }
    Ok(hits)
}

/// Searches every folder of a multi-root workspace, stopping as soon as the
/// global hit limit is reached.
pub fn search_sources_in_roots(
    roots: &[PathBuf],
    pattern: &str,
    opts: &SearchOptions,
    limit: usize,
    cancel: &AtomicBool,
    respect_ignores: bool,
    open: Option<&[(PathBuf, String)]>,
) -> Result<Vec<Hit>, String> {
    if open.is_some() {
        let root = roots.first().map(PathBuf::as_path).unwrap_or(Path::new(""));
        return search_sources(root, pattern, opts, limit, cancel, respect_ignores, open);
    }
    let mut all = Vec::new();
    for root in roots {
        if cancel.load(Ordering::Relaxed) || all.len() >= limit {
            break;
        }
        let remaining = limit.saturating_sub(all.len());
        let mut hits = search_sources(
            root,
            pattern,
            opts,
            remaining,
            cancel,
            respect_ignores,
            None,
        )?;
        all.append(&mut hits);
    }
    Ok(all)
}

pub fn replace_in_file(
    path: &Path,
    find: &str,
    replacement: &str,
    opts: &SearchOptions,
) -> Result<usize, String> {
    let mut doc = crate::document::Document::open(path).map_err(|e| e.to_string())?;
    let (updated, count) = replace_text_with_options(&doc.text, find, replacement, opts)?;
    if count > 0 && updated != doc.text {
        doc.text = updated;
        doc.save().map_err(|e| e.to_string())?;
    }
    Ok(count)
}

pub fn replace_in_workspace(
    hits: &[Hit],
    find: &str,
    replacement: &str,
    opts: &SearchOptions,
) -> Result<(usize, usize), String> {
    if find.is_empty() {
        return Ok((0, 0));
    }
    let mut unique_files: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for h in hits {
        if seen.insert(h.path.clone()) {
            unique_files.push(h.path.clone());
        }
    }

    let mut files_changed = 0usize;
    let mut total_replacements = 0usize;

    for path in unique_files {
        let count = replace_in_file(&path, find, replacement, opts).map_err(|e| {
            format!(
                "Stopped after {files_changed} files at {}: {e}",
                path.display()
            )
        })?;
        if count > 0 {
            files_changed += 1;
            total_replacements += count;
        }
    }
    Ok((files_changed, total_replacements))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_respects_ignores_line_numbers_and_result_limit() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(".ignore"), "skip.txt\n").unwrap();
        std::fs::write(root.path().join("skip.txt"), "needle\n").unwrap();
        std::fs::write(root.path().join("keep.txt"), "a\nneedle\nneedle\n").unwrap();
        let results = search(root.path(), "need.e", 1, &Default::default()).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].path, root.path().join("keep.txt"));
        assert_eq!(results[0].line, 2);
    }

    #[test]
    fn search_and_replace_support_case_and_whole_word() {
        let root = tempfile::tempdir().unwrap();
        let f = root.path().join("sample.rs");
        std::fs::write(&f, "let foo = 1;\nlet foobar = 2;\nlet FOO = 3;\n").unwrap();
        let opts = SearchOptions {
            case_sensitive: true,
            whole_word: true,
            use_regex: false,
            preserve_case: false,
            include_filter: "**/*.rs".into(),
            exclude_filter: String::new(),
        };
        let hits = search_with_options(root.path(), "foo", &opts, 50, &Default::default()).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, 1);

        let (files, count) = replace_in_workspace(&hits, "foo", "baz", &opts).unwrap();
        assert_eq!(files, 1);
        assert_eq!(count, 1);
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            "let baz = 1;\nlet foobar = 2;\nlet FOO = 3;\n"
        );
    }

    #[test]
    fn multi_root_search_collects_hits_from_every_folder() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        std::fs::write(first.path().join("a.txt"), "needle\n").unwrap();
        std::fs::write(second.path().join("b.txt"), "x\nneedle\n").unwrap();
        let roots = vec![first.path().to_path_buf(), second.path().to_path_buf()];
        let opts = SearchOptions::default();
        let cancel = AtomicBool::new(false);
        let hits =
            search_sources_in_roots(&roots, "needle", &opts, 10, &cancel, true, None).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().any(|h| h.path == first.path().join("a.txt")));
        assert!(hits.iter().any(|h| h.path == second.path().join("b.txt")));

        let limited =
            search_sources_in_roots(&roots, "needle", &opts, 1, &cancel, true, None).unwrap();
        assert_eq!(limited.len(), 1);
    }

    #[test]
    fn glob_and_regex_capture_and_preserve_case_work() {
        assert!(path_matches_glob_filter("src/app/main.ts", "src/**/*.ts"));
        assert!(!path_matches_glob_filter("src/app/main.ts.bak", "*.ts"));
        assert!(path_matches_glob_filter(
            "crates/foo/lib.rs",
            "**/*.rs, !**/tests/**"
        ));
        assert!(!path_matches_glob_filter(
            "crates/foo/tests/a.rs",
            "**/*.rs, !**/tests/**"
        ));

        let opts = SearchOptions {
            case_sensitive: false,
            whole_word: false,
            use_regex: true,
            preserve_case: false,
            include_filter: String::new(),
            exclude_filter: String::new(),
        };
        let (rep, n) =
            replace_text_with_options("fn old_foo()", r"old_(\w+)", "new_$1", &opts).unwrap();
        assert_eq!(n, 1);
        assert_eq!(rep, "fn new_foo()");

        let p_opts = SearchOptions {
            case_sensitive: false,
            whole_word: true,
            use_regex: false,
            preserve_case: true,
            include_filter: String::new(),
            exclude_filter: String::new(),
        };
        let (pc, m) = replace_text_with_options("foo Foo FOO", "foo", "bar", &p_opts).unwrap();
        assert_eq!(m, 3);
        assert_eq!(pc, "bar Bar BAR");
    }
}
