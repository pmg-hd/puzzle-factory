//! The licences of everything in the game, which have to come along with it.
//!
//! The text is long, so only the lines in sight are laid out. It has lines of
//! at most 78 characters that say themselves where they end; a narrow window
//! breaks them once more.

use super::{header, scrim};
use crate::game::{Context, Go, Screen};
use crate::i18n::t;
use crate::input::Key;
use anyhow::{Context as _, Result, anyhow};
use pf_ui::{Icon, IconButton, Rect, ScrollArea, TextStyle, Ui};
use std::collections::HashMap;
use std::ops::Range;

/// `docs/licenses/NOTICES.txt`, compressed by the build script.
static PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/notices.z"));
/// Length of the lines of `=` around the headings.
const RULE: usize = 78;

fn unpack() -> Result<String> {
    let bytes =
        miniz_oxide::inflate::decompress_to_vec_zlib(PACKED).map_err(|error| anyhow!("{error}"))?;
    String::from_utf8(bytes).context("the notices are no text")
}

/// One line on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Text(Range<usize>),
    Heading(Range<usize>),
    Rule,
}

/// Breaks `line`, which starts at `start` of the whole text, into pieces that
/// are at most `width` wide.
fn wrap(line: &str, start: usize, width: f32, advance: &mut dyn FnMut(char) -> f32) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut from, mut x) = (0, 0.0);
    // Where the line may be broken, and how wide it is up to there.
    let mut space = None;
    for (at, c) in line.char_indices() {
        let step = advance(c);
        if x + step > width && at > from {
            if c == ' ' {
                // Spaces at the end need no room.
                space = Some((at, at + 1, x));
                continue;
            }
            let (end, next, before) = space.take().unwrap_or((at, at, x));
            rows.push(Row::Text(start + from..start + end));
            (from, x) = (next, x - before);
        }
        x += step;
        // Not the indentation, or nothing would be gained.
        if c == ' ' && !line[from..at].trim().is_empty() {
            space = Some((at, at + 1, x));
        }
    }
    rows.push(Row::Text(start + from..start + line.len()));
    rows
}

/// Lays out the whole text for a width.
fn arrange(text: &str, width: f32, advance: &mut dyn FnMut(char) -> f32) -> Vec<Row> {
    let is_rule = |line: &str| line.len() == RULE && line.bytes().all(|b| b == b'=');
    let mut rows = Vec::new();
    let mut in_heading = false;
    // What comes before the first heading is for whoever opens the file.
    let mut start = text.find(&"=".repeat(RULE)).unwrap_or(0);
    for line in text[start..].split_inclusive('\n') {
        let shown = line.trim_end();
        if is_rule(shown) {
            in_heading = !in_heading;
        } else if in_heading {
            rows.push(Row::Heading(start..start + shown.len()));
        } else if shown.len() > 20 && shown.bytes().all(|b| b == b'=') {
            rows.push(Row::Rule);
        } else {
            rows.extend(wrap(shown, start, width, advance));
        }
        start += line.len();
    }
    rows
}

pub struct Notices {
    text: String,
    rows: Vec<Row>,
    /// First rows of the headings.
    sections: Vec<usize>,
    /// Width and size of the letters that the rows were made for.
    made_for: (f32, f32),
}

impl Notices {
    pub fn new() -> Self {
        let text = unpack().unwrap_or_else(|error| {
            log::error!("notices: {error:#}");
            String::new()
        });
        Self {
            text: text.replace('\t', "    "),
            rows: Vec::new(),
            sections: Vec::new(),
            made_for: (0.0, 0.0),
        }
    }

    fn lay_out(&mut self, ui: &mut Ui, width: f32, style: TextStyle) {
        if self.made_for == (width, style.size) {
            return;
        }
        self.made_for = (width, style.size);
        let mut known = HashMap::new();
        let mut advance = |c: char| {
            *known
                .entry(c)
                // Between two others, as a space alone may have no width.
                .or_insert_with(|| {
                    let mut wide = |text: &str| ui.measure(text, &style, f32::MAX).x;
                    wide(&format!("n{c}n")) - wide("nn")
                })
        };
        // The distances between certain letters differ a little.
        self.rows = arrange(&self.text, width * 0.985, &mut advance);
        let is_heading = |row: Option<&Row>| matches!(row, Some(Row::Heading(_)));
        self.sections = (0..self.rows.len())
            .filter(|&i| {
                let before = i.checked_sub(1).and_then(|i| self.rows.get(i));
                is_heading(self.rows.get(i)) && !is_heading(before)
            })
            .collect();
    }
}

impl Default for Notices {
    fn default() -> Self {
        Self::new()
    }
}

/// The section to go to from a row: the next one, or the one before it.
fn section_from(sections: &[usize], row: usize, down: bool) -> usize {
    if down {
        let next = sections.iter().find(|s| **s > row);
        next.or(sections.last()).copied().unwrap_or(0)
    } else {
        let last = sections.iter().rev().find(|s| **s < row);
        last.copied().unwrap_or(0)
    }
}

