//! Levels as text, to send them in a message.
//!
//! The level is compressed and written with letters that survive any chat
//! program, after a marker that tells what it is. The marker may be anywhere
//! in the text, and line breaks do not matter.

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;
use pf_core::level::MAX_JSON_BYTES;
use pf_core::{Level, LevelError};

const MARKER: &str = "PuzzleFactory1:";
/// Longer than any level becomes, short enough to be handled at once.
const MAX_TEXT: usize = 3 * MAX_JSON_BYTES;
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

#[derive(Clone, Debug, PartialEq)]
pub enum ShareError {
    /// There is no level in the text.
    Nothing,
    TooLarge,
    /// Something is missing or was changed.
    Damaged,
    Level(LevelError),
}

pub fn encode(level: &Level) -> String {
    let json = serde_json::to_string(level).unwrap_or_default();
    let packed = compress_to_vec_zlib(json.as_bytes(), 10);
    let mut text = String::with_capacity(MARKER.len() + packed.len() * 4 / 3 + 4);
    text.push_str(MARKER);
    for chunk in packed.chunks(3) {
        let bits = chunk
            .iter()
            .fold(0u32, |bits, byte| bits << 8 | u32::from(*byte))
            << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            let index = bits >> (18 - 6 * i) & 63;
            text.push(char::from(LETTERS[index as usize]));
        }
    }
    text
}

fn unpack(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let Some(value) = LETTERS.iter().position(|l| *l == c) else {
            // The message goes on after the level.
            break;
        };
        bits = bits << 6 | value as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    bytes
}

/// Finds a level in a text: one made by [`encode`], or a whole level file.
/// The level is well-formed, but has to be checked before it is used.
pub fn decode(text: &str) -> Result<Level, ShareError> {
    if text.len() > MAX_TEXT {
        return Err(ShareError::TooLarge);
    }
    if let Some((_, rest)) = text.split_once(MARKER) {
        let packed = unpack(rest);
        let json = unzip(&packed)?;
        let json = String::from_utf8(json).map_err(|_| ShareError::Damaged)?;
        return Level::from_json(&json).map_err(ShareError::Level);
    }
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.starts_with('{') {
        return Level::from_json(text).map_err(ShareError::Level);
    }
    Err(ShareError::Nothing)
}

fn unzip(packed: &[u8]) -> Result<Vec<u8>, ShareError> {
    use miniz_oxide::inflate::TINFLStatus;
    // A word that follows on the next line looks like more letters. They come
    // after the checksum, where they are ignored.
    decompress_to_vec_zlib_with_limit(packed, MAX_JSON_BYTES).map_err(|error| match error.status {
        TINFLStatus::HasMoreOutput => ShareError::TooLarge,
        _ => ShareError::Damaged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::Campaign;

    #[test]
    fn levels_survive_a_message() {
        for entry in &Campaign::load().entries {
            let text = encode(&entry.level);
            assert_eq!(decode(&text), Ok(entry.level.clone()), "{}", entry.id);
            let json = entry.level.to_json();
            assert!(text.len() * 2 < json.len(), "{}: {}", entry.id, text.len());
            assert_eq!(decode(&json), Ok(entry.level.clone()));
        }
    }

    #[test]
    fn quotes_and_line_breaks_do_no_harm() {
        let level = Level::empty("Ñandú", "Me");
        let text = encode(&level);
        let (a, b) = text.split_at(40);
        let message = format!("Try this:\n> {a}\r\n{b}\nIt is hard!");
        assert_eq!(decode(&message), Ok(level.clone()));
        assert_eq!(decode(&format!("\"{text}\"")), Ok(level));
    }

    #[test]
    fn broken_text_is_refused() {
        let text = encode(&Level::empty("Test", "Me"));
        assert_eq!(decode("hello"), Err(ShareError::Nothing));
        assert_eq!(decode(""), Err(ShareError::Nothing));
        assert_eq!(decode(MARKER), Err(ShareError::Damaged));
        assert_eq!(decode(&text[..text.len() - 6]), Err(ShareError::Damaged));
        let changed = text.replacen(&text[60..64], "AAAA", 1);
        assert!(decode(&changed).is_err());
        assert!(matches!(decode("{ half"), Err(ShareError::Level(_))));
        let huge = " ".repeat(MAX_TEXT + 1);
        assert_eq!(decode(&huge), Err(ShareError::TooLarge));
        // Something small that would become enormous.
        let bomb = compress_to_vec_zlib(&vec![b' '; MAX_JSON_BYTES * 4], 10);
        assert_eq!(unzip(&bomb), Err(ShareError::TooLarge));
    }
}
