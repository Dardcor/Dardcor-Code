/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartEditOptions {
    pub max_levenshtein_threshold: u8,
    pub allow_multiple: bool,
    pub strict_boundaries: bool,
}

impl Default for SmartEditOptions {
    fn default() -> Self {
        Self {
            max_levenshtein_threshold: 65,
            allow_multiple: false,
            strict_boundaries: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartEditResult {
    pub success: bool,
    pub new_content: String,
    pub layer_matched: u8,
    pub replacements_count: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum SmartEditError {
    #[error("Target text not found across all 9 fuzzy matching layers")]
    NotFound,
    #[error("Safety violation: {0}")]
    SafetyViolation(String),
}

pub struct SmartEditor;

impl SmartEditor {
    pub fn replace(
        original: &str,
        target: &str,
        replacement: &str,
        options: &SmartEditOptions,
    ) -> Result<SmartEditResult, SmartEditError> {
        if target.is_empty() {
            return Err(SmartEditError::SafetyViolation(
                "Target cannot be empty".to_string(),
            ));
        }

        if let Some(res) = Self::layer1_exact(original, target, replacement, options) {
            return Ok(res);
        }

        if let Some(res) = Self::layer2_line_trimmed(original, target, replacement) {
            return Ok(res);
        }

        if let Some(res) = Self::layer3_whitespace_normalized(original, target, replacement) {
            return Ok(res);
        }

        if let Some(res) = Self::layer4_indentation_flexible(original, target, replacement) {
            return Ok(res);
        }

        if let Some(res) = Self::layer5_escape_normalized(original, target, replacement) {
            return Ok(res);
        }

        if let Some(res) = Self::layer6_boundary_trimmed(original, target, replacement) {
            return Ok(res);
        }

        if let Some(res) = Self::layer7_context_aware(original, target, replacement) {
            return Ok(res);
        }

        if let Some(res) = Self::layer8_block_anchor_levenshtein(
            original,
            target,
            replacement,
            options.max_levenshtein_threshold,
        ) {
            return Ok(res);
        }

        if let Some(res) = Self::layer9_multi_occurrence(original, target, replacement, options) {
            return Ok(res);
        }

        Err(SmartEditError::NotFound)
    }

    fn layer1_exact(
        original: &str,
        target: &str,
        replacement: &str,
        options: &SmartEditOptions,
    ) -> Option<SmartEditResult> {
        if !original.contains(target) {
            return None;
        }

        let count = original.matches(target).count();
        if count == 1 || options.allow_multiple {
            let new_content = original.replace(target, replacement);
            return Some(SmartEditResult {
                success: true,
                new_content,
                layer_matched: 1,
                replacements_count: count,
            });
        }
        None
    }

    fn layer2_line_trimmed(
        original: &str,
        target: &str,
        replacement: &str,
    ) -> Option<SmartEditResult> {
        let orig_lines: Vec<&str> = original.lines().collect();
        let target_lines: Vec<&str> = target.lines().collect();

        if target_lines.is_empty() || orig_lines.len() < target_lines.len() {
            return None;
        }

        let target_trimmed: Vec<&str> = target_lines.iter().map(|l| l.trim()).collect();
        let get_indent = |s: &str| -> usize { s.chars().take_while(|c| c.is_whitespace()).count() };

        for i in 0..=(orig_lines.len() - target_lines.len()) {
            if get_indent(orig_lines[i]) != get_indent(target_lines[0]) {
                continue;
            }

            let mut matches = true;
            for j in 0..target_lines.len() {
                if orig_lines[i + j].trim() != target_trimmed[j] {
                    matches = false;
                    break;
                }
            }

            if matches {
                let mut reconstructed = Vec::new();
                for l in &orig_lines[..i] {
                    reconstructed.push((*l).to_string());
                }
                for r_line in replacement.lines() {
                    reconstructed.push(r_line.to_string());
                }
                for l in &orig_lines[i + target_lines.len()..] {
                    reconstructed.push((*l).to_string());
                }

                let has_trailing_newline = original.ends_with('\n');
                let mut res = reconstructed.join("\n");
                if has_trailing_newline && !res.ends_with('\n') {
                    res.push('\n');
                }

                return Some(SmartEditResult {
                    success: true,
                    new_content: res,
                    layer_matched: 2,
                    replacements_count: 1,
                });
            }
        }
        None
    }

    fn layer3_whitespace_normalized(
        original: &str,
        target: &str,
        replacement: &str,
    ) -> Option<SmartEditResult> {
        let normalize = |s: &str| -> String {
            s.lines()
                .map(|line| {
                    let indent_len = line.chars().take_while(|c| c.is_whitespace()).count();
                    let indent = &line[..indent_len];
                    let rest = &line[indent_len..];
                    let normalized_rest = rest.split_whitespace().collect::<Vec<&str>>().join(" ");
                    format!("{}{}", indent, normalized_rest)
                })
                .collect::<Vec<String>>()
                .join("\n")
        };

        let norm_target = normalize(target);
        if norm_target.is_empty() {
            return None;
        }

        let orig_lines: Vec<&str> = original.lines().collect();
        let target_line_count = target.lines().count().max(1);

        if orig_lines.len() < target_line_count {
            return None;
        }

        for i in 0..=(orig_lines.len() - target_line_count) {
            let candidate = orig_lines[i..i + target_line_count].join("\n");
            let norm_cand = normalize(&candidate);
            if norm_cand == norm_target && (candidate != norm_cand || target != norm_target) {
                let mut reconstructed = Vec::new();
                for l in &orig_lines[..i] {
                    reconstructed.push((*l).to_string());
                }
                for r_line in replacement.lines() {
                    reconstructed.push(r_line.to_string());
                }
                for l in &orig_lines[i + target_line_count..] {
                    reconstructed.push((*l).to_string());
                }

                let has_trailing_newline = original.ends_with('\n');
                let mut res = reconstructed.join("\n");
                if has_trailing_newline && !res.ends_with('\n') {
                    res.push('\n');
                }

                return Some(SmartEditResult {
                    success: true,
                    new_content: res,
                    layer_matched: 3,
                    replacements_count: 1,
                });
            }
        }
        None
    }

    fn layer4_indentation_flexible(
        original: &str,
        target: &str,
        replacement: &str,
    ) -> Option<SmartEditResult> {
        let strip_common_indent = |text: &str| -> (usize, Vec<String>) {
            let lines: Vec<&str> = text.lines().collect();
            let mut min_indent = usize::MAX;
            for l in &lines {
                if !l.trim().is_empty() {
                    let indent = l.chars().take_while(|c| c.is_whitespace()).count();
                    if indent < min_indent {
                        min_indent = indent;
                    }
                }
            }
            if min_indent == usize::MAX {
                min_indent = 0;
            }
            let stripped = lines
                .iter()
                .map(|l| {
                    if l.len() >= min_indent {
                        l[min_indent..].to_string()
                    } else {
                        l.trim().to_string()
                    }
                })
                .collect();
            (min_indent, stripped)
        };

        let (_, target_stripped) = strip_common_indent(target);
        if target_stripped.is_empty() {
            return None;
        }

        let orig_lines: Vec<&str> = original.lines().collect();
        let target_len = target_stripped.len();

        if orig_lines.len() < target_len {
            return None;
        }

        for i in 0..=(orig_lines.len() - target_len) {
            let slice = &orig_lines[i..i + target_len];
            let (slice_indent, slice_stripped) = strip_common_indent(&slice.join("\n"));

            if slice_stripped == target_stripped {
                let indent_prefix = " ".repeat(slice_indent);
                let mut reconstructed = Vec::new();
                for l in &orig_lines[..i] {
                    reconstructed.push((*l).to_string());
                }
                for r_line in replacement.lines() {
                    if r_line.trim().is_empty() {
                        reconstructed.push(String::new());
                    } else {
                        reconstructed.push(format!("{}{}", indent_prefix, r_line));
                    }
                }
                for l in &orig_lines[i + target_len..] {
                    reconstructed.push((*l).to_string());
                }

                let has_trailing_newline = original.ends_with('\n');
                let mut res = reconstructed.join("\n");
                if has_trailing_newline && !res.ends_with('\n') {
                    res.push('\n');
                }

                return Some(SmartEditResult {
                    success: true,
                    new_content: res,
                    layer_matched: 4,
                    replacements_count: 1,
                });
            }
        }
        None
    }

    fn layer5_escape_normalized(
        original: &str,
        target: &str,
        replacement: &str,
    ) -> Option<SmartEditResult> {
        let unescape = |s: &str| -> String {
            s.replace("\\n", "\n")
                .replace("\\t", "\t")
                .replace("\\\"", "\"")
                .replace("\\\'", "\'")
                .replace("\\\\", "\\")
        };

        let unescaped_target = unescape(target);
        if unescaped_target == target {
            return None;
        }

        if original.contains(&unescaped_target) {
            let new_content = original.replacen(&unescaped_target, replacement, 1);
            return Some(SmartEditResult {
                success: true,
                new_content,
                layer_matched: 5,
                replacements_count: 1,
            });
        }
        None
    }

    fn layer6_boundary_trimmed(
        original: &str,
        target: &str,
        replacement: &str,
    ) -> Option<SmartEditResult> {
        let trimmed_target = target.trim();
        if trimmed_target == target || trimmed_target.is_empty() {
            return None;
        }

        if original.contains(trimmed_target) {
            let count = original.matches(trimmed_target).count();
            if count == 1 {
                let new_content = original.replacen(trimmed_target, replacement, 1);
                return Some(SmartEditResult {
                    success: true,
                    new_content,
                    layer_matched: 6,
                    replacements_count: 1,
                });
            }
        }
        None
    }

    fn layer7_context_aware(
        original: &str,
        target: &str,
        replacement: &str,
    ) -> Option<SmartEditResult> {
        let target_lines: Vec<&str> = target.lines().collect();
        if target_lines.len() < 3 {
            return None;
        }

        let first = target_lines.first()?.trim();
        let last = target_lines.last()?.trim();

        if first.is_empty() || last.is_empty() {
            return None;
        }

        let orig_lines: Vec<&str> = original.lines().collect();
        for i in 0..orig_lines.len() {
            if orig_lines[i].trim() == first {
                for j in (i + 1)..orig_lines.len() {
                    if orig_lines[j].trim() == last && (j - i + 1) == target_lines.len() {
                        let mut reconstructed = Vec::new();
                        for l in &orig_lines[..i] {
                            reconstructed.push((*l).to_string());
                        }
                        for r_line in replacement.lines() {
                            reconstructed.push(r_line.to_string());
                        }
                        for l in &orig_lines[j + 1..] {
                            reconstructed.push((*l).to_string());
                        }

                        let has_trailing_newline = original.ends_with('\n');
                        let mut res = reconstructed.join("\n");
                        if has_trailing_newline && !res.ends_with('\n') {
                            res.push('\n');
                        }

                        return Some(SmartEditResult {
                            success: true,
                            new_content: res,
                            layer_matched: 7,
                            replacements_count: 1,
                        });
                    }
                }
            }
        }
        None
    }

    fn layer8_block_anchor_levenshtein(
        original: &str,
        target: &str,
        replacement: &str,
        threshold_pct: u8,
    ) -> Option<SmartEditResult> {
        let orig_lines: Vec<&str> = original.lines().collect();
        let target_lines: Vec<&str> = target.lines().collect();

        if target_lines.is_empty() || orig_lines.len() < target_lines.len() {
            return None;
        }

        let target_block = target_lines.join("\n");
        let threshold = (threshold_pct as f64) / 100.0;
        let mut best_sim = 0.0;
        let mut best_range: Option<(usize, usize)> = None;

        let window = target_lines.len();

        for i in 0..=(orig_lines.len() - window) {
            let candidate = orig_lines[i..i + window].join("\n");
            let sim = strsim::normalized_levenshtein(&candidate, &target_block);
            if sim >= threshold && sim > best_sim {
                best_sim = sim;
                best_range = Some((i, i + window));
            }
        }

        if let Some((start, end)) = best_range {
            let mut reconstructed = Vec::new();
            for l in &orig_lines[..start] {
                reconstructed.push((*l).to_string());
            }
            for r_line in replacement.lines() {
                reconstructed.push(r_line.to_string());
            }
            for l in &orig_lines[end..] {
                reconstructed.push((*l).to_string());
            }

            let has_trailing_newline = original.ends_with('\n');
            let mut res = reconstructed.join("\n");
            if has_trailing_newline && !res.ends_with('\n') {
                res.push('\n');
            }

            return Some(SmartEditResult {
                success: true,
                new_content: res,
                layer_matched: 8,
                replacements_count: 1,
            });
        }
        None
    }

    fn layer9_multi_occurrence(
        original: &str,
        target: &str,
        replacement: &str,
        options: &SmartEditOptions,
    ) -> Option<SmartEditResult> {
        let count = original.matches(target).count();
        if count > 1 && !options.allow_multiple {
            let first_replaced = original.replacen(target, replacement, 1);
            return Some(SmartEditResult {
                success: true,
                new_content: first_replaced,
                layer_matched: 9,
                replacements_count: 1,
            });
        }
        None
    }

    pub fn heal_failed_edit(
        original: &str,
        failed_target: &str,
        replacement: &str,
    ) -> Option<SmartEditResult> {
        let orig_lines: Vec<&str> = original.lines().collect();
        let target_lines: Vec<&str> = failed_target
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect();

        if orig_lines.is_empty() || target_lines.is_empty() || orig_lines.len() < target_lines.len()
        {
            return None;
        }

        let min_win = target_lines.len().saturating_sub(1).max(1);
        let max_win = (target_lines.len() + 1).min(orig_lines.len());

        let mut best_score = 0.0f64;
        let mut best_range: Option<(usize, usize)> = None;

        for win in min_win..=max_win {
            if orig_lines.len() < win {
                continue;
            }
            for start in 0..=(orig_lines.len() - win) {
                let slice = &orig_lines[start..start + win];
                let mut total_sim = 0.0f64;
                for t_line in &target_lines {
                    let best_line_sim = slice
                        .iter()
                        .map(|o| strsim::normalized_levenshtein(o.trim(), t_line))
                        .fold(0.0f64, f64::max);
                    total_sim += best_line_sim;
                }
                let avg_sim = total_sim / (target_lines.len() as f64);
                if avg_sim > best_score {
                    best_score = avg_sim;
                    best_range = Some((start, start + win));
                }
            }
        }

        if best_score < 0.55 {
            return None;
        }

        if let Some((start, end)) = best_range {
            let mut reconstructed = Vec::new();
            for l in &orig_lines[..start] {
                reconstructed.push((*l).to_string());
            }
            for r_line in replacement.lines() {
                reconstructed.push(r_line.to_string());
            }
            for l in &orig_lines[end..] {
                reconstructed.push((*l).to_string());
            }

            let has_trailing_newline = original.ends_with('\n');
            let mut res = reconstructed.join("\n");
            if has_trailing_newline && !res.ends_with('\n') {
                res.push('\n');
            }

            return Some(SmartEditResult {
                success: true,
                new_content: res,
                layer_matched: 10,
                replacements_count: 1,
            });
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_heal_failed_edit_recovers_fuzzy_line_similarity() {
        let original = "fn compute_total(items: &[i32]) -> i32 {\n    let mut sum = 0;\n    for item in items {\n        sum += item;\n    }\n    sum\n}\n";
        let drifted_target = "fn compute_total(list: &[i64]) -> i64 {\n    let mut accumulator = 0;\n    accumulator += list.iter().sum::<i64>();\n    return accumulator;\n}";
        let replacement = "fn compute_total(items: &[i32]) -> i32 {\n    items.iter().sum()\n}";

        let strict = SmartEditor::replace(
            original,
            drifted_target,
            replacement,
            &SmartEditOptions::default(),
        );
        assert!(strict.is_err());

        let healed = SmartEditor::heal_failed_edit(original, drifted_target, replacement).unwrap();
        assert!(healed.success);
        assert!(healed.new_content.contains("items.iter().sum()"));
    }

    #[test]
    fn test_heal_failed_edit_rejects_unrelated_text() {
        let original = "fn alpha() {\n    println!(\"alpha\");\n}\n";
        let unrelated = "struct CompletelyDifferent {\n    x: f64,\n    y: f64,\n}";
        assert!(SmartEditor::heal_failed_edit(original, unrelated, "replacement").is_none());
    }
}
