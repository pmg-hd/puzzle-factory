//! Level selection by chapter.

use super::ending::Ending;
use super::workshop::{Source, Workshop};
use super::{header, scrim, stars};
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{self, t, tf};
use glam::{Vec2, vec2};
use pf_scene::Color;
use pf_ui::{
    Button, ButtonKind, Icon, IconButton, Rect, Response, ScrollArea, Spinner, TabNote, Tabs,
    TextStyle, ToastKind, Ui,
};

pub struct Levels {
    chapter: usize,
    /// The level to go on with.
    next: usize,
    /// Whether it still has to be brought into view.
    seek: bool,
}

impl Levels {
    pub fn new(core: &Core) -> Self {
        let mut levels = Self {
            chapter: 0,
            next: 0,
            seek: true,
        };
        levels.look(core);
        levels
    }

    /// Turns to where the player goes on.
    fn look(&mut self, core: &Core) {
        self.next = core.campaign.next_place(&core.progress, core.last_level);
        self.chapter = core.campaign.chapter_of(self.next).unwrap_or(0);
        self.seek = true;
    }
}

/// How the cards of a chapter are spread over the space there is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shelf {
    columns: usize,
    card: Vec2,
    /// Whether all cards can be seen at once.
    fits: bool,
}

/// Height of a card below its picture, and the border around that.
const CAPTION: (f32, f32) = (34.0, 44.0);
const BORDER: f32 = 6.0;

impl Shelf {
    fn gap(compact: bool) -> f32 {
        if compact { 12.0 } else { 18.0 }
    }

    /// As few empty places in the last row and as large cards as possible.
    fn new(count: usize, space: Vec2, compact: bool) -> Self {
        /// Beyond this the pictures only get blurred.
        const WIDEST: f32 = 480.0;
        const MOST: usize = 12;
        let gap = Self::gap(compact);
        let (caption, smallest, comfortable) = if compact {
            (CAPTION.0, 132.0, 160.0)
        } else {
            (CAPTION.1, 200.0, 230.0)
        };
        let around = caption + 2.0 * BORDER;
        let height = |width: f32| (width - 2.0 * BORDER) * 9.0 / 16.0 + around;
        let width = |height: f32| (height - around) * 16.0 / 9.0 + 2.0 * BORDER;
        let count = count.max(1);
        let mut best: Option<(f32, Self)> = None;
        for fits in [true, false] {
            for columns in 1..=count.min(MOST) {
                let rows = count.div_ceil(columns);
                let across = (space.x - gap * (columns - 1) as f32) / columns as f32;
                let high = if fits {
                    (space.y - gap * (rows - 1) as f32) / rows as f32
                } else {
                    // Two rows and a bit of the next, so that one sees there is
                    // more, or at least one where there is little height.
                    (space.y * 0.42).max((space.y * 0.62).min(150.0))
                };
                let wide = across.min(width(high)).min(WIDEST);
                if wide < if fits { smallest } else { comfortable } {
                    continue;
                }
                let empty = (rows * columns - count) as f32 / columns as f32;
                // Without an end below, it is the width that has to be used.
                let used = if fits {
                    1.0
                } else {
                    columns as f32 * (wide + gap) / (space.x + gap)
                };
                let penalty = if fits { 0.35 } else { 0.25 };
                let score = wide * used * (1.0 - penalty * empty);
                let shelf = Self {
                    columns,
                    card: vec2(wide, height(wide)).floor(),
                    fits,
                };
                if best.is_none_or(|(most, _)| score > most) {
                    best = Some((score, shelf));
                }
            }
            if let Some((_, shelf)) = best {
                return shelf;
            }
        }
        // Hardly any room at all.
        let wide = space.x.clamp(60.0, comfortable);
        Self {
            columns: 1,
            card: vec2(wide, height(wide)).floor(),
            fits: false,
        }
    }

    fn height(&self, count: usize, gap: f32) -> f32 {
        let rows = count.div_ceil(self.columns) as f32;
        rows * (self.card.y + gap) - gap
    }

