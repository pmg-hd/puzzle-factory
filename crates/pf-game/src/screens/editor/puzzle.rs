//! What the player has to add, and what else is in the parts bin.

use super::draft::{Draft, Kept, all_items};
use crate::board::{Board, Selection};
use crate::game::Context;
use crate::i18n::t;
use crate::pictures;
use crate::screens::bin::{Bin, Look};
use crate::screens::item_name;
use crate::screens::tips::placeholder;
use glam::{Vec2, vec2};
use pf_audio::Sfx;
use pf_core::StockKind;
use pf_core::level::MAX_STOCK_COUNT;
use pf_scene::Color;
use pf_ui::{Button, Icon, Rect, ScrollArea, Stepper, TextStyle, ToastKind, Ui};

#[derive(Default)]
pub struct Puzzle {
    /// Other parts are being added to the bin.
    adding: bool,
    bin: Bin,
}

impl Kept {
    pub fn text(self) -> &'static str {
        match self {
            Kept::ByGoal => t("puzzle.kept_by_goal"),
            Kept::ByPart => t("puzzle.kept_by_part"),
        }
    }
}

impl Puzzle {
    pub fn back(&mut self) -> bool {
        std::mem::take(&mut self.adding)
    }

    pub fn panel(&mut self, cx: &mut Context, mut area: Rect, draft: &mut Draft) {
        let compact = cx.ui.is_compact();
        let button = area.cut_top(if compact { 44.0 } else { 46.0 });
        area.cut_top(8.0);
        cx.core.mark("add-stock", button);
        let (text, icon) = if self.adding {
            (t("common.done"), Icon::Check)
        } else {
            (t("puzzle.add"), Icon::Plus)
        };
        let toggle = Button::secondary(text).icon(icon);
        if toggle.show(cx.ui, button).clicked {
            self.adding = !self.adding;
        }
        let stock = draft.stock();
        if self.adding {
            let items: Vec<StockKind> = all_items().collect();
            let count = |item| {
                stock
                    .iter()
                    .find(|(s, _)| s.item == item)
                    .map(|s| s.0.count)
            };
            let look = |item| Look {
                count: count(item),
                chosen: count(item).is_some(),
            };
            let touched = self.bin.cards(cx, area, &items, look);
            if let Some(item) = touched {
                draft.add_extra(item);
                cx.core.sound.play(Sfx::UiPlace);
            }
            // The cards are for tapping here, not for dragging.
            if cx.ui.drag_out().is_some() {
                cx.ui.cancel_drag_out();
            }
            return;
        }
        if stock.is_empty() {
            placeholder(cx.ui, area, Icon::Hand, t("puzzle.empty"));
            return;
        }
        let height = 72.0;
        let content = stock.len() as f32 * (height + 6.0);
        ScrollArea::vertical("stock", content).show(cx.ui, area, |ui, content| {
            let mut column = content.column(6.0);
            for (index, (stock, needed)) in stock.iter().enumerate() {
                let rect = column.next(height);
                ui.well(rect, ui.theme.radius_control);
                let mut row = rect.inset(6.0);
                let picture = row.cut_left(52.0).center_fit(Vec2::splat(50.0));
                ui.paint
                    .thumbnail(picture, pictures::icon(stock.item), Color::WHITE);
                row.cut_left(8.0);
                let name = row.cut_top(18.0);
                row.cut_top(2.0);
                let style = TextStyle::new(12.5).bold().fit(0.8);
                ui.label(name, &item_name(stock.item), style);
                let mut count = stock.count as f32;
                ui.scope(index, |ui| {
                    // What the solution needs cannot be taken away.
                    let least = *needed as f32;
                    Stepper::new("stock", &mut count, least..=MAX_STOCK_COUNT as f32).show(ui, row);
                });
                let count = count.round().max(0.0) as u32;
                if count != stock.count {
                    draft.set_extra(stock.item, count.saturating_sub(*needed));
                }
            }
        });
    }

    /// Lets parts and links on the board change sides.
    pub fn update(&mut self, cx: &mut Context, board: &mut Board, draft: &mut Draft) {
        let tap = board.update_view(cx.ui, cx.frame);
        let pointer = cx.frame.ui.pointer.map(|p| p / cx.ui.scale());
        board.point_at(pointer.filter(|_| !cx.ui.pointer_over_ui()), |_| true);
        let Some(target) = tap.and_then(|at| board.target_at(at)) else {
            return;
        };
        let (on, result) = match target {
            Selection::Part(id) => {
                let on = !draft.is_supplied(id);
                (on, draft.supply(id, on))
            }
            Selection::Link(index) => {
                let links = &draft.level.machine.links;
                let on = links.get(index).is_some_and(|l| !draft.is_link_supplied(l));
                (on, draft.supply_link(index, on))
            }
        };
        match result {
            Ok(()) => cx
                .core
                .sound
                .play(if on { Sfx::UiPlace } else { Sfx::UiRotate }),
            Err(kept) => {
                cx.core.sound.play(Sfx::UiInvalid);
                cx.ui.toast(ToastKind::Warning, kept.text());
            }
        }
    }
}

/// Marks what is left to the player. `quiet` is for while something else is
/// being done.
pub fn draw(ui: &mut Ui, board: &Board, draft: &Draft, quiet: bool) {
    let camera = &board.camera;
    let machine = &draft.level.machine;
    let radius = if quiet { 9.0 } else { 15.0 };
    let parts = machine
        .parts
        .iter()
        .filter(|p| draft.is_supplied(p.id))
        .map(|p| p.pos);
    let middles = board.link_middles().into_iter().filter_map(|(index, at)| {
        let link = machine.links.get(index)?;
        draft.is_link_supplied(link).then_some(at)
    });
    let places: Vec<Vec2> = parts.chain(middles).collect();
    let (light, dark) = (Color::hex(0x7fc4f2), Color::hex(0x2f7fb8));
    ui.clipped(camera.view(), |ui| {
        for place in places {
            let at = camera.to_screen(place) + if quiet { vec2(0.0, 0.0) } else { Vec2::ZERO };
            ui.paint.circle(at, radius + 1.5, Color::BLACK.alpha(0.5));
            ui.paint.circle_gradient(at, radius, light, dark);
            let rect = Rect::from_center(at, Vec2::splat(radius * 2.0));
            ui.paint.icon(Icon::Hand, rect, radius * 1.3, Color::WHITE);
        }
    });
}