impl Screen for Notices {
    fn show(&mut self, cx: &mut Context) -> Go {
        const SCROLL: &str = "notices";
        scrim(cx.ui, 0.90);
        let (back, area) = header(cx, t("notices.title"));
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        let size = if compact { 13.0 } else { 15.0 };
        let line = (size * 1.4f32).round();
        let style = TextStyle::new(size).color(ui.theme.text_dim);
        let heading = TextStyle::new(size + 1.0).bold().color(ui.theme.accent);

        let button = if compact { 44.0 } else { 52.0 };
        let gap = if compact { 8.0 } else { 18.0 };
        let mut corner = Rect {
            y: area.y - gap - button,
            h: button,
            ..area
        };
        let row_now = (ui.scroll_offset(SCROLL) / line).round().max(0.0) as usize;
        let mut wanted = None;
        for (icon, tip, down, mark) in [
            (Icon::ArrowDown, "notices.next", true, "notices:next"),
            (Icon::ArrowUp, "notices.previous", false, "notices:previous"),
        ] {
            let rect = corner.cut_right(button);
            corner.cut_right(8.0);
            if IconButton::new(icon, t(tip)).show(ui, rect).clicked {
                wanted = Some(section_from(&self.sections, row_now, down) as f32 * line);
            }
            cx.core.mark(mark, rect);
        }

        let ui = &mut *cx.ui;
        let width = area.w.min(size * 47.0);
        let area = Rect {
            x: area.x + (area.w - width) * 0.5,
            w: width,
            ..area
        };
        ui.panel(area);
        let area = area.inset(if compact { 12.0 } else { 20.0 });
        // The scroll bar needs room as well.
        self.lay_out(ui, area.w - 16.0, style);
        let page = (area.h - line).max(line);
        for key in &cx.frame.keys {
            let at = ui.scroll_offset(SCROLL);
            wanted = match key.key {
                Key::Up => Some(at - 3.0 * line),
                Key::Down => Some(at + 3.0 * line),
                Key::Left => Some(at - page),
                Key::Right | Key::Space => Some(at + page),
                _ => wanted,
            };
        }
        let height = self.rows.len() as f32 * line;
        if let Some(offset) = wanted {
            ui.scroll_to(SCROLL, offset.clamp(0.0, (height - area.h).max(0.0)));
        }
        ScrollArea::vertical(SCROLL, height).show(ui, area, |ui, content| {
            let above = ((area.y - content.y) / line).floor().max(0.0) as usize;
            let count = (area.h / line).ceil() as usize + 1;
            for (index, row) in self.rows.iter().enumerate().skip(above).take(count) {
                let rect = Rect {
                    y: content.y + index as f32 * line,
                    h: line,
                    w: area.w - 16.0,
                    ..content
                };
                match row {
                    Row::Text(range) => {
                        // The width was only added up; nothing may be cut off.
                        let loose = Rect { w: area.w, ..rect };
                        ui.label(loose, &self.text[range.clone()], style);
                    }
                    Row::Heading(range) => {
                        ui.label(rect, &self.text[range.clone()], heading.fit(0.6));
                    }
                    Row::Rule => ui.separator(Rect {
                        y: rect.center().y - 1.0,
                        h: 2.0,
                        ..rect
                    }),
                }
            }
        });
        if back { Go::Back } else { Go::Stay }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts<'a>(text: &'a str, rows: &[Row]) -> Vec<&'a str> {
        let rows = rows.iter().map(|row| match row {
            Row::Text(range) | Row::Heading(range) => &text[range.clone()],
            Row::Rule => "---",
        });
        rows.collect()
    }

    #[test]
    fn the_game_carries_every_notice() {
        let notices = Notices::new();
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/licenses/NOTICES.txt"
        );
        let file = std::fs::read_to_string(file).unwrap();
        assert_eq!(unpack().unwrap(), file.replace('\r', ""));
        assert!(PACKED.len() < file.len() / 3);
        let rows = arrange(&notices.text, 40.0, &mut |_| 1.0);
        for name in ["Puzzle Factory: LICENSE", "Libraries: SDL3", "Rust crates"] {
            let found = rows.iter().any(|row| match row {
                Row::Heading(range) => &notices.text[range.clone()] == name,
                _ => false,
            });
            assert!(found, "{name}");
        }
        // No word is lost and nothing is too wide.
        let shown = texts(&notices.text, &rows).into_iter();
        let words = shown.flat_map(str::split_whitespace);
        let from = notices.text.find("====").unwrap();
        let whole = notices.text[from..].split_whitespace();
        let plain = |word: &&str| !word.starts_with("====") && *word != "---";
        assert!(words.filter(plain).collect::<String>() == whole.filter(plain).collect::<String>());
        let widest = rows.iter().map(|row| match row {
            Row::Text(range) => notices.text[range.clone()].trim_end().chars().count(),
            _ => 0,
        });
        assert_eq!(widest.max(), Some(40));
    }

    #[test]
    fn long_lines_are_broken_between_words() {
        let text = "  one two three\nabcdefghij\n\nend";
        let rows = arrange(text, 9.0, &mut |_| 1.0);
        let expected = ["  one two", "three", "abcdefghi", "j", "", "end"];
        assert_eq!(texts(text, &rows), expected);
    }

    #[test]
    fn headings_stand_between_lines() {
        let rule = "=".repeat(RULE);
        let text = format!("about\n{rule}\nTitle\n{rule}\nb\n{}\nc", "=".repeat(71));
        let rows = arrange(&text, 500.0, &mut |_| 1.0);
        assert!(matches!(rows[0], Row::Heading(_)));
        assert_eq!(texts(&text, &rows), ["Title", "b", "---", "c"]);
    }

    #[test]
    fn sections_are_visited_one_by_one() {
        let sections = [3, 10, 20];
        assert_eq!(section_from(&sections, 0, true), 3);
        assert_eq!(section_from(&sections, 3, true), 10);
        assert_eq!(section_from(&sections, 25, true), 20);
        assert_eq!(section_from(&sections, 10, false), 3);
        assert_eq!(section_from(&sections, 2, false), 0);
        assert_eq!(section_from(&[], 2, true), 0);
    }
}
