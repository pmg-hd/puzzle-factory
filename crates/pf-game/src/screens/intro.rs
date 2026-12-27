//! Announces a level: its name, what has to be done, and where in the room.
//! Then everything flies to its place in the bar at the top.
//!
//! None of it can be touched, so whatever the player does reaches the workshop
//! and only makes the announcement leave early.

use super::calmest;
use super::medals::{FLIGHT, Medal, Row, Sign, comet, medal};
use crate::input::Frame;
use crate::sound::Sound;
use glam::{Vec2, vec2};
use pf_audio::{Play, Sfx};
use pf_core::PartKind;
use pf_scene::Color;
use pf_ui::{
    Anchor, Icon, Motion, Rect, TextStyle, Ui, ease_in_out, ease_out, ease_out_back, segment,
};
use std::ops::Range;

/// When things appear, in seconds.
const TITLE: f32 = 0.14;
const RULE: f32 = 0.30;
const WORDS: f32 = 0.40;
/// From one word to the next, and all of them at most.
const WORD: (f32, f32) = (0.035, 0.5);
/// From one goal to the next.
const GOAL: f32 = 0.22;
/// From a goal on the card to the light that shows its place.
const SHOW: f32 = 0.30;
/// How long the rings run that spread from the place of a goal.
const RIPPLES: f32 = 1.25;
/// How long the way to the bar takes, and when the player is in a hurry.
const LEAVE: (f32, f32) = (0.55, 0.28);
/// How long everything fades when motion is reduced.
const FADE: f32 = 0.15;
/// How dark the room gets.
const DIM: f32 = 0.62;

/// Seconds to read a text of so many letters.
fn reading(letters: usize, goals: usize) -> f32 {
    let more = goals.saturating_sub(1).min(3) as f32 * 0.4;
    (1.6 + 0.045 * letters as f32).clamp(2.5, 4.0) + more
}

/// One goal of the level.
pub struct Item {
    pub medal: Medal,
    /// What to do, in one sentence.
    pub text: String,
}

pub struct Words {
    /// Chapter and number.
    pub place: String,
    pub title: String,
    pub objective: String,
    pub items: Vec<Item>,
}

/// Something in the room that the announcement is about.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub rect: Rect,
    pub radius: f32,
    /// The goal whose place this is, or none for a part that has to get there.
    pub goal: Option<usize>,
}

/// Where the parts of the announcement end up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Landing {
    pub title: Rect,
    pub objective: Rect,
    /// Sizes of the two texts.
    pub sizes: Vec2,
    pub medals: Row,
}

pub struct Intro {
    words: Words,
    time: f32,
    /// When it leaves unless the player is faster.
    until: f32,
    /// Seconds since it began to leave, and how long that takes.
    leaving: Option<(f32, f32)>,
    card: Option<Card>,
    /// How many goals were heard.
    heard: usize,
}

impl Intro {
    pub fn new(words: Words) -> Self {
        let count = words.objective.split_whitespace().count();
        let goals = words.items.len();
        let shown = WORDS + goals_after(count) + goals.min(Row::MOST) as f32 * GOAL + SHOW + FLIGHT;
        let read = WORDS + reading(words.objective.chars().count(), goals);
        Self {
            words,
            time: 0.0,
            until: read.max(shown + 0.8),
            leaving: None,
            card: None,
            heard: 0,
        }
    }

    /// Lets time pass. Returns false when it is over.
    pub fn update(&mut self, ui: &mut Ui, dt: f32, sound: &Sound) -> bool {
        if ui.motion() == Motion::Off {
            return false;
        }
        // Not behind the curtain.
        if ui.is_holding() {
            return true;
        }
        if let Some((time, length)) = &mut self.leaving {
            *time += dt;
            ui.keep_moving();
            return *time < *length;
        }
        if self.time == 0.0 {
            sound.play_with(Sfx::UiPlace, Play::gain(0.55).pitched(0.8));
        }
        self.time += dt;
        let goals = self.words.items.len().min(Row::MOST);
        if self.heard < goals && self.time > self.arrival(self.heard) {
            // Each one a step higher than the one before.
            let pitch = 1.0 + 0.18 * self.heard as f32;
            sound.play_with(Sfx::UiPick, Play::gain(0.8).pitched(pitch));
            self.heard += 1;
        }
        // While it is read, nothing has to be drawn again.
        if self.time < self.settled(goals) {
            ui.keep_moving();
        }
        if self.time >= self.until {
            self.leave(LEAVE.0, ui);
            sound.play_with(Sfx::UiTab, Play::gain(0.7));
        }
        true
    }

