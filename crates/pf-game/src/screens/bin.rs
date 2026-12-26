//! The parts bin: cards to drag onto the board.

use crate::board::{Board, Rules, payload};
use crate::game::Context;
use crate::i18n::t;
use crate::pictures;
use crate::screens::{item_blurb, item_name, link_id};
use pf_core::part::Category;
use pf_core::{LinkKind, StockKind};
use pf_ui::{Icon, PartCard, Rect, ScrollArea, Tabs, TextStyle};

/// Up to this many items are shown without categories.
const FEW: usize = 8;

/// All items there are, for building without limits.
pub fn everything() -> Vec<StockKind> {
    let parts = pf_core::PartKind::all().map(StockKind::Part);
    let links = [LinkKind::Rope, LinkKind::Belt, LinkKind::Wire].map(StockKind::Link);
    parts.chain(links).collect()
}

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
        let mut area = area;
        let mut shown = items.to_vec();
        if items.len() > FEW {
            let mut present: Vec<usize> = items.iter().map(|i| category(*i)).collect();
            present.sort_unstable();
            present.dedup();
            let names: Vec<String> = present
                .iter()
                .map(|c| t(&format!("category.{}", category_name(*c))).to_owned())
                .collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let icons: Vec<Icon> = present.iter().map(|c| category_icon(*c)).collect();
            self.tab = self.tab.min(present.len() - 1);
            let bar = area.cut_top(36.0);
            Tabs::new("bin tabs", &mut self.tab, &names)
                .icons(&icons)
                .icons_only()
                .show(cx.ui, bar);
            for (rect, category) in bar.columns(present.len(), 0.0).zip(&present) {
                let name = format!("category:{}", category_name(*category));
                cx.core.mark(name, rect);
            }
            let heading = area.cut_top(26.0);
            let style = TextStyle::new(13.0).bold().color(cx.ui.theme.text_dim);
            cx.ui.label(heading, names[self.tab], style.centered());
            shown.retain(|item| category(*item) == present[self.tab]);
        }
        let compact = cx.ui.is_compact();
        let cell = if compact { 88.0 } else { 104.0 };
        let gap = 8.0;
        let grid = area.grid(2, cell, gap);
        let content = grid.height(shown.len()) + 4.0;
        let ui = &mut *cx.ui;
        let mut marks = Vec::new();
        ScrollArea::vertical(("bin", self.tab), content).show(ui, area, |ui, content| {
            let grid = content.grid(2, cell, gap);
            for (index, item) in shown.iter().enumerate() {
                let rect = grid.cell(index);
                let left = rules.remaining(&board.machine, *item);
                let chosen = match *item {
                    StockKind::Part(kind) => board.armed() == Some(kind),
                    StockKind::Link(kind) => board.tool() == Some(kind),
                };
                let name = item_name(*item);
                let mut card = PartCard::new(&name, pictures::icon(*item), payload(*item))
                    .selected(chosen)
                    .locked(false);
                if let Some(left) = left {
                    card = card.count(left);
                }
                let response = card.show(ui, rect);
                if !board.is_dragging() {
                    ui.tooltip(&response, &item_blurb(*item));
                }
                if response.clicked && left != Some(0) {
                    match *item {
                        StockKind::Part(kind) => board.arm((!chosen).then_some(kind)),
                        StockKind::Link(kind) => board.set_tool((!chosen).then_some(kind)),
                    }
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
    }
}
