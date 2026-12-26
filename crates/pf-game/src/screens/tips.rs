//! Tips for what is not obvious. Each one is shown until it was read.

use super::calmest;
use crate::game::Context;
use crate::i18n::t;
use crate::input::Key;
use glam::{Vec2, vec2};
use pf_ui::{Anchor, Button, Icon, Rect, TextStyle};

/// Shows a tip at the bottom of `view` unless it was read. `id` is the end of
/// its translation key. Returns whether it is there.
pub fn tip(cx: &mut Context, view: Rect, id: &str) -> bool {
    tip_beside(cx, view, id, |_| 0.0)
}

/// Like [`tip`], but moves away from the bottom when it hides less elsewhere.
pub fn tip_beside(cx: &mut Context, view: Rect, id: &str, hidden: impl Fn(Rect) -> f32) -> bool {
    if cx.core.settings.tips.contains(id) || cx.ui.is_modal_open() {
        return false;
    }
    let compact = cx.ui.is_compact();
    let ui = &mut *cx.ui;
    let key = format!("tip.{id}");
    let text = t(&key);
    let style = TextStyle::new(if compact { 14.0 } else { 16.0 }).wrap();
    let done = Button::primary(t("tip.done"));
    let height = if compact { 44.0 } else { 46.0 };
    let button = done.width(ui, height);
    let width = (view.w - 24.0).min(if compact { 560.0 } else { 660.0 });
    let text_width = width - button - 24.0 - 42.0 - 14.0;
    let text_height = ui.measure(text, &style, text_width).y;
    let size = vec2(width, text_height.max(height) + 24.0);
    let places = [Anchor::Bottom, Anchor::Center, Anchor::Top];
    let place = calmest(view.inset(12.0), size, &places, hidden).clamp_into(view);
    let anim = ui.id(("tip", id));
    let appear = ui.animate_from(anim, 0, 0.0, 1.0, 9.0);
    let rect = place.translate(vec2(0.0, 24.0 * (1.0 - appear)));
    let clicked = ui.faded(appear, |ui| {
        ui.panel(rect);
        let accent = ui.theme.accent;
        ui.paint
            .border(rect, ui.theme.radius_panel, 1.5, accent.alpha(0.7));
        let mut row = rect.inset(12.0);
        let icon = row.cut_left(30.0);
        ui.paint.icon(Icon::Hint, icon, 26.0, accent);
        row.cut_left(12.0);
        let place = row.cut_right(button);
        row.cut_right(14.0);
        ui.label(row, text, style);
        let place = place.center_fit(vec2(button, height));
        (done.show(ui, place).clicked, place)
    });
    cx.core.mark("tip", clicked.1);
    if clicked.0 || cx.frame.pressed(Key::Enter) && !cx.ui.wants_keyboard() {
        cx.core.settings.tips.insert(id.to_owned());
    }
    true
}

/// Shortens a text with an ellipsis and puts it on one line, for messages.
pub fn short(text: &str) -> String {
    const MAX: usize = 40;
    let text = text.trim().replace(char::is_whitespace, " ");
    if text.chars().count() <= MAX {
        return text;
    }
    let start: String = text.chars().take(MAX - 1).collect();
    format!("{}…", start.trim_end())
}

/// A message in the middle of an empty area.
pub fn placeholder(ui: &mut pf_ui::Ui, area: Rect, icon: Icon, text: &str) {
    let style = TextStyle::new(if ui.is_compact() { 14.0 } else { 15.0 })
        .color(ui.theme.text_dim)
        .wrap()
        .centered()
        .top();
    let height = 52.0 + ui.measure(text, &style, area.w).y;
    let mut middle = area.center_fit(vec2(area.w, height));
    let faint = ui.theme.text_faint;
    let place = middle.cut_top(52.0).center_fit(Vec2::splat(40.0));
    ui.paint.icon(icon, place, 36.0, faint);
    ui.label(middle, text, style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_messages_are_short_and_on_one_line() {
        assert_eq!(short(" One\n\nTwo "), "One  Two");
        let long = short(&"x\n".repeat(100_000));
        assert!(long.chars().count() <= 40 && long.ends_with('…') && !long.contains('\n'));
    }
}