    /// Makes room at once because the player wants to do something.
    pub fn hurry(&mut self, ui: &Ui) {
        if self.leaving.is_none() {
            self.leave(LEAVE.1, ui);
        }
    }

    fn leave(&mut self, length: f32, ui: &Ui) {
        let length = if ui.is_motion_full() { length } else { FADE };
        self.leaving = Some((0.0, length));
    }

    /// Whether it still waits for the player to read it.
    pub fn is_open(&self) -> bool {
        self.leaving.is_none()
    }

    /// How far it is on the way to the bar.
    fn way(&self) -> f32 {
        self.leaving
            .map_or(0.0, |(time, length)| (time / length).min(1.0))
    }

    /// How much of the text in the bar is there.
    pub fn landed(&self) -> f32 {
        segment(self.way(), 0.72, 0.26)
    }

    /// When the light of a goal reaches its place.
    fn arrival(&self, goal: usize) -> f32 {
        self.goal_start(goal) + SHOW + FLIGHT * 0.9
    }

    /// When nothing moves any more until it leaves.
    fn settled(&self, goals: usize) -> f32 {
        self.arrival(goals.saturating_sub(1)) + RIPPLES
    }

    fn goal_start(&self, goal: usize) -> f32 {
        let words = self.words.objective.split_whitespace().count();
        WORDS + goals_after(words) + GOAL * goal.min(Row::MOST - 1) as f32
    }

    /// Darkens the room except for what matters. Belongs below the controls.
    pub fn draw_room(&self, ui: &mut Ui, view: Rect, spots: &mut Vec<Spot>) {
        let full = ui.is_motion_full();
        let fade = if full { 0.3 } else { FADE };
        let dim = ease_out(self.time / fade) * (1.0 - ease_in_out(self.way()));
        let color = Color::hex(0x07080a).alpha(DIM * dim);
        // How far the light of each place is open.
        let open = |spot: &Spot| {
            let goal = spot.goal.unwrap_or_default();
            if full {
                segment(self.time, self.arrival(goal), 0.32)
            } else {
                1.0
            }
        };
        let rings: Vec<(Spot, f32)> = spots.iter().map(|s| (*s, open(s))).collect();
        spots.retain_mut(|spot| {
            let open = ease_out_back(open(spot));
            let size = spot.rect.size() * open;
            spot.rect = Rect::from_center(spot.rect.center(), size);
            spot.radius *= open;
            open > 0.02
        });
        ui.clipped(view, |ui| {
            veil(ui, view, spots, color);
            let accent = ui.theme().accent;
            for (spot, open) in &rings {
                if spot.goal.is_none() || *open <= 0.0 {
                    continue;
                }
                let ring = accent.alpha(dim * open);
                let size = ease_out_back(*open);
                let rect = Rect::from_center(spot.rect.center(), spot.rect.size() * size);
                ui.paint.border(rect, spot.radius * size, 3.0, ring);
                if full {
                    let goal = spot.goal.unwrap_or_default();
                    let since = self.time - self.arrival(goal);
                    let light = accent.alpha(0.9 * dim);
                    ui.ripple(spot.rect, spot.radius, since / 0.7, light);
                    let second = (since - 0.45) / (RIPPLES - 0.45);
                    ui.ripple(spot.rect, spot.radius, second, light);
                }
            }
        });
    }

