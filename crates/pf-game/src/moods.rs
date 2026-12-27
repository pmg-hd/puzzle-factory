//! Signs above robot cats that tell how they feel, as in a comic.

use crate::board::camera::BoardCamera;
use glam::{Vec2, vec2};
use pf_core::sim::CatMood;
use pf_core::{PartId, PartView, SimEvent};
use pf_scene::Color;
use pf_ui::{Rect, TextStyle, Ui, segment};
use std::f32::consts::TAU;

/// Metres from the middle of a cat to its sign.
const ABOVE: f32 = 0.85;
/// Seconds that a sign stays.
const STAYS: f32 = 1.5;
/// Seconds that a snore takes to rise and fade.
const SNORE: f32 = 3.0;

#[derive(Clone, Copy, Debug)]
struct Feeling {
    cat: PartId,
    mood: CatMood,
    before: CatMood,
    /// Seconds since the mood changed.
    age: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Moods {
    feelings: Vec<Feeling>,
    clock: f32,
}

impl Moods {
    pub fn clear(&mut self) {
        self.feelings.clear();
        self.clock = 0.0;
    }

    pub fn event(&mut self, event: &SimEvent) {
        let SimEvent::CatMoodChanged { part, mood, .. } = *event else {
            return;
        };
        let known = self.feelings.iter().position(|f| f.cat == part);
        let before = known.map_or(CatMood::Asleep, |i| self.feelings.swap_remove(i).mood);
        self.feelings.push(Feeling {
            cat: part,
            mood,
            before,
            age: 0.0,
        });
    }

    pub fn update(&mut self, dt: f32) {
        self.clock += dt;
        for feeling in &mut self.feelings {
            feeling.age += dt;
        }
    }

