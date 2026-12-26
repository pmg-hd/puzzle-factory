//! Single-line text field and multi-line text area.

use crate::edit::TextEdit;
use crate::font::{TextLayout, TextStyle};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::id::Id;
use crate::input::{Key, KeyEvent};
use crate::ui::{ClipboardRequest, Response, Sense, SoundCue, Ui};
use crate::widgets::button::{ButtonKind, IconButton};
use crate::widgets::scroll::ScrollArea;
use glam::{Vec2, vec2};
use std::hash::Hash;

/// The text field that has the focus, for the on-screen keyboard and the
/// position of input method windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInputRequest {
    pub id: Id,
    /// Field area in physical pixels; keep it visible above the keyboard.
    pub rect: Rect,
    /// Horizontal caret position relative to `rect`, in physical pixels.
    pub caret_x: f32,
    pub multiline: bool,
}

/// Persistent state of a text field.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FieldState {
    edit: TextEdit,
    /// Horizontal scroll position of single-line fields.
    scroll: f32,
    /// Horizontal position that Up and Down try to keep.
    column: Option<f32>,
    /// When the caret last moved; it stays solid for a moment.
    moved: f64,
    had_focus: bool,
}

/// What happened to a text field.
#[derive(Clone, Copy, Debug)]
pub struct TextResponse {
    pub response: Response,
    pub changed: bool,
    /// Enter was pressed in a single-line field.
    pub submitted: bool,
    pub focused: bool,
}

/// Single-line text field.
#[must_use]
pub struct TextField<'a, K> {
    key: K,
    text: &'a mut String,
    placeholder: &'a str,
    icon: Option<Icon>,
    max_chars: usize,
    clearable: bool,
}

impl<'a, K: Hash> TextField<'a, K> {
    pub fn new(key: K, text: &'a mut String) -> Self {
        Self {
            key,
            text,
            placeholder: "",
            icon: None,
            max_chars: 256,
            clearable: false,
        }
    }

    /// Shown while the field is empty.
    pub fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn max_chars(mut self, max_chars: usize) -> Self {
        self.max_chars = max_chars;
        self
    }

    /// Adds a button that empties the field.
    pub fn clearable(mut self) -> Self {
        self.clearable = true;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> TextResponse {
        let id = ui.claim(self.key);
        let response = ui.interact(id, rect, Sense::Text);
        let focused = update_focus(ui, id, &response);
        frame(ui, id, rect, focused, &response);

        let mut inner = rect.inset_xy(12.0, 0.0);
        if let Some(icon) = self.icon {
            let cell = inner.cut_left(20.0);
            inner.cut_left(8.0);
            let color = if focused {
                ui.theme.accent
            } else {
                ui.theme.text_faint
            };
            ui.paint.icon(icon, cell, 19.0, color);
        }
        let mut cleared = false;
        if self.clearable && !self.text.is_empty() {
            let cell = Rect::new(rect.right() - rect.h, rect.y, rect.h, rect.h);
            inner.w = (cell.x - inner.x).max(0.0);
            let name = ui.words.clear.clone();
            let button = IconButton::new(Icon::Close, &name)
                .kind(ButtonKind::Ghost)
                .id(id.with("x"));
            cleared = button.show(ui, cell.inset(4.0)).clicked;
        }

        let mut state = ui.fields.get(&id).copied().unwrap_or_default();
        state.edit.clamp(self.text);
        let mut changed = false;
        let mut submitted = false;
        if cleared {
            self.text.clear();
            state.edit = TextEdit::default();
            changed = true;
            ui.focus = Some(id);
            ui.focus_seen = true;
        }
        let style = TextStyle::new(ui.theme.text_body);
        if focused {
            if !state.had_focus && !response.dragging {
                state.edit.select_all(self.text);
            }
            let old = state.edit;
            let result = keyboard(ui, &mut state, self.text, self.max_chars, None);
            changed |= result.changed;
            submitted = result.submitted;
            if changed || old != state.edit {
                state.moved = ui.time;
            }
        }
        let layout = ui.paint.fonts.layout(self.text, &style, f32::MAX);
        let origin = vec2(inner.x - state.scroll, inner.y);
        pointer(ui, &mut state, self.text, &layout, &response, origin);

        // Keep the caret in view, and no empty space at the right.
        let caret = layout.x_of(0, state.edit.caret);
        let room = inner.w - 2.0;
        if focused {
            state.scroll = state.scroll.min(caret).max(caret - room);
        } else {
            state.scroll = 0.0;
        }
        state.scroll = state.scroll.clamp(0.0, (layout.width - room).max(0.0));
        let origin = vec2(inner.x - state.scroll, inner.y);
        ui.clipped(inner.expand(1.0), |ui| {
            if self.text.is_empty() {
                let faint = ui.theme.text_faint;
                ui.label(inner, self.placeholder, style.color(faint));
            } else if focused {
                let line = Rect::new(
                    origin.x,
                    inner.center().y - layout.line_height * 0.5,
                    0.0,
                    0.0,
                );
                selection(ui, &layout, &state.edit, line.min());
            }
            let place = if focused || layout.width <= inner.w {
                Rect::new(origin.x, inner.y, layout.width + 1.0, inner.h)
            } else {
                inner
            };
            ui.label(place, self.text, style);
            if focused {
                draw_caret(
                    ui,
                    &state,
                    vec2(origin.x + caret, inner.center().y),
                    style.size,
                );
            }
        });
        if focused {
            request_keyboard(ui, id, rect, origin.x + caret, false);
        }
        if submitted {
            // Hands the keyboard back, which also hides it on phones.
            ui.focus = None;
        }
        state.had_focus = focused;
        ui.fields.insert(id, state);
        TextResponse {
            response,
            changed,
            submitted,
            focused,
        }
    }
}

/// Multi-line text field that wraps and scrolls.
#[must_use]
pub struct TextArea<'a, K> {
    key: K,
    text: &'a mut String,
    placeholder: &'a str,
    max_chars: usize,
}

