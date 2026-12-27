//! Tips for what is not obvious. Each one is shown until it was read.

use super::calmest;
use crate::game::Context;
use crate::i18n::t;
use crate::input::Key;
use glam::{Vec2, vec2};
use pf_core::PartKind;
use pf_ui::{Anchor, Button, Icon, Rect, TextStyle};

/// Shows a tip at the bottom of `view` unless it was read. `id` is the end of
/// its translation key. Returns whether it is there.
pub fn tip(cx: &mut Context, view: Rect, id: &str) -> bool {
    tip_beside(cx, view, id, |_| 0.0)
}

/// The tip about a part that works in a way of its own.
pub fn about(kind: PartKind) -> Option<&'static str> {
    match kind {
        PartKind::Mirror => Some("mirror"),
        PartKind::Electromagnet => Some("electromagnet"),
        PartKind::Lift => Some("lift"),
        PartKind::RobotCat => Some("robot_cat"),
        _ => None,
    }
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
    let rect = resting_place(view.inset(12.0), size, hidden).clamp_into(view);
    // Messages come below it when it is where they usually are.
    if rect.y < view.y + rect.h {
        ui.toasts_below(rect.bottom());
    }
    let anim = ui.id(("tip", id));
    let clicked = ui.entrance(anim, 0.1, vec2(0.0, 28.0), |ui| {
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

/// At the bottom, in the middle or at the top, whichever hides least. A height
/// between them only where it helps a lot, because it looks less tidy.
fn resting_place(area: Rect, size: Vec2, hidden: impl Fn(Rect) -> f32) -> Rect {
    const STEPS: u8 = 24;
    let places = [Anchor::Bottom, Anchor::Center, Anchor::Top];
    let tidy = calmest(area, size, &places, &hidden);
    let mut best = (hidden(tidy) * 0.25, tidy);
    let room = (area.h - size.y).max(0.0);
    for step in (1..STEPS).rev() {
        let y = area.y + room * f32::from(step) / f32::from(STEPS);
        let place = Rect::new(tidy.x, y, tidy.w, tidy.h);
        let cost = hidden(place);
        if cost < best.0 {
            best = (cost, place);
        }
    }
    best.1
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
    fn tips_rest_between_what_must_be_seen() {
        let area = Rect::new(0.0, 0.0, 600.0, 300.0);
        let place = |busy: &[Rect]| {
            let hidden = |r: Rect| busy.iter().map(|b| b.intersect(r).h.max(0.0)).sum();
            resting_place(area, vec2(400.0, 60.0), hidden)
        };
        let shelf = Rect::new(0.0, 100.0, 600.0, 50.0);
        let floor = Rect::new(0.0, 250.0, 600.0, 50.0);
        let ceiling = Rect::new(0.0, 0.0, 600.0, 50.0);
        assert_eq!(place(&[]).bottom(), 300.0);
        assert_eq!(place(&[floor]).y, 120.0);
        let between = place(&[shelf, floor, ceiling]);
        assert!(between.y >= shelf.bottom() && between.bottom() <= floor.y);
    }

    #[test]
    fn names_in_messages_are_short_and_on_one_line() {
        assert_eq!(short(" One\n\nTwo "), "One  Two");
        let long = short(&"x\n".repeat(100_000));
        assert!(long.chars().count() <= 40 && long.ends_with('…') && !long.contains('\n'));
    }
}