    /// Draws the words above everything but dialogs.
    pub fn draw_card(
        &mut self,
        ui: &mut Ui,
        view: Rect,
        landing: &Landing,
        spots: &[Spot],
        hidden: impl Fn(Rect) -> f32,
    ) {
        if self.card.as_ref().is_none_or(|card| card.view != view) {
            self.card = Some(Card::new(ui, view, &self.words, hidden));
        }
        let Some(card) = &self.card else {
            return;
        };
        ui.popup(|ui| {
            if ui.is_motion_full() {
                self.draw_moving(ui, card, landing, spots);
            } else {
                let shown = ease_out(self.time / FADE) * (1.0 - self.way());
                ui.faded(shown, |ui| card.draw_still(ui, &self.words));
            }
        });
    }

    fn draw_moving(&self, ui: &mut Ui, card: &Card, landing: &Landing, spots: &[Spot]) {
        let way = ease_in_out(self.way());
        // What has no place in the bar goes first, and the rest gives way to
        // the text that is already there.
        let gone = 1.0 - segment(self.way(), 0.0, 0.35);
        let rest = 1.0 - segment(self.way(), 0.56, 0.22);
        let shown = |start: f32, length: f32| segment(self.time, start, length);

        let glow = ease_out(shown(0.0, 0.35)) * gone;
        card.draw_shade(ui, glow);
        let place = ease_out(shown(0.06, 0.3));
        ui.faded(place * gone, |ui| {
            ui.moved(vec2(0.0, 10.0 * (1.0 - place)), |ui| {
                card.draw_place(ui, &self.words.place);
            });
        });
        let title = shown(TITLE, 0.42);
        let fly = |from: Rect, to: Rect, scale: f32| {
            // Texts on the card are centred, and those in the bar are not.
            let half = from.w * scale * 0.5;
            let to = vec2(to.x + half, to.center().y);
            (to - from.center()) * way
        };
        let scale = 1.0 + (landing.sizes.x / card.title_size - 1.0) * way;
        let offset = fly(card.title, landing.title, landing.sizes.x / card.title_size);
        let entry = 0.72 + 0.28 * ease_out_back(title);
        ui.faded(ease_out(title * 1.6) * rest, |ui| {
            ui.placed(offset, card.title.center(), scale * entry, |ui| {
                card.draw_title(ui, &self.words.title);
            });
        });
        card.draw_rule(ui, ease_out(shown(RULE, 0.4)), gone);

        let scale = landing.sizes.y / card.text_size;
        let offset = fly(card.text, landing.objective, scale);
        let count = card.words.len().max(1) as f32;
        let step = WORD.0.min(WORD.1 / count);
        ui.faded(rest, |ui| {
            let scale = 1.0 + (scale - 1.0) * way;
            ui.placed(offset, card.text.center(), scale, |ui| {
                for (index, word) in card.words.iter().enumerate() {
                    let t = ease_out(shown(WORDS + step * index as f32, 0.32));
                    ui.faded(t, |ui| {
                        ui.moved(vec2(0.0, 16.0 * (1.0 - t)), |ui| {
                            card.draw_word(ui, &self.words.objective, word);
                        });
                    });
                }
            });
        });

        let light = ui.theme().accent_light;
        for (index, tile) in card.tiles.iter().enumerate() {
            let start = self.goal_start(index);
            let t = shown(start, 0.38);
            let entry = ease_out_back(t).max(way);
            let item = &self.words.items[index];
            ui.faded(ease_out(t) * gone, |ui| tile.draw_text(ui, item));
            if let (Some((at, arrow)), Some(kind)) = (tile.what, item.medal.what) {
                ui.faded(ease_out(t) * gone, |ui| {
                    ui.zoomed(at, entry, |ui| tile.draw_what(ui, at, kind, item));
                    tile.draw_arrow(ui, arrow);
                });
            }
            // The one that is flying is the one that stays.
            let to = landing.medals.center(index);
            // First to the side and then up, around the words.
            let side = ease_in_out(segment(self.way(), 0.0, 0.62));
            let up = ease_in_out(segment(self.way(), 0.28, 0.72));
            let center = tile.medal + (to - tile.medal) * vec2(side, up);
            let radius = tile.radius + (landing.medals.radius - tile.radius) * way;
            ui.faded(ease_out(t * 2.0).max(way), |ui| {
                medal(ui, center, radius * entry, item.medal.target, 0.0);
            });
            let since = self.time - start - SHOW;
            let place = spots.iter().find(|s| s.goal == Some(index));
            if let Some(spot) = place {
                ui.faded(gone, |ui| {
                    comet(ui, tile.medal, spot.rect.center(), since, light);
                });
            }
        }
    }
}

