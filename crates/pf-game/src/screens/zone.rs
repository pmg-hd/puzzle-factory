//! The moment between two chapters: the one that was completed gets its stamp,
//! then a shutter closes on it with the name of the next.

use super::flourish::{STAMP, award, moving, rays, shutter, stamp};
use crate::campaign::Campaign;
use crate::i18n::t;
use crate::save::Progress;
use crate::sound::Sound;
use glam::{Vec2, vec2};
use pf_audio::{Play, Sfx, Stinger};
use pf_scene::Color;
use pf_ui::{Icon, Rect, TextStyle, Ui, ease_out, ease_out_back, segment};

/// When the stamp comes down, and when the shutter does, in seconds.
const STAMPED: f32 = 1.0;
const CLOSES: f32 = 2.3;
/// How long the shutter takes to close, and how long it stays so.
const CLOSING: f32 = 0.34;
const CLOSED: f32 = 1.0;

/// A completed chapter.
pub struct Zone {
    name: String,
    stars: u32,
    of: u32,
    /// The chapter to go on with.
    next: Option<String>,
    /// The level that follows, or none for the list of levels.
    pub then: Option<usize>,
    time: f32,
}

impl Zone {
    /// The chapter of a level that was just solved. `then` is the level that
    /// the player goes on with.
    pub fn new(
        campaign: &Campaign,
        progress: &Progress,
        level: usize,
        then: Option<usize>,
    ) -> Option<Self> {
        let at = campaign.chapter_of(level)?;
        let chapter = &campaign.chapters[at];
        let (stars, of) = campaign.stars_in(chapter.levels.clone(), progress);
        let next = then.and_then(|level| campaign.chapter_of(level));
        let next = next.filter(|next| *next != at);
        Some(Self {
            name: chapter.name.text().to_owned(),
            stars,
            of,
            next: next.map(|next| campaign.chapters[next].name.text().to_owned()),
            then,
            time: 0.0,
        })
    }

    fn end(&self) -> f32 {
        match self.next {
            Some(_) => CLOSES + CLOSING + CLOSED,
            None => CLOSES + 0.2,
        }
    }

    /// One frame. `touched` when the player wants to go on. Returns whether it
    /// is over.
    pub fn show(&mut self, ui: &mut Ui, dt: f32, sound: &Sound, touched: bool) -> bool {
        let before = self.time;
        self.time += dt;
        // The touch that opened it does not end it as well.
        if touched && before > 0.25 {
            self.time = if before < CLOSES && self.next.is_some() {
                CLOSES
            } else {
                self.end()
            };
        }
        let passed = |at: f32| before < at && self.time >= at;
        if before == 0.0 {
            sound.stinger(Stinger::GoalMet);
        }
        // A blow with some weight, and the bell of the time clock.
        if passed(STAMPED + 0.8 * STAMP) {
            sound.play_with(Sfx::UiPlace, Play::gain(1.6).pitched(0.55));
            sound.play_with(Sfx::Bell, Play::gain(0.45));
        }
        if passed(CLOSES) && self.next.is_some() {
            sound.play_with(Sfx::UiTab, Play::gain(0.9).pitched(0.6));
        }
        ui.keep_moving();
        let screen = ui.screen();
        ui.block_pointer(screen);
        self.draw(ui);
        self.time >= self.end()
    }

