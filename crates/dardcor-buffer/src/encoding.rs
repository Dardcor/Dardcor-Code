/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use serde::{Deserialize, Serialize};

/// Text encodings the editor can round-trip without data loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 with BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    Lf,
    Crlf,
    Cr,
}

impl LineEnding {
    pub fn sequence(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::Crlf => "CRLF",
            LineEnding::Cr => "CR",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedText {
    pub text: String,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
    /// True when the source mixed line endings; the dominant one is stored above.
    pub mixed_line_endings: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadLimits {
    pub max_bytes: usize,
    pub max_lines: usize,
}

impl Default for LoadLimits {
    fn default() -> Self {
        Self {
            max_bytes: 64 * 1024 * 1024,
            max_lines: usize::MAX,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedText {
    pub decoded: DecodedText,
    /// True when the file was cut off because a limit was hit.
    pub truncated: bool,
}

const UTF8_BOM: [u8; 3] = [0xEF, 0xBB, 0xBF];
const UTF16LE_BOM: [u8; 2] = [0xFF, 0xFE];
const UTF16BE_BOM: [u8; 2] = [0xFE, 0xFF];

pub fn detect_encoding(bytes: &[u8]) -> Encoding {
    if bytes.starts_with(&UTF8_BOM) {
        Encoding::Utf8Bom
    } else if bytes.starts_with(&UTF16LE_BOM) {
        Encoding::Utf16Le
    } else if bytes.starts_with(&UTF16BE_BOM) {
        Encoding::Utf16Be
    } else {
        Encoding::Utf8
    }
}

/// Counts CRLF, lone LF and lone CR occurrences.
pub fn detect_line_ending(text: &str) -> (LineEnding, bool) {
    let bytes = text.as_bytes();
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let mut cr = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                if bytes.get(index + 1) == Some(&b'\n') {
                    crlf += 1;
                    index += 1;
                } else {
                    cr += 1;
                }
            }
            b'\n' => lf += 1,
            _ => {}
        }
        index += 1;
    }
    let total = crlf + lf + cr;
    let dominant = if total == 0 {
        LineEnding::Lf
    } else if crlf >= lf && crlf >= cr {
        LineEnding::Crlf
    } else if lf >= cr {
        LineEnding::Lf
    } else {
        LineEnding::Cr
    };
    (
        dominant,
        total > 0 && [crlf, lf, cr].iter().filter(|&&n| n > 0).count() > 1,
    )
}

pub fn decode(bytes: &[u8]) -> Result<DecodedText, String> {
    let encoding = detect_encoding(bytes);
    let text = match encoding {
        Encoding::Utf8 => decode_utf8(bytes)?,
        Encoding::Utf8Bom => decode_utf8(&bytes[UTF8_BOM.len()..])?,
        Encoding::Utf16Le => return decode_utf16_text(&bytes[UTF16LE_BOM.len()..], true, encoding),
        Encoding::Utf16Be => {
            return decode_utf16_text(&bytes[UTF16BE_BOM.len()..], false, encoding)
        }
    };
    let (line_ending, mixed_line_endings) = detect_line_ending(&text);
    Ok(DecodedText {
        text,
        encoding,
        line_ending,
        mixed_line_endings,
    })
}

fn decode_utf16_text(
    bytes: &[u8],
    little_endian: bool,
    encoding: Encoding,
) -> Result<DecodedText, String> {
    let (text, _) = decode_utf16(bytes, little_endian)?;
    let (line_ending, mixed_line_endings) = detect_line_ending(&text);
    Ok(DecodedText {
        text,
        encoding,
        line_ending,
        mixed_line_endings,
    })
}

fn decode_utf8(bytes: &[u8]) -> Result<String, String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.to_string()),
        Err(error) => {
            let valid_up_to = error.valid_up_to();
            Err(format!("File is not valid UTF-8 at byte offset {valid_up_to}"))
        }
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<(String, bool), String> {
    if !bytes.len().is_multiple_of(2) {
        return Err("UTF-16 file has an odd number of bytes".into());
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes(*pair)
            } else {
                u16::from_be_bytes(*pair)
            }
        })
        .collect();
    let text = String::from_utf16(&units)
        .map_err(|_| "UTF-16 file contains an invalid surrogate pair".to_string())?;
    let (_, mixed) = detect_line_ending(&text);
    Ok((text, mixed))
}

pub fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => {
            let mut bytes = UTF8_BOM.to_vec();
            bytes.extend_from_slice(text.as_bytes());
            bytes
        }
        Encoding::Utf16Le => {
            let mut bytes = UTF16LE_BOM.to_vec();
            for unit in text.encode_utf16() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            bytes
        }
        Encoding::Utf16Be => {
            let mut bytes = UTF16BE_BOM.to_vec();
            for unit in text.encode_utf16() {
                bytes.extend_from_slice(&unit.to_be_bytes());
            }
            bytes
        }
    }
}