    pub fn draw(&self, ui: &mut Ui, camera: &BoardCamera, parts: &[PartView]) {
        // Letters that move everywhere are what some people switch off.
        let calm = !ui.is_motion_full();
        ui.clipped(camera.view(), |ui| {
            for view in parts {
                let Some(mood) = view.mood() else { continue };
                let feeling = self.feelings.iter().find(|f| f.cat == view.id);
                let (age, before) = feeling.map_or((f32::MAX, mood), |f| (f.age, f.before));
                let side = if view.flip { -1.0 } else { 1.0 };
                let head = |up: f32| camera.to_screen(view.pos + vec2(0.25 * side, up));
                let unit = (0.42 / camera.metres_per_pixel()).clamp(17.0, 40.0);
                match mood {
                    CatMood::Asleep if view.power < 0.1 => {
                        // Not all cats breathe at the same time.
                        let clock = self.clock + 0.7 * view.id.0 as f32;
                        snore(ui, head(0.55), side, unit, if calm { 0.0 } else { clock });
                    }
                    CatMood::Asleep => {}
                    _ if age < STAYS => {
                        let grown = if calm { 1.0 } else { segment(age, 0.0, 0.14) };
                        let jump = if calm { 0.0 } else { pop(age) };
                        let fade = 1.0 - segment(age, STAYS - 0.35, 0.35);
                        let at = head(ABOVE) - vec2(0.0, jump * unit * 0.4);
                        sign(ui, at, unit * grown, fade, mood, before);
                    }
                    _ => {}
                }
            }
        });
    }
}

/// Height of a hop at the beginning.
fn pop(age: f32) -> f32 {
    (segment(age, 0.0, 0.35) * TAU * 0.5).sin()
}

fn letters(ui: &mut Ui, at: Vec2, text: &str, size: f32, color: Color, alpha: f32) {
    let place = Rect::from_center(at, Vec2::splat(size * 3.0));
    let style = TextStyle::new(size).bold().centered();
    let off = (size * 0.06).max(1.0);
    let ink = Color::BLACK.alpha(0.55 * alpha);
    for shift in [vec2(off, off), vec2(-off, off), vec2(0.0, -off)] {
        ui.label(place.translate(shift), text, style.color(ink));
    }
    ui.label(place, text, style.color(color.alpha(alpha)));
}

/// Three letters that rise one after the other.
fn snore(ui: &mut Ui, from: Vec2, side: f32, unit: f32, clock: f32) {
    let color = Color::hex(0xcfe3ff);
    for index in 0..3 {
        let t = (clock / SNORE + index as f32 / 3.0).fract();
        let sway = (t * TAU).sin() * 0.12;
        let at = from + vec2((0.15 + 0.7 * t + sway) * side, -1.5 * t) * unit;
        // A few sizes only, because each needs its own glyph.
        let size = unit * [0.42, 0.55, 0.7][((t * 3.0) as usize).min(2)];
        let alpha = segment(t, 0.0, 0.15) * (1.0 - segment(t, 0.7, 0.3));
        letters(ui, at, "z", size.round(), color, 0.9 * alpha);
    }
}

fn sign(ui: &mut Ui, at: Vec2, unit: f32, fade: f32, mood: CatMood, before: CatMood) {
    if unit < 4.0 {
        return;
    }
    let (text, color) = match mood {
        CatMood::Asleep => return,
        CatMood::Alert if before == CatMood::Asleep => ("!", Color::hex(0xffd84a)),
        CatMood::Alert => ("?", Color::hex(0xffe9a8)),
        CatMood::Chasing => ("!!", Color::hex(0x9bff7a)),
        CatMood::Scared => ("!!", Color::hex(0x7fd8ff)),
        CatMood::Pleased => return heart(ui, at, unit * 0.62, Color::hex(0xff7fb4).alpha(fade)),
    };
    letters(ui, at, text, unit.round(), color, fade);
}

/// Two circles and a square on its corner.
fn heart(ui: &mut Ui, at: Vec2, size: f32, color: Color) {
    let shape = |ui: &mut Ui, grow: f32, color: Color| {
        let half = size * 0.36;
        let width = 2.0 * (half + grow);
        let low = at + vec2(0.0, size * 0.62);
        for side in [-1.0, 1.0] {
            // A thick line with round ends from the tip to each cheek.
            let cheek = at + vec2(side * half * 0.75, -size * 0.12);
            ui.paint.line(low - vec2(0.0, half), cheek, width, color);
        }
    };
    shape(ui, 2.0, Color::BLACK.alpha(0.5 * color.a));
    shape(ui, 0.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::GameAssets;
    use pf_core::level::Room;
    use pf_core::{Machine, PartKind, Placed};
    use pf_ui::{Fonts, Input};

    #[test]
    fn signs_come_with_a_mood_and_go_again() {
        let machine = Machine {
            parts: vec![Placed::new(7, PartKind::RobotCat, 5.0, 0.5)],
            links: Vec::new(),
        };
        let asleep = pf_core::sim::rest_views(&machine).0[0];
        let mut ui = Ui::new(Fonts::load(&GameAssets).unwrap());
        let mut camera = BoardCamera::new(&Room::default());
        let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
        camera.layout(screen, screen);
        let mut moods = Moods::default();
        let mut drawn = |moods: &Moods, view: PartView| {
            ui.begin(&Input::default());
            moods.draw(&mut ui, &camera, &[view]);
            ui.end().quads.len()
        };
        moods.update(1.0);
        assert!(drawn(&moods, asleep) > 0);
        for mood in [
            CatMood::Alert,
            CatMood::Chasing,
            CatMood::Pleased,
            CatMood::Scared,
        ] {
            moods.event(&SimEvent::CatMoodChanged {
                part: PartId(7),
                pos: Vec2::ZERO,
                mood,
            });
            let view = PartView {
                pose: f32::from(mood as u8),
                power: 1.0,
                ..asleep
            };
            moods.update(0.3);
            assert!(drawn(&moods, view) > 0, "{mood:?}");
            assert_eq!(moods.feelings.len(), 1);
            moods.update(STAYS);
            assert_eq!(drawn(&moods, view), 0, "{mood:?}");
        }
    }
}