    fn draw(&self, ui: &mut Ui) {
        let time = self.time;
        let screen = ui.screen();
        let compact = ui.is_compact();
        let grow = if compact {
            1.0
        } else {
            (screen.h / 640.0).clamp(1.1, 2.0)
        };
        let perfect = self.stars == self.of;
        let shade = ease_out(segment(time, 0.0, 0.25));
        ui.paint
            .rect(screen, 0.0, Color::hex(0x07080a).alpha(0.74 * shade));

        // Award, name and stars, one below the other.
        let radius = 50.0 * grow;
        let title = 40.0 * grow;
        let row = 26.0 * grow;
        let gap = 14.0 * grow;
        // The stamp hangs over the edge of the award.
        let below = 27.0 * grow;
        let whole = 2.0 * radius + 1.25 * title + row + below + gap;
        let mut area = ui.safe().center_fit(vec2(ui.safe().w - 32.0, whole));
        let top = area.cut_top(2.0 * radius).center();
        area.cut_top(below);
        let name = area.cut_top(1.25 * title);
        area.cut_top(gap);
        let count = area.cut_top(row);

        // The blow of the stamp shakes everything a little.
        let blow = time - STAMPED - STAMP;
        let shake = if ui.is_motion_full() && (0.0..0.3).contains(&blow) {
            let left = 1.0 - blow / 0.3;
            vec2((blow * 95.0).sin(), (blow * 120.0).cos()) * 4.0 * grow * left * left
        } else {
            Vec2::ZERO
        };
        ui.moved(shake, |ui| {
            if perfect {
                let strength = ease_out(segment(time, 0.2, 0.6));
                let turn = moving(ui, 0.12 * time, 0.0);
                rays(ui, top, 0.6 * screen.h, turn, strength);
            }
            let pop = moving(ui, ease_out_back(segment(time, 0.05, 0.45)), 1.0);
            ui.faded(ease_out(segment(time, 0.05, 0.2)), |ui| {
                ui.zoomed(top, 0.4 + 0.6 * pop, |ui| {
                    let icon = if perfect { Icon::Star } else { Icon::Trophy };
                    award(ui, top, radius, icon, 0.5 * ease_out(time / 3.0));
                });
            });
            let come = |delay: f32| ease_out(segment(time, delay, 0.4));
            let shown = come(0.18);
            ui.faded(shown, |ui| {
                ui.moved(vec2(0.0, moving(ui, 20.0 * (1.0 - shown), 0.0)), |ui| {
                    let style = TextStyle::new(title)
                        .display()
                        .centered()
                        .fit(0.5)
                        .gradient(ui.theme.accent_light, ui.theme.accent);
                    ui.label(name, &self.name, style);
                });
            });
            let shown = come(0.32);
            // The stars are counted while one looks.
            let counted = ease_out(segment(time, 0.35, 0.6));
            let stars = (self.stars as f32 * counted).round() as u32;
            let text = format!("{stars} / {}", self.of);
            ui.faded(shown, |ui| {
                let style = TextStyle::new(0.86 * row).bold().tabular();
                let last = format!("{} / {}", self.of, self.of);
                let width = ui.measure(&last, &style, f32::MAX).x + 1.0;
                let mut line = count.center_fit(vec2(row + 8.0 + width, row));
                let accent = ui.theme.accent;
                ui.paint.icon(Icon::Star, line.cut_left(row), row, accent);
                line.cut_left(8.0);
                ui.label(line, &text, style);
            });
            let (word, color) = if perfect {
                (t("zone.perfect"), ui.theme.accent_light)
            } else {
                (t("zone.complete"), ui.theme.success)
            };
            let place = top + vec2(0.0, 0.84 * radius);
            stamp(ui, place, 24.0 * grow, word, color, time - STAMPED);
        });

        if let Some(next) = &self.next {
            let closed = 0.5 * ease_out(segment(time, CLOSES, CLOSING));
            shutter(ui, closed, |ui, panel| {
                let shown = ease_out(segment(time, CLOSES + 0.14, 0.4));
                let size = 46.0 * grow;
                let width = ui.safe().w - 32.0;
                let middle = Rect::from_center(panel.center(), vec2(width, 1.3 * size));
                let above = middle.translate(vec2(0.0, -0.95 * size));
                let dim = ui.theme.text_dim;
                let small = TextStyle::new(0.4 * size).bold().centered().color(dim);
                // Like the sign at a stop.
                let style = TextStyle::new(size).display();
                let wide = ui.measure(next, &style, f32::MAX).x.min(width - 1.6 * size);
                let sign = vec2((wide + 1.6 * size).max(5.4 * size), 3.6 * size);
                let sign = Rect::from_center(panel.center(), sign);
                let (accent, radius) = (ui.theme.accent, 0.24 * size);
                let shade = Color::BLACK.alpha(0.45);
                ui.paint.shadow(sign, radius, 0.4 * size, shade);
                let (light, dark) = (Color::hex(0x2a2e34), Color::hex(0x16181b));
                ui.paint.gradient(sign, radius, light, dark);
                ui.paint.border(sign, radius, 0.055 * size, accent);
                ui.faded(shown, |ui| {
                    ui.label(above, t("zone.next"), small);
                    let style = TextStyle::new(size)
                        .display()
                        .centered()
                        .fit(0.5)
                        .gradient(ui.theme.accent_light, ui.theme.accent);
                    ui.zoomed(middle.center(), 0.9 + 0.1 * shown, |ui| {
                        ui.label(middle, next, style);
                    });
                    let below = middle.center() + vec2(0.0, 1.0 * size);
                    let arrow = Rect::from_center(below, Vec2::splat(0.7 * size));
                    let accent = ui.theme.accent;
                    let way = vec2(8.0 * segment(time, CLOSES + CLOSING, CLOSED), 0.0);
                    ui.paint
                        .icon(Icon::ArrowRight, arrow.translate(way), 0.7 * size, accent);
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::Achieved;

    fn campaign() -> (Campaign, Progress) {
        let campaign = Campaign::load();
        let mut progress = Progress::default();
        for entry in &campaign.entries[campaign.chapters[0].levels.clone()] {
            let achieved = Achieved {
                solved: true,
                ..Achieved::default()
            };
            progress.levels.insert(entry.id.clone(), achieved);
        }
        (campaign, progress)
    }

    #[test]
    fn it_leads_to_the_next_chapter() {
        let (campaign, progress) = campaign();
        let next = campaign.chapters[1].levels.start;
        let zone = Zone::new(&campaign, &progress, 0, Some(next)).unwrap();
        assert_eq!(zone.name, campaign.chapters[0].name.text());
        assert_eq!(zone.next.as_deref(), Some(campaign.chapters[1].name.text()));
        let count = campaign.chapters[0].levels.len() as u32;
        assert_eq!((zone.stars, zone.of), (count, 3 * count));
        assert!((2.0..=4.0).contains(&zone.end()));
        // To the list, there is no other one to announce.
        let zone = Zone::new(&campaign, &progress, 0, None).unwrap();
        assert!(zone.next.is_none() && (2.0..=4.0).contains(&zone.end()));
        assert!(Zone::new(&campaign, &progress, 999, None).is_none());
    }
}
