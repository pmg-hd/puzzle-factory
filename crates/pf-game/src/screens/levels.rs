//! Level selection by chapter.

use super::tips::tip;
use super::workshop::{Source, Workshop};
use super::{header, scrim};
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{self, t};
use glam::{Vec2, vec2};
use pf_scene::Color;
use pf_ui::{Icon, Rect, ScrollArea, Spinner, StarRating, Tabs, TextStyle, ToastKind, Ui};

pub struct Levels {
    chapter: usize,
}

impl Levels {
    pub fn new(core: &Core) -> Self {
        let next = core.campaign.next_unsolved(&core.progress).unwrap_or(0);
        let chapter = core
            .campaign
            .chapters
            .iter()
            .position(|c| c.levels.contains(&next))
            .unwrap_or(0);
        Self { chapter }
    }
}

/// What a tile shows of a machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preview {
    /// Index of the picture.
    Ready(u32),
    Waiting,
    /// There will be no picture.
    Missing,
}

impl From<Option<u32>> for Preview {
    fn from(picture: Option<u32>) -> Self {
        picture.map_or(Self::Waiting, Self::Ready)
    }
}

/// Tile with a picture of a machine. `caption` is drawn below the picture.
/// Returns whether it was clicked, the rectangle of the picture and whether
/// the pointer is over the tile.
pub fn picture_tile(
    ui: &mut Ui,
    key: impl std::hash::Hash,
    rect: Rect,
    picture: Preview,
    enabled: bool,
) -> (bool, Rect, Rect) {
    let (response, face) = ui.tile(key, rect, false, enabled);
    let mut inner = face.inset(6.0);
    let image = inner.cut_top(inner.w * 9.0 / 16.0);
    match picture {
        Preview::Ready(index) => {
            let tint = match (enabled, response.hovered) {
                (false, _) => Color::hex(0x4a4a4a),
                (true, true) => Color::WHITE,
                (true, false) => Color::hex(0xe4e4e4),
            };
            ui.paint.picture(image, 7.0, index, tint);
        }
        Preview::Waiting | Preview::Missing => {
            ui.paint.rect(image, 7.0, Color::hex(0x191614));
            if picture == Preview::Missing {
                let faint = ui.theme.text_faint;
                ui.paint.icon(Icon::Warning, image, 34.0, faint);
            } else if enabled {
                Spinner.show(ui, image.center_fit(Vec2::splat(26.0)));
            }
        }
    }
    (response.clicked, image, inner)
}

