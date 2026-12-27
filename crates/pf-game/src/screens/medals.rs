//! Goals as small round pictures, and the lights that connect them with the
//! things in the room.

use crate::pictures;
use glam::{Vec2, vec2};
use pf_core::{Goal, Machine, PartKind, StockKind};
use pf_scene::Color;
use pf_ui::{Icon, Rect, Ui, ease_in_out};

/// What stands for one side of a goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Part(PartKind),
    /// A marked area.
    Area,
}

/// What a goal is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Medal {
    /// The part that has to get somewhere.
    pub what: Option<PartKind>,
    /// How many of them.
    pub count: u32,
    /// Where it has to get, or what something has to happen to.
    pub target: Sign,
}

impl Medal {
    pub fn new(goal: &Goal, machine: &Machine) -> Option<Self> {
        let kind = |id| machine.part(id).map(|p| p.kind);
        let count = match *goal {
            Goal::Collect { count, .. } => count,
            _ => 1,
        };
        let (what, target) = match *goal {
            Goal::Inside { part, container } => (kind(part), Sign::Part(kind(container)?)),
            Goal::Collect {
                kind: what,
                container,
                ..
            } => (Some(what), Sign::Part(kind(container)?)),
            Goal::Activate { part } | Goal::Destroy { part } => (None, Sign::Part(kind(part)?)),
            Goal::Reach { part, .. } => (kind(part), Sign::Area),
        };
        Some(Self {
            what,
            count,
            target,
        })
    }
}

/// Radius in which medals are designed. Others are the same picture scaled, so
/// that a medal may change its size without new glyphs.
const RADIUS: f32 = 24.0;

/// Draws a medal. `done` runs from 0 to 1 when the goal is met, and may
/// overshoot.
pub fn medal(ui: &mut Ui, center: Vec2, radius: f32, sign: Sign, done: f32) {
    ui.placed(Vec2::ZERO, center, radius / RADIUS, |ui| {
        let t = ui.theme();
        let (top, bottom) = (Color::hex(0x3a3e45), Color::hex(0x17191c));
        let rim = t.accent.mix(t.success, done.clamp(0.0, 1.0));
        let (light, success) = (t.accent_light, t.success);
        ui.paint.shadow(
            around(center, RADIUS - 3.0),
            RADIUS,
            7.0,
            Color::BLACK.alpha(0.55),
        );
        ui.paint.circle_gradient(center, RADIUS, top, bottom);
        match sign {
            Sign::Part(kind) => {
                let index = pictures::icon(StockKind::Part(kind));
                ui.paint
                    .thumbnail(around(center, 19.0), index, Color::WHITE);
            }
            Sign::Area => ui.paint.icon(Icon::Flag, around(center, 14.0), 26.0, light),
        }
        ui.paint.ring(center, RADIUS, 2.5, rim);
        if done > 0.01 {
            let badge = center + Vec2::splat(RADIUS * 0.66);
            ui.placed(Vec2::ZERO, badge, done, |ui| {
                ui.paint.circle(badge, 13.0, Color::hex(0x14251a));
                ui.paint.circle(badge, 11.5, success);
                ui.paint
                    .icon(Icon::Check, around(badge, 9.0), 17.0, Color::WHITE);
            });
        }
    });
}

/// Square with half the side `half` around a point.
pub fn around(center: Vec2, half: f32) -> Rect {
    Rect::from_center(center, Vec2::splat(2.0 * half))
}

/// Seconds that a light is on its way.
pub const FLIGHT: f32 = 0.5;
/// How much later its tail arrives.
const TAIL: f32 = 0.22;

/// A light with a tail that flies in a bow from one point to another. `time`
/// counts the seconds since it set out.
pub fn comet(ui: &mut Ui, from: Vec2, to: Vec2, time: f32, color: Color) {
    if time <= 0.0 || time >= FLIGHT + TAIL || !ui.is_motion_full() {
        return;
    }
    let way = to - from;
    // To the side on which it does not sag.
    let side = if way.x < 0.0 { way.perp() } else { -way.perp() };
    let bend = (from + to) * 0.5 + side * 0.18;
    // So close together that the tail is one line also where it is fastest.
    let pieces = (way.length() / 6.0).clamp(14.0, 80.0) as usize;
    for piece in (0..pieces).rev() {
        let back = piece as f32 / pieces as f32;
        let t = (time - TAIL * back) / FLIGHT;
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        let t = ease_in_out(t);
        let at = from.lerp(bend, t).lerp(bend.lerp(to, t), t);
        let left = 1.0 - back;
        if piece == 0 {
            ui.paint
                .shadow(around(at, 5.0), 5.0, 13.0, color.alpha(0.75));
        }
        ui.paint
            .circle(at, 1.0 + 4.5 * left, color.alpha(left * left));
    }
}

/// A row of medals in a bar or on a card.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row {
    /// Middle of the first one.
    first: Vec2,
    pitch: f32,
    pub radius: f32,
    pub count: usize,
}

impl Row {
    /// More than this many would leave no room for words.
    pub const MOST: usize = 4;

    /// Starts at the left edge of `area`. The second value is the width.
    pub fn left(area: Rect, radius: f32, count: usize) -> (Self, f32) {
        let count = count.min(Self::MOST);
        let pitch = 2.0 * radius + 5.0;
        let row = Self {
            first: vec2(area.x + radius, area.center().y),
            pitch,
            radius,
            count,
        };
        (row, count as f32 * pitch)
    }

    /// Where the medal of a goal is; those without one share the last.
    pub fn center(&self, index: usize) -> Vec2 {
        let slot = index.min(self.count.saturating_sub(1)) as f32;
        self.first + vec2(self.pitch * slot, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{PartId, Placed};

    #[test]
    fn medals_show_what_has_to_happen() {
        let machine = Machine {
            parts: vec![
                Placed::new(1, PartKind::BowlingBall, 1.0, 1.0),
                Placed::new(2, PartKind::Basket, 4.0, 1.0),
            ],
            links: Vec::new(),
        };
        let (part, container) = (PartId(1), PartId(2));
        let medal = |goal: Goal| Medal::new(&goal, &machine);
        assert_eq!(
            medal(Goal::Inside { part, container }),
            Some(Medal {
                what: Some(PartKind::BowlingBall),
                count: 1,
                target: Sign::Part(PartKind::Basket),
            })
        );
        let area = Goal::Reach {
            part,
            min: Vec2::ZERO,
            max: Vec2::ONE,
        };
        assert_eq!(medal(area).unwrap().target, Sign::Area);
        // A level from a file may be about parts that are not there.
        assert_eq!(medal(Goal::Destroy { part: PartId(9) }), None);
    }

    #[test]
    fn goals_beyond_the_last_medal_share_it() {
        let area = Rect::new(10.0, 0.0, 300.0, 60.0);
        let (row, width) = Row::left(area, 15.0, 9);
        assert_eq!((row.count, width), (4, 140.0));
        assert_eq!(row.center(0), vec2(25.0, 30.0));
        assert_eq!(row.center(8), row.center(3));
        assert!(Row::left(area, 15.0, 0).0.center(0).is_finite());
    }
}