/// Rewrites every line terminator to the requested style.
pub fn convert_line_endings(text: &str, target: LineEnding) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str(target.sequence());
            }
            '\n' => out.push_str(target.sequence()),
            _ => out.push(ch),
        }
    }
    out
}

/// Decodes a byte buffer while enforcing byte and line limits, reporting truncation.
pub fn load_with_limits(bytes: &[u8], limits: LoadLimits) -> Result<LoadedText, String> {
    let mut truncated = false;
    let mut slice = bytes;
    if slice.len() > limits.max_bytes {
        slice = &slice[..limits.max_bytes];
        truncated = true;
    }
    let encoding = detect_encoding(slice);
    // Avoid cutting a multi-byte code unit in half when the limit is not a BOM boundary.
    if truncated {
        let mut end = slice.len();
        while end > 0 && std::str::from_utf8(&slice[..end]).is_err() {
            end -= 1;
        }
        if end > 0 {
            slice = &slice[..end];
        }
    }
    let mut decoded = decode(slice)?;
    if limits.max_lines != usize::MAX {
        let mut count = 0usize;
        let mut cut = None;
        for (index, ch) in decoded.text.char_indices() {
            if ch == '\n' {
                count += 1;
                if count >= limits.max_lines {
                    cut = Some(index);
                    break;
                }
            }
        }
        if let Some(index) = cut {
            decoded.text.truncate(index);
            truncated = true;
        }
    }
    if encoding != detect_encoding(bytes) {
        decoded.encoding = encoding;
    }
    Ok(LoadedText { decoded, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_encoding() {
        let text = "héllo\r\nwörld\n";
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf8Bom,
            Encoding::Utf16Le,
            Encoding::Utf16Be,
        ] {
            let bytes = encode(text, encoding);
            let decoded = decode(&bytes).unwrap();
            assert_eq!(decoded.text, text, "{encoding:?}");
            assert_eq!(decoded.encoding, encoding);
        }
    }

    #[test]
    fn detects_dominant_line_ending_and_mixed_input() {
        assert_eq!(detect_line_ending("a\nb\n").0, LineEnding::Lf);
        assert_eq!(detect_line_ending("a\r\nb\r\n").0, LineEnding::Crlf);
        assert_eq!(detect_line_ending("a\rb\r").0, LineEnding::Cr);
        let (ending, mixed) = detect_line_ending("a\r\nb\nc\r\n");
        assert_eq!(ending, LineEnding::Crlf);
        assert!(mixed);
        assert!(!detect_line_ending("plain").1);
    }

    #[test]
    fn converts_line_endings_idempotently() {
        assert_eq!(
            convert_line_endings("a\r\nb\nc\rd", LineEnding::Lf),
            "a\nb\nc\nd"
        );
        assert_eq!(convert_line_endings("a\nb", LineEnding::Crlf), "a\r\nb");
        assert_eq!(convert_line_endings("a\r\nb", LineEnding::Crlf), "a\r\nb");
        assert_eq!(convert_line_endings("a\nb", LineEnding::Cr), "a\rb");
    }

    #[test]
    fn rejects_invalid_utf8_and_odd_utf16() {
        assert!(decode(&[0xFF, 0xFF, 0xFF]).is_err());
        assert!(decode(&[0xFF, 0xFE, 0x41]).is_err());
    }

    #[test]
    fn enforces_large_file_limits() {
        let text = "one\ntwo\nthree\nfour\n";
        let bytes = encode(text, Encoding::Utf8);
        let limited = load_with_limits(
            &bytes,
            LoadLimits {
                max_bytes: 8,
                max_lines: usize::MAX,
            },
        )
        .unwrap();
        assert!(limited.truncated);
        assert_eq!(limited.decoded.text, "one\ntwo\n");
        assert_eq!(limited.decoded.encoding, Encoding::Utf8);

        let line_limited = load_with_limits(
            &bytes,
            LoadLimits {
                max_bytes: usize::MAX,
                max_lines: 2,
            },
        )
        .unwrap();
        assert!(line_limited.truncated);
        assert_eq!(line_limited.decoded.text, "one\ntwo");
        assert_eq!(line_limited.decoded.line_ending, LineEnding::Lf);
    }

    #[test]
    fn detects_bom_variants() {
        assert_eq!(
            detect_encoding(&encode("x", Encoding::Utf8Bom)),
            Encoding::Utf8Bom
        );
        assert_eq!(
            detect_encoding(&encode("x", Encoding::Utf16Le)),
            Encoding::Utf16Le
        );
        assert_eq!(
            detect_encoding(&encode("x", Encoding::Utf16Be)),
            Encoding::Utf16Be
        );
        assert_eq!(detect_encoding(b"plain"), Encoding::Utf8);
    }
}
