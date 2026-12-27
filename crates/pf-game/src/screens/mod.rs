//! The screens of the game and the pieces they have in common.

pub mod bin;
pub mod credits;
pub mod editor;
pub mod ending;
mod flourish;
pub mod import;
mod intro;
pub mod levels;
mod medals;
pub mod my_levels;
pub mod notices;
pub mod running;
pub mod settings;
mod stars;
pub mod tips;
pub mod title;
mod tour;
pub mod workshop;
mod zone;

use crate::board::{Board, BoardEvent};
use crate::game::{Context, Core};
use crate::i18n::t;
use crate::pictures;
use glam::{Vec2, vec2};
use pf_audio::Stinger;
use pf_core::{Level, LinkKind, PartKind, StockKind};
use pf_scene::Color;
use pf_ui::{Anchor, Icon, IconButton, Rect, Sense, TextStyle, ToastKind, Ui};
use std::path::Path;

pub fn link_id(kind: LinkKind) -> &'static str {
    match kind {
        LinkKind::Rope => "rope",
        LinkKind::Belt => "belt",
        LinkKind::Wire => "wire",
    }
}

pub fn part_name(kind: PartKind) -> String {
    t(&format!("part.{}.name", kind.def().id)).to_owned()
}

pub fn item_name(item: StockKind) -> String {
    match item {
        StockKind::Part(kind) => part_name(kind),
        StockKind::Link(kind) => t(&format!("link.{}.name", link_id(kind))).to_owned(),
    }
}

pub fn item_blurb(item: StockKind) -> String {
    match item {
        StockKind::Part(kind) => t(&format!("part.{}.blurb", kind.def().id)).to_owned(),
        StockKind::Link(kind) => t(&format!("link.{}.blurb", link_id(kind))).to_owned(),
    }
}