impl<'a, K: Hash> TextArea<'a, K> {
    pub fn new(key: K, text: &'a mut String) -> Self {
        Self {
            key,
            text,
            placeholder: "",
            max_chars: 4000,
        }
    }

    pub fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    pub fn max_chars(mut self, max_chars: usize) -> Self {
        self.max_chars = max_chars;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> TextResponse {
        let id = ui.claim(self.key);
        let focused_before = ui.focus == Some(id);
        // The frame has to be drawn first, but its look depends on the
        // interaction inside; hovering is not worth a second pass.
        let idle = ui.interact(id.with("frame"), rect, Sense::Block);
        frame(ui, id, rect, focused_before, &idle);
        let view = rect.inset_xy(4.0, 6.0);
        let style = TextStyle::new(ui.theme.text_body).wrap().top();
        let width = view.w - 24.0;
        let mut state = ui.fields.get(&id).copied().unwrap_or_default();
        state.edit.clamp(self.text);

        let mut changed = false;
        let old = state.edit;
        if focused_before {
            let layout = ui.paint.fonts.layout(self.text, &style, width);
            changed = keyboard(ui, &mut state, self.text, self.max_chars, Some(&layout)).changed;
        }
        let layout = ui.paint.fonts.layout(self.text, &style, width);
        let scroll_id = ui.scope_id(id, |ui| ui.id("scroll"));
        let caret_line = layout.line_of(state.edit.caret);
        if focused_before && (changed || old != state.edit) {
            state.moved = ui.time;
            // Follow the caret.
            let top = caret_line as f32 * layout.line_height;
            let offset = ui.scrolls.get(&scroll_id).map_or(0.0, |s| s.offset);
            let target = offset.min(top).max(top + layout.line_height - view.h);
            if target != offset {
                ui.scroll_id_to(scroll_id, target);
            }
        }

        let area = ScrollArea::vertical("scroll", layout.height());
        let (response, focused) = ui.scope_id(id, |ui| {
            area.show(ui, view, |ui, content| {
                let response = ui.interact(id, content, Sense::Text);
                let focused = update_focus(ui, id, &response);
                let origin = content.min() + vec2(8.0, 0.0);
                pointer(ui, &mut state, self.text, &layout, &response, origin);
                let place = Rect::new(origin.x, origin.y, width, content.h);
                if self.text.is_empty() {
                    let faint = ui.theme.text_faint;
                    ui.label(place, self.placeholder, style.color(faint));
                } else {
                    if focused {
                        selection(ui, &layout, &state.edit, origin);
                    }
                    ui.label(place, self.text, style);
                }
                if focused {
                    let line = layout.line_of(state.edit.caret);
                    let x = origin.x + layout.x_of(line, state.edit.caret).min(width);
                    let y = origin.y + (line as f32 + 0.5) * layout.line_height;
                    draw_caret(ui, &state, vec2(x, y), style.size);
                    request_keyboard(ui, id, rect, x, true);
                }
                (response, focused)
            })
        });
        state.had_focus = focused;
        ui.fields.insert(id, state);
        TextResponse {
            response,
            changed,
            submitted: false,
            focused,
        }
    }
}

/// Gives or removes the focus. Returns whether the field has it.
fn update_focus(ui: &mut Ui, id: Id, response: &Response) -> bool {
    ui.field_order.push(id);
    // A mouse focuses as soon as it is pressed, so that dragging selects. A
    // finger might still turn out to be scrolling.
    if response.clicked || (response.dragging && ui.focus != Some(id)) {
        if ui.focus != Some(id) {
            ui.cue(SoundCue::Click);
        }
        ui.focus = Some(id);
    }
    // Fields behind a dialog cannot be typed into.
    let behind = !ui.modals.is_empty() || !ui.prev_modals.is_empty();
    if ui.focus == Some(id) && behind && ui.current_layer < crate::ui::layer::MODAL {
        ui.focus = None;
    }
    let focused = ui.focus == Some(id);
    ui.focus_seen |= focused;
    focused
}

fn frame(ui: &mut Ui, id: Id, rect: Rect, focused: bool, response: &Response) {
    let focus = ui.animate(id, 0, f32::from(focused), 18.0);
    let hover = ui.animate(id, 1, f32::from(response.hovered), 16.0);
    let radius = ui.theme.radius_control;
    let accent = ui.theme.accent;
    if focus > 0.01 {
        ui.paint
            .shadow(rect, radius, 8.0, accent.alpha(0.30 * focus));
    }
    ui.well(rect, radius);
    let idle = pf_scene::Color::WHITE.alpha(0.10 + 0.10 * hover);
    ui.paint.border(rect, radius, 1.0, idle.mix(accent, focus));
}

/// Places the caret and selects with the pointer. `origin` is the top left of
/// the first line.
fn pointer(
    ui: &mut Ui,
    state: &mut FieldState,
    text: &str,
    layout: &TextLayout,
    response: &Response,
    origin: Vec2,
) {
    // A finger only starts selecting after some travel, and then begins afresh
    // in a field that was not being edited.
    let began = response.dragging && (response.held_for == 0.0 || !state.had_focus);
    if !(response.clicked || response.dragging) {
        return;
    }
    let local = ui.pointer - origin;
    let line = if layout.lines.len() > 1 {
        (local.y / layout.line_height).max(0.0) as usize
    } else {
        0
    };
    let line = line.min(layout.lines.len() - 1);
    let offset = layout.byte_at(line, local.x);
    let old = state.edit;
    if response.double_clicked {
        state.edit.select_word(text, offset);
    } else if response.clicked || began {
        let shift = ui.input.keys.iter().any(|k| k.shift);
        state.edit.move_to(offset, shift);
    } else if ui.pointer_delta != Vec2::ZERO {
        state.edit.move_to(offset, true);
    }
    if state.edit != old {
        state.moved = ui.time;
        state.column = None;
    }
}

struct KeyboardResult {
    changed: bool,
    submitted: bool,
}

/// Applies typed text and keys. `lines` is given for multi-line editing.
fn keyboard(
    ui: &mut Ui,
    state: &mut FieldState,
    text: &mut String,
    max_chars: usize,
    lines: Option<&TextLayout>,
) -> KeyboardResult {
    let multiline = lines.is_some();
    let mut changed = false;
    let mut submitted = false;
    let clean = |new: &str| -> String {
        new.chars()
            .filter_map(|c| match c {
                '\n' if multiline => Some(c),
                '\n' | '\t' => Some(' '),
                c if c.is_control() => None,
                c => Some(c),
            })
            .collect()
    };
    let typed = std::mem::take(&mut ui.input.text);
    let pasted = ui.input.paste.take();
    for new in [Some(typed), pasted].into_iter().flatten() {
        if new.is_empty() {
            continue;
        }
        let inserted = state.edit.insert(text, &clean(&new), max_chars);
        ui.cue(if inserted {
            SoundCue::Type
        } else {
            SoundCue::Error
        });
        changed |= inserted;
        state.column = None;
    }
    for KeyEvent { key, shift, ctrl } in std::mem::take(&mut ui.input.keys) {
        let edit = &mut state.edit;
        // Line geometry is out of date once the text changed in this frame;
        // that can only happen when several events arrive together.
        let layout = lines.filter(|_| !changed);
        if !matches!(key, Key::Up | Key::Down) {
            state.column = None;
        }
        match key {
            Key::Left => edit.left(text, shift, ctrl),
            Key::Right => edit.right(text, shift, ctrl),
            Key::Up | Key::Down => {
                if let Some(layout) = layout {
                    let line = layout.line_of(edit.caret);
                    let x = state
                        .column
                        .unwrap_or_else(|| layout.x_of(line, edit.caret));
                    let target = match key {
                        Key::Up if line == 0 => 0,
                        Key::Down if line + 1 == layout.lines.len() => text.len(),
                        Key::Up => layout.byte_at(line - 1, x),
                        _ => layout.byte_at(line + 1, x),
                    };
                    edit.move_to(target, shift);
                    state.column = Some(x);
                } else if !multiline {
                    edit.move_to(if key == Key::Up { 0 } else { text.len() }, shift);
                }
            }
            Key::Home | Key::End => {
                let line = layout
                    .filter(|_| !ctrl)
                    .map(|l| l.lines[l.line_of(edit.caret)].range.clone());
                let range = line.unwrap_or(0..text.len());
                edit.move_to(
                    if key == Key::Home {
                        range.start
                    } else {
                        range.end
                    },
                    shift,
                );
            }
            Key::Backspace | Key::Delete => {
                let deleted = if key == Key::Backspace {
                    edit.backspace(text, ctrl)
                } else {
                    edit.delete(text, ctrl)
                };
                changed |= deleted;
                if deleted {
                    ui.cue(SoundCue::Type);
                }
            }
            Key::Enter if multiline => changed |= edit.insert(text, "\n", max_chars),
            Key::Enter => submitted = true,
            Key::Escape => ui.focus = None,
            Key::A if ctrl => edit.select_all(text),
            Key::C | Key::X if ctrl && edit.has_selection() => {
                let copied = text[edit.selection()].to_owned();
                ui.clipboard.push(ClipboardRequest::Copy(copied));
                if key == Key::X {
                    changed |= edit.delete_selection(text);
                }
            }
            Key::V if ctrl => ui.clipboard.push(ClipboardRequest::Paste),
            Key::A | Key::C | Key::V | Key::X | Key::Tab => {}
        }
    }
    KeyboardResult { changed, submitted }
}

fn selection(ui: &mut Ui, layout: &TextLayout, edit: &TextEdit, origin: Vec2) {
    let range = edit.selection();
    if range.is_empty() {
        return;
    }
    let color = ui.theme.selection;
    for (i, line) in layout.lines.iter().enumerate() {
        if range.end < line.range.start || range.start > line.range.end {
            continue;
        }
        let from = layout.x_of(i, range.start);
        let mut to = layout.x_of(i, range.end);
        if range.end > line.range.end && line.range.is_empty() {
            // Show that an empty line is selected as well.
            to += 6.0;
        }
        let y = origin.y + i as f32 * layout.line_height;
        let mark = Rect::new(origin.x + from, y, to - from, layout.line_height);
        ui.paint.rect(mark, 3.0, color);
    }
}

fn draw_caret(ui: &mut Ui, state: &FieldState, center: Vec2, size: f32) {
    let since = ui.time - state.moved;
    if since > 0.5 && since.fract() < 0.5 {
        return;
    }
    let caret = Rect::from_center(center, vec2(2.0, size * 1.25));
    let color = ui.theme.accent_light;
    ui.paint.rect(caret, 1.0, color);
}

fn request_keyboard(ui: &mut Ui, id: Id, rect: Rect, caret_x: f32, multiline: bool) {
    let scale = ui.scale();
    let px = Rect::new(
        rect.x * scale,
        rect.y * scale,
        rect.w * scale,
        rect.h * scale,
    );
    let caret_x = (caret_x * scale - px.x).clamp(0.0, px.w);
    ui.text_input = Some(TextInputRequest {
        id,
        rect: px,
        caret_x,
        multiline,
    });
}

impl Ui {
    /// Moves the keyboard focus to a text field of the current scope. It takes
    /// effect once the field is shown.
    pub fn focus_field(&mut self, key: impl Hash) {
        self.focus = Some(self.id(key));
        self.focus_seen = true;
    }

