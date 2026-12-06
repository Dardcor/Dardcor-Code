/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffOperation {
    Equal(String),
    Insert(String),
    Delete(String),
}

pub type DiffOp = DiffOperation;

pub struct FastDiff;

impl FastDiff {
    pub fn line_diff(old_text: &str, new_text: &str) -> Vec<DiffOperation> {
        let old_lines: Vec<&str> = old_text.lines().collect();
        let new_lines: Vec<&str> = new_text.lines().collect();
        diff_slices(&old_lines, &new_lines)
            .into_iter()
            .map(|op| match op {
                DiffOperation::Equal(s) => DiffOperation::Equal(s.to_string()),
                DiffOperation::Insert(s) => DiffOperation::Insert(s.to_string()),
                DiffOperation::Delete(s) => DiffOperation::Delete(s.to_string()),
            })
            .collect()
    }

    pub fn inline_word_diff(old_line: &str, new_line: &str) -> Vec<DiffOp> {
        inline_word_diff(old_line, new_line)
    }
}

pub fn inline_word_diff(old_line: &str, new_line: &str) -> Vec<DiffOp> {
    if old_line.is_empty() && new_line.is_empty() {
        return Vec::new();
    }
    if old_line == new_line {
        return vec![DiffOp::Equal(old_line.to_string())];
    }
    let old_tokens = tokenize_inline(old_line);
    let new_tokens = tokenize_inline(new_line);
    let raw = diff_slices(&old_tokens, &new_tokens);
    coalesce_ops(raw)
}

