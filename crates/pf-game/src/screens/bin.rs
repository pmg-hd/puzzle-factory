//! The parts bin: cards to drag onto the board.

use crate::board::{Board, Rules, payload};
use crate::game::Context;
use crate::i18n::t;
use crate::pictures;
use crate::save::plain_letter;
use crate::screens::tips::placeholder;
use crate::screens::{item_blurb, item_name, link_id};
use glam::vec2;
use pf_core::StockKind;
use pf_core::part::Category;
use pf_ui::{Icon, PartCard, Rect, ScrollArea, Tabs, TextField, TextStyle};

/// Up to this many items are shown without categories.
const FEW: usize = 8;
/// Smallest side of something to touch, in logical pixels.
const FINGER: f32 = 44.0;
/// More than this many items can be searched.
const MANY: usize = 24;

fn category(item: StockKind) -> usize {
    match item {
        StockKind::Part(kind) => Category::ALL
            .iter()
            .position(|c| *c == kind.def().category)
            .unwrap_or_default(),
        StockKind::Link(_) => Category::ALL.len(),
    }
}

fn category_icon(category: usize) -> Icon {
    match Category::ALL.get(category) {
        Some(Category::Balls) => Icon::Ball,
        Some(Category::Structure) => Icon::Layers,
        Some(Category::Motion) => Icon::Settings,
        Some(Category::Power) => Icon::Bolt,
        Some(Category::Fire) => Icon::Flame,
        Some(Category::Ropes) => Icon::Rope,
        Some(Category::Gadgets) => Icon::Wrench,
        None => Icon::Wire,
    }
}

fn category_name(category: usize) -> &'static str {
    match Category::ALL.get(category) {
        Some(category) => category.id(),
        None => "links",
    }
}

/// Which category of the bin is open.
#[derive(Default)]
pub struct Bin {
    tab: usize,
    /// Text that items have to contain.
    search: String,
}

/// How an item is shown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// Number in the corner; nothing is left at zero.
    pub count: Option<u32>,
    pub chosen: bool,
}

/// Lower case and without accents, so that both ways of typing find it.
fn plain(text: &str) -> String {
    text.to_lowercase().chars().map(plain_letter).collect()
}

fn matches(item: StockKind, search: &str) -> bool {
    let name = plain(&item_name(item));
    plain(search).split_whitespace().all(|w| name.contains(w))
}

impl Bin {
    /// Draws the cards of `items` into `area`. A tap on a card chooses it for
    /// the board.
    pub fn show(
        &mut self,
        cx: &mut Context,
        area: Rect,
        items: &[StockKind],
        board: &mut Board,
        rules: &dyn Rules,
    ) {
        let look = |item| Look {
            count: rules.remaining(&board.machine, item),
            chosen: match item {
                StockKind::Part(kind) => board.armed() == Some(kind),
                StockKind::Link(kind) => board.tool() == Some(kind),
            },
        };
        let Some(item) = self.cards(cx, area, items, look) else {
            return;
        };
        let Look { count, chosen } = look(item);
        if count == Some(0) {
            return;
        }
        match item {
            StockKind::Part(kind) => board.arm((!chosen).then_some(kind)),
            StockKind::Link(kind) => board.set_tool((!chosen).then_some(kind)),
        }
    }

