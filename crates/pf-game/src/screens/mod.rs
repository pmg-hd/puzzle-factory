//! The screens of the game and the pieces they have in common.

pub mod bin;
pub mod credits;
pub mod editor;
pub mod import;
pub mod levels;
pub mod my_levels;
pub mod running;
pub mod settings;
pub mod tips;
pub mod title;
pub mod workshop;

use crate::board::{Board, BoardEvent};
use crate::game::{Context, Core};
use crate::i18n::t;
use crate::pictures;
use glam::{Vec2, vec2};
use pf_audio::Stinger;
use pf_core::{Level, LinkKind, PartKind, StockKind};
use pf_scene::Color;
use pf_ui::{Icon, IconButton, Rect, Sense, TextStyle, ToastKind, Ui};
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
    ui.paint.gradient(
        screen,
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

/// Explains the selected part in a corner of the board. On small screens it
/// is only the name until it is touched, because it would hide too much.
pub fn info_card(ui: &mut Ui, board: &mut Board) {
    let Some(part) = board.selected_part().copied() else {
        return;
    };
    if board.is_dragging() {
        return;
    }
    let item = StockKind::Part(part.kind);
    let view = board.camera.view();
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
    let mut rect = Rect::new(view.x + 12.0, view.bottom() - height - 12.0, width, height);
    // Get out of the way of what it is about.
    let at = board.camera.to_screen(part.pos);
    if rect.expand(30.0).contains(at) {
        rect.x = view.right() - width - 12.0;
    }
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
            .place(pf_ui::Anchor::Left, Vec2::splat(picture));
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

/// Logical size that fits a dialog on the screen.
pub fn dialog_size(ui: &Ui, wanted: Vec2) -> Vec2 {
    wanted.min(ui.safe().size() - vec2(32.0, 24.0))
}
