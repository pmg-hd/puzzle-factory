//! Size, look and gravity of the room, and the way to the texts.

use super::draft::Draft;
use crate::board::{Board, group};
use crate::campaign::theme_id;
use crate::game::Context;
use crate::i18n::{self, t, tf};
use glam::{Vec2, vec2};
use pf_core::level::{MAX_ROOM, MIN_ROOM, Room, Theme};
use pf_ui::{Button, Icon, Rect, ScrollArea, Slider, Stepper, TextStyle};

/// Room sizes to choose from, in metres.
const SIZES: [(&str, Vec2); 4] = [
    ("small", vec2(14.0, 8.0)),
    ("medium", vec2(20.0, 11.25)),
    ("large", vec2(28.0, 15.75)),
    ("huge", vec2(40.0, 22.5)),
];
const EARTH: f32 = 9.81;
const MOON: f32 = 1.62;
/// Strongest gravity to choose. More is no fun.
const STRONGEST: f32 = 20.0;

/// How far the parts reach. They may touch the wall without being outside.
fn reach(draft: &Draft) -> Vec2 {
    let far = group::bounds(&draft.level.machine.parts).map_or(Vec2::ZERO, |(_, hi)| hi);
    far - 0.01
}

/// Smallest room that holds all parts, on whole metres.
fn smallest(draft: &Draft) -> Vec2 {
    reach(draft).ceil().max(MIN_ROOM).min(MAX_ROOM)
}

/// Draws the settings. Returns whether the texts are to be edited.
pub fn panel(cx: &mut Context, area: Rect, draft: &mut Draft, custom: &mut bool) -> bool {
    let compact = cx.ui.is_compact();
    let (least, reach) = (smallest(draft), reach(draft));
    let objective = draft.level.text(i18n::current().code()).objective;
    let row = if compact { 44.0 } else { 40.0 };
    let gap = 8.0;
    let room = &mut draft.level.room;
    let own = *custom || ![EARTH, MOON].contains(&room.gravity);
    let note = TextStyle::new(12.5).wrap().top();
    let width = area.w - 8.0;
    let (summary, missing) = if objective.trim().is_empty() {
        (t("room.no_objective").to_owned(), true)
    } else {
        (objective, false)
    };
    let summary_height = cx.ui.measure(&summary, &note, width).y.min(52.0);
    let section = 24.0 + 6.0;
    let content = (row + 6.0 + summary_height + 12.0)
        + (section + 4.0 * (row + gap) + 6.0)
        + (section + 2.0 * (row + gap) + 6.0)
        + (section + (row + gap) + if own { row + gap } else { 0.0 });
    let mut texts = false;
    let mut marks = Vec::new();
    ScrollArea::vertical("room", content).show(cx.ui, area, |ui, mut column| {
        let button = column.cut_top(row);
        marks.push(("texts".to_owned(), button));
        texts = Button::secondary(t("room.texts"))
            .icon(Icon::Text)
            .show(ui, button)
            .clicked;
        column.cut_top(6.0);
        let color = if missing {
            ui.theme.warning
        } else {
            ui.theme.text_dim
        };
        let place = column.cut_top(summary_height).inset_xy(4.0, 0.0);
        ui.label(place, &summary, note.color(color).max_lines(3));
        column.cut_top(12.0);

        ui.section(column.cut_top(24.0), t("room.size"));
        column.cut_top(6.0);
        for pair in SIZES.chunks(2) {
            let cells = column.cut_top(row).columns(2, 6.0);
            column.cut_top(gap);
            for (rect, (name, size)) in cells.zip(pair) {
                let now = vec2(room.width, room.height) == *size;
                let fits = reach.cmple(*size).all();
                let key = format!("room.size.{name}");
                let button = Button::secondary(t(&key)).selected(now).enabled(fits);
                marks.push((format!("size:{name}"), rect));
                if button.show(ui, rect).clicked {
                    (room.width, room.height) = (size.x, size.y);
                }
            }
        }
        for (id, value, least, most) in [
            ("room.width", &mut room.width, least.x, MAX_ROOM.x),
            ("room.height", &mut room.height, least.y, MAX_ROOM.y),
        ] {
            let mut rect = column.cut_top(row);
            column.cut_top(gap);
            let label = rect.cut_left(58.0);
            let style = TextStyle::new(13.0).fit(0.75);
            ui.label(label.inset_xy(4.0, 0.0), t(id), style);
            let digits = if value.fract() == 0.0 { 0 } else { 2 };
            let text = tf("room.metres", &[("size", &i18n::number(*value, digits))]);
            // The presets may be a little smaller than whole metres.
            Stepper::new(id, value, least.min(*value)..=most)
                .value_text(text)
                .show(ui, rect);
        }
        column.cut_top(6.0);

        ui.section(column.cut_top(24.0), t("room.theme"));
        column.cut_top(6.0);
        for pair in Theme::ALL.chunks(2) {
            let cells = column.cut_top(row).columns(2, 6.0);
            column.cut_top(gap);
            for (rect, theme) in cells.zip(pair) {
                let key = format!("theme.{}", theme_id(*theme));
                let button = Button::secondary(t(&key)).selected(room.theme == *theme);
                marks.push((format!("theme:{}", theme_id(*theme)), rect));
                if button.show(ui, rect).clicked {
                    room.theme = *theme;
                }
            }
        }
        column.cut_top(6.0);

        ui.section(column.cut_top(24.0), t("room.gravity"));
        column.cut_top(6.0);
        let cells = column.cut_top(row).columns(3, 6.0);
        column.cut_top(gap);
        let choices = [
            ("earth", Some(EARTH)),
            ("moon", Some(MOON)),
            ("custom", None),
        ];
        for (rect, (name, gravity)) in cells.zip(choices) {
            let now = match gravity {
                Some(gravity) => !own && room.gravity == gravity,
                None => own,
            };
            let key = format!("room.gravity.{name}");
            marks.push((format!("gravity:{name}"), rect));
            let button = Button::secondary(t(&key)).text_size(13.0).selected(now);
            if button.show(ui, rect).clicked {
                *custom = gravity.is_none();
                room.gravity = gravity.unwrap_or(room.gravity);
            }
        }
        if own {
            let rect = column.cut_top(row);
            let text = i18n::number(room.gravity, 1);
            Slider::new("gravity", &mut room.gravity, 0.0..=STRONGEST)
                .step(0.1)
                .value_text(text)
                .show(ui, rect);
        }
    });
    for (name, rect) in marks {
        cx.core.mark(name, rect);
    }
    texts
}

/// Carries a changed room to the board.
pub fn apply(room: &Room, board: &mut Board) {
    if board.room != *room {
        board.room = room.clone();
        board.camera.set_room(room);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{Level, PartKind, Placed};

    #[test]
    fn a_room_never_becomes_too_small_for_its_parts() {
        let mut level = Level::empty("", "");
        assert_eq!(smallest(&Draft::new(level.clone())), MIN_ROOM);
        level.machine.parts = vec![Placed::new(1, PartKind::BowlingBall, 17.2, 9.4)];
        let least = smallest(&Draft::new(level.clone()));
        level.room.width = least.x;
        level.room.height = least.y;
        assert!(least.x < 19.0 && least.y < 11.0);
        assert!(
            !level
                .validate()
                .iter()
                .any(|p| p.to_string().contains("outside"))
        );
    }

    #[test]
    fn the_sizes_to_choose_from_are_allowed() {
        for (_, size) in SIZES {
            assert!(size.cmpge(MIN_ROOM).all() && size.cmple(MAX_ROOM).all());
        }
    }
}