impl Screen for Levels {
    fn show(&mut self, cx: &mut Context) -> Go {
        scrim(cx.ui, 0.80);
        let (back, mut area) = header(cx, t("levels.title"));
        let compact = cx.ui.is_compact();
        let (stars, of) = cx.core.campaign.stars(&cx.core.progress);
        {
            let ui = &mut *cx.ui;
            let safe = ui.safe();
            let mut corner = Rect::new(
                safe.right() - 220.0 - if compact { 18.0 } else { 40.0 },
                safe.y + if compact { 10.0 } else { 24.0 },
                220.0,
                if compact { 44.0 } else { 52.0 },
            );
            let text = format!("{stars} / {of}");
            let style = TextStyle::new(20.0).bold().right().tabular();
            let width = ui.measure(&text, &style, f32::INFINITY).x;
            ui.label(corner, &text, style);
            corner.cut_right(width + 8.0);
            let color = ui.theme.accent;
            let star = corner.cut_right(24.0);
            ui.paint.icon(Icon::Star, star, 24.0, color);
        }
        let chapters = cx.core.campaign.chapters.clone();
        self.chapter = self.chapter.min(chapters.len().saturating_sub(1));
        let Some(chapter) = chapters.get(self.chapter).cloned() else {
            return if back { Go::Back } else { Go::Stay };
        };
        if chapters.len() > 1 {
            let names: Vec<&str> = chapters.iter().map(|c| c.name.text()).collect();
            let bar = area.cut_top(if compact { 38.0 } else { 44.0 });
            let bar = Rect {
                w: bar.w.min(200.0 * names.len() as f32),
                ..bar
            };
            Tabs::new("chapters", &mut self.chapter, &names).show(cx.ui, bar);
            for (index, tab) in bar.columns(names.len(), 0.0).enumerate() {
                cx.core.mark(format!("chapter:{}", index + 1), tab);
            }
            area.cut_top(if compact { 10.0 } else { 18.0 });
        }

        let gap = if compact { 12.0 } else { 18.0 };
        let cell = if compact { 196.0 } else { 270.0 };
        let columns = ((area.w + gap) / (cell + gap)).floor().max(1.0) as usize;
        let width = (area.w - gap * (columns - 1) as f32) / columns as f32;
        let height = (width - 12.0) * 9.0 / 16.0 + if compact { 48.0 } else { 58.0 };
        let content = area.grid(columns, height, gap).height(chapter.levels.len()) + 12.0;
        let mut chosen = None;
        let mut marks = Vec::new();
        let core = &mut *cx.core;
        let key = ("levels", self.chapter);
        ScrollArea::vertical(key, content).show(cx.ui, area, |ui, content| {
            let grid = content.grid(columns, height, gap);
            let list = ui.id("tiles");
            for (slot, index) in chapter.levels.clone().enumerate() {
                let rect = grid.cell(slot).translate(vec2(0.0, 4.0));
                if !rect.intersects(ui.paint.clip()) {
                    continue;
                }
                ui.stagger(list, slot, vec2(0.0, 26.0), |ui| {
                    let open = core.campaign.is_open(index, &core.progress);
                    let entry = &core.campaign.entries[index];
                    let achieved = core.progress.of(&entry.id);
                    let picture = core.pictures.get(&entry.id, || {
                        (entry.level.room.clone(), entry.level.machine.clone())
                    });
                    let (clicked, image, mut caption) =
                        picture_tile(ui, ("level", index), rect, picture.into(), open);
                    if clicked && open {
                        chosen = Some(index);
                    } else if clicked {
                        ui.toast(ToastKind::Info, t("levels.why_locked"));
                    }
                    marks.push((format!("level:{}", index + 1), rect));
                    if !open {
                        ui.paint
                            .circle(image.center(), 24.0, Color::BLACK.alpha(0.6));
                        let tint = Color::WHITE.alpha(0.8);
                        ui.paint.icon(Icon::Lock, image, 26.0, tint);
                    }
                    if achieved.solved {
                        let badge = image.place(pf_ui::Anchor::TopRight, Vec2::splat(34.0));
                        let fill = ui.theme.success;
                        ui.paint
                            .circle(badge.center(), 13.0, Color::BLACK.alpha(0.5));
                        ui.paint.circle(badge.center(), 11.5, fill);
                        ui.paint.icon(Icon::Check, badge, 16.0, Color::WHITE);
                    }
                    caption = caption.inset_xy(4.0, 0.0);
                    let number = format!("{}", index + 1);
                    let style = TextStyle::new(if compact { 18.0 } else { 23.0 }).display();
                    let dim = if open {
                        ui.theme.accent
                    } else {
                        ui.theme.text_faint
                    };
                    let room = if compact { 30.0 } else { 38.0 };
                    // From 100 on, numbers are wider.
                    let wide = ui.measure(&number, &style, f32::INFINITY).x + 7.0;
                    let column = caption.cut_left(wide.max(room));
                    ui.label(column, &number, style.color(dim));
                    let stars_width = if compact { 48.0 } else { 58.0 };
                    if open {
                        let stars = caption.cut_right(stars_width);
                        let row = stars.center_fit(vec2(stars_width, 18.0));
                        StarRating::new(achieved.stars(), 3).show(ui, row);
                        caption.cut_right(6.0);
                    }
                    let title = if open {
                        entry.level.text(i18n::current().code()).title.to_string()
                    } else {
                        t("levels.locked").to_owned()
                    };
                    let color = if open {
                        ui.theme.text
                    } else {
                        ui.theme.text_faint
                    };
                    let style = TextStyle::new(if compact { 13.0 } else { 15.0 })
                        .bold()
                        .wrap()
                        .max_lines(2)
                        .color(color);
                    ui.label(caption, &title, style);
                });
            }
        });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if stars > 0 {
            let safe = cx.ui.safe();
            tip(cx, safe, "stars");
        }
        if let Some(play) = chosen.and_then(|i| Workshop::new(cx.core, Source::Campaign(i))) {
            return Go::Open(Box::new(play));
        }
        if back { Go::Back } else { Go::Stay }
    }
}