/// Seconds from the first word to the first goal.
fn goals_after(words: usize) -> f32 {
    (words as f32 * WORD.0).min(WORD.1) + 0.08
}

/// Whether the player did something that must not have to wait.
pub fn is_touched(frame: &Frame) -> bool {
    let ui = &frame.ui;
    ui.pressed
        || ui.wheel != Vec2::ZERO
        || !(ui.keys.is_empty() && ui.text.is_empty() && frame.keys.is_empty())
        || frame.pan != Vec2::ZERO
        || frame.pinch != 1.0
}

/// Fills `area` except for the places. Every pixel is only drawn once: the area
/// is cut between the places until each has its own piece, and that is the wide
/// border of a hole.
fn veil(ui: &mut Ui, area: Rect, spots: &mut [Spot], color: Color) {
    let bounds = |spots: &[Spot]| {
        let rects = spots.iter().map(|s| s.rect);
        rects.reduce(Rect::union)
    };
    let Some(all) = bounds(spots) else {
        ui.paint.rect(area, 0.0, color);
        return;
    };
    // The widest gap between two places, across or down.
    let mut best = (0.0, 0, false);
    for upright in [false, true] {
        let lo = |s: &Spot| if upright { s.rect.y } else { s.rect.x };
        let hi = |s: &Spot| {
            if upright {
                s.rect.bottom()
            } else {
                s.rect.right()
            }
        };
        spots.sort_by(|a, b| lo(a).total_cmp(&lo(b)));
        let mut end = f32::NEG_INFINITY;
        for (index, spot) in spots.iter().enumerate() {
            if index > 0 && lo(spot) - end > best.0 {
                best = (lo(spot) - end, index, upright);
            }
            end = end.max(hi(spot));
        }
    }
    let (gap, index, upright) = best;
    if gap > 0.0 {
        if !upright {
            spots.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
        }
        let (first, second) = spots.split_at_mut(index);
        let (mut one, mut two) = (area, area);
        if upright {
            let ends = first.iter().map(|s| s.rect.bottom());
            let cut = ends.fold(f32::MIN, f32::max) + gap * 0.5;
            two.cut_top(cut - area.y);
            one.h = two.y - area.y;
        } else {
            let ends = first.iter().map(|s| s.rect.right());
            let cut = ends.fold(f32::MIN, f32::max) + gap * 0.5;
            two.cut_left(cut - area.x);
            one.w = two.x - area.x;
        }
        veil(ui, one, first, color);
        veil(ui, two, second, color);
        return;
    }
    let radius = spots.iter().map(|s| s.radius).fold(0.0, f32::max);
    let around = area.w + area.h + all.w + all.h;
    ui.clipped(area, |ui| {
        ui.paint
            .border(all.expand(around), radius + around, around, color);
        // A soft edge.
        for (step, alpha) in [(0.0, 0.55), (4.0, 0.3), (8.0, 0.12)] {
            let ring = all.inset(step);
            if ring.w > 8.0 && ring.h > 8.0 {
                let radius = (radius - step).max(0.0);
                let width = if step < 8.0 { 4.0 } else { 5.0 };
                ui.paint
                    .border(ring, radius, width, color.alpha(color.a * alpha));
            }
        }
    });
}

/// A goal on the card.
struct Tile {
    medal: Vec2,
    radius: f32,
    /// What has to get there, and the arrow between the two.
    what: Option<(Vec2, Vec2)>,
    /// Empty when the objective says it all.
    label: Rect,
}

impl Tile {
    fn label_style(compact: bool) -> TextStyle {
        TextStyle::new(if compact { 14.0 } else { 17.0 })
            .bold()
            .wrap()
            .max_lines(2)
            .line_height(1.15)
            .shadow(Color::BLACK.alpha(0.7))
    }

