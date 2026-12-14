/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CodeChunk {
    pub file_path: String,
    pub chunk_index: usize,
    pub start_line: usize,
    pub end_line: usize,
    pub start_offset: usize,
    pub end_offset: usize,
    pub content: String,
    pub content_hash: String,
    pub language: Option<String>,
    pub token_estimate: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChunkingConfig {
    pub window_size_lines: usize,
    pub overlap_lines: usize,
    pub max_chars_per_chunk: usize,
}

impl Default for ChunkingConfig {
    fn default() -> Self {
        Self {
            window_size_lines: 50,
            overlap_lines: 10,
            max_chars_per_chunk: 4000,
        }
    }
}

#[derive(Debug, Default)]
pub struct WorkspaceChunkIndexer {
    config: ChunkingConfig,
    chunks: Vec<CodeChunk>,
    file_to_chunks: HashMap<String, Vec<usize>>,
    token_index: HashMap<String, Vec<usize>>,
}

impl WorkspaceChunkIndexer {
    pub fn new(config: ChunkingConfig) -> Self {
        Self {
            config,
            chunks: Vec::new(),
            file_to_chunks: HashMap::new(),
            token_index: HashMap::new(),
        }
    }

    pub fn with_defaults() -> Self {
        Self::new(ChunkingConfig::default())
    }

    pub fn chunk_source(file_path: &str, content: &str, config: &ChunkingConfig) -> Vec<CodeChunk> {
        if content.is_empty() {
            return Vec::new();
        }

        let mut line_ranges = Vec::new();
        let mut byte_idx = 0;

        for line in content.split_inclusive('\n') {
            let start = byte_idx;
            let end = byte_idx + line.len();
            line_ranges.push((start, end));
            byte_idx = end;
        }

        if line_ranges.is_empty() {
            return Vec::new();
        }

        let total_lines = line_ranges.len();
        let window_size = config.window_size_lines.max(1);
        let max_chars = config.max_chars_per_chunk;
        let overlap = config.overlap_lines.min(window_size.saturating_sub(1));
        let step = (window_size - overlap).max(1);

        let lang = Self::detect_language(file_path);
        let mut result = Vec::new();
        let mut line_idx = 0;
        let mut chunk_idx = 0;

        while line_idx < total_lines {
            let end_line_idx = (line_idx + window_size).min(total_lines);
            let start_line = line_idx + 1;
            let end_line = end_line_idx;

            let start_offset = line_ranges[line_idx].0;
            let end_offset = line_ranges[end_line_idx - 1].1;

            let mut chunk_slice = &content[start_offset..end_offset];
            let mut final_end_offset = end_offset;

            if chunk_slice.len() > max_chars && max_chars > 0 {
                let limit = max_chars;
                let mut valid_end = limit;
                while !content.is_char_boundary(start_offset + valid_end) && valid_end > 0 {
                    valid_end -= 1;
                }
                chunk_slice = &content[start_offset..start_offset + valid_end];
                final_end_offset = start_offset + valid_end;
            }

            let hash = Self::sha256_hex(chunk_slice.as_bytes());
            let words = chunk_slice.split_whitespace().count();
            let token_est = words.max(chunk_slice.len() / 4);

            result.push(CodeChunk {
                file_path: file_path.to_string(),
                chunk_index: chunk_idx,
                start_line,
                end_line,
                start_offset,
                end_offset: final_end_offset,
                content: chunk_slice.to_string(),
                content_hash: hash,
                language: lang.clone(),
                token_estimate: token_est,
            });

            chunk_idx += 1;
            if end_line_idx == total_lines {
                break;
            }
            if max_chars > 0 && final_end_offset < end_offset {
                let mut next_line = line_idx + 1;
                while next_line < end_line_idx && line_ranges[next_line].0 < final_end_offset {
                    next_line += 1;
                }
                line_idx = next_line.max(line_idx + 1);
            } else {
                line_idx += step;
            }
        }

        result
    }

    pub fn index_file(&mut self, file_path: &str, content: &str) -> Vec<CodeChunk> {
        self.remove_file(file_path);

        let new_chunks = Self::chunk_source(file_path, content, &self.config);
        let mut chunk_indices = Vec::new();

        for chunk in &new_chunks {
            let idx = self.chunks.len();
            chunk_indices.push(idx);

            let tokens = Self::tokenize(&chunk.content);
            let mut seen = HashSet::new();
            for tok in tokens {
                if seen.insert(tok.clone()) {
                    self.token_index.entry(tok).or_default().push(idx);
                }
            }

            self.chunks.push(chunk.clone());
        }

        self.file_to_chunks
            .insert(file_path.to_string(), chunk_indices);
        new_chunks
    }

    pub fn remove_file(&mut self, file_path: &str) {
        if let Some(indices) = self.file_to_chunks.remove(file_path) {
            let index_set: HashSet<usize> = indices.into_iter().collect();

            for postings in self.token_index.values_mut() {
                postings.retain(|idx| !index_set.contains(idx));
            }
        }
    }

    pub fn get_file_chunks(&self, file_path: &str) -> Vec<&CodeChunk> {
        if let Some(indices) = self.file_to_chunks.get(file_path) {
            indices.iter().filter_map(|&i| self.chunks.get(i)).collect()
        } else {
            Vec::new()
        }
    }

    pub fn get_chunk_at_line(&self, file_path: &str, line: usize) -> Option<&CodeChunk> {
        self.get_file_chunks(file_path)
            .into_iter()
            .find(|c| line >= c.start_line && line <= c.end_line)
    }

    pub fn search_chunks(&self, query: &str, limit: usize) -> Vec<&CodeChunk> {
        let q_tokens = Self::tokenize(query);
        if q_tokens.is_empty() || self.chunks.is_empty() {
            return Vec::new();
        }

        let mut scores: HashMap<usize, f64> = HashMap::new();

        for tok in &q_tokens {
            if let Some(postings) = self.token_index.get(tok) {
                let idf = ((self.chunks.len() as f64) / (postings.len() as f64 + 1.0)).ln() + 1.0;
                for &idx in postings {
                    *scores.entry(idx).or_insert(0.0) += idf;
                }
            }
        }

        let mut ranked: Vec<(usize, f64)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        ranked
            .into_iter()
            .take(limit)
            .filter_map(|(idx, _)| self.chunks.get(idx))
            .collect()
    }

    pub fn all_chunks(&self) -> &[CodeChunk] {
        &self.chunks
    }

    pub fn total_chunks(&self) -> usize {
        self.chunks.len()
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
        self.file_to_chunks.clear();
        self.token_index.clear();
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
        digest
            .as_ref()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect()
    }

    fn detect_language(file_path: &str) -> Option<String> {
        let p = Path::new(file_path);
        let ext = p.extension()?.to_str()?.to_lowercase();
        match ext.as_str() {
            "rs" => Some("rust".to_string()),
            "ts" => Some("typescript".to_string()),
            "tsx" => Some("typescriptreact".to_string()),
            "js" => Some("javascript".to_string()),
            "jsx" => Some("javascriptreact".to_string()),
            "json" => Some("json".to_string()),
            "toml" => Some("toml".to_string()),
            "yaml" | "yml" => Some("yaml".to_string()),
            "md" => Some("markdown".to_string()),
            "py" => Some("python".to_string()),
            "go" => Some("go".to_string()),
            "c" | "h" => Some("c".to_string()),
            "cpp" | "hpp" | "cc" => Some("cpp".to_string()),
            "html" => Some("html".to_string()),
            "css" => Some("css".to_string()),
            "sh" | "bash" => Some("shell".to_string()),
            "sql" => Some("sql".to_string()),
            _ => None,
        }
    }

    fn tokenize(text: &str) -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|s| s.len() >= 2)
            .map(|s| s.to_string())
            .collect()
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn chunk_offsets_remain_valid_when_multibyte_content_hits_char_limit() {
        let content = "ééé\nnext\n";
        let chunks = WorkspaceChunkIndexer::chunk_source(
            "test.rs",
            content,
            &ChunkingConfig {
                window_size_lines: 2,
                overlap_lines: 0,
                max_chars_per_chunk: 3,
            },
        );

        assert!(!chunks.is_empty());
        for chunk in chunks {
            assert!(content.is_char_boundary(chunk.start_offset));
            assert!(content.is_char_boundary(chunk.end_offset));
            assert!(chunk.end_offset > chunk.start_offset);
        }
    }
}
