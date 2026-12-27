//! Electromagnets: pull iron things to their face and hold them.
//!
//! The rule is meant to be easy to guess: whatever iron sticks its nose into the
//! field is caught, however heavy it is, and nothing outside feels anything. What
//! has reached the face is nailed to it until the power goes, so it neither
//! trembles nor slides, and only a punch or a blast knocks it off.

use super::event::SimEvent;
use super::physics::Surface;
use super::{DT, Sim};
use crate::math::unit_deg;
use crate::part::PartKind;
use crate::shape::{MAGNET_HALF_WIDTH, MAGNET_POLE, MAGNET_REACH, MAGNET_SPREAD, Role};
use glam::Vec2;

/// Pull in newtons at the end of the field and at the face. A weight takes 100 to
/// lift.
const FAR_FORCE: f32 = 160.0;
const NEAR_FORCE: f32 = 320.0;
/// Speed at which things come flying.
const PULL_SPEED: f32 = 4.0;
/// Share of the missing speed that is made up in a step.
const GRIP: f32 = 0.5;
/// Newtons per second by which the pull grows on something that hardly moves, such as
/// a full bucket, and the speed that counts as moving.
const STRAIN: f32 = 400.0;
const HARDLY: f32 = 0.5;
/// Distance at which the handle of a bucket has arrived.
const HANDLE: f32 = 0.04;
/// Seconds that something knocked off is left alone.
const LOOSE_TIME: f32 = 0.5;
/// Momentum in kg m/s that knocks something off.
const KNOCK: f32 = 8.0;
/// How much further out it keeps pulling what it has begun to pull, so that nothing
/// hops at the edge of the field.
const EDGE: f32 = 0.15;
/// Field at which the magnet starts to hold.
const HOLDS: f32 = 0.5;

impl Sim {
    /// Catches what has arrived and lets go when the power is off.
    pub(super) fn run_magnets(&mut self) {
        let magnets = self.magnets();
        for &magnet in &magnets {
            // Things stop at its face instead of hopping against it.
            self.surfaces[magnet] = Surface::Padded;
        }
        for index in 0..self.parts.len() {
            let part = &mut self.parts[index];
            part.loose = (part.loose - DT).max(0.0);
            if let Some(magnet) = part.held.filter(|_| part.alive) {
                if !self.parts[magnet].on {
                    self.release(index);
                }
                continue;
            }
            if !part.alive || !part.kind().is_magnetic() || part.loose > 0.0 {
                continue;
            }
            let body = part.bodies.main;
            let handle = self.handle_of(index);
            let caught = magnets.iter().copied().find(|magnet| {
                self.parts[*magnet].power >= HOLDS
                    && self.pull_of(*magnet, index).is_some()
                    && (handle.is_some_and(|handle| self.distance(*magnet, handle) < HANDLE)
                        || self.physics.touching(body).any(|tag| {
                            // Things that already stick to it are magnetic as well.
                            tag.role == Role::Pole && tag.part == *magnet
                                || (self.parts.get(tag.part))
                                    .is_some_and(|p| p.held == Some(*magnet))
                        }))
            });
            if let Some(magnet) = caught {
                self.parts[index].held = Some(magnet);
                self.physics.hold(body, true);
                let pos = self.parts[magnet].point(MAGNET_POLE);
                self.events.push(SimEvent::MagnetCaught {
                    part: self.parts[magnet].placed.id,
                    pos,
                    caught: self.parts[index].placed.id,
                });
            }
        }
    }

    /// Magnets that are switched on.
    pub(super) fn magnets(&self) -> Vec<usize> {
        (0..self.parts.len())
            .filter(|i| self.parts[*i].kind() == PartKind::Electromagnet && self.parts[*i].on)
            .collect()
    }

