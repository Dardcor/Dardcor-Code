/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use dardcor_buffer::encoding::{self, Encoding, LineEnding};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_UNDO_HISTORY: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct InlineDiffHunk {
    pub start_line: usize,
    pub old_lines: Vec<String>,
    pub new_lines: Vec<String>,
}

pub struct Document {
    pub path: PathBuf,
    pub text: String,
    pub dirty: bool,
    pub version: u64,
    #[allow(dead_code)]
    pub multi_cursors: Vec<(usize, usize)>,
    #[allow(dead_code)]
    pub folded_start_lines: BTreeSet<usize>,
    #[allow(dead_code)]
    pub ghost_text: Option<(usize, String)>,
    #[allow(dead_code)]
    pub inline_diff_hunks: Vec<InlineDiffHunk>,
    fingerprint: Option<[u8; 32]>,
    encoding: Encoding,
    saved_encoding: Encoding,
    line_ending: &'static str,
    saved_snapshot: String,
    saved_line_ending: &'static str,
    has_saved_on_disk: bool,
    undo_stack: Vec<String>,
    redo_stack: Vec<String>,
}

enum CommentSyntax {
    Line(&'static str),
    Wrap(&'static str, &'static str),
}

fn comment_syntax_for(lang_id: &str) -> CommentSyntax {
    let norm = lang_id.trim().trim_start_matches('.').to_ascii_lowercase();
    match norm.as_str() {
        "python" | "py" | "toml" | "yaml" | "yml" | "shellscript" | "shell script" | "sh"
        | "bash" | "zsh" | "fish" | "powershell" | "ps1" | "ruby" | "rb" | "perl" | "pl" | "r"
        | "dockerfile" | "docker" | "makefile" | "dotenv" | "ignore" | "properties" | "ini"
        | "coffeescript" | "julia" | "jl" => CommentSyntax::Line("#"),
        "sql" | "ms sql" | "dsql" | "lua" | "haskell" | "hs" => CommentSyntax::Line("--"),
        "css" => CommentSyntax::Wrap(concat!("/", "*"), concat!("*", "/")),
        "html" | "htm" | "xml" | "svg" | "markdown" | "md" => CommentSyntax::Wrap("<!--", "-->"),
        _ => CommentSyntax::Line(concat!("/", "/")),
    }
}

fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(b, _)| b)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn word_bounds_at(text: &str, char_idx: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let anchor = if char_idx < chars.len() && is_word_char(chars[char_idx]) {
        char_idx
    } else if char_idx > 0 && char_idx <= chars.len() && is_word_char(chars[char_idx - 1]) {
        char_idx - 1
    } else {
        return None;
    };
    let mut start = anchor;
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = anchor + 1;
    while end < chars.len() && is_word_char(chars[end]) {
        end += 1;
    }
    Some((start, end))
}

fn char_to_line_col(spans: &[(usize, usize)], char_idx: usize) -> (usize, usize) {
    for (idx, &(ls, le)) in spans.iter().enumerate() {
        if char_idx <= le {
            return (idx, char_idx.saturating_sub(ls));
        }
    }
    let last = spans.len().saturating_sub(1);
    (last, spans.get(last).map_or(0, |&(ls, le)| le - ls))
}

fn line_indent_width(line: &str) -> usize {
    let mut width = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => width += 1,
            '\t' => width += 4,
            _ => break,
        }
    }
    width
}

#[allow(dead_code)]
pub fn find_matching_bracket(text: &str, cursor_char_idx: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let is_open = |c: char| matches!(c, '(' | '[' | '{');
    let is_close = |c: char| matches!(c, ')' | ']' | '}');
    let pair_for = |c: char| -> Option<char> {
        match c {
            '(' => Some(')'),
            '[' => Some(']'),
            '{' => Some('}'),
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => None,
        }
    };

    let idx = if cursor_char_idx < chars.len()
        && (is_open(chars[cursor_char_idx]) || is_close(chars[cursor_char_idx]))
    {
        cursor_char_idx
    } else if cursor_char_idx > 0
        && cursor_char_idx <= chars.len()
        && (is_open(chars[cursor_char_idx - 1]) || is_close(chars[cursor_char_idx - 1]))
    {
        cursor_char_idx - 1
    } else {
        return None;
    };

    let ch = chars[idx];
    let target = pair_for(ch)?;
    let mut depth = 1usize;

    if is_open(ch) {
        for (pos, &c) in chars.iter().enumerate().skip(idx + 1) {
            if c == ch {
                depth += 1;
            } else if c == target {
                depth -= 1;
                if depth == 0 {
                    return Some((idx, pos));
                }
            }
        }
    } else {
        let mut pos = idx;
        while pos > 0 {
            pos -= 1;
            let c = chars[pos];
            if c == ch {
                depth += 1;
            } else if c == target {
                depth -= 1;
                if depth == 0 {
                    return Some((idx, pos));
                }
            }
        }
    }
    None
}

fn line_char_spans(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut spans = Vec::with_capacity(lines.len());
    let mut pos = 0usize;
    for line in lines {
        let len = line.chars().count();
        spans.push((pos, pos + len));
        pos += len + 1;
    }
    spans
}

fn selected_line_range(
    spans: &[(usize, usize)],
    sel_start: usize,
    sel_end: usize,
) -> (usize, usize) {
    if spans.is_empty() {
        return (0, 0);
    }
    let mut first = spans.len() - 1;
    for (idx, &(ls, le)) in spans.iter().enumerate() {
        if sel_start <= le || sel_start == ls {
            first = idx;
            break;
        }
    }
    let mut last = first;
    for (idx, &(ls, le)) in spans.iter().enumerate().skip(first) {
        if sel_end > ls {
            last = idx;
        }
        if sel_end <= le {
            break;
        }
    }
    if sel_end > sel_start && last > first && sel_end == spans[last].0 {
        last -= 1;
    }
    (first, last)
}

