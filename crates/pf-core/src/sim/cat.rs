//! The robot cat: sleeps, chases mice and is afraid of noise.

use super::event::SimEvent;
use super::physics::{Medium, Surface};
use super::view::CatMood;
use super::{DT, Sim};
use crate::math::{approach, left};
use crate::part::PartKind;
use crate::shape;
use glam::Vec2;

/// How far it sees a mouse and hears a bell or a bang, in metres.
pub(super) const SIGHT: f32 = 5.0;
const HEARING: f32 = 5.0;
/// Cosine of the angle to each side of straight ahead that a sleeping cat minds.
pub(super) const ATTENTION: f32 = 0.7;
const CHASE_SPEED: f32 = 2.6;
const FLEE_SPEED: f32 = 3.0;
/// Seconds that it takes to get up, that it looks around, that it runs on without
/// seeing the mouse, that it runs from a noise and that it enjoys its catch.
const STARTLE_TIME: f32 = 0.4;
const LOOK_TIME: f32 = 2.0;
const SEARCH_TIME: f32 = 1.0;
const FLEE_TIME: f32 = 3.0;
const ENJOY_TIME: f32 = 2.5;
/// Seconds without progress after which a scared cat stays where it is.
const BLOCKED_TIME: f32 = 0.35;
/// Steps between two looks for mice, which cost a ray each.
const LOOK_STEPS: u64 = 6;
/// Height of a mouse above its middle.
const MOUSE_BACK: f32 = 0.2;
/// How far it fishes for a mouse with its paw when something is in between.
const PAW: f32 = 0.6;
/// Slope in radians up to which its tyres grip. A ramp has 0.46.
const STEEPEST: f32 = 0.5;
const WHEEL_RADIUS: f32 = 0.1;
/// Torque in N m that gets it back on its paws, a little more than it takes to roll over the longest side.
const RIGHTING: f32 = 35.0;

/// State of a robot cat.
#[derive(Clone, Copy, Default)]
pub(super) struct Cat {
    pub mood: CatMood,
    /// Seconds in this mood.
    time: f32,
    /// Seconds since it saw the mouse, and without getting anywhere.
    unseen: f32,
    blocked: f32,
}

impl Sim {
    /// Something loud happened: bells and explosions.
    pub(super) fn make_noise(&mut self, pos: Vec2) {
        self.noises.push(pos);
    }

    /// Wakes a sleeping cat.
    pub(super) fn wake_cat(&mut self, index: usize) {
        if self.parts[index].cat.mood == CatMood::Asleep {
            self.set_mood(index, CatMood::Alert);
        }
    }

    fn set_mood(&mut self, index: usize, mood: CatMood) {
        let part = &mut self.parts[index];
        part.cat = Cat {
            mood,
            ..Cat::default()
        };
        part.activated |= matches!(mood, CatMood::Chasing | CatMood::Scared);
        self.events.push(SimEvent::CatMoodChanged {
            part: part.placed.id,
            pos: part.pos,
            mood,
        });
    }

    pub(super) fn run_cats(&mut self) {
        let noises = std::mem::take(&mut self.noises);
        for index in 0..self.parts.len() {
            if self.parts[index].kind() == PartKind::RobotCat && self.parts[index].alive {
                self.run_cat(index, &noises);
            }
        }
    }

    fn run_cat(&mut self, index: usize, noises: &[Vec2]) {
        let part = &mut self.parts[index];
        part.cat.time += DT;
        let pos = part.pos;
        let nearest = noises
            .iter()
            .filter(|noise| noise.distance(pos) < HEARING)
            .min_by(|a, b| a.distance(pos).total_cmp(&b.distance(pos)));
        if let Some(noise) = nearest {
            // From something right above it just runs ahead.
            if (pos.x - noise.x).abs() > 0.05 {
                part.flip = pos.x < noise.x;
            }
            if part.cat.mood == CatMood::Scared {
                (part.cat.time, part.cat.blocked) = (0.0, 0.0);
            } else {
                self.set_mood(index, CatMood::Scared);
            }
        }
        // A mood that has just begun starts from zero.
        let time = self.parts[index].cat.time;
        // Not all cats look in the same step.
        let looks = (self.tick + index as u64).is_multiple_of(LOOK_STEPS);
        match self.parts[index].cat.mood {
            CatMood::Asleep if looks && self.mouse_in_sight(index, true).is_some() => {
                self.set_mood(index, CatMood::Alert);
            }
            CatMood::Alert if looks && time > STARTLE_TIME => {
                if self.mouse_in_sight(index, false).is_some() {
                    self.set_mood(index, CatMood::Chasing);
                } else if time > LOOK_TIME {
                    self.set_mood(index, CatMood::Asleep);
                }
            }
            CatMood::Chasing if looks => match self.mouse_in_sight(index, false) {
                Some(mouse) => self.chase(index, mouse),
                None => {
                    let unseen = &mut self.parts[index].cat.unseen;
                    *unseen += DT * LOOK_STEPS as f32;
                    if *unseen > SEARCH_TIME {
                        self.set_mood(index, CatMood::Alert);
                    }
                }
            },
            CatMood::Scared if time > FLEE_TIME => self.set_mood(index, CatMood::Alert),
            CatMood::Pleased if time > ENJOY_TIME => self.set_mood(index, CatMood::Asleep),
            _ => {}
        }
        self.move_cat(index);
    }

