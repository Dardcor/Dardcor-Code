/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchChunk {
    pub file_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub chunk: SearchChunk,
    pub score: f64,
}

#[derive(Debug, Default)]
pub struct WorkspaceIndex {
    chunks: Vec<SearchChunk>,
    inverted_index: HashMap<String, Vec<usize>>,
    doc_lengths: Vec<usize>,
    avg_doc_length: f64,
}

impl WorkspaceIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn index_file(&mut self, file_path: &str, content: &str) {
        let lines: Vec<&str> = content.split('\n').collect();
        if lines.is_empty() {
            return;
        }

        let chunk_size = 40;
        let overlap = 10;
        let mut i = 0;

        while i < lines.len() {
            let end = (i + chunk_size).min(lines.len());
            let chunk_lines = &lines[i..end];
            let mut chunk_text = chunk_lines.join("\n");
            if end == lines.len() && content.ends_with('\n') && !chunk_text.ends_with('\n') {
                chunk_text.push('\n');
            }
            let chunk = SearchChunk {
                file_path: file_path.to_string(),
                start_line: i + 1,
                end_line: end,
                text: chunk_text,
            };
            self.add_chunk(chunk);
            if end == lines.len() {
                break;
            }
            i += chunk_size - overlap;
        }
    }

    pub fn add_chunk(&mut self, chunk: SearchChunk) {
        let chunk_idx = self.chunks.len();
        let tokens = Self::tokenize(&chunk.text);
        let len = tokens.len();

        let mut seen = HashSet::new();
        for tok in tokens {
            if seen.insert(tok.clone()) {
                self.inverted_index.entry(tok).or_default().push(chunk_idx);
            }
        }

        self.doc_lengths.push(len);
        self.chunks.push(chunk);

        let total_len: usize = self
            .doc_lengths
            .iter()
            .fold(0usize, |total, length| total.saturating_add(*length));
        self.avg_doc_length = if !self.doc_lengths.is_empty() {
            total_len as f64 / self.doc_lengths.len() as f64
        } else {
            0.0
        };
    }

    pub fn search(&self, query: &str, top_k: usize) -> Vec<SearchResult> {
        let query_tokens = Self::tokenize(query);
        if query_tokens.is_empty() || self.chunks.is_empty() {
            return Vec::new();
        }

        let total_docs = self.chunks.len() as f64;
        let k1 = 1.2;
        let b = 0.75;

        let mut scores: HashMap<usize, f64> = HashMap::new();

        for q_tok in &query_tokens {
            if let Some(postings) = self.inverted_index.get(q_tok) {
                let n_q = postings.len() as f64;
                let idf = ((total_docs - n_q + 0.5) / (n_q + 0.5) + 1.0).ln();

                for &doc_idx in postings {
                    let doc_tokens = Self::tokenize(&self.chunks[doc_idx].text);
                    let tf = doc_tokens.iter().filter(|&t| t == q_tok).count() as f64;
                    let doc_len = self.doc_lengths[doc_idx] as f64;

                    let tf_norm = tf * (k1 + 1.0)
                        / (tf + k1 * (1.0 - b + b * (doc_len / self.avg_doc_length.max(1.0))));
                    let term_score = idf * tf_norm;

                    *scores.entry(doc_idx).or_insert(0.0) += term_score;
                }
            }
        }

        let mut results: Vec<SearchResult> = scores
            .into_iter()
            .map(|(idx, score)| SearchResult {
                chunk: self.chunks[idx].clone(),
                score,
            })
            .collect();

        results.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        results.truncate(top_k);
        results
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    fn tokenize(text: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        for word in text.split(|c: char| !c.is_alphanumeric()) {
            if !word.is_empty() {
                tokens.push(word.to_lowercase());
            }
        }
        tokens
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;

    #[test]
    fn indexing_preserves_final_empty_line_as_reference_lines_split() {
        let mut index = WorkspaceIndex::new();
        index.index_file("trailing.rs", "fn main() {}\n");

        assert_eq!(index.chunk_count(), 1);
        assert_eq!(index.search("main", 1)[0].chunk.text, "fn main() {}\n");
    }
}