    /// Lets go of something without a push.
    fn release(&mut self, index: usize) {
        let Some(magnet) = self.parts[index].held.take() else {
            return;
        };
        self.physics.hold(self.parts[index].bodies.main, false);
        self.events.push(SimEvent::MagnetReleased {
            part: self.parts[magnet].placed.id,
            pos: self.parts[magnet].point(MAGNET_POLE),
            released: self.parts[index].placed.id,
        });
    }

    /// Knocks a part off its magnet, if a change of its velocity is enough for it.
    pub(super) fn knock_loose(&mut self, index: usize, velocity_change: Vec2) {
        if self.parts[index].held.is_some()
            && velocity_change.length() * self.body_mass(index) > KNOCK
        {
            let magnet = self.parts[index].held;
            self.parts[index].loose = LOOSE_TIME;
            // What hung on it comes off too, and may be caught again.
            for other in 0..self.parts.len() {
                if self.parts[other].held == magnet {
                    self.release(other);
                }
            }
        }
    }

    /// Top of a bucket's handle, which nothing else collides with. It sticks to the
    /// magnet, so that it does not end up inside of it.
    fn handle_of(&self, index: usize) -> Option<Vec2> {
        let part = &self.parts[index];
        let top = part.kind().def().sockets.first()?.pos;
        (part.kind() == PartKind::Bucket).then(|| part.point(top))
    }

    /// Way from something iron to the face of a magnet and how deep it is in the
    /// field from 0 to 1, `None` outside of it.
    pub(super) fn pull_of(&self, magnet: usize, index: usize) -> Option<(Vec2, f32)> {
        let part = &self.parts[index];
        let face = self.parts[magnet].point(MAGNET_POLE);
        let ahead = self.parts[magnet].direction(Vec2::NEG_Y);
        let offset = part.pos - face;
        if offset.length() > MAGNET_REACH + 1.0 {
            return None;
        }
        let margin = if part.drawn { EDGE } else { 0.0 };
        let along = offset.dot(ahead);
        let across = (offset - ahead * along).length();
        let half = 0.5 * part.placed.size().min_element();
        let edge = unit_deg(MAGNET_SPREAD);
        let width = MAGNET_HALF_WIDTH + half + margin;
        if along < -margin || across * edge.x > along.max(0.0) * edge.y + width * edge.x {
            return None;
        }
        let mut gap = self.distance(index, face).max(0.0);
        if let Some(handle) = self.handle_of(index) {
            gap = gap.min(handle.distance(face));
        }
        (gap < MAGNET_REACH + margin).then(|| (-offset, (1.0 - gap / MAGNET_REACH).max(0.0)))
    }

    /// Pulls a part with all magnets and returns their force.
    pub(super) fn attract(&mut self, magnets: &[usize], index: usize, velocity: Vec2) -> Vec2 {
        let pull = self.magnetism(magnets, index, velocity);
        let part = &mut self.parts[index];
        part.drawn = pull != Vec2::ZERO;
        part.strain = if !part.drawn {
            0.0
        } else if velocity.length() < HARDLY {
            (part.strain + STRAIN * DT).min(NEAR_FORCE)
        } else {
            (part.strain - STRAIN * DT).max(0.0)
        };
        pull
    }

    fn magnetism(&self, magnets: &[usize], index: usize, velocity: Vec2) -> Vec2 {
        let part = &self.parts[index];
        let mut force = Vec2::ZERO;
        if !part.kind().is_magnetic() || part.held.is_some() || part.loose > 0.0 {
            return force;
        }
        let mass = self.body_mass(index);
        for &magnet in magnets {
            let Some((way, depth)) = self.pull_of(magnet, index) else {
                continue;
            };
            // Heads straight for the face instead of swinging around it.
            let way = way.normalize_or_zero();
            let missing = way * PULL_SPEED - velocity;
            let weight = Vec2::new(0.0, mass * self.room.gravity);
            let limit = FAR_FORCE + (NEAR_FORCE - FAR_FORCE) * depth;
            let pull = missing * (GRIP * mass / DT) + weight + way * part.strain;
            force += pull.clamp_length_max(limit * self.parts[magnet].power);
        }
        force
    }
}