    /// Draws the cards and returns the one that was touched.
    pub fn cards(
        &mut self,
        cx: &mut Context,
        mut area: Rect,
        items: &[StockKind],
        look: impl Fn(StockKind) -> Look,
    ) -> Option<StockKind> {
        let mut shown = items.to_vec();
        let compact = cx.ui.is_compact();
        // For fingers the categories take the whole height on the left.
        let many = items.len() > MANY;
        let touch = cx.ui.is_touch() || compact;
        let upright = items.len() > FEW && touch && area.w > 220.0;
        if upright && self.tabs(cx, &mut area, items, true) {
            self.search.clear();
        }
        if many {
            let row = area.cut_top(if compact { 40.0 } else { 38.0 });
            area.cut_top(if compact { 6.0 } else { 8.0 });
            TextField::new("search parts", &mut self.search)
                .placeholder(t("bin.search"))
                .icon(Icon::Search)
                .max_chars(24)
                .clearable()
                .show(cx.ui, row);
            cx.core.mark("search", row);
        }
        let searching = many && !self.search.trim().is_empty();
        if searching {
            shown.retain(|item| matches(*item, &self.search));
        } else if items.len() > FEW {
            if !upright {
                self.tabs(cx, &mut area, items, false);
            }
            let present = present(items);
            let chosen = present.get(self.tab).or(present.last()).copied();
            shown.retain(|item| Some(category(*item)) == chosen);
        }
        if shown.is_empty() {
            // An empty bin is explained by whoever shows it.
            if searching {
                placeholder(cx.ui, area, Icon::Search, t("bin.nothing"));
            }
            return None;
        }
        let cell = if compact { 88.0 } else { 104.0 };
        let gap = 8.0;
        let grid = area.grid(2, cell, gap);
        let content = grid.height(shown.len()) + 4.0;
        let ui = &mut *cx.ui;
        let mut marks = Vec::new();
        let mut touched = None;
        let key = ("bin", if searching { usize::MAX } else { self.tab });
        ScrollArea::vertical(key, content).show(ui, area, |ui, content| {
            let grid = content.grid(2, cell, gap);
            let list = ui.id("cards");
            for (index, item) in shown.iter().enumerate() {
                let rect = grid.cell(index);
                let Look { count, chosen } = look(*item);
                let name = item_name(*item);
                let mut card =
                    PartCard::new(&name, pictures::icon(*item), payload(*item)).selected(chosen);
                if let Some(count) = count {
                    card = card.count(count);
                }
                let response = ui.stagger(list, index, vec2(28.0, 0.0), |ui| card.show(ui, rect));
                if ui.drag_out().is_none() {
                    ui.tooltip(&response, &item_blurb(*item));
                }
                if response.clicked {
                    touched = Some(*item);
                }
                let mark = match item {
                    StockKind::Part(kind) => format!("part:{}", kind.def().id),
                    StockKind::Link(kind) => format!("link:{}", link_id(*kind)),
                };
                marks.push((mark, rect));
            }
        });
        for (mark, rect) in marks {
            cx.core.mark(mark, rect);
        }
        touched
    }

    /// Categories, in a row or in a column on the left. Returns whether
    /// another one was chosen.
    fn tabs(
        &mut self,
        cx: &mut Context,
        area: &mut Rect,
        items: &[StockKind],
        upright: bool,
    ) -> bool {
        let present = present(items);
        let names: Vec<String> = present
            .iter()
            .map(|c| t(&format!("category.{}", category_name(*c))).to_owned())
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let icons: Vec<Icon> = present.iter().map(|c| category_icon(*c)).collect();
        self.tab = self.tab.min(present.len().saturating_sub(1));
        let before = self.tab;
        let mut tabs = Tabs::new("bin tabs", &mut self.tab, &names)
            .icons(&icons)
            .icons_only();
        let count = present.len();
        let bar = if upright {
            tabs = tabs.vertical();
            let column = area.cut_left(FINGER);
            area.cut_left(6.0);
            let height = tab_height(column.h, count);
            let shade = cx.ui.theme.panel_bottom;
            // Low screens show some of the categories and scroll to the rest.
            ScrollArea::vertical("bin tabs", height)
                .hide_bar()
                .fade(shade)
                .show(cx.ui, column, |ui, content| {
                    let bar = Rect {
                        h: height,
                        ..content
                    };
                    tabs.show(ui, bar);
                    bar
                })
        } else {
            let bar = area.cut_top(36.0);
            tabs.show(cx.ui, bar);
            bar
        };
        let cells: Vec<Rect> = if upright {
            bar.rows(count, 0.0).collect()
        } else {
            bar.columns(count, 0.0).collect()
        };
        for (rect, category) in cells.into_iter().zip(&present) {
            let name = format!("category:{}", category_name(*category));
            cx.core.mark(name, rect);
        }
        if !upright {
            let heading = area.cut_top(26.0);
            let style = TextStyle::new(13.0).bold().color(cx.ui.theme.text_dim);
            cx.ui.label(heading, names[self.tab], style.centered());
        }
        self.tab != before
    }
}

/// Height of all category tabs in a column of the height `room`: whatever
/// there is, but no tab gets too low for a finger.
fn tab_height(room: f32, count: usize) -> f32 {
    let count = count as f32;
    room.clamp(count * FINGER, count * 50.0)
}

/// The categories of some parts, in their usual order.
fn present(items: &[StockKind]) -> Vec<usize> {
    let mut present: Vec<usize> = items.iter().map(|i| category(*i)).collect();
    present.sort_unstable();
    present.dedup();
    present
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::PartKind;

    #[test]
    fn categories_never_get_too_low_for_fingers() {
        assert_eq!(tab_height(1000.0, 8), 400.0);
        assert_eq!(tab_height(370.0, 8), 370.0);
        // An 800 x 360 phone.
        assert_eq!(tab_height(232.0, 8), 352.0);
        assert_eq!(tab_height(232.0, 0), 0.0);
    }

    #[test]
    fn searching_ignores_case_and_accents() {
        let ramp = StockKind::Part(PartKind::Ramp);
        assert!(matches(ramp, "RÁM"));
        assert!(!matches(ramp, "ramp x"));
        assert!(matches(StockKind::Part(PartKind::SteelBall), " ball st "));
    }
}