    fn draw_text(&self, ui: &mut Ui, item: &Item) {
        if self.label.w > 0.0 {
            let style = Self::label_style(ui.is_compact());
            ui.label(self.label, &item.text, style);
        }
    }

    fn draw_what(&self, ui: &mut Ui, at: Vec2, kind: PartKind, item: &Item) {
        medal(ui, at, self.radius, Sign::Part(kind), 0.0);
        if item.medal.count > 1 {
            let corner = at + Vec2::splat(self.radius * 0.72) * vec2(1.0, -1.0);
            ui.count_badge(corner, item.medal.count);
        }
    }

    fn draw_arrow(&self, ui: &mut Ui, at: Vec2) {
        let color = ui.theme().accent_light;
        let place = Rect::from_center(at, Vec2::splat(24.0));
        ui.paint.icon(Icon::ArrowRight, place, 22.0, color);
    }
}

/// The announcement laid out for one size of the view.
struct Card {
    view: Rect,
    rect: Rect,
    place: Rect,
    title: Rect,
    title_size: f32,
    rule: Rect,
    /// Around the words of the objective.
    text: Rect,
    text_size: f32,
    words: Vec<(Range<usize>, Rect)>,
    tiles: Vec<Tile>,
}

impl Card {
    fn title_style(size: f32) -> TextStyle {
        TextStyle::new(size).display().centered().fit(0.6)
    }

    fn text_style(size: f32) -> TextStyle {
        TextStyle::new(size).bold().shadow(Color::BLACK.alpha(0.75))
    }

    fn new(ui: &mut Ui, view: Rect, words: &Words, hidden: impl Fn(Rect) -> f32) -> Self {
        let compact = ui.is_compact();
        let pick = |small: f32, large: f32| if compact { small } else { large };
        // Large screens are looked at from further away.
        let grow = (view.h / 760.0).clamp(1.0, 1.35);
        let grow = if compact { 1.0 } else { grow };
        let width = (view.w - 32.0).min(pick(600.0, 860.0 * grow));
        let title_size = pick(23.0, 36.0 * grow);
        let text_size = pick(27.0, 42.0 * grow);
        let radius = pick(23.0, 32.0 * grow);

        // The objective, word by word and centred line by line.
        let style = Self::text_style(text_size);
        let line = (text_size * 1.28).round();
        let gap = ui.measure("n n", &style, f32::MAX).x - ui.measure("nn", &style, f32::MAX).x;
        let mut placed: Vec<(Range<usize>, Rect)> = Vec::new();
        let (mut x, mut y, mut first, mut widest) = (0.0, 0.0, 0, 0.0f32);
        let center = |row: &mut [(Range<usize>, Rect)], used: f32| {
            for (_, rect) in row {
                rect.x -= used * 0.5;
            }
        };
        let text = &words.objective;
        // Two lines of about the same length read better than a long and a
        // short one.
        let whole = ui.measure(text, &style, f32::MAX).x;
        let lines = (whole / width).ceil().max(1.0);
        let limit = if lines > 1.0 {
            (whole / lines + 2.2 * text_size).min(width)
        } else {
            width
        };
        for word in text.split_whitespace() {
            let start = word.as_ptr() as usize - text.as_ptr() as usize;
            let w = ui.measure(word, &style, f32::MAX).x;
            if x > 0.0 && x + gap + w > limit {
                center(&mut placed[first..], x);
                widest = widest.max(x);
                (x, y, first) = (0.0, y + line, placed.len());
            }
            let left = if x > 0.0 { x + gap } else { 0.0 };
            placed.push((start..start + word.len(), Rect::new(left, y, w, line)));
            x = left + w;
        }
        center(&mut placed[first..], x);
        widest = widest.max(x);
        let text_height = if text.is_empty() { 0.0 } else { y + line };

        let place_height = pick(20.0, 26.0);
        let title_height = (title_size * 1.12).round();
        let rule_height = pick(14.0, 24.0);
        let tiles_gap = pick(12.0, 24.0);
        let (tiles, tiles_size) = Self::tiles(ui, words, width, radius);
        let below = if tiles.is_empty() {
            0.0
        } else {
            tiles_gap + tiles_size.y
        };
        let height = place_height + title_height + rule_height + text_height + below;
        let title_width = ui
            .measure(&words.title, &Self::title_style(title_size), width)
            .x;
        let used = widest.max(title_width).max(tiles_size.x);
        let size = vec2(
            used.min(width) + pick(28.0, 56.0),
            height + pick(20.0, 44.0),
        );
        let places = [Anchor::Center, Anchor::Top, Anchor::Bottom];
        let rect = calmest(view.inset(pick(4.0, 14.0)), size, &places, hidden);

        let middle = rect.center().x;
        let mut column = rect.center_fit(vec2(rect.w, height));
        let place = column.cut_top(place_height);
        let title = column.cut_top(title_height);
        let title = title.center_fit(vec2(title_width.min(width), title_height));
        let rule = column.cut_top(rule_height);
        let rule = rule.center_fit(vec2(pick(64.0, 96.0), pick(2.0, 3.0)));
        let origin = vec2(middle, column.y);
        for (_, rect) in &mut placed {
            *rect = rect.translate(origin);
        }
        let text = Rect::new(middle - widest * 0.5, column.y, widest, text_height);
        column.cut_top(text_height + tiles_gap);
        let shift = vec2(middle - tiles_size.x * 0.5, column.y);
        let tiles = tiles
            .into_iter()
            .map(|tile| Tile {
                medal: tile.medal + shift,
                what: tile.what.map(|(at, arrow)| (at + shift, arrow + shift)),
                label: tile.label.translate(shift),
                ..tile
            })
            .collect();
        Self {
            view,
            rect,
            place,
            title,
            title_size,
            rule,
            text,
            text_size,
            words: placed,
            tiles,
        }
    }

