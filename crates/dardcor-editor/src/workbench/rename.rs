use super::*;
use crate::language_server::{offset, position, WorkspaceTextEdit};
use std::collections::BTreeMap;

pub(super) struct PendingRename {
    source: PathBuf,
    versions: HashMap<PathBuf, u64>,
    symbol: String,
}

impl Workbench {
    pub(super) fn request_rename(&mut self, idx: usize, name: &str) -> Result<(), String> {
        let doc = &self.docs[idx];
        let server = self
            .language_server
            .as_mut()
            .ok_or("Rename requires a language server")?;
        let language = dardcor_extensions::language(&doc.path).map_or("plaintext", |l| l.id);
        server.sync_document(&doc.path, language, &doc.text)?;
        let pos = position(&doc.text, self.cursor);
        server.rename_symbol_request(
            &doc.path,
            pos["line"].as_u64().unwrap_or_default() as u32,
            pos["character"].as_u64().unwrap_or_default() as u32,
            name,
        )?;
        self.pending_rename = Some(PendingRename {
            source: doc.path.clone(),
            versions: self
                .docs
                .iter()
                .map(|d| (d.path.clone(), d.version))
                .collect(),
            symbol: self.rename_symbol_old.clone(),
        });
        self.status = "Requesting rename…".into();
        Ok(())
    }

    // Stage all documents before changing any buffer. Leave the files unsaved for review.
    pub(super) fn apply_rename(&mut self, edits: Vec<WorkspaceTextEdit>) -> Result<(), String> {
        let pending = self.pending_rename.take().ok_or("No pending rename")?;
        let mut grouped = BTreeMap::new();
        for edit in edits {
            let path = canonical_clean(&edit.path).map_err(|e| e.to_string())?;
            if !path.starts_with(&self.root) {
                return Err("Rename includes a file outside the workspace".into());
            }
            grouped.entry(path).or_insert_with(Vec::new).push(edit);
        }
        let mut staged = Vec::new();
        for (path, changes) in grouped {
            let idx = self.docs.iter().position(|d| d.path == path);
            let new_doc = if idx.is_none() {
                Some(Document::open(&path).map_err(|e| e.to_string())?)
            } else {
                None
            };
            let doc = idx
                .map(|i| &self.docs[i])
                .or(new_doc.as_ref())
                .ok_or("Missing document")?;
            if pending.versions.get(&path).copied() != idx.map(|_| doc.version)
                || (path != pending.source && doc.dirty)
            {
                return Err(format!(
                    "Resolve changes to {} before renaming",
                    path.display()
                ));
            }
            let mut ranges = Vec::new();
            for edit in changes {
                let byte = |line, character| {
                    offset(
                        &doc.text,
                        &serde_json::json!({ "line": line, "character": character }),
                    )
                    .ok_or("Invalid rename position")
                };
                let start = byte(edit.start_line, edit.start_character)?;
                let end = byte(edit.end_line, edit.end_character)?;
                if doc.text.get(start..end) != Some(pending.symbol.as_str()) {
                    return Err("Rename target changed or requires a complex edit".into());
                }
                ranges.push((start, end, edit.new_text));
            }
            ranges.sort_by_key(|range| range.0);
            let mut updated = String::with_capacity(doc.text.len());
            let mut cursor = 0;
            for (start, end, replacement) in ranges {
                if start < cursor {
                    return Err("Overlapping rename edits".into());
                }
                updated.push_str(&doc.text[cursor..start]);
                updated.push_str(&replacement);
                cursor = end;
            }
            updated.push_str(&doc.text[cursor..]);
            staged.push((idx, new_doc, updated));
        }
        let count = staged.len();
        for (idx, new_doc, updated) in staged {
            if let Some(i) = idx {
                self.docs[i].clear_secondary_cursors();
                self.docs[i].set_text_with_undo(updated);
            } else if let Some(mut doc) = new_doc {
                doc.set_text_with_undo(updated);
                self.docs.push(doc);
            }
        }
        if let Some(idx) = self.active_doc_index() {
            let doc = &self.docs[idx];
            let lang = dardcor_extensions::language(&doc.path).map_or("", |l| l.id);
            self.outline = scan_outline(&doc.text, lang);
        }
        self.status = format!("Renamed in {count} file(s). Review unsaved changes.");
        Ok(())
    }
}