    /// The closest running mouse that a cat can see. A sleeping cat only minds
    /// what is in front of it.
    fn mouse_in_sight(&self, index: usize, ahead: bool) -> Option<usize> {
        let cat = &self.parts[index];
        let side = if cat.flip { -1.0 } else { 1.0 };
        let eyes = cat.pos + crate::math::rotate(cat.rot, shape::CAT_EYES * Vec2::new(side, 1.0));
        let mut best: Option<(f32, usize)> = None;
        for (mouse, part) in self.parts.iter().enumerate() {
            if part.kind() != PartKind::ToyMouse || !part.alive || part.timer <= 0.0 {
                continue;
            }
            let way = part.pos - cat.pos;
            let distance = way.length();
            let seen = distance <= SIGHT
                && best.is_none_or(|(d, _)| distance < d)
                && (!ahead || way.dot(cat.rot * side) > ATTENTION * distance)
                && [0.0, MOUSE_BACK].iter().any(|height| {
                    // A ball in front of it does not hide it.
                    let spot = part.pos + Vec2::new(0.0, *height);
                    self.clear(eyes, spot, &[index, mouse], Medium::Light)
                });
            if seen {
                best = Some((distance, mouse));
            }
        }
        best.map(|(_, mouse)| mouse)
    }

    fn chase(&mut self, index: usize, mouse: usize) {
        let way = self.parts[mouse].pos - self.parts[index].pos;
        let reach = 0.5 * (PartKind::RobotCat.def().size + PartKind::ToyMouse.def().size);
        let paw = if self.parts[index].cat.blocked > BLOCKED_TIME {
            PAW
        } else {
            0.06
        };
        if way.x.abs() < reach.x + paw && way.y.abs() < reach.y + 0.06 {
            // The clockwork stops under its paw.
            let prey = &mut self.parts[mouse];
            (prey.timer, prey.caught) = (0.0, ENJOY_TIME);
            self.set_mood(index, CatMood::Pleased);
            return;
        }
        let part = &mut self.parts[index];
        part.cat.unseen = 0.0;
        // One that is above or below does not make it turn on the spot.
        if way.x.abs() > 0.3 {
            part.flip = way.x < 0.0;
        }
    }

    /// Torque that puts a cat on its paws again.
    pub(super) fn balance_cat(&self, index: usize) -> f32 {
        let part = &self.parts[index];
        let lean = libm::atan2f(part.rot.y, part.rot.x);
        // Weight does the rest. Fading in keeps a cat calm that leans on something.
        let effort = ((lean.abs() - STEEPEST) / 0.3).clamp(0.0, 1.0);
        let spin = (self.physics.body(part.bodies.main)).map_or(0.0, |body| body.angvel());
        -effort * (lean.signum() * RIGHTING + spin * 4.0)
    }

    fn move_cat(&mut self, index: usize) {
        let velocity = self.body_velocity(index);
        // Squeezing under something fixed would only wedge it in.
        let up = left(self.parts[index].rot);
        let ducks = self.parts[index].power > 0.0
            && (self.physics.touching_at(self.parts[index].bodies.main, up))
                .any(|tag| !self.parts.get(tag.part).is_some_and(|p| p.is_dynamic()));
        let part = &mut self.parts[index];
        let heading = part.rot * if part.flip { -1.0 } else { 1.0 };
        let (speed, awake) = match part.cat.mood {
            CatMood::Asleep => (0.0, 0.0),
            CatMood::Alert | CatMood::Pleased => (0.0, 0.5),
            CatMood::Chasing => (CHASE_SPEED, 1.0),
            CatMood::Scared if part.cat.blocked > BLOCKED_TIME => (0.0, 0.5),
            CatMood::Scared => (FLEE_SPEED, 1.0),
        };
        if speed > 0.0 {
            // Turning round at full speed is no obstacle: it only has to brake first.
            let along = velocity.dot(heading);
            if along > 0.25 {
                part.cat.blocked = 0.0;
            } else if along > -0.25 {
                part.cat.blocked += DT;
            }
        }
        part.power = approach(part.power, awake, 4.0 * DT);
        part.spin -= velocity.dot(part.rot) / WHEEL_RADIUS * DT;
        // Standing still, the tyres hold it on a slope. When it has reared up against
        // something, or on anything steeper, it slides back instead.
        let grip = part.rot.x > libm::cosf(STEEPEST) && !ducks;
        self.surfaces[index] = Surface::Tyres {
            heading,
            up,
            speed: if ducks { 0.0 } else { speed },
            grip,
        };
    }
}
