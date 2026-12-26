//! The parts bin: cards to drag onto the board.

use crate::board::{Board, Rules, payload};
use crate::game::Context;
use crate::i18n::t;
use crate::pictures;
use crate::save::plain_letter;
use crate::screens::tips::placeholder;
use crate::screens::{item_blurb, item_name, link_id};
use pf_core::StockKind;
use pf_core::part::Category;
use pf_ui::{Icon, PartCard, Rect, ScrollArea, Tabs, TextField, TextStyle};

/// Up to this many items are shown without categories.
const FEW: usize = 8;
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
            placeholder(cx.ui, area, Icon::Search, t("bin.nothing"));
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
            for (index, item) in shown.iter().enumerate() {
                let rect = grid.cell(index);
                let Look { count, chosen } = look(*item);
                let name = item_name(*item);
                let mut card =
                    PartCard::new(&name, pictures::icon(*item), payload(*item)).selected(chosen);
                if let Some(count) = count {
                    card = card.count(count);
                }
                let response = card.show(ui, rect);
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
            let mut column = area.cut_left(44.0);
            area.cut_left(6.0);
            column.h = column.h.min(count as f32 * 50.0);
            column
        } else {
            area.cut_top(36.0)
        };
        tabs.show(cx.ui, bar);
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
    fn searching_ignores_case_and_accents() {
        let ramp = StockKind::Part(PartKind::Ramp);
        assert!(matches(ramp, "RÁM"));
        assert!(!matches(ramp, "ramp x"));
        assert!(matches(StockKind::Part(PartKind::SteelBall), " ball st "));
    }
}