    /// Where a card is. A last row that is not full stands in the middle, as
    /// long as nothing is scrolled.
    fn cell(&self, slot: usize, count: usize, area: Rect, gap: f32) -> Rect {
        let (row, column) = (slot / self.columns, slot % self.columns);
        let last = row == (count - 1) / self.columns;
        let left = count - row * self.columns;
        let used = if self.fits && last {
            left.min(self.columns)
        } else {
            self.columns
        };
        let width = used as f32 * (self.card.x + gap) - gap;
        let corner = vec2(
            area.x + (area.w - width) * 0.5 + column as f32 * (self.card.x + gap),
            area.y + row as f32 * (self.card.y + gap),
        );
        Rect::new(corner.x.round(), corner.y.round(), self.card.x, self.card.y)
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

/// Tile with a picture of a machine. Returns what happened to it, where the
/// picture is and what is free below that.
pub fn picture_tile(
    ui: &mut Ui,
    key: impl std::hash::Hash,
    rect: Rect,
    picture: Preview,
    selected: bool,
    enabled: bool,
) -> (Response, Rect, Rect) {
    let (response, face) = ui.tile(key, rect, selected, enabled);
    let mut inner = face.inset(BORDER);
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
    (response, image, inner)
}

impl Levels {
    /// What stands to the right of the title: the signs, the way to the ending
    /// and the number of stars. Returns whether the ending was asked for, and
    /// whether there was room for the signs.
    fn corner(&self, cx: &mut Context) -> (bool, bool) {
        let earned = cx.core.campaign.is_ending_earned(&cx.core.progress);
        let (stars, of) = cx.core.campaign.stars(&cx.core.progress);
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        let safe = ui.safe();
        let height = if compact { 44.0 } else { 52.0 };
        let mut row = safe.inset_xy(if compact { 18.0 } else { 40.0 }, 0.0);
        row = Rect {
            y: safe.y + if compact { 10.0 } else { 24.0 },
            h: height,
            ..row
        };
        let title = TextStyle::new(if compact { 24.0 } else { 32.0 }).display();
        let title = ui.measure(t("levels.title"), &title, f32::INFINITY).x;
        row.cut_left(height + 16.0 + title + 24.0);

        let text = format!("{stars} / {of}");
        let style = TextStyle::new(20.0).bold().right().tabular();
        let width = ui.measure(&text, &style, f32::INFINITY).x;
        ui.label(row.cut_right(width + 1.0), &text, style);
        row.cut_right(8.0);
        let color = ui.theme.accent;
        ui.paint.icon(Icon::Star, row.cut_right(24.0), 24.0, color);
        let mut watch = false;
        if earned {
            row.cut_right(14.0);
            let place = row.cut_right(height).center_fit(Vec2::splat(44.0));
            let button = IconButton::new(Icon::Trophy, t("levels.ending"));
            watch = button.show(ui, place).clicked;
            cx.core.mark("ending", place);
        }
        row.cut_right(if compact { 16.0 } else { 28.0 });
        let room = stars::legend_width(ui) <= row.w;
        if room {
            stars::legend(ui, row);
        }
        (watch, room)
    }

    /// Tells somebody who has solved everything before there was an ending, or
    /// left before it, that there is one. Returns whether it was asked for.
    fn offer(&self, cx: &mut Context, area: &mut Rect) -> bool {
        if !cx.core.campaign.is_ending_due(&cx.core.progress) {
            return false;
        }
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        let height = if compact { 46.0 } else { 56.0 };
        let card = area.cut_top(height);
        area.cut_top(if compact { 8.0 } else { 14.0 });
        let id = ui.id("offer");
        let (mut watch, mut never) = (false, false);
        let mut marks = Vec::new();
        ui.entrance(id, 0.35, vec2(0.0, -14.0), |ui| {
            let (accent, radius) = (ui.theme.accent, ui.theme.radius_control);
            ui.paint.gradient(
                card,
                radius,
                Color::hex(0x43351c).alpha(0.94),
                Color::hex(0x241d12).alpha(0.94),
            );
            ui.paint.border(card, radius, 1.5, accent.alpha(0.65));
            let mut row = card.inset_xy(if compact { 10.0 } else { 16.0 }, 0.0);
            let icon = row.cut_left(28.0);
            ui.paint.icon(Icon::Trophy, icon, 24.0, accent);
            row.cut_left(10.0);
            let close = row
                .cut_right(height)
                .center_fit(Vec2::splat(height.min(44.0)));
            let button = IconButton::new(Icon::Close, t("levels.offer_later"));
            never = button.kind(ButtonKind::Ghost).show(ui, close).clicked;
            row.cut_right(6.0);
            let button = Button::primary(t("levels.offer_watch"))
                .icon(Icon::Play)
                .text_size(if compact { 14.0 } else { 16.0 });
            let tall = height - if compact { 8.0 } else { 12.0 };
            let width = button.width(ui, tall);
            let place = row.cut_right(width).center_fit(vec2(width, tall));
            watch = button.show(ui, place).clicked;
            row.cut_right(12.0);
            let style = TextStyle::new(if compact { 14.0 } else { 17.0 });
            let count = cx.core.campaign.entries.len().to_string();
            let text = tf("levels.offer", &[("count", &count)]);
            ui.label(row, &text, style.bold().fit(0.7));
            marks = vec![("offer:watch", place), ("offer:close", close)];
        });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if never {
            // The button with the trophy stays.
            let campaign = cx.core.campaign.clone();
            cx.core.change_progress(|p| campaign.note_ending(p));
        }
        watch
    }

    /// Chapters with what was collected in them.
    fn tabs(&mut self, cx: &mut Context, area: &mut Rect) {
        let compact = cx.ui.is_compact();
        let core = &mut *cx.core;
        let chapters = &core.campaign.chapters;
        if chapters.len() < 2 {
            return;
        }
        let names: Vec<&str> = chapters.iter().map(|c| c.name.text()).collect();
        let counts: Vec<(u32, u32)> = chapters
            .iter()
            .map(|c| core.campaign.stars_in(c.levels.clone(), &core.progress))
            .collect();
        let texts: Vec<String> = counts.iter().map(|(s, of)| format!("{s} / {of}")).collect();
        let notes = texts.iter().zip(&counts).enumerate();
        let notes: Vec<TabNote> = notes
            .map(|(index, (text, (stars, of)))| {
                let done = core.campaign.is_chapter_done(index, &core.progress);
                TabNote {
                    icon: match done {
                        true if stars == of => Icon::Trophy,
                        true => Icon::Check,
                        false => Icon::Star,
                    },
                    text,
                    bright: done,
                }
            })
            .collect();
        let bar = area.cut_top(if compact { 46.0 } else { 56.0 });
        let widest = if compact { 190.0 } else { 220.0 };
        let bar = Rect {
            w: bar.w.min(widest * names.len() as f32),
            ..bar
        };
        Tabs::new("chapters", &mut self.chapter, &names)
            .notes(&notes)
            .show(cx.ui, bar);
        let count = names.len();
        for (index, tab) in bar.columns(count, 0.0).enumerate() {
            core.mark(format!("chapter:{}", index + 1), tab);
        }
        area.cut_top(if compact { 8.0 } else { 16.0 });
    }

    /// One level. Returns whether it was chosen.
    fn card(&self, ui: &mut Ui, core: &mut Core, index: usize, rect: Rect) -> bool {
        let compact = ui.is_compact();
        let open = core.campaign.is_open(index, &core.progress);
        let entry = &core.campaign.entries[index];
        let achieved = core.progress.of(&entry.id);
        let picture = core.pictures.get(&entry.id, || {
            (entry.level.room.clone(), entry.level.machine.clone())
        });
        let next = index == self.next && open && !achieved.solved;
        let key = ("level", index);
        let (response, image, mut caption) =
            picture_tile(ui, key, rect, picture.into(), next, open);
        if response.clicked && !open {
            ui.toast(ToastKind::Info, t("levels.why_locked"));
        }
        if open {
            let size = if compact { 22.0 } else { 25.0 };
            let place = image.inset(5.0).place(
                pf_ui::Anchor::BottomRight,
                vec2(stars::badge_width(size), size + 4.0),
            );
            stars::badge(ui, place, achieved);
            if achieved.solved
                && let Some(text) = stars::missing(achieved)
            {
                ui.tooltip(&response, &text);
            }
        } else {
            ui.paint
                .circle(image.center(), 24.0, Color::BLACK.alpha(0.6));
            let tint = Color::WHITE.alpha(0.8);
            ui.paint.icon(Icon::Lock, image, 26.0, tint);
        }
        caption = caption.inset_xy(4.0, 0.0);
        let number = format!("{}", index + 1);
        let style = TextStyle::new(if compact { 18.0 } else { 23.0 }).display();
        let (number_color, color) = if open {
            (ui.theme.accent, ui.theme.text)
        } else {
            (ui.theme.text_faint, ui.theme.text_faint)
        };
        let room = if compact { 28.0 } else { 36.0 };
        // From 100 on, numbers are wider.
        let wide = ui.measure(&number, &style, f32::INFINITY).x + 7.0;
        let column = caption.cut_left(wide.max(room));
        ui.label(column, &number, style.color(number_color));
        let title = if open {
            entry.level.text(i18n::current().code()).title.to_string()
        } else {
            t("levels.locked").to_owned()
        };
        let style = TextStyle::new(if compact { 13.5 } else { 16.0 })
            .bold()
            .wrap()
            .max_lines(2)
            .line_height(1.2)
            .color(color);
        ui.label(caption, &title, style);
        response.clicked && open
    }
}

impl Screen for Levels {
    fn show(&mut self, cx: &mut Context) -> Go {
        scrim(cx.ui, 0.80);
        let (back, mut area) = header(cx, t("levels.title"));
        let compact = cx.ui.is_compact();
        let (mut watch, explained) = self.corner(cx);
        let last = cx.core.campaign.chapters.len().saturating_sub(1);
        self.chapter = self.chapter.min(last);
        self.tabs(cx, &mut area);
        watch |= self.offer(cx, &mut area);
        let Some(chapter) = cx.core.campaign.chapters.get(self.chapter) else {
            return if back { Go::Back } else { Go::Stay };
        };

        let levels = chapter.levels.clone();
        let count = levels.len();
        let gap = Shelf::gap(compact);
        // Room for the shadow and for a card that lifts itself.
        const LIFT: f32 = 4.0;
        let shelf = Shelf::new(count, area.size() - vec2(0.0, 2.0 * LIFT), compact);
        let used = shelf.height(count, gap) + 2.0 * LIFT;
        if shelf.fits {
            // Above the middle looks like the middle.
            area.cut_top(((area.h - used) * 0.4).max(0.0).round());
            let mut below = area;
            below.cut_top(used + 10.0);
            if !explained && below.h >= 24.0 && stars::legend_width(cx.ui) <= below.w {
                let width = stars::legend_width(cx.ui);
                let place = below.cut_top(24.0).center_fit(vec2(width, 24.0));
                stars::legend(cx.ui, place);
            }
        }
        let key = ("levels", self.chapter);
        if std::mem::take(&mut self.seek) && levels.contains(&self.next) {
            let row = (self.next - levels.start) / shelf.columns;
            let top = row as f32 * (shelf.card.y + gap);
            let offset = top - (area.h - shelf.card.y) * 0.5;
            cx.ui
                .scroll_jump(key, offset.clamp(0.0, (used - area.h).max(0.0)));
        }
        let mut chosen = None;
        let mut marks = Vec::new();
        let core = &mut *cx.core;
        ScrollArea::vertical(key, used).show(cx.ui, area, |ui, content| {
            let list = ui.id("tiles");
            let content = content.inset_ltrb(0.0, LIFT, 0.0, 0.0);
            for (slot, index) in levels.enumerate() {
                let rect = shelf.cell(slot, count, content, gap);
                if !rect.intersects(ui.paint.clip()) {
                    continue;
                }
                ui.stagger(list, slot, vec2(0.0, 26.0), |ui| {
                    if self.card(ui, core, index, rect) {
                        chosen = Some(index);
                    }
                });
                marks.push((format!("level:{}", index + 1), rect));
            }
        });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if watch {
            return Go::Open(Box::new(Ending::new(cx.core)));
        }
        if let Some(play) = chosen.and_then(|i| Workshop::new(cx.core, Source::Campaign(i))) {
            return Go::Open(Box::new(play));
        }
        if back { Go::Back } else { Go::Stay }
    }

    fn resume(&mut self, core: &mut Core) {
        self.look(core);
    }

    fn is_level_list(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: Vec2 = vec2(1200.0, 530.0);
    const PHONE: Vec2 = vec2(924.0, 300.0);
    const TABLET: Vec2 = vec2(944.0, 580.0);

    #[test]
    fn few_levels_fill_the_space_in_even_rows() {
        let columns = |count, space, compact| {
            let shelf = Shelf::new(count, space, compact);
            assert!(shelf.fits, "{count} in {space}");
            assert!(shelf.height(count, Shelf::gap(compact)) <= space.y);
            shelf.columns
        };
        assert_eq!(columns(8, DESKTOP, false), 4);
        assert_eq!(columns(8, PHONE, true), 4);
        assert_eq!(columns(8, vec2(1840.0, 890.0), false), 4);
        assert_eq!(columns(10, DESKTOP, false), 5);
        assert_eq!(columns(10, PHONE, true), 5);
        assert_eq!(columns(9, PHONE, true), 5);
        assert_eq!(columns(5, DESKTOP, false), 3);
        assert_eq!(columns(9, TABLET, false), 3);
        assert_eq!(columns(1, DESKTOP, false), 1);
    }

    #[test]
    fn many_levels_are_scrolled_and_stay_large() {
        for (space, compact) in [(DESKTOP, false), (PHONE, true), (TABLET, false)] {
            for count in [20, 30, 47] {
                let shelf = Shelf::new(count, space, compact);
                assert!(!shelf.fits && shelf.card.x >= 160.0, "{shelf:?}");
                assert!(shelf.card.y < 0.65 * space.y, "{shelf:?}");
                let gap = Shelf::gap(compact);
                assert!(shelf.columns as f32 * (shelf.card.x + gap) - gap <= space.x);
            }
        }
        // The card that offers the ending leaves room for two rows.
        let offered = Shelf::new(8, PHONE - vec2(0.0, 54.0), true);
        assert_eq!((offered.columns, offered.fits), (4, true));
        // Even where a row is almost as high as the space.
        let low = Shelf::new(8, vec2(884.0, 236.0), true);
        assert_eq!((low.columns, low.fits), (4, false));
        // Whatever the window is like, there is an answer.
        for space in [Vec2::ZERO, vec2(100.0, 2000.0), vec2(3000.0, 10.0)] {
            assert!(Shelf::new(8, space, false).columns >= 1);
        }
    }

    #[test]
    fn a_short_last_row_stands_in_the_middle() {
        let area = Rect::new(0.0, 0.0, 1200.0, 530.0);
        let shelf = Shelf::new(5, area.size(), false);
        let cell = |slot| shelf.cell(slot, 5, area, 18.0);
        let middle = (cell(3).x + cell(4).right()) * 0.5;
        assert!((middle - 600.0).abs() < 2.0 && cell(3).y > cell(2).bottom());
        assert!((cell(1).center().x - 600.0).abs() < 2.0);
    }
}