/// Reads a level from a file, or from the levels of the game.
pub fn read_level(path: &Path) -> Result<Level, String> {
    let text = std::fs::read_to_string(path)
        .or_else(|error| crate::assets::text(&path.to_string_lossy()).map_err(|_| error))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Level::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Sounds and messages for what happened on the board.
pub fn react(ui: &mut Ui, core: &Core, events: &[BoardEvent]) {
    for event in events {
        core.sound.board(event);
        match event {
            BoardEvent::Refused(refusal) => ui.toast(ToastKind::Warning, refusal.text()),
            BoardEvent::Placed(_) | BoardEvent::Linked(_) => core.sound.stinger(Stinger::Placed),
            _ => {}
        }
    }
}

/// Height of the bar at the top.
pub fn bar_height(ui: &Ui) -> f32 {
    if ui.is_compact() { 52.0 } else { 60.0 }
}

/// Darkens the scene behind a screen full of controls.
pub fn scrim(ui: &mut Ui, strength: f32) {
    let screen = ui.screen();
    ui.block_pointer(screen);
    let color = ui.theme.panel_bottom;
    // Beyond the edges as well, for the moment in which the screen glides in.
    ui.paint.gradient(
        screen.expand(40.0),
        0.0,
        color.alpha(strength),
        color.alpha((strength + 0.08).min(1.0)),
    );
}

/// Title row of a menu screen with a way back. Returns whether that was
/// chosen, and the area below.
pub fn header(cx: &mut Context, title: &str) -> (bool, Rect) {
    let ui = &mut *cx.ui;
    let compact = ui.is_compact();
    let side = if compact { 18.0 } else { 40.0 };
    let mut area = ui.safe().inset_xy(side, if compact { 10.0 } else { 24.0 });
    let mut row = area.cut_top(if compact { 44.0 } else { 52.0 });
    let button = row.cut_left(row.h);
    let back = IconButton::new(Icon::Back, t("common.back")).show(ui, button);
    cx.core.mark("back", button);
    row.cut_left(16.0);
    let size = if compact { 24.0 } else { 32.0 };
    ui.label(row, title, TextStyle::new(size).display());
    area.cut_top(if compact { 8.0 } else { 18.0 });
    (back.clicked || cx.back_pressed(), area)
}

/// Explains the selected part in the corner of `view` where that hides least.
/// On small screens it is only the name until it is touched.
pub fn info_card(ui: &mut Ui, board: &mut Board, view: Rect) {
    board.info_card = None;
    let Some(part) = board.selected_part().copied() else {
        return;
    };
    if board.is_dragging() {
        return;
    }
    let item = StockKind::Part(part.kind);
    let compact = ui.is_compact();
    let (name, blurb) = (item_name(item), item_blurb(item));
    let title = TextStyle::new(if compact { 15.0 } else { 17.0 }).bold();
    let folded = compact && !board.info_open;
    let (width, height, picture) = if folded {
        let text = ui.measure(&name, &title, f32::MAX).x;
        (text + 44.0 + 34.0, 44.0, 32.0)
    } else {
        let picture = if compact { 48.0 } else { 64.0 };
        let width = (if compact { 290.0 } else { 330.0f32 }).min(view.w - 24.0);
        let body = TextStyle::new(if compact { 12.5 } else { 13.5 }).wrap();
        let text_height = ui.measure(&blurb, &body, width - picture - 34.0).y;
        (width, (text_height + 44.0).max(picture + 20.0), picture)
    };
    let covered = |rect: Rect| board.hidden_by(rect);
    let rect = calmest(
        view.inset(12.0),
        vec2(width, height),
        // The upper right corner is for the hint.
        &[Anchor::BottomLeft, Anchor::BottomRight, Anchor::TopLeft],
        covered,
    );
    board.info_card = Some(rect);
    let id = ui.id(("info", part.id));
    let appear = ui.animate_from(id, 0, 0.0, 1.0, 12.0);
    let response = ui.interact(id, rect, if compact { Sense::Click } else { Sense::Block });
    if response.clicked {
        board.info_open = !board.info_open;
        ui.cue(pf_ui::SoundCue::Click);
    }
    ui.faded(appear, |ui| {
        ui.panel(rect);
        let mut inner = rect.inset(if folded { 6.0 } else { 10.0 });
        let icon = inner
            .cut_left(picture)
            .place(Anchor::Left, Vec2::splat(picture));
        ui.paint.thumbnail(icon, pictures::icon(item), Color::WHITE);
        let dim = ui.theme.text_dim;
        if folded {
            inner.cut_left(8.0);
            let more = inner.cut_right(20.0);
            ui.paint.icon(Icon::Info, more, 18.0, dim);
            ui.label(inner, &name, title);
            return;
        }
        inner.cut_left(12.0);
        ui.label(inner.cut_top(22.0), &name, title);
        let body = TextStyle::new(if compact { 12.5 } else { 13.5 });
        ui.label(inner, &blurb, body.color(dim).wrap().top());
    });
}

/// Where something of `size` hides least in `area`; the first of equally good
/// places.
pub fn calmest(area: Rect, size: Vec2, places: &[Anchor], hidden: impl Fn(Rect) -> f32) -> Rect {
    let mut best = (f32::INFINITY, area);
    for anchor in places {
        let place = area.place(*anchor, size);
        let cost = hidden(place);
        if cost < best.0 {
            best = (cost, place);
        }
    }
    best.1
}

/// Logical size that fits a dialog on the screen.
pub fn dialog_size(ui: &Ui, wanted: Vec2) -> Vec2 {
    wanted.min(ui.safe().size() - vec2(32.0, 24.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calmest_place_hides_least() {
        let area = Rect::new(0.0, 0.0, 700.0, 300.0);
        let size = vec2(200.0, 40.0);
        let corner = |busy: &[Rect]| {
            let covered = |r: Rect| busy.iter().filter(|b| b.intersects(r)).count() as f32;
            let places = [Anchor::BottomLeft, Anchor::BottomRight, Anchor::TopLeft];
            calmest(area, size, &places, covered).min()
        };
        let left = Rect::new(20.0, 280.0, 30.0, 10.0);
        let right = Rect::new(600.0, 280.0, 30.0, 10.0);
        assert_eq!(corner(&[]), vec2(0.0, 260.0));
        assert_eq!(corner(&[left]), vec2(500.0, 260.0));
        assert_eq!(corner(&[left, right]), Vec2::ZERO);
        // Something has to be covered when all are busy.
        let top = Rect::new(10.0, 10.0, 5.0, 5.0);
        assert_eq!(corner(&[left, right, top]), vec2(0.0, 260.0));
    }
}