    /// The goals side by side, and their size together.
    fn tiles(ui: &mut Ui, words: &Words, width: f32, radius: f32) -> (Vec<Tile>, Vec2) {
        let items = &words.items[..words.items.len().min(Row::MOST)];
        let style = Tile::label_style(ui.is_compact());
        // One goal is what the objective says, and neither equal ones nor two
        // pictures with an arrow need words.
        let several = items.iter().any(|item| item.text != items[0].text);
        // Pairs with an arrow need more room to be told apart.
        let pairs = items.iter().any(|item| item.medal.what.is_some());
        let between = radius * if pairs { 2.2 } else { 1.1 };
        let arrow = radius * 1.3;
        let used: f32 = items
            .iter()
            .map(|i| 2.0 * radius + i.medal.what.map_or(0.0, |_| 2.0 * radius + arrow))
            .sum::<f32>()
            + between * items.len().saturating_sub(1) as f32;
        let room = (width - used) / items.len().max(1) as f32 - 12.0;
        let labelled = several && room > 90.0;
        let mut tiles = Vec::new();
        let mut x = 0.0;
        for item in items {
            if !tiles.is_empty() {
                x += between;
            }
            let what = item.medal.what.map(|_| {
                let at = vec2(x + radius, radius);
                x += 2.0 * radius + arrow;
                (at, vec2(x - arrow * 0.5, radius))
            });
            let medal = vec2(x + radius, radius);
            x += 2.0 * radius;
            let mut label = Rect::new(x, 0.0, 0.0, 2.0 * radius);
            if labelled && item.medal.what.is_none() {
                let size = ui.measure(&item.text, &style, room.min(230.0));
                label = Rect::new(x + 11.0, 0.0, size.x + 1.0, 2.0 * radius);
                x = label.right();
            }
            tiles.push(Tile {
                medal,
                radius,
                what,
                label,
            });
        }
        let height = if tiles.is_empty() { 0.0 } else { 2.0 * radius };
        (tiles, vec2(x, height))
    }

    /// Makes the words readable without a box around them.
    fn draw_shade(&self, ui: &mut Ui, strength: f32) {
        // So soft that it has no edges.
        let blur = self.rect.h * 0.42;
        let shade = Color::hex(0x050607).alpha(0.66 * strength);
        let rect = self.rect.inset_xy(0.0, blur * 0.35);
        ui.clipped(self.view, |ui| ui.paint.shadow(rect, blur, blur, shade));
    }

