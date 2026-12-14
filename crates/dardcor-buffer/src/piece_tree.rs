/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferType {
    Original = 0,
    Add = 1,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub buffer: BufferType,
    pub start: usize,
    pub length: usize,
    pub line_feeds: usize,
}

pub struct PieceTree {
    original_buffer: String,
    add_buffer: String,
    pieces: Vec<Piece>,
}

impl PieceTree {
    pub fn new(initial_text: &str) -> Self {
        let line_feeds = initial_text.chars().filter(|&c| c == '\n').count();
        let piece = Piece {
            buffer: BufferType::Original,
            start: 0,
            length: initial_text.len(),
            line_feeds,
        };

        Self {
            original_buffer: initial_text.to_string(),
            add_buffer: String::new(),
            pieces: if initial_text.is_empty() {
                vec![]
            } else {
                vec![piece]
            },
        }
    }

    pub fn len(&self) -> usize {
        self.pieces.iter().map(|p| p.length).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn line_count(&self) -> usize {
        self.pieces.iter().map(|p| p.line_feeds).sum::<usize>() + 1
    }

    pub fn insert(&mut self, offset: usize, text: &str) {
        if text.is_empty() {
            return;
        }

        let line_feeds = text.chars().filter(|&c| c == '\n').count();
        let new_piece = Piece {
            buffer: BufferType::Add,
            start: self.add_buffer.len(),
            length: text.len(),
            line_feeds,
        };
        self.add_buffer.push_str(text);

        if self.pieces.is_empty() {
            self.pieces.push(new_piece);
            return;
        }

        let mut curr_offset = 0;
        let mut target_idx = self.pieces.len();
        let mut split_offset = 0;

        for (idx, piece) in self.pieces.iter().enumerate() {
            if curr_offset + piece.length >= offset {
                target_idx = idx;
                split_offset = offset - curr_offset;
                break;
            }
            curr_offset += piece.length;
        }

        if target_idx == self.pieces.len() {
            self.pieces.push(new_piece);
        } else if split_offset == 0 {
            self.pieces.insert(target_idx, new_piece);
        } else if split_offset == self.pieces[target_idx].length {
            self.pieces.insert(target_idx + 1, new_piece);
        } else {
            let left_piece = self.split_piece_left(&self.pieces[target_idx], split_offset);
            let right_piece = self.split_piece_right(&self.pieces[target_idx], split_offset);

            self.pieces.remove(target_idx);
            self.pieces.insert(target_idx, right_piece);
            self.pieces.insert(target_idx, new_piece);
            self.pieces.insert(target_idx, left_piece);
        }
    }

    pub fn delete(&mut self, offset: usize, length: usize) {
        if length == 0 || self.is_empty() {
            return;
        }

        let mut new_pieces = Vec::new();
        let mut curr_offset = 0;
        let delete_end = offset + length;

        for piece in &self.pieces {
            let piece_start = curr_offset;
            let piece_end = curr_offset + piece.length;

            if piece_end <= offset || piece_start >= delete_end {
                new_pieces.push(piece.clone());
            } else {
                if piece_start < offset {
                    let left_len = offset - piece_start;
                    new_pieces.push(self.split_piece_left(piece, left_len));
                }
                if piece_end > delete_end {
                    let right_len = piece_end - delete_end;
                    let skip_len = piece.length - right_len;
                    new_pieces.push(self.split_piece_right(piece, skip_len));
                }
            }

            curr_offset += piece.length;
        }

        self.pieces = new_pieces;
    }

    pub fn to_string_content(&self) -> String {
        let mut result = String::with_capacity(self.len());
        for piece in &self.pieces {
            let buf = match piece.buffer {
                BufferType::Original => &self.original_buffer,
                BufferType::Add => &self.add_buffer,
            };
            result.push_str(&buf[piece.start..piece.start + piece.length]);
        }
        result
    }

    fn split_piece_left(&self, piece: &Piece, split_offset: usize) -> Piece {
        let buf = match piece.buffer {
            BufferType::Original => &self.original_buffer,
            BufferType::Add => &self.add_buffer,
        };
        let slice = &buf[piece.start..piece.start + split_offset];
        let line_feeds = slice.chars().filter(|&c| c == '\n').count();

        Piece {
            buffer: piece.buffer,
            start: piece.start,
            length: split_offset,
            line_feeds,
        }
    }

    fn split_piece_right(&self, piece: &Piece, split_offset: usize) -> Piece {
        let buf = match piece.buffer {
            BufferType::Original => &self.original_buffer,
            BufferType::Add => &self.add_buffer,
        };
        let slice = &buf[piece.start + split_offset..piece.start + piece.length];
        let line_feeds = slice.chars().filter(|&c| c == '\n').count();

        Piece {
            buffer: piece.buffer,
            start: piece.start + split_offset,
            length: piece.length - split_offset,
            line_feeds,
        }
    }
}
