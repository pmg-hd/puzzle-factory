//! Caret and selection logic of text fields, independent of drawing.

use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// Caret and selection in a string owned by someone else. Offsets are bytes
/// and always sit between user-perceived characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextEdit {
    pub caret: usize,
    /// The other end of the selection; equal to `caret` when there is none.
    pub anchor: usize,
}

impl TextEdit {
    /// Makes the offsets valid again after the text was changed from outside.
    pub fn clamp(&mut self, text: &str) {
        for offset in [&mut self.caret, &mut self.anchor] {
            *offset = (*offset).min(text.len());
            while !text.is_char_boundary(*offset) {
                *offset -= 1;
            }
        }
    }

    pub fn selection(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    /// Moves the caret; `select` extends the selection instead of dropping it.
    pub fn move_to(&mut self, offset: usize, select: bool) {
        self.caret = offset;
        if !select {
            self.anchor = offset;
        }
    }

    pub fn select_all(&mut self, text: &str) {
        self.anchor = 0;
        self.caret = text.len();
    }

    pub fn select_word(&mut self, text: &str, offset: usize) {
        let word = text
            .split_word_bound_indices()
            .find(|(start, word)| offset < start + word.len())
            .or_else(|| text.split_word_bound_indices().next_back());
        if let Some((start, word)) = word {
            self.anchor = start;
            self.caret = start + word.len();
        }
    }

    /// Left arrow. With a selection and without extending it, the caret jumps
    /// to the start of the selection.
    pub fn left(&mut self, text: &str, select: bool, word: bool) {
        let target = if self.has_selection() && !select && !word {
            self.selection().start
        } else if word {
            previous_word(text, self.caret)
        } else {
            previous(text, self.caret)
        };
        self.move_to(target, select);
    }

    pub fn right(&mut self, text: &str, select: bool, word: bool) {
        let target = if self.has_selection() && !select && !word {
            self.selection().end
        } else if word {
            next_word(text, self.caret)
        } else {
            next(text, self.caret)
        };
        self.move_to(target, select);
    }

    /// Replaces the selection. Characters beyond `max_chars` in total are
    /// dropped. Returns whether the text changed.
    pub fn insert(&mut self, text: &mut String, new: &str, max_chars: usize) -> bool {
        let selection = self.selection();
        let kept = text.chars().count() - text[selection.clone()].chars().count();
        let room = max_chars.saturating_sub(kept);
        let mut end = 0;
        let mut used = 0;
        for grapheme in new.graphemes(true) {
            used += grapheme.chars().count();
            if used > room {
                break;
            }
            end += grapheme.len();
        }
        let new = &new[..end];
        if new.is_empty() && selection.is_empty() {
            return false;
        }
        text.replace_range(selection.clone(), new);
        self.move_to(selection.start + new.len(), false);
        true
    }

    pub fn backspace(&mut self, text: &mut String, word: bool) -> bool {
        if !self.has_selection() {
            self.anchor = if word {
                previous_word(text, self.caret)
            } else {
                previous(text, self.caret)
            };
        }
        self.delete_selection(text)
    }

    pub fn delete(&mut self, text: &mut String, word: bool) -> bool {
        if !self.has_selection() {
            self.anchor = if word {
                next_word(text, self.caret)
            } else {
                next(text, self.caret)
            };
        }
        self.delete_selection(text)
    }

    pub fn delete_selection(&mut self, text: &mut String) -> bool {
        let selection = self.selection();
        if selection.is_empty() {
            return false;
        }
        text.replace_range(selection.clone(), "");
        self.move_to(selection.start, false);
        true
    }
}

fn previous(text: &str, offset: usize) -> usize {
    GraphemeCursor::new(offset, text.len(), true)
        .prev_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(0)
}

fn next(text: &str, offset: usize) -> usize {
    GraphemeCursor::new(offset, text.len(), true)
        .next_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(text.len())
}

fn previous_word(text: &str, offset: usize) -> usize {
    text[..offset]
        .unicode_word_indices()
        .next_back()
        .map_or(0, |(start, _)| start)
}

fn next_word(text: &str, offset: usize) -> usize {
    text[offset..]
        .unicode_word_indices()
        .map(|(start, word)| offset + start + word.len())
        .next()
        .unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(caret: usize) -> TextEdit {
        TextEdit {
            caret,
            anchor: caret,
        }
    }

    #[test]
    fn typing_and_deleting_multibyte() {
        let mut text = String::new();
        let mut edit = TextEdit::default();
        for part in ["M", "á", "q", "u", "i", "ñ", "a", "€"] {
            assert!(edit.insert(&mut text, part, 99));
        }
        assert_eq!(text, "Máquiña€");
        assert_eq!(edit.caret, text.len());
        assert!(edit.backspace(&mut text, false));
        assert_eq!(text, "Máquiña");
        for _ in 0..5 {
            edit.left(&text, false, false);
        }
        assert_eq!(&text[edit.caret..], "quiña");
        assert!(edit.backspace(&mut text, false));
        assert_eq!(text, "Mquiña");
        assert!(edit.delete(&mut text, false));
        assert_eq!(text, "Muiña");
        assert_eq!(edit.caret, 1);
    }

    #[test]
    fn combined_characters_are_one_step() {
        // An e with a combining accent, then a family emoji of seven code points.
        let mut text = String::from("e\u{301}👨‍👩‍👧x");
        let mut edit = at(text.len());
        edit.left(&text, false, false);
        edit.left(&text, false, false);
        assert_eq!(edit.caret, "e\u{301}".len());
        assert!(edit.delete(&mut text, false));
        assert_eq!(text, "e\u{301}x");
        edit.left(&text, false, false);
        assert_eq!(edit.caret, 0);
        assert!(!edit.backspace(&mut text, false));
    }

    #[test]
    fn selection_is_replaced() {
        let mut text = String::from("größe zehn");
        let mut edit = at(0);
        edit.right(&text, true, true);
        assert_eq!(&text[edit.selection()], "größe");
        assert!(edit.insert(&mut text, "size", 99));
        assert_eq!(text, "size zehn");
        assert!(!edit.has_selection());
        edit.select_all(&text);
        assert!(edit.delete(&mut text, false));
        assert!(text.is_empty());
        assert!(!edit.delete(&mut text, false));
    }

    #[test]
    fn arrows_collapse_a_selection() {
        let text = "abcd";
        let mut edit = TextEdit {
            caret: 3,
            anchor: 1,
        };
        edit.left(text, false, false);
        assert_eq!(edit, at(1));
        let mut edit = TextEdit {
            caret: 1,
            anchor: 3,
        };
        edit.right(text, false, false);
        assert_eq!(edit, at(3));
    }

    #[test]
    fn length_limit_counts_characters() {
        let mut text = String::from("ñandú");
        let mut edit = at(text.len());
        assert!(edit.insert(&mut text, "ééé", 7));
        assert_eq!(text, "ñandúéé");
        assert!(!edit.insert(&mut text, "x", 7));
        edit.select_all(&text);
        assert!(edit.insert(&mut text, "0123456789", 7));
        assert_eq!(text, "0123456");
    }

    #[test]
    fn words() {
        let text = "roll the ball";
        let mut edit = at(text.len());
        edit.left(text, false, true);
        assert_eq!(edit.caret, 9);
        edit.left(text, true, true);
        assert_eq!(&text[edit.selection()], "the ");
        edit.select_word(text, 6);
        assert_eq!(&text[edit.selection()], "the");
        edit.select_word(text, 999);
        assert_eq!(&text[edit.selection()], "ball");
    }

    #[test]
    fn clamps_after_external_changes() {
        let mut edit = TextEdit {
            caret: 2,
            anchor: 40,
        };
        edit.clamp("aé");
        assert_eq!(
            edit,
            TextEdit {
                caret: 1,
                anchor: 3
            }
        );
        edit.clamp("");
        assert_eq!(edit, at(0));
    }
}