    fn draw_place(&self, ui: &mut Ui, text: &str) {
        let size = if ui.is_compact() { 12.0 } else { 15.0 };
        let style = TextStyle::new(size)
            .bold()
            .tracking(0.16)
            .centered()
            .color(ui.theme().accent);
        ui.label(self.place, text, style);
    }

    fn draw_title(&self, ui: &mut Ui, text: &str) {
        let t = ui.theme();
        let style = Self::title_style(self.title_size);
        let (light, accent) = (t.accent_light, t.accent);
        let area = self.title.inset_xy(-4.0, 0.0);
        let deep = area.translate(vec2(0.0, self.title_size * 0.05));
        ui.label(deep, text, style.color(Color::BLACK.alpha(0.6)));
        ui.label(area, text, style.gradient(light, accent));
    }

    fn draw_rule(&self, ui: &mut Ui, grown: f32, alpha: f32) {
        let (light, dark) = (ui.theme().accent_light, ui.theme().accent_dark);
        let size = vec2(self.rule.w * grown, self.rule.h);
        let rule = Rect::from_center(self.rule.center(), size);
        let (light, dark) = (light.alpha(alpha), dark.alpha(alpha));
        if grown > 0.0 {
            ui.paint.gradient(rule, 1.5, light, dark);
        }
    }

    fn draw_word(&self, ui: &mut Ui, text: &str, (range, rect): &(Range<usize>, Rect)) {
        // A little wider, so that rounding never cuts it.
        let area = Rect {
            w: rect.w + 2.0,
            ..*rect
        };
        ui.label(area, &text[range.clone()], Self::text_style(self.text_size));
    }