impl Document {
    pub fn new(path: &Path) -> io::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing directory"))?;
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("Missing file name"))?;
        let line_ending = if cfg!(windows) { "\r\n" } else { "\n" };
        Ok(Self {
            path: crate::explorer::canonical_clean(parent)?.join(name),
            text: String::new(),
            dirty: true,
            version: 1,
            multi_cursors: Vec::new(),
            folded_start_lines: BTreeSet::new(),
            ghost_text: None,
            inline_diff_hunks: Vec::new(),
            fingerprint: None,
            encoding: Encoding::Utf8,
            saved_encoding: Encoding::Utf8,
            line_ending,
            saved_snapshot: String::new(),
            saved_line_ending: line_ending,
            has_saved_on_disk: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        })
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let path = crate::explorer::canonical_clean(path)?;
        let bytes = Self::read(&path)?;
        let fingerprint = Some(Sha256::digest(&bytes).into());
        let decoded = encoding::decode(&bytes).map_err(io::Error::other)?;
        if decoded.text.contains('\0') {
            return Err(io::Error::other("Cannot edit a binary file"));
        }
        let line_ending = decoded.line_ending.sequence();
        let text = if decoded.text.contains('\r') {
            encoding::convert_line_endings(&decoded.text, LineEnding::Lf)
        } else {
            decoded.text
        };
        let saved_snapshot = text.clone();
        Ok(Self {
            path,
            text,
            dirty: false,
            version: 1,
            multi_cursors: Vec::new(),
            folded_start_lines: BTreeSet::new(),
            ghost_text: None,
            inline_diff_hunks: Vec::new(),
            fingerprint,
            encoding: decoded.encoding,
            saved_encoding: decoded.encoding,
            line_ending,
            saved_snapshot,
            saved_line_ending: line_ending,
            has_saved_on_disk: true,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        })
    }

    fn refresh_dirty(&mut self) {
        self.dirty = !self.has_saved_on_disk
            || self.text != self.saved_snapshot
            || self.encoding != self.saved_encoding
            || self.line_ending != self.saved_line_ending;
    }

    pub fn record_snapshot(&mut self, previous_text: String) {
        if previous_text == self.text {
            return;
        }
        self.version = self.version.wrapping_add(1);
        if !self.undo_stack.last().is_some_and(|s| s == &previous_text) {
            self.undo_stack.push(previous_text);
            if self.undo_stack.len() > MAX_UNDO_HISTORY {
                let overflow = self.undo_stack.len() - MAX_UNDO_HISTORY;
                self.undo_stack.drain(0..overflow);
            }
        }
        self.redo_stack.clear();
        self.refresh_dirty();
    }

    #[allow(dead_code)]
    pub fn set_text_with_undo(&mut self, next: String) {
        if next == self.text {
            return;
        }
        let prev = std::mem::replace(&mut self.text, next);
        self.record_snapshot(prev);
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            let current = std::mem::replace(&mut self.text, prev);
            self.redo_stack.push(current);
            if self.redo_stack.len() > MAX_UNDO_HISTORY {
                let overflow = self.redo_stack.len() - MAX_UNDO_HISTORY;
                self.redo_stack.drain(0..overflow);
            }
            self.version = self.version.wrapping_add(1);
            self.refresh_dirty();
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            let current = std::mem::replace(&mut self.text, next);
            self.undo_stack.push(current);
            if self.undo_stack.len() > MAX_UNDO_HISTORY {
                let overflow = self.undo_stack.len() - MAX_UNDO_HISTORY;
                self.undo_stack.drain(0..overflow);
            }
            self.version = self.version.wrapping_add(1);
            self.refresh_dirty();
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    pub fn set_encoding(&mut self, encoding: Encoding) {
        if self.encoding != encoding {
            self.encoding = encoding;
            self.version = self.version.wrapping_add(1);
            self.refresh_dirty();
        }
    }

    pub fn line_ending_label(&self) -> &'static str {
        match self.line_ending {
            "\r\n" => "CRLF",
            "\r" => "CR",
            _ => "LF",
        }
    }

    #[allow(dead_code)]
    pub fn toggle_line_ending(&mut self) {
        self.line_ending = if self.line_ending == "\r\n" {
            "\n"
        } else {
            "\r\n"
        };
        self.version = self.version.wrapping_add(1);
        self.refresh_dirty();
    }

    #[allow(dead_code)]
    pub fn auto_indent_newline(&mut self, char_cursor: usize, tab_size: usize) -> usize {
        let total = self.text.chars().count();
        let cursor = char_cursor.min(total);
        let byte_pos = char_to_byte(&self.text, cursor);
        let line_start = self.text[..byte_pos].rfind('\n').map_or(0, |i| i + 1);
        let before = &self.text[line_start..byte_pos];
        let base_indent: String = before
            .chars()
            .take_while(|&ch| ch == ' ' || ch == '\t')
            .collect();
        let trimmed_before = before.trim_end();
        let last_non_ws = trimmed_before.chars().last();
        let opens_block = matches!(last_non_ws, Some('{' | '(' | '[' | ':'));
        let extra = if opens_block {
            " ".repeat(tab_size.max(1))
        } else {
            String::new()
        };
        let next_ch = self.text[byte_pos..].chars().next();
        let split_pair = matches!(
            (last_non_ws, next_ch),
            (Some('{'), Some('}')) | (Some('('), Some(')')) | (Some('['), Some(']'))
        );
        let insert = if split_pair {
            format!("\n{base_indent}{extra}\n{base_indent}")
        } else {
            format!("\n{base_indent}{extra}")
        };
        let new_cursor = cursor + 1 + base_indent.chars().count() + extra.chars().count();
        let mut next = String::with_capacity(self.text.len() + insert.len());
        next.push_str(&self.text[..byte_pos]);
        next.push_str(&insert);
        next.push_str(&self.text[byte_pos..]);
        self.set_text_with_undo(next);
        new_cursor
    }

    #[allow(dead_code)]
    pub fn indent_lines(
        &mut self,
        start_char: usize,
        end_char: usize,
        tab_size: usize,
        outdent: bool,
    ) -> (usize, usize) {
        let total = self.text.chars().count();
        let (sel_start, sel_end) = if start_char <= end_char {
            (start_char.min(total), end_char.min(total))
        } else {
            (end_char.min(total), start_char.min(total))
        };
        let lines: Vec<&str> = self.text.split('\n').collect();
        let spans = line_char_spans(&lines);
        let (first, last) = selected_line_range(&spans, sel_start, sel_end);
        let pad_len = tab_size.max(1);
        let pad = " ".repeat(pad_len);

        let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());
        let mut new_start = sel_start;
        let mut new_end = sel_end;
        let mut changed = false;

        for (idx, line) in lines.iter().enumerate() {
            if idx < first || idx > last {
                out_lines.push((*line).to_string());
                continue;
            }
            if !outdent {
                let mut s = String::with_capacity(line.len() + pad.len());
                s.push_str(&pad);
                s.push_str(line);
                out_lines.push(s);
                changed = true;
                if idx == first {
                    new_start += pad_len;
                }
                new_end += pad_len;
            } else {
                let remove = if line.starts_with('\t') {
                    1
                } else {
                    line.chars().take(pad_len).take_while(|&c| c == ' ').count()
                };
                if remove > 0 {
                    let cut = char_to_byte(line, remove);
                    out_lines.push(line[cut..].to_string());
                    changed = true;
                    let line_orig_start = spans[idx].0;
                    if idx == first {
                        let offset_in_line = sel_start.saturating_sub(line_orig_start);
                        let delta = remove.min(offset_in_line);
                        new_start = new_start.saturating_sub(delta);
                    }
                    let end_offset_in_line = sel_end.saturating_sub(line_orig_start);
                    let end_delta = if idx == last {
                        remove.min(end_offset_in_line)
                    } else {
                        remove
                    };
                    new_end = new_end.saturating_sub(end_delta);
                } else {
                    out_lines.push((*line).to_string());
                }
            }
        }

        if new_end < new_start {
            new_end = new_start;
        }
        if changed {
            self.set_text_with_undo(out_lines.join("\n"));
        }
        (new_start, new_end)
    }

    #[allow(dead_code)]
    pub fn toggle_line_comment(
        &mut self,
        start_char: usize,
        end_char: usize,
        lang_id: &str,
    ) -> (usize, usize) {
        let total = self.text.chars().count();
        let (sel_start, sel_end) = if start_char <= end_char {
            (start_char.min(total), end_char.min(total))
        } else {
            (end_char.min(total), start_char.min(total))
        };
        let lines: Vec<&str> = self.text.split('\n').collect();
        let spans = line_char_spans(&lines);
        let (first, last) = selected_line_range(&spans, sel_start, sel_end);
        let syntax = comment_syntax_for(lang_id);

        let any_non_empty = (first..=last).any(|i| !lines[i].trim().is_empty());
        let is_target = |idx: usize| -> bool {
            idx >= first && idx <= last && (!any_non_empty || !lines[idx].trim().is_empty())
        };

        let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());
        let mut new_start = sel_start as isize;
        let mut new_end = sel_end as isize;

        match syntax {
            CommentSyntax::Line(prefix) => {
                let prefix_chars = prefix.chars().count();
                let all_commented = (first..=last)
                    .filter(|&i| is_target(i))
                    .all(|i| lines[i].trim_start().starts_with(prefix));

                let min_indent = if all_commented {
                    0
                } else {
                    (first..=last)
                        .filter(|&i| is_target(i))
                        .map(|i| {
                            lines[i]
                                .chars()
                                .take_while(|&c| c == ' ' || c == '\t')
                                .count()
                        })
                        .min()
                        .unwrap_or(0)
                };

                for (idx, line) in lines.iter().enumerate() {
                    if !is_target(idx) {
                        out_lines.push((*line).to_string());
                        continue;
                    }
                    if all_commented {
                        let indent_chars =
                            line.chars().take_while(|&c| c == ' ' || c == '\t').count();
                        let indent_byte = char_to_byte(line, indent_chars);
                        let after = &line[indent_byte..];
                        let stripped = after.strip_prefix(prefix).unwrap_or(after);
                        let (rest, removed_chars) = if let Some(s) = stripped.strip_prefix(' ') {
                            (s, prefix_chars + 1)
                        } else {
                            (stripped, prefix_chars)
                        };
                        let mut rebuilt = String::with_capacity(line.len());
                        rebuilt.push_str(&line[..indent_byte]);
                        rebuilt.push_str(rest);
                        out_lines.push(rebuilt);
                        if idx == first {
                            let off = sel_start.saturating_sub(spans[idx].0);
                            if off > indent_chars {
                                new_start -= (removed_chars.min(off - indent_chars)) as isize;
                            }
                        }
                        if idx == last {
                            let off = sel_end.saturating_sub(spans[idx].0);
                            if off > indent_chars {
                                new_end -= (removed_chars.min(off - indent_chars)) as isize;
                            }
                        } else {
                            new_end -= removed_chars as isize;
                        }
                    } else {
                        let insert_byte = char_to_byte(line, min_indent);
                        let mut rebuilt = String::with_capacity(line.len() + prefix.len() + 1);
                        rebuilt.push_str(&line[..insert_byte]);
                        rebuilt.push_str(prefix);
                        rebuilt.push(' ');
                        rebuilt.push_str(&line[insert_byte..]);
                        out_lines.push(rebuilt);
                        let added = (prefix_chars + 1) as isize;
                        if idx == first {
                            new_start += added;
                        }
                        new_end += added;
                    }
                }
            }
            CommentSyntax::Wrap(open, close) => {
                let open_chars = open.chars().count();
                let close_chars = close.chars().count();
                let all_commented = (first..=last).filter(|&i| is_target(i)).all(|i| {
                    let t = lines[i].trim();
                    t.starts_with(open) && t.ends_with(close) && t.len() >= open.len() + close.len()
                });
                for (idx, line) in lines.iter().enumerate() {
                    if !is_target(idx) {
                        out_lines.push((*line).to_string());
                        continue;
                    }
                    let indent_chars = line.chars().take_while(|&c| c == ' ' || c == '\t').count();
                    let indent_byte = char_to_byte(line, indent_chars);
                    let body = line[indent_byte..].trim_end();
                    let trail = &line[indent_byte + body.len()..];
                    if all_commented {
                        let inner = body
                            .strip_prefix(open)
                            .unwrap_or(body)
                            .strip_suffix(close)
                            .unwrap_or(body);
                        let inner = inner
                            .strip_prefix(' ')
                            .unwrap_or(inner)
                            .strip_suffix(' ')
                            .unwrap_or(inner);
                        let rebuilt = format!("{}{}{}", &line[..indent_byte], inner, trail);
                        let delta =
                            (line.chars().count() as isize) - (rebuilt.chars().count() as isize);
                        out_lines.push(rebuilt);
                        if idx == first {
                            new_start -= (open_chars + 1).min(delta.max(0) as usize) as isize;
                        }
                        new_end -= delta;
                    } else {
                        let rebuilt = format!(
                            "{}{} {} {}{}",
                            &line[..indent_byte],
                            open,
                            body,
                            close,
                            trail
                        );
                        let added_front = (open_chars + 1) as isize;
                        let added_total = (open_chars + close_chars + 2) as isize;
                        out_lines.push(rebuilt);
                        if idx == first {
                            new_start += added_front;
                        }
                        new_end += added_total;
                    }
                }
            }
        }

        let next = out_lines.join("\n");
        let max_c = next.chars().count();
        let ns = (new_start.max(0) as usize).min(max_c);
        let ne = (new_end.max(0) as usize).min(max_c).max(ns);
        self.set_text_with_undo(next);
        (ns, ne)
    }

    #[allow(dead_code)]
    pub fn move_lines(&mut self, start_char: usize, end_char: usize, up: bool) -> (usize, usize) {
        let total = self.text.chars().count();
        let (sel_start, sel_end) = if start_char <= end_char {
            (start_char.min(total), end_char.min(total))
        } else {
            (end_char.min(total), start_char.min(total))
        };
        let has_trailing_nl = self.text.ends_with('\n');
        let body = if has_trailing_nl {
            &self.text[..self.text.len() - 1]
        } else {
            self.text.as_str()
        };
        let mut lines: Vec<&str> = body.split('\n').collect();
        let spans = line_char_spans(&lines);
        let body_chars = body.chars().count();
        let (first, last) =
            selected_line_range(&spans, sel_start.min(body_chars), sel_end.min(body_chars));

        if up {
            if first == 0 {
                return (sel_start, sel_end);
            }
            let above = lines.remove(first - 1);
            let shift = above.chars().count() + 1;
            lines.insert(last, above);
            let mut next = lines.join("\n");
            if has_trailing_nl {
                next.push('\n');
            }
            self.set_text_with_undo(next);
            (
                sel_start.saturating_sub(shift),
                sel_end.saturating_sub(shift),
            )
        } else {
            if last + 1 >= lines.len() {
                return (sel_start, sel_end);
            }
            let below = lines.remove(last + 1);
            let shift = below.chars().count() + 1;
            lines.insert(first, below);
            let mut next = lines.join("\n");
            if has_trailing_nl {
                next.push('\n');
            }
            self.set_text_with_undo(next);
            let max_c = self.text.chars().count();
            ((sel_start + shift).min(max_c), (sel_end + shift).min(max_c))
        }
    }

    #[allow(dead_code)]
    pub fn duplicate_lines(&mut self, start_char: usize, end_char: usize) -> (usize, usize) {
        let total = self.text.chars().count();
        let (sel_start, sel_end) = if start_char <= end_char {
            (start_char.min(total), end_char.min(total))
        } else {
            (end_char.min(total), start_char.min(total))
        };
        let has_trailing_nl = self.text.ends_with('\n');
        let body = if has_trailing_nl {
            &self.text[..self.text.len() - 1]
        } else {
            self.text.as_str()
        };
        let mut lines: Vec<&str> = body.split('\n').collect();
        let spans = line_char_spans(&lines);
        let body_chars = body.chars().count();
        let (first, last) =
            selected_line_range(&spans, sel_start.min(body_chars), sel_end.min(body_chars));

        let dup: Vec<&str> = lines[first..=last].to_vec();
        let shift: usize = dup.iter().map(|l| l.chars().count() + 1).sum();
        for (offset, line) in dup.into_iter().enumerate() {
            lines.insert(last + 1 + offset, line);
        }
        let mut next = lines.join("\n");
        if has_trailing_nl {
            next.push('\n');
        }
        self.set_text_with_undo(next);
        let max_c = self.text.chars().count();
        ((sel_start + shift).min(max_c), (sel_end + shift).min(max_c))
    }

    #[allow(dead_code)]
    pub fn delete_lines(&mut self, start_char: usize, end_char: usize) -> usize {
        let total = self.text.chars().count();
        let (sel_start, sel_end) = if start_char <= end_char {
            (start_char.min(total), end_char.min(total))
        } else {
            (end_char.min(total), start_char.min(total))
        };
        let has_trailing_nl = self.text.ends_with('\n');
        let body = if has_trailing_nl {
            &self.text[..self.text.len() - 1]
        } else {
            self.text.as_str()
        };
        let mut lines: Vec<&str> = body.split('\n').collect();
        let spans = line_char_spans(&lines);
        let body_chars = body.chars().count();
        let (first, last) =
            selected_line_range(&spans, sel_start.min(body_chars), sel_end.min(body_chars));

        lines.drain(first..=last);
        if lines.is_empty() {
            self.set_text_with_undo(String::new());
            return 0;
        }
        let new_spans = line_char_spans(&lines);
        let cursor_line = first.min(new_spans.len() - 1);
        let cursor = new_spans[cursor_line].0;
        let mut next = lines.join("\n");
        if has_trailing_nl {
            next.push('\n');
        }
        self.set_text_with_undo(next);
        cursor.min(self.text.chars().count())
    }

    #[allow(dead_code)]
    pub fn clear_secondary_cursors(&mut self) {
        self.multi_cursors.clear();
    }

    fn all_needle_char_ranges(&self, needle: &str) -> Vec<(usize, usize)> {
        if needle.is_empty() {
            return Vec::new();
        }
        let needle_chars = needle.chars().count();
        let mut results = Vec::new();
        let mut search_byte = 0usize;
        let mut char_offset = 0usize;
        while search_byte <= self.text.len() {
            let Some(rel_byte) = self.text[search_byte..].find(needle) else {
                break;
            };
            let prefix_chars = self.text[search_byte..search_byte + rel_byte]
                .chars()
                .count();
            let start_char = char_offset + prefix_chars;
            let end_char = start_char + needle_chars;
            results.push((start_char, end_char));
            search_byte += rel_byte + needle.len();
            char_offset = end_char;
        }
        results
    }

    #[allow(dead_code)]
    pub fn add_cursor_next_occurrence(
        &mut self,
        primary_start: usize,
        primary_end: usize,
    ) -> Option<(usize, usize)> {
        let total = self.text.chars().count();
        let ps = primary_start.min(primary_end).min(total);
        let pe = primary_start.max(primary_end).min(total);
        if ps == pe {
            return word_bounds_at(&self.text, ps);
        }
        let sb = char_to_byte(&self.text, ps);
        let eb = char_to_byte(&self.text, pe);
        let needle = &self.text[sb..eb];
        let occs = self.all_needle_char_ranges(needle);
        let last_end = self
            .multi_cursors
            .iter()
            .map(|&(_, e)| e)
            .max()
            .unwrap_or(pe)
            .max(pe);
        let is_taken = |os: usize, oe: usize| -> bool {
            let overlaps_primary = os < pe && ps < oe;
            let overlaps_secondary = self
                .multi_cursors
                .iter()
                .any(|&(ms, me)| os < me && ms < oe);
            overlaps_primary || overlaps_secondary
        };
        let next_occ = occs
            .iter()
            .copied()
            .find(|&(os, oe)| os >= last_end && !is_taken(os, oe))
            .or_else(|| occs.iter().copied().find(|&(os, oe)| !is_taken(os, oe)))?;
        self.multi_cursors.push(next_occ);
        self.multi_cursors.sort_unstable();
        self.multi_cursors.dedup();
        Some(next_occ)
    }

    #[allow(dead_code)]
    pub fn select_all_occurrences(
        &mut self,
        primary_start: usize,
        primary_end: usize,
    ) -> (usize, usize) {
        let total = self.text.chars().count();
        let mut ps = primary_start.min(primary_end).min(total);
        let mut pe = primary_start.max(primary_end).min(total);
        if ps == pe {
            if let Some((ws, we)) = word_bounds_at(&self.text, ps) {
                ps = ws;
                pe = we;
            } else {
                return (ps, pe);
            }
        }
        let sb = char_to_byte(&self.text, ps);
        let eb = char_to_byte(&self.text, pe);
        let needle = self.text[sb..eb].to_string();
        let occs = self.all_needle_char_ranges(&needle);
        self.multi_cursors.clear();
        for (os, oe) in occs {
            if !(os < pe && ps < oe) {
                self.multi_cursors.push((os, oe));
            }
        }
        (ps, pe)
    }

    #[allow(dead_code)]
    pub fn add_cursor_above(&mut self, primary_cursor: usize) -> usize {
        let total = self.text.chars().count();
        let pc = primary_cursor.min(total);
        let lines: Vec<&str> = self.text.split('\n').collect();
        let spans = line_char_spans(&lines);
        let (p_line, p_col) = char_to_line_col(&spans, pc);
        let min_line = self
            .multi_cursors
            .iter()
            .map(|&(s, _)| char_to_line_col(&spans, s.min(total)).0)
            .min()
            .unwrap_or(p_line)
            .min(p_line);
        if min_line == 0 {
            return pc;
        }
        let target_line = min_line - 1;
        let line_len = spans[target_line].1 - spans[target_line].0;
        let pos = spans[target_line].0 + p_col.min(line_len);
        if pos != pc && !self.multi_cursors.contains(&(pos, pos)) {
            self.multi_cursors.push((pos, pos));
            self.multi_cursors.sort_unstable();
        }
        pc
    }

    #[allow(dead_code)]
    pub fn add_cursor_below(&mut self, primary_cursor: usize) -> usize {
        let total = self.text.chars().count();
        let pc = primary_cursor.min(total);
        let lines: Vec<&str> = self.text.split('\n').collect();
        let spans = line_char_spans(&lines);
        let (p_line, p_col) = char_to_line_col(&spans, pc);
        let max_line = self
            .multi_cursors
            .iter()
            .map(|&(s, _)| char_to_line_col(&spans, s.min(total)).0)
            .max()
            .unwrap_or(p_line)
            .max(p_line);
        if max_line + 1 >= spans.len() {
            return pc;
        }
        let target_line = max_line + 1;
        let line_len = spans[target_line].1 - spans[target_line].0;
        let pos = spans[target_line].0 + p_col.min(line_len);
        if pos != pc && !self.multi_cursors.contains(&(pos, pos)) {
            self.multi_cursors.push((pos, pos));
            self.multi_cursors.sort_unstable();
        }
        pc
    }

    #[allow(dead_code)]
    pub fn add_cursors_to_line_ends(&mut self, start_char: usize, end_char: usize) -> usize {
        let total = self.text.chars().count();
        let sel_start = start_char.min(end_char).min(total);
        let sel_end = start_char.max(end_char).min(total);
        let lines: Vec<&str> = self.text.split('\n').collect();
        let spans = line_char_spans(&lines);
        let (first, last) = selected_line_range(&spans, sel_start, sel_end);
        self.multi_cursors.clear();
        for span in &spans[first..last] {
            self.multi_cursors.push((span.1, span.1));
        }
        spans[last].1
    }

    fn apply_multi_cursor_ranges(
        &mut self,
        mut ranges: Vec<(usize, usize, bool)>,
        insert_text: &str,
    ) -> (usize, usize) {
        ranges.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(b.2.cmp(&a.2)));
        let mut merged: Vec<(usize, usize, bool)> = Vec::with_capacity(ranges.len());
        for (s, e, is_prim) in ranges {
            if let Some(last) = merged.last_mut() {
                if s < last.1 || (s == last.0 && e == last.1) {
                    last.1 = last.1.max(e);
                    last.2 |= is_prim;
                    continue;
                }
            }
            merged.push((s, e, is_prim));
        }

        let insert_chars = insert_text.chars().count();
        let mut next = String::with_capacity(self.text.len() + merged.len() * insert_text.len());
        let mut last_byte = 0usize;
        let mut new_primary = 0usize;
        let mut new_secondaries = Vec::new();

        for (s, e, is_prim) in merged {
            let sb = char_to_byte(&self.text, s);
            let eb = char_to_byte(&self.text, e);
            next.push_str(&self.text[last_byte..sb]);
            let pos = next.chars().count() + insert_chars;
            next.push_str(insert_text);
            last_byte = eb;
            if is_prim {
                new_primary = pos;
            } else {
                new_secondaries.push((pos, pos));
            }
        }
        next.push_str(&self.text[last_byte..]);
        self.set_text_with_undo(next);
        self.multi_cursors = new_secondaries;
        (new_primary, new_primary)
    }

    #[allow(dead_code)]
    pub fn apply_multi_cursor_insert(
        &mut self,
        primary_start: usize,
        primary_end: usize,
        insert_text: &str,
    ) -> (usize, usize) {
        let total = self.text.chars().count();
        let mut ranges = Vec::with_capacity(1 + self.multi_cursors.len());
        ranges.push((
            primary_start.min(primary_end).min(total),
            primary_start.max(primary_end).min(total),
            true,
        ));
        for &(s, e) in &self.multi_cursors {
            ranges.push((s.min(e).min(total), s.max(e).min(total), false));
        }
        self.apply_multi_cursor_ranges(ranges, insert_text)
    }

    #[allow(dead_code)]
    pub fn apply_multi_cursor_backspace(
        &mut self,
        primary_start: usize,
        primary_end: usize,
    ) -> (usize, usize) {
        let total = self.text.chars().count();
        let del_range = |s: usize, e: usize| -> (usize, usize) {
            let ns = s.min(e).min(total);
            let ne = s.max(e).min(total);
            if ns != ne {
                (ns, ne)
            } else if ns > 0 {
                (ns - 1, ns)
            } else {
                (0, 0)
            }
        };
        let mut ranges = Vec::with_capacity(1 + self.multi_cursors.len());
        let (ps, pe) = del_range(primary_start, primary_end);
        ranges.push((ps, pe, true));
        for &(s, e) in &self.multi_cursors {
            let (ds, de) = del_range(s, e);
            ranges.push((ds, de, false));
        }
        self.apply_multi_cursor_ranges(ranges, "")
    }

    #[allow(dead_code)]
    pub fn compute_fold_regions(&self) -> Vec<(usize, usize)> {
        let lines: Vec<&str> = self.text.split('\n').collect();
        let mut regions: Vec<(usize, usize)> = Vec::new();
        let mut brace_stack: Vec<(usize, char)> = Vec::new();
        let mut brace_starts: BTreeSet<usize> = BTreeSet::new();

        for (line_idx, line) in lines.iter().enumerate() {
            let mut in_string = false;
            let mut quote = '\0';
            let mut escaped = false;
            for ch in line.chars() {
                if escaped {
                    escaped = false;
                    continue;
                }
                if in_string {
                    if ch == '\\' {
                        escaped = true;
                    } else if ch == quote {
                        in_string = false;
                    }
                    continue;
                }
                if ch == '"' || ch == '\'' {
                    in_string = true;
                    quote = ch;
                    continue;
                }
                match ch {
                    '{' | '[' => brace_stack.push((line_idx, ch)),
                    '}' => {
                        if let Some(pos) = brace_stack.iter().rposition(|&(_, c)| c == '{') {
                            let (start_line, _) = brace_stack.remove(pos);
                            if line_idx > start_line {
                                regions.push((start_line, line_idx));
                                brace_starts.insert(start_line);
                            }
                        }
                    }
                    ']' => {
                        if let Some(pos) = brace_stack.iter().rposition(|&(_, c)| c == '[') {
                            let (start_line, _) = brace_stack.remove(pos);
                            if line_idx > start_line {
                                regions.push((start_line, line_idx));
                                brace_starts.insert(start_line);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        for i in 0..lines.len() {
            if brace_starts.contains(&i) {
                continue;
            }
            let trimmed = lines[i].trim();
            if trimmed.is_empty() || !trimmed.ends_with(':') {
                continue;
            }
            let base_indent = line_indent_width(lines[i]);
            let mut last_body_line = None;
            for (j, line) in lines.iter().enumerate().skip(i + 1) {
                if line.trim().is_empty() {
                    continue;
                }
                if line_indent_width(line) > base_indent {
                    last_body_line = Some(j);
                } else {
                    break;
                }
            }
            if let Some(end_line) = last_body_line {
                if end_line > i {
                    regions.push((i, end_line));
                }
            }
        }

        regions.sort_unstable();
        regions.dedup_by(|a, b| a.0 == b.0);
        regions
    }

    #[allow(dead_code)]
    pub fn toggle_fold_at_line(&mut self, line: usize) -> bool {
        if self.folded_start_lines.contains(&line) {
            self.folded_start_lines.remove(&line);
            return false;
        }
        let is_foldable = self
            .compute_fold_regions()
            .iter()
            .any(|&(start, _)| start == line);
        if is_foldable {
            self.folded_start_lines.insert(line);
            true
        } else {
            false
        }
    }

    #[allow(dead_code)]
    pub fn fold_all(&mut self) {
        for (start, _) in self.compute_fold_regions() {
            self.folded_start_lines.insert(start);
        }
    }

    #[allow(dead_code)]
    pub fn unfold_all(&mut self) {
        self.folded_start_lines.clear();
    }

    #[allow(dead_code)]
    pub fn set_ghost_text(&mut self, offset_char: usize, text: String) {
        if text.is_empty() {
            self.ghost_text = None;
        } else {
            let clamped = offset_char.min(self.text.chars().count());
            self.ghost_text = Some((clamped, text));
        }
    }

    #[allow(dead_code)]
    pub fn accept_ghost_text(&mut self) -> Option<usize> {
        let (offset_char, ghost) = self.ghost_text.take()?;
        let clamped = offset_char.min(self.text.chars().count());
        let byte_pos = char_to_byte(&self.text, clamped);
        let ghost_chars = ghost.chars().count();
        let mut next = String::with_capacity(self.text.len() + ghost.len());
        next.push_str(&self.text[..byte_pos]);
        next.push_str(&ghost);
        next.push_str(&self.text[byte_pos..]);
        self.set_text_with_undo(next);
        Some(clamped + ghost_chars)
    }

    #[allow(dead_code)]
    pub fn dismiss_ghost_text(&mut self) {
        self.ghost_text = None;
    }

    #[allow(dead_code)]
    pub fn accept_inline_hunk(&mut self, index: usize) -> bool {
        if index >= self.inline_diff_hunks.len() {
            return false;
        }
        let hunk = self.inline_diff_hunks.remove(index);
        let has_trailing_nl = self.text.ends_with('\n');
        let body = if has_trailing_nl {
            &self.text[..self.text.len() - 1]
        } else {
            self.text.as_str()
        };
        let mut lines: Vec<String> = if body.is_empty() && !has_trailing_nl {
            Vec::new()
        } else {
            body.split('\n').map(str::to_string).collect()
        };
        let start = hunk.start_line.min(lines.len());
        let remove_count = hunk.old_lines.len().min(lines.len().saturating_sub(start));
        let new_len = hunk.new_lines.len();
        lines.splice(start..start + remove_count, hunk.new_lines);
        let mut next = lines.join("\n");
        if has_trailing_nl && !next.is_empty() {
            next.push('\n');
        }
        self.set_text_with_undo(next);

        let delta = (new_len as isize) - (remove_count as isize);
        for other in &mut self.inline_diff_hunks {
            if other.start_line > start {
                let adjusted = (other.start_line as isize) + delta;
                other.start_line = adjusted.max(0) as usize;
            }
        }
        true
    }

    #[allow(dead_code)]
    pub fn reject_inline_hunk(&mut self, index: usize) -> bool {
        if index >= self.inline_diff_hunks.len() {
            return false;
        }
        self.inline_diff_hunks.remove(index);
        true
    }

    pub fn reload_from_disk(&mut self) -> io::Result<()> {
        let fresh = Self::open(&self.path)?;
        self.text = fresh.text;
        self.fingerprint = fresh.fingerprint;
        self.encoding = fresh.encoding;
        self.saved_encoding = fresh.saved_encoding;
        self.line_ending = fresh.line_ending;
        self.saved_snapshot = fresh.saved_snapshot;
        self.saved_line_ending = fresh.saved_line_ending;
        self.has_saved_on_disk = true;
        self.dirty = false;
        self.version = self.version.wrapping_add(1);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.multi_cursors.clear();
        self.folded_start_lines.clear();
        self.ghost_text = None;
        self.inline_diff_hunks.clear();
        Ok(())
    }

    fn read(path: &Path) -> io::Result<Vec<u8>> {
        let metadata = fs::metadata(path)?;
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
            return Err(io::Error::other("Select a text file of at most 4 MiB"));
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        File::open(path)?
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::other("File grew beyond 4 MiB during read"));
        }
        Ok(bytes)
    }

    pub fn save(&mut self) -> io::Result<()> {
        let mut output = NamedTempFile::new_in(self.path.parent().unwrap())?;
        let mut hash = Sha256::new();
        {
            let mut writer = io::BufWriter::new(output.as_file_mut());
            let mut size = 0_u64;
            let mut write = |bytes: &[u8]| -> io::Result<()> {
                size += bytes.len() as u64;
                if size > MAX_FILE_BYTES {
                    return Err(io::Error::other("Edited file exceeds the 4 MiB limit"));
                }
                writer.write_all(bytes)?;
                hash.update(bytes);
                Ok(())
            };
            let eol = match self.line_ending {
                "\r\n" => LineEnding::Crlf,
                "\r" => LineEnding::Cr,
                _ => LineEnding::Lf,
            };
            if self.encoding == Encoding::Utf8 && eol == LineEnding::Lf {
                write(self.text.as_bytes())?;
            } else {
                let text = encoding::convert_line_endings(&self.text, eol);
                write(&encoding::encode(&text, self.encoding))?;
            }
            writer.flush()?;
        }
        output.as_file().sync_all()?;
        if let Some(previous) = self.fingerprint {
            let current: [u8; 32] = Sha256::digest(Self::read(&self.path)?).into();
            if previous != current {
                return Err(io::Error::other(
                    "File changed on disk. Save a copy to keep your edits.",
                ));
            }
            let permissions = fs::metadata(&self.path)?.permissions();
            if permissions.readonly() {
                return Err(io::Error::other("File is read-only"));
            }
            output.as_file().set_permissions(permissions)?;
            output.persist(&self.path)?;
        } else {
            output.persist_noclobber(&self.path)?;
        }
        self.fingerprint = Some(hash.finalize().into());
        self.saved_snapshot = self.text.clone();
        self.saved_encoding = self.encoding;
        self.saved_line_ending = self.line_ending;
        self.has_saved_on_disk = true;
        self.dirty = false;
        Ok(())
    }

    pub fn save_copy(&self, path: &Path) -> io::Result<()> {
        let mut copy = Self::new(path)?;
        copy.text.clone_from(&self.text);
        copy.encoding = self.encoding;
        copy.line_ending = self.line_ending;
        copy.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn save_preserves_windows_endings_and_bom() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.rs");
        fs::write(&path, "\u{feff}one\r\n二\r\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.text, "one\n二\n");
        doc.text.push_str("three\n");
        doc.save().unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "\u{feff}one\r\n二\r\nthree\r\n"
        );
    }

    #[test]
    fn mixed_newlines_use_the_most_common_existing_format() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mixed.rs");
        fs::write(&path, "one\r\ntwo\nthree\r\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.text.push_str("four\n");
        doc.save().unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "one\r\ntwo\r\nthree\r\nfour\r\n"
        );
    }

    #[test]
    fn save_copy_creates_a_new_file_and_keeps_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.rs");
        let copy = dir.path().join("copy.rs");
        fs::write(&source, "source").unwrap();
        let doc = Document::open(&source).unwrap();
        doc.save_copy(&copy).unwrap();
        assert_eq!(fs::read_to_string(&source).unwrap(), "source");
        assert_eq!(fs::read_to_string(&copy).unwrap(), "source");
    }

    #[test]
    fn save_detects_external_edits_and_deletions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.rs");
        fs::write(&path, "original").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.text = "unsaved".into();
        fs::write(&path, "external").unwrap();
        assert!(doc.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        fs::remove_file(&path).unwrap();
        assert!(doc.save().is_err());
        assert!(!path.exists());
    }

    #[test]
    fn new_file_cannot_overwrite_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.rs");
        let mut doc = Document::new(&path).unwrap();
        fs::write(&path, "external").unwrap();
        assert!(doc.save().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "external");
    }

    #[test]
    fn rejects_binary_and_oversized_files_before_editing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("binary");
        fs::write(&path, b"abc\0xyz").unwrap();
        assert!(Document::open(&path).is_err());
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
        assert!(Document::open(&path).is_err());
    }

    #[test]
    fn undo_and_redo_restore_snapshots_and_clear_dirty_at_saved_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("undo.rs");
        fs::write(&path, "v1").unwrap();
        let mut doc = Document::open(&path).unwrap();
        let v0 = doc.version;
        assert!(!doc.can_undo());
        assert!(!doc.dirty);
        doc.set_text_with_undo("v2".into());
        assert!(doc.dirty);
        assert!(doc.version > v0);
        doc.set_text_with_undo("v3".into());
        assert!(doc.can_undo());
        assert!(doc.undo());
        assert_eq!(doc.text, "v2");
        assert!(doc.dirty);
        assert!(doc.undo());
        assert_eq!(doc.text, "v1");
        assert!(!doc.dirty);
        assert!(doc.can_redo());
        assert!(doc.redo());
        assert_eq!(doc.text, "v2");
        assert!(doc.dirty);
    }

    #[test]
    fn supports_512_undo_steps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("many.rs");
        fs::write(&path, "0").unwrap();
        let mut doc = Document::open(&path).unwrap();
        for i in 1..=512 {
            doc.set_text_with_undo(i.to_string());
        }
        for expected in (0..512).rev() {
            assert!(doc.undo());
            assert_eq!(doc.text, expected.to_string());
        }
        assert!(!doc.dirty);
        assert!(!doc.can_undo());
    }

    #[test]
    fn editing_operations_preserve_cursor_and_undo_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("edit.rs");
        fs::write(&path, "fn main() {").unwrap();
        let mut doc = Document::open(&path).unwrap();

        let c = doc.auto_indent_newline(11, 4);
        assert_eq!(doc.text, "fn main() {\n    ");
        assert_eq!(c, 16);
        assert!(doc.undo());
        assert!(!doc.dirty);

        doc.set_text_with_undo("fn main() {}".into());
        let c2 = doc.auto_indent_newline(11, 4);
        assert_eq!(doc.text, "fn main() {\n    \n}");
        assert_eq!(c2, 16);

        doc.set_text_with_undo("alpha\nbeta\ngamma".into());
        let (s, e) = doc.indent_lines(0, 10, 2, false);
        assert_eq!(doc.text, "  alpha\n  beta\ngamma");
        assert_eq!((s, e), (2, 14));
        let (s2, e2) = doc.indent_lines(s, e, 2, true);
        assert_eq!(doc.text, "alpha\nbeta\ngamma");
        assert_eq!((s2, e2), (0, 10));

        let (cs, ce) = doc.toggle_line_comment(0, 10, "rust");
        assert_eq!(doc.text, concat!("/", "/ alpha\n", "/", "/ beta\ngamma"));
        let _ = doc.toggle_line_comment(cs, ce, "rust");
        assert_eq!(doc.text, "alpha\nbeta\ngamma");

        let (ps, pe) = doc.toggle_line_comment(0, 4, "python");
        assert_eq!(doc.text, "# alpha\nbeta\ngamma");
        let _ = doc.toggle_line_comment(ps, pe, "python");
        assert_eq!(doc.text, "alpha\nbeta\ngamma");

        let (ss, se) = doc.toggle_line_comment(0, 4, "sql");
        assert_eq!(doc.text, "-- alpha\nbeta\ngamma");
        let _ = doc.toggle_line_comment(ss, se, "sql");
        assert_eq!(doc.text, "alpha\nbeta\ngamma");

        let (ws, we) = doc.toggle_line_comment(0, 4, "css");
        assert_eq!(doc.text, concat!("/", "* alpha *", "/\nbeta\ngamma"));
        let _ = doc.toggle_line_comment(ws, we, "css");
        assert_eq!(doc.text, "alpha\nbeta\ngamma");

        let (ms, me) = doc.move_lines(6, 10, true);
        assert_eq!(doc.text, "beta\nalpha\ngamma");
        assert_eq!((ms, me), (0, 4));
        let (ms2, me2) = doc.move_lines(ms, me, false);
        assert_eq!(doc.text, "alpha\nbeta\ngamma");
        assert_eq!((ms2, me2), (6, 10));

        let (ds, de) = doc.duplicate_lines(6, 10);
        assert_eq!(doc.text, "alpha\nbeta\nbeta\ngamma");
        assert_eq!((ds, de), (11, 15));

        let cur = doc.delete_lines(11, 15);
        assert_eq!(doc.text, "alpha\nbeta\ngamma");
        assert_eq!(cur, 11);

        let before_eol = doc.line_ending_label();
        let before_ver = doc.version;
        doc.toggle_line_ending();
        assert_ne!(doc.line_ending_label(), before_eol);
        assert!(doc.version > before_ver);
        assert!(doc.dirty);
    }

    #[test]
    fn test_multi_cursor_occurrences_and_edits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multi.rs");
        fs::write(&path, "let foo = 1;\nlet bar = foo + foo;").unwrap();
        let mut doc = Document::open(&path).unwrap();
        assert!(doc.multi_cursors.is_empty());

        let first = doc.add_cursor_next_occurrence(4, 4).unwrap();
        assert_eq!(first, (4, 7));
        assert!(doc.multi_cursors.is_empty());

        let second = doc.add_cursor_next_occurrence(first.0, first.1).unwrap();
        assert_eq!(second, (23, 26));
        assert_eq!(doc.multi_cursors, vec![(23, 26)]);

        let third = doc.add_cursor_next_occurrence(first.0, first.1).unwrap();
        assert_eq!(third, (29, 32));
        assert_eq!(doc.multi_cursors, vec![(23, 26), (29, 32)]);

        assert!(doc.add_cursor_next_occurrence(first.0, first.1).is_none());

        let (ps, pe) = doc.apply_multi_cursor_insert(first.0, first.1, "baz");
        assert_eq!(doc.text, "let baz = 1;\nlet bar = baz + baz;");
        assert_eq!((ps, pe), (7, 7));
        assert_eq!(doc.multi_cursors, vec![(26, 26), (32, 32)]);

        let (bs, be) = doc.apply_multi_cursor_backspace(ps, pe);
        assert_eq!(doc.text, "let ba = 1;\nlet bar = ba + ba;");
        assert_eq!((bs, be), (6, 6));
        assert_eq!(doc.multi_cursors, vec![(24, 24), (29, 29)]);

        assert!(doc.undo());
        assert_eq!(doc.text, "let baz = 1;\nlet bar = baz + baz;");

        doc.clear_secondary_cursors();
        assert!(doc.multi_cursors.is_empty());

        let (as_s, as_e) = doc.select_all_occurrences(4, 4);
        assert_eq!((as_s, as_e), (4, 7));
        assert_eq!(doc.multi_cursors, vec![(23, 26), (29, 32)]);
    }

    #[test]
    fn test_multi_cursor_vertical_and_line_ends() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vert.rs");
        fs::write(&path, "alpha\nbeta\ngamma").unwrap();
        let mut doc = Document::open(&path).unwrap();

        let p = doc.add_cursor_below(2);
        assert_eq!(p, 2);
        assert_eq!(doc.multi_cursors, vec![(8, 8)]);

        let p2 = doc.add_cursor_below(2);
        assert_eq!(p2, 2);
        assert_eq!(doc.multi_cursors, vec![(8, 8), (13, 13)]);

        doc.clear_secondary_cursors();
        let p3 = doc.add_cursor_above(13);
        assert_eq!(p3, 13);
        assert_eq!(doc.multi_cursors, vec![(8, 8)]);

        doc.clear_secondary_cursors();
        let end_p = doc.add_cursors_to_line_ends(1, 13);
        assert_eq!(end_p, 16);
        assert_eq!(doc.multi_cursors, vec![(5, 5), (10, 10)]);
    }

    #[test]
    fn test_code_folding_braces_and_indentation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fold.rs");
        fs::write(
            &path,
            "fn main() {\n    if true {\n        let x = 1;\n    }\n}",
        )
        .unwrap();
        let mut doc = Document::open(&path).unwrap();

        let regions = doc.compute_fold_regions();
        assert_eq!(regions, vec![(0, 4), (1, 3)]);

        assert!(doc.toggle_fold_at_line(1));
        assert!(doc.folded_start_lines.contains(&1));
        assert!(!doc.toggle_fold_at_line(1));
        assert!(!doc.folded_start_lines.contains(&1));
        assert!(!doc.toggle_fold_at_line(2));

        doc.fold_all();
        assert_eq!(doc.folded_start_lines.len(), 2);
        doc.unfold_all();
        assert!(doc.folded_start_lines.is_empty());

        let py_path = dir.path().join("fold.py");
        fs::write(&py_path, "def hello():\n    x = 1\n    return x\ny = 2").unwrap();
        let py_doc = Document::open(&py_path).unwrap();
        assert_eq!(py_doc.compute_fold_regions(), vec![(0, 2)]);
    }

    #[test]
    fn test_ghost_text_set_accept_and_dismiss() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ghost.rs");
        fs::write(&path, "let x = ").unwrap();
        let mut doc = Document::open(&path).unwrap();

        doc.set_ghost_text(8, "42;".into());
        assert_eq!(doc.ghost_text, Some((8, "42;".to_string())));

        doc.dismiss_ghost_text();
        assert!(doc.ghost_text.is_none());
        assert!(doc.accept_ghost_text().is_none());

        doc.set_ghost_text(8, "42;".into());
        let next_cur = doc.accept_ghost_text().unwrap();
        assert_eq!(next_cur, 11);
        assert_eq!(doc.text, "let x = 42;");
        assert!(doc.ghost_text.is_none());
        assert!(doc.undo());
        assert_eq!(doc.text, "let x = ");
    }

    #[test]
    fn test_inline_diff_hunks_and_bracket_matching() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hunk.rs");
        fs::write(&path, "line0\nold1\nold2\nline3\nold4").unwrap();
        let mut doc = Document::open(&path).unwrap();

        doc.inline_diff_hunks.push(InlineDiffHunk {
            start_line: 1,
            old_lines: vec!["old1".into(), "old2".into()],
            new_lines: vec!["new1".into()],
        });
        doc.inline_diff_hunks.push(InlineDiffHunk {
            start_line: 4,
            old_lines: vec!["old4".into()],
            new_lines: vec!["new4".into()],
        });

        assert!(doc.accept_inline_hunk(0));
        assert_eq!(doc.text, "line0\nnew1\nline3\nold4");
        assert_eq!(doc.inline_diff_hunks.len(), 1);
        assert_eq!(doc.inline_diff_hunks[0].start_line, 3);

        assert!(doc.reject_inline_hunk(0));
        assert!(doc.inline_diff_hunks.is_empty());
        assert_eq!(doc.text, "line0\nnew1\nline3\nold4");
        assert!(!doc.reject_inline_hunk(0));

        let code = "fn f(a: [i32; 2]) { return (a[0]); }";
        assert_eq!(find_matching_bracket(code, 4), Some((4, 16)));
        assert_eq!(find_matching_bracket(code, 16), Some((16, 4)));
        assert_eq!(find_matching_bracket(code, 18), Some((18, 35)));
        assert_eq!(find_matching_bracket(code, 35), Some((35, 18)));
        assert_eq!(find_matching_bracket(code, 0), None);
    }
}