    /// Leaves the focused text field, closing the on-screen keyboard.
    pub fn clear_focus(&mut self) {
        self.focus = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Driver;

    const FIELD: Rect = Rect {
        x: 100.0,
        y: 100.0,
        w: 300.0,
        h: 48.0,
    };

    struct Form {
        d: Driver,
        text: String,
    }

    impl Form {
        fn new(touch: bool, text: &str) -> Self {
            let mut form = Self {
                d: Driver::new(touch),
                text: text.into(),
            };
            form.show();
            form
        }

        fn focused(text: &str) -> Self {
            let mut form = Self::new(false, text);
            form.d.ui.focus_field("name");
            form.show();
            form
        }

        fn show(&mut self) -> TextResponse {
            let text = &mut self.text;
            self.d
                .frame(|ui| TextField::new("name", text).max_chars(12).show(ui, FIELD))
        }

        fn keys(&mut self, keys: impl IntoIterator<Item = KeyEvent>) -> TextResponse {
            self.d.input.keys.extend(keys);
            self.show()
        }

        fn typed(&mut self, text: &str) -> TextResponse {
            self.d.input.text.push_str(text);
            self.show()
        }

        fn requests(&mut self) -> Vec<ClipboardRequest> {
            self.d.ui.drain_clipboard().collect()
        }
    }

    #[test]
    fn editing_multibyte_text() {
        let mut f = Form::focused("café");
        assert!(f.d.ui.wants_keyboard());
        // Focusing selects everything, so typing replaces it.
        assert!(f.typed("niño 🙂").changed);
        assert_eq!(f.text, "niño 🙂");
        f.keys([KeyEvent::new(Key::Backspace), KeyEvent::new(Key::Backspace)]);
        assert_eq!(f.text, "niño");
        f.keys([KeyEvent::new(Key::Left), KeyEvent::new(Key::Backspace)]);
        assert_eq!(f.text, "nio");
        f.keys([KeyEvent::new(Key::Home), KeyEvent::new(Key::Delete)]);
        f.typed("Ñ");
        assert_eq!(f.text, "Ñio");
        f.keys([KeyEvent::shift(Key::End)]);
        f.typed("u\u{7}\n");
        assert_eq!(f.text, "Ñu ", "control characters are dropped");
    }

    #[test]
    fn length_limit_and_refusal() {
        let mut f = Form::focused("");
        f.typed("áéíóúáéíóúáéíóú");
        assert_eq!(f.text.chars().count(), 12);
        f.d.ui.drain_cues();
        assert!(!f.typed("x").changed);
        assert!(f.d.ui.drain_cues().any(|c| c == SoundCue::Error));
    }

    #[test]
    fn clipboard_round_trip() {
        let mut f = Form::focused("Añejo");
        f.keys([KeyEvent::ctrl(Key::A), KeyEvent::ctrl(Key::C)]);
        assert_eq!(f.requests(), [ClipboardRequest::Copy("Añejo".into())]);
        assert!(f.keys([KeyEvent::ctrl(Key::X)]).changed);
        assert_eq!((f.requests().len(), f.text.as_str()), (1, ""));
        f.keys([KeyEvent::ctrl(Key::V)]);
        assert_eq!(f.requests(), [ClipboardRequest::Paste]);
        f.d.input.paste = Some("Dos\nlíneas".into());
        f.show();
        assert_eq!(f.text, "Dos líneas");
        // Nothing selected, nothing to copy.
        f.keys([KeyEvent::ctrl(Key::C)]);
        assert!(f.requests().is_empty());
    }

    #[test]
    fn enter_submits_and_escape_leaves() {
        let mut f = Form::focused("a");
        let r = f.keys([KeyEvent::new(Key::Enter)]);
        assert!(r.submitted && !f.d.ui.wants_keyboard());
        assert!(f.d.ui.text_input().is_none());
        let mut f = Form::focused("a");
        assert!(!f.keys([KeyEvent::new(Key::Escape)]).submitted);
        assert!(!f.d.ui.wants_keyboard());
        f.typed("b");
        assert_eq!(f.text, "a");
    }

    #[test]
    fn the_mouse_places_the_caret_and_selects() {
        let mut f = Form::new(false, "Máquina");
        f.d.press(FIELD.x + 13.0, 124.0);
        f.show();
        f.d.move_to(390.0, 124.0);
        f.show();
        f.d.release();
        f.show();
        f.keys([KeyEvent::ctrl(Key::C)]);
        assert_eq!(f.requests(), [ClipboardRequest::Copy("Máquina".into())]);
        // Clicking elsewhere leaves the field.
        f.d.press(600.0, 500.0);
        f.show();
        assert!(!f.d.ui.wants_keyboard());
    }

    #[test]
    fn a_tap_asks_for_the_keyboard() {
        let mut f = Form::new(true, "Ana");
        f.d.input.scale = 2.0;
        f.show();
        f.d.press(400.0, 250.0);
        f.show();
        f.d.release();
        assert!(f.show().focused);
        let request = f.d.ui.text_input().expect("focused");
        assert_eq!(request.rect, Rect::new(200.0, 200.0, 600.0, 96.0));
        assert!(!request.multiline && request.caret_x > 0.0);
        // The field disappears together with its screen.
        f.d.frame(|_| ());
        f.d.frame(|_| ());
        assert!(!f.d.ui.wants_keyboard());
    }

    #[test]
    fn external_changes_keep_the_caret_valid() {
        let mut f = Form::focused("a long text");
        f.keys([KeyEvent::new(Key::End)]);
        f.text = "ñ".into();
        f.typed("!");
        assert_eq!(f.text, "ñ!");
    }

    #[test]
    fn tab_moves_between_fields() {
        let (mut a, mut b) = (String::new(), String::new());
        let mut d = Driver::new(false);
        let mut show = |d: &mut Driver| {
            d.frame(|ui| {
                let first = TextField::new("a", &mut a).show(ui, FIELD).focused;
                let second = TextField::new("b", &mut b)
                    .show(ui, FIELD.translate(vec2(0.0, 60.0)))
                    .focused;
                (first, second)
            })
        };
        show(&mut d);
        d.ui.focus_field("a");
        assert_eq!(show(&mut d), (true, false));
        d.input.keys.push(KeyEvent::new(Key::Tab));
        assert_eq!(show(&mut d), (false, true));
        d.input.keys.push(KeyEvent::shift(Key::Tab));
        assert_eq!(show(&mut d), (true, false));
    }

    #[test]
    fn text_area_moves_by_lines_and_follows_the_caret() {
        let mut text = String::from("áé\nlonger line");
        let mut d = Driver::new(false);
        let mut show = |d: &mut Driver, keys: &[KeyEvent], typed: &str| {
            d.input.keys.extend(keys);
            d.input.text.push_str(typed);
            d.frame(|ui| TextArea::new("notes", &mut text).show(ui, Rect { h: 80.0, ..FIELD }));
            text.clone()
        };
        show(&mut d, &[], "");
        d.ui.focus_field("notes");
        show(&mut d, &[KeyEvent::ctrl(Key::End)], "");
        show(&mut d, &[KeyEvent::new(Key::Up)], "");
        assert_eq!(show(&mut d, &[], "í"), "áéí\nlonger line");
        show(
            &mut d,
            &[KeyEvent::new(Key::Down), KeyEvent::new(Key::Home)],
            "",
        );
        assert_eq!(
            show(&mut d, &[KeyEvent::new(Key::Enter)], ""),
            "áéí\n\nlonger line"
        );
        for _ in 0..12 {
            show(&mut d, &[KeyEvent::new(Key::Enter)], "");
        }
        for _ in 0..60 {
            show(&mut d, &[], "");
        }
        let id = d.ui.id("notes").with("scroll");
        assert!(d.ui.scrolls[&id].offset > 100.0);
    }
}