    fn draw_still(&self, ui: &mut Ui, words: &Words) {
        self.draw_shade(ui, 1.0);
        self.draw_place(ui, &words.place);
        self.draw_title(ui, &words.title);
        self.draw_rule(ui, 1.0, 1.0);
        for word in &self.words {
            self.draw_word(ui, &words.objective, word);
        }
        for (tile, item) in self.tiles.iter().zip(&words.items) {
            if let (Some((at, arrow)), Some(kind)) = (tile.what, item.medal.what) {
                tile.draw_what(ui, at, kind, item);
                tile.draw_arrow(ui, arrow);
            }
            medal(ui, tile.medal, tile.radius, item.medal.target, 0.0);
            tile.draw_text(ui, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::GameAssets;
    use pf_ui::{Fonts, Input};

    const DT: f32 = 1.0 / 60.0;

    fn words(objective: &str, goals: usize) -> Words {
        let item = |index: usize| Item {
            medal: Medal {
                what: (index == 0).then_some(PartKind::TennisBall),
                count: 2,
                target: Sign::Part(PartKind::Bell),
            },
            text: format!("Goal {index}"),
        };
        Words {
            place: "THE WORKSHOP · 1".into(),
            title: "A title".into(),
            objective: objective.into(),
            items: (0..goals).map(item).collect(),
        }
    }

    fn ui(motion: Motion) -> Ui {
        let mut ui = Ui::new(Fonts::load(&GameAssets).unwrap());
        ui.set_motion(motion);
        ui
    }

    fn begin(ui: &mut Ui, size: Vec2) {
        ui.begin(&Input {
            screen: size,
            scale: 1.0,
            dt: DT,
            ..Input::default()
        });
    }

    /// Seconds until it is over.
    fn lasts(intro: &mut Intro, ui: &mut Ui) -> f32 {
        let frames = (0..1000).find(|_| !intro.update(ui, DT, &Sound::default()));
        frames.expect("it never ends") as f32 * DT
    }

    #[test]
    fn longer_texts_stay_longer() {
        let mut ui = ui(Motion::Full);
        let short = lasts(&mut Intro::new(words("Ring the bell.", 1)), &mut ui);
        let long = lasts(&mut Intro::new(words(&"many words ".repeat(7), 1)), &mut ui);
        assert!((2.5..4.0).contains(&short), "{short}");
        assert!(long > short + 1.0 && long < 6.0, "{long}");
        // An empty one does no harm either.
        assert!(lasts(&mut Intro::new(words("", 0)), &mut ui) < 4.0);
    }

    #[test]
    fn whoever_is_in_a_hurry_does_not_wait() {
        let mut full = ui(Motion::Full);
        let mut intro = Intro::new(words("Ring the bell.", 1));
        assert!(intro.is_open() && intro.landed() == 0.0);
        intro.update(&mut full, DT, &Sound::default());
        intro.hurry(&full);
        assert!(!intro.is_open());
        assert!(lasts(&mut intro, &mut full) <= LEAVE.1 + DT);
        assert_eq!(intro.landed(), 1.0);
        // Pictures made by a script never show it.
        let mut off = ui(Motion::Off);
        assert_eq!(lasts(&mut Intro::new(words("Ring.", 1)), &mut off), 0.0);
    }

    #[test]
    fn only_moving_the_pointer_does_not_end_it() {
        let mut frame = Frame {
            pinch: 1.0,
            ..Frame::default()
        };
        frame.ui.pointer = Some(vec2(50.0, 60.0));
        assert!(!is_touched(&frame));
        frame.ui.pressed = true;
        assert!(is_touched(&frame));
    }

    #[test]
    fn everything_fits_on_every_screen() {
        let long = "Bring both tennis balls into the basket and all of the others elsewhere.";
        for size in [vec2(1036.0, 660.0), vec2(700.0, 330.0), vec2(420.0, 300.0)] {
            for goals in 0..7 {
                let mut ui = ui(Motion::Full);
                begin(&mut ui, size + vec2(200.0, 60.0));
                let view = Rect::new(0.0, 60.0, size.x, size.y);
                let words = words(long, goals);
                let card = Card::new(&mut ui, view, &words, |_| 0.0);
                ui.end();
                let inside = |r: Rect| {
                    assert!(
                        r.x >= view.x - 1.0 && r.right() <= view.right() + 1.0,
                        "{r:?}"
                    );
                    assert!(
                        r.y >= view.y - 1.0 && r.bottom() <= view.bottom() + 1.0,
                        "{r:?}"
                    );
                };
                inside(card.title);
                assert_eq!(card.words.len(), long.split_whitespace().count());
                for (index, (_, rect)) in card.words.iter().enumerate() {
                    inside(*rect);
                    let others = &card.words[..index];
                    assert!(others.iter().all(|(_, o)| !o.inset(0.1).intersects(*rect)));
                }
                for tile in &card.tiles {
                    let size = Vec2::splat(2.0 * tile.radius);
                    inside(Rect::from_center(tile.medal, size));
                    inside(tile.label);
                }
            }
        }
    }

    #[test]
    fn the_veil_leaves_every_place_free_and_covers_the_rest_once() {
        let view = Rect::new(0.0, 0.0, 800.0, 400.0);
        let spot = |x: f32, y: f32| Spot {
            rect: Rect::from_center(vec2(x, y), Vec2::splat(80.0)),
            radius: 40.0,
            goal: Some(0),
        };
        let mut ui = ui(Motion::Full);
        for (mut spots, pieces) in [
            (vec![], 1),
            (vec![spot(200.0, 200.0)], 1),
            (vec![spot(600.0, 100.0), spot(200.0, 100.0)], 2),
            (vec![spot(200.0, 300.0), spot(220.0, 100.0)], 2),
            // Too close to be told apart.
            (vec![spot(200.0, 200.0), spot(230.0, 220.0)], 1),
            (
                vec![spot(600.0, 80.0), spot(610.0, 300.0), spot(90.0, 90.0)],
                3,
            ),
        ] {
            begin(&mut ui, view.size());
            veil(&mut ui, view, &mut spots, Color::BLACK.alpha(0.5));
            let frame = ui.end();
            let areas = frame.batches.iter().map(|b| match b.clip {
                Some(c) => c.w * c.h,
                None => 800 * 400,
            });
            assert_eq!(areas.clone().count(), pieces);
            assert_eq!(areas.sum::<i32>(), 800 * 400);
        }
    }
}