fn tokenize_inline(line: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut iter = line.char_indices().peekable();
    while let Some((start, ch)) = iter.next() {
        let end = if ch.is_alphanumeric() || ch == '_' {
            let mut last_end = start + ch.len_utf8();
            while let Some(&(idx, next_ch)) = iter.peek() {
                if next_ch.is_alphanumeric() || next_ch == '_' {
                    last_end = idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            last_end
        } else if ch.is_whitespace() {
            let mut last_end = start + ch.len_utf8();
            while let Some(&(idx, next_ch)) = iter.peek() {
                if next_ch.is_whitespace() {
                    last_end = idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            last_end
        } else {
            start + ch.len_utf8()
        };
        tokens.push(&line[start..end]);
    }
    tokens
}

fn coalesce_ops(ops: Vec<DiffOp>) -> Vec<DiffOp> {
    let mut merged: Vec<DiffOp> = Vec::with_capacity(ops.len());
    for op in ops {
        match (merged.last_mut(), op) {
            (Some(DiffOp::Equal(prev)), DiffOp::Equal(cur)) => prev.push_str(&cur),
            (Some(DiffOp::Insert(prev)), DiffOp::Insert(cur)) => prev.push_str(&cur),
            (Some(DiffOp::Delete(prev)), DiffOp::Delete(cur)) => prev.push_str(&cur),
            (_, other) => merged.push(other),
        }
    }
    merged
}

fn diff_slices<'a>(old_items: &[&'a str], new_items: &[&'a str]) -> Vec<DiffOperation> {
    let old_len = old_items.len();
    let new_len = new_items.len();
    let mut prefix = 0;
    while prefix < old_len && prefix < new_len && old_items[prefix] == new_items[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < (old_len - prefix)
        && suffix < (new_len - prefix)
        && old_items[old_len - 1 - suffix] == new_items[new_len - 1 - suffix]
    {
        suffix += 1;
    }

    let mut out = Vec::with_capacity(old_len + new_len);
    for item in &old_items[..prefix] {
        out.push(DiffOperation::Equal((*item).to_string()));
    }

    let a = &old_items[prefix..old_len - suffix];
    let b = &new_items[prefix..new_len - suffix];
    if !a.is_empty() || !b.is_empty() {
        out.extend(myers_diff(a, b));
    }

    for item in &old_items[old_len - suffix..] {
        out.push(DiffOperation::Equal((*item).to_string()));
    }
    out
}

fn myers_diff<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<DiffOperation> {
    let n = a.len();
    let m = b.len();
    if n == 0 {
        return b
            .iter()
            .map(|s| DiffOperation::Insert((*s).to_string()))
            .collect();
    }
    if m == 0 {
        return a
            .iter()
            .map(|s| DiffOperation::Delete((*s).to_string()))
            .collect();
    }

    let max_d = (n + m).min(4096);
    let offset = max_d as isize;
    let mut v = vec![0isize; 2 * max_d + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();

    for d in 0..=max_d {
        trace.push(v.clone());
        let d_i = d as isize;
        let mut k = -d_i;
        while k <= d_i {
            let idx = (k + offset) as usize;
            let down = k == -d_i || (k != d_i && v[idx - 1] < v[idx + 1]);
            let mut x = if down { v[idx + 1] } else { v[idx - 1] + 1 };
            let mut y = x - k;

            while (x as usize) < n && (y as usize) < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;

            if x as usize >= n && y as usize >= m {
                return backtrack_myers(a, b, &trace, offset);
            }
            k += 2;
        }
    }

    let mut fallback = Vec::with_capacity(n + m);
    for item in a {
        fallback.push(DiffOperation::Delete((*item).to_string()));
    }
    for item in b {
        fallback.push(DiffOperation::Insert((*item).to_string()));
    }
    fallback
}

fn backtrack_myers<'a>(
    a: &[&'a str],
    b: &[&'a str],
    trace: &[Vec<isize>],
    offset: isize,
) -> Vec<DiffOperation> {
    let mut x = a.len() as isize;
    let mut y = b.len() as isize;
    let mut rev_ops = Vec::new();

    for (d, v) in trace.iter().enumerate().rev() {
        let d_i = d as isize;
        let k = x - y;
        let idx = (k + offset) as usize;
        let down = k == -d_i || (k != d_i && v[idx - 1] < v[idx + 1]);
        let prev_k = if down { k + 1 } else { k - 1 };
        let prev_x = v[(prev_k + offset) as usize];
        let prev_y = prev_x - prev_k;

        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            rev_ops.push(DiffOperation::Equal(a[x as usize].to_string()));
        }

        if d > 0 {
            if down {
                y -= 1;
                rev_ops.push(DiffOperation::Insert(b[y as usize].to_string()));
            } else {
                x -= 1;
                rev_ops.push(DiffOperation::Delete(a[x as usize].to_string()));
            }
        }
    }

    rev_ops.reverse();
    rev_ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_line_diff_single_insertion_does_not_desync() {
        let old_text = "alpha\nbeta\ngamma\ndelta";
        let new_text = "alpha\ninserted\nbeta\ngamma\ndelta";
        let ops = FastDiff::line_diff(old_text, new_text);
        assert_eq!(
            ops,
            vec![
                DiffOperation::Equal("alpha".to_string()),
                DiffOperation::Insert("inserted".to_string()),
                DiffOperation::Equal("beta".to_string()),
                DiffOperation::Equal("gamma".to_string()),
                DiffOperation::Equal("delta".to_string()),
            ]
        );
    }

    #[test]
    fn test_line_diff_single_deletion_does_not_desync() {
        let old_text = "alpha\nremoved\nbeta\ngamma\ndelta";
        let new_text = "alpha\nbeta\ngamma\ndelta";
        let ops = FastDiff::line_diff(old_text, new_text);
        assert_eq!(
            ops,
            vec![
                DiffOperation::Equal("alpha".to_string()),
                DiffOperation::Delete("removed".to_string()),
                DiffOperation::Equal("beta".to_string()),
                DiffOperation::Equal("gamma".to_string()),
                DiffOperation::Equal("delta".to_string()),
            ]
        );
    }

    #[test]
    fn test_line_diff_empty_and_identical() {
        assert_eq!(FastDiff::line_diff("", ""), Vec::<DiffOperation>::new());
        assert_eq!(
            FastDiff::line_diff("a\nb", "a\nb"),
            vec![
                DiffOperation::Equal("a".to_string()),
                DiffOperation::Equal("b".to_string()),
            ]
        );
        assert_eq!(
            FastDiff::line_diff("", "a\nb"),
            vec![
                DiffOperation::Insert("a".to_string()),
                DiffOperation::Insert("b".to_string()),
            ]
        );
        assert_eq!(
            FastDiff::line_diff("a\nb", ""),
            vec![
                DiffOperation::Delete("a".to_string()),
                DiffOperation::Delete("b".to_string()),
            ]
        );
    }

    #[test]
    fn test_inline_word_diff_basic_replacement() {
        let ops = inline_word_diff("let count = 10;", "let count = 42;");
        assert_eq!(
            ops,
            vec![
                DiffOp::Equal("let count = ".to_string()),
                DiffOp::Delete("10".to_string()),
                DiffOp::Insert("42".to_string()),
                DiffOp::Equal(";".to_string()),
            ]
        );
    }

    #[test]
    fn test_inline_word_diff_insertion_and_deletion() {
        let ins = inline_word_diff("foo bar baz", "foo qux bar baz");
        assert_eq!(
            ins,
            vec![
                DiffOp::Equal("foo ".to_string()),
                DiffOp::Insert("qux ".to_string()),
                DiffOp::Equal("bar baz".to_string()),
            ]
        );
        let del = inline_word_diff("foo bar baz", "foo baz");
        assert_eq!(
            del,
            vec![
                DiffOp::Equal("foo ".to_string()),
                DiffOp::Delete("bar ".to_string()),
                DiffOp::Equal("baz".to_string()),
            ]
        );
    }

    #[test]
    fn test_inline_word_diff_identical_and_empty() {
        assert_eq!(
            inline_word_diff("same line", "same line"),
            vec![DiffOp::Equal("same line".to_string())]
        );
        assert_eq!(inline_word_diff("", ""), Vec::<DiffOp>::new());
        assert_eq!(
            inline_word_diff("", "added"),
            vec![DiffOp::Insert("added".to_string())]
        );
        assert_eq!(
            inline_word_diff("removed", ""),
            vec![DiffOp::Delete("removed".to_string())]
        );
    }
}
