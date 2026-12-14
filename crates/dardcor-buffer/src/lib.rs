/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod diff;
pub mod encoding;
pub mod piece_tree;

pub use diff::{DiffOperation, FastDiff};
pub use encoding::{
    convert_line_endings, decode, detect_encoding, detect_line_ending, encode, load_with_limits,
    DecodedText, Encoding, LineEnding, LoadLimits, LoadedText,
};
pub use piece_tree::{BufferType, Piece, PieceTree};

pub fn version() -> &'static str {
    "1.0.1"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version() {
        assert_eq!(version(), "1.0.1");
    }

    #[test]
    fn test_piece_tree_create_and_read() {
        let text = "Hello world\nThis is Dardcor Code v1.0.1";
        let tree = PieceTree::new(text);
        assert_eq!(tree.len(), text.len());
        assert_eq!(tree.line_count(), 2);
        assert_eq!(tree.to_string_content(), text);
    }

    #[test]
    fn test_piece_tree_insert() {
        let mut tree = PieceTree::new("Hello world");
        tree.insert(5, " beautiful");
        assert_eq!(tree.to_string_content(), "Hello beautiful world");
        assert_eq!(tree.len(), 21);
    }

    #[test]
    fn test_piece_tree_delete() {
        let mut tree = PieceTree::new("Hello beautiful world");
        tree.delete(5, 10);
        assert_eq!(tree.to_string_content(), "Hello world");
    }

    #[test]
    fn test_piece_tree_multiline() {
        let mut tree = PieceTree::new("line 1\nline 3\n");
        assert_eq!(tree.line_count(), 3);
        tree.insert(7, "line 2\n");
        assert_eq!(tree.to_string_content(), "line 1\nline 2\nline 3\n");
        assert_eq!(tree.line_count(), 4);
    }

    #[test]
    fn test_fast_diff() {
        let old_text = "line 1\nline 2\nline 3";
        let new_text = "line 1\nline 2 modified\nline 3";
        let diffs = FastDiff::line_diff(old_text, new_text);
        assert_eq!(diffs.len(), 4);
        assert_eq!(diffs[0], DiffOperation::Equal("line 1".to_string()));
        assert_eq!(diffs[1], DiffOperation::Delete("line 2".to_string()));
        assert_eq!(
            diffs[2],
            DiffOperation::Insert("line 2 modified".to_string())
        );
        assert_eq!(diffs[3], DiffOperation::Equal("line 3".to_string()));
    }
}
