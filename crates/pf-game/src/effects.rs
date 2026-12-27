//! Particles, flashes and camera shake that accompany what the machine does.

use glam::{Vec2, Vec3, Vec4, vec2, vec3};
use pf_core::PartId;
use pf_core::part::PartKind;
use pf_core::sim::{CatMood, MaterialClass};
use pf_core::{Machine, PartView, SimEvent};
use pf_models::Emit;
use pf_scene::{Particle, ParticleKind, PointLight};
use std::f32::consts::TAU;

/// Enough for two explosions at once; the oldest go first.
const MOST: usize = 900;

#[derive(Clone, Copy, Debug)]
struct Speck {
    kind: ParticleKind,
    pos: Vec3,
    velocity: Vec3,
    size: f32,
    /// Size gained per second.
    growth: f32,
    rotation: f32,
    spin: f32,
    color: Vec3,
    alpha: f32,
    age: f32,
    life: f32,
    gravity: f32,
    drag: f32,
    seed: f32,
}

impl Speck {
    fn advance(&mut self, dt: f32) {
        self.age += dt;
        self.velocity.y -= self.gravity * dt;
        self.velocity *= (-self.drag * dt).exp();
        self.pos += self.velocity * dt;
        self.rotation += self.spin * dt;
        self.size += self.growth * dt;
    }
}

#[derive(Clone, Copy, Debug)]
struct Flash {
    pos: Vec3,
    color: Vec3,
    radius: f32,
    left: f32,
    life: f32,
}

/// The smoke behind a burning rocket, or the dust behind a running cat.
#[derive(Clone, Copy, Debug)]
struct Trail {
    part: PartId,
    /// Where it came from at the last frame.
    nozzle: Vec2,
    /// Puffs that are due, not yet a whole one.
    due: f32,
}

/// Metres between the puffs of a trail, which are at least twice as large.
const PUFF_GAP: f32 = 0.11;
/// Puffs per second of a rocket that something holds back.
const PUFF_RATE: f32 = 18.0;
/// Puffs per frame, however far a rocket came.
const MOST_PUFFS: f32 = 40.0;
/// Metres between the puffs behind a cat, and the speed below which it raises none.
const DUST_GAP: f32 = 0.35;
const DUST_SPEED: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct Effects {
    specks: Vec<Speck>,
    flashes: Vec<Flash>,
    /// 0 to 1.
    trauma: f32,
    clock: f32,
    random: u32,
    trails: Vec<Trail>,
    /// Whether all paper is of gold, for what is perfect.
    pub golden: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            specks: Vec::new(),
            flashes: Vec::new(),
            trauma: 0.0,
            clock: 0.0,
            random: 0x2f6e_2b1d,
            trails: Vec::new(),
            golden: false,
        }
    }
}

const CONFETTI: [Vec3; 6] = [
    vec3(0.95, 0.12, 0.10),
    vec3(1.0, 0.62, 0.05),
    vec3(0.10, 0.62, 0.25),
    vec3(0.08, 0.35, 0.95),
    vec3(0.75, 0.15, 0.75),
    vec3(0.95, 0.90, 0.80),
];

const GOLD: [Vec3; 4] = [
    vec3(1.0, 0.66, 0.12),
    vec3(1.0, 0.80, 0.34),
    vec3(0.86, 0.46, 0.05),
    vec3(1.0, 0.93, 0.72),
];

impl Effects {
    pub fn clear(&mut self) {
        self.specks.clear();
        self.flashes.clear();
        self.trails.clear();
        self.trauma = 0.0;
    }

    pub fn is_idle(&self) -> bool {
        self.specks.is_empty() && self.flashes.is_empty()
    }

    /// Random number from 0 to 1. The effects never influence the machine.
    fn chance(&mut self) -> f32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        (self.random >> 8) as f32 / (1u32 << 24) as f32
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.chance()
    }

    /// Random direction, mostly in the machine plane.
    fn direction(&mut self) -> Vec3 {
        let angle = self.between(0.0, TAU);
        let depth = self.between(-0.35, 0.6);
        vec3(angle.cos(), angle.sin(), depth)
    }

    /// Colour of a piece of confetti.
    fn paper(&mut self) -> Vec3 {
        let colors: &[Vec3] = if self.golden { &GOLD } else { &CONFETTI };
        let pick = (self.chance() * colors.len() as f32) as usize;
        colors[pick.min(colors.len() - 1)]
    }

    fn add(&mut self, speck: Speck) {
        if self.specks.len() >= MOST {
            self.specks.remove(0);
        }
        self.specks.push(speck);
    }

    fn speck(&mut self, kind: ParticleKind, pos: Vec2) -> Speck {
        Speck {
            kind,
            pos: pos.extend(0.25),
            velocity: Vec3::ZERO,
            size: 0.1,
            growth: 0.0,
            rotation: self.between(0.0, TAU),
            spin: 0.0,
            color: Vec3::ONE,
            alpha: 1.0,
            age: 0.0,
            life: 1.0,
            gravity: 0.0,
            drag: 1.0,
            seed: self.chance(),
        }
    }

    fn sparks(&mut self, pos: Vec2, count: usize, speed: f32, color: Vec3) {
        for _ in 0..count {
            let velocity = self.direction() * self.between(0.3, 1.0) * speed;
            let life = self.between(0.25, 0.7);
            let size = self.between(0.03, 0.06);
            let speck = self.speck(ParticleKind::Spark, pos);
            self.add(Speck {
                velocity,
                life,
                size,
                color: color * 5.0,
                gravity: 7.0,
                drag: 1.2,
                ..speck
            });
        }
    }

    fn smoke(&mut self, pos: Vec2, count: usize, spread: f32, size: f32, shade: f32) {
        for _ in 0..count {
            let velocity = self.direction() * self.between(0.2, 1.0) * spread;
            let (life, size) = (self.between(0.7, 1.8), size * self.between(0.6, 1.2));
            let spin = self.between(-0.8, 0.8);
            let speck = self.speck(ParticleKind::Smoke, pos);
            self.add(Speck {
                velocity: velocity + Vec3::Y * 0.35,
                life,
                size,
                growth: size * 1.1,
                spin,
                color: Vec3::splat(shade),
                alpha: 0.42,
                gravity: -0.35,
                drag: 2.4,
                ..speck
            });
        }
    }

    fn chips(&mut self, pos: Vec2, count: usize, speed: f32, size: f32, colors: &[Vec3]) {
        for _ in 0..count {
            let velocity = self.direction() * self.between(0.35, 1.0) * speed + Vec3::Y * 1.2;
            let (life, size) = (self.between(0.7, 1.5), size * self.between(0.5, 1.2));
            let spin = self.between(-9.0, 9.0);
            let pick = (self.chance() * colors.len() as f32) as usize;
            let speck = self.speck(ParticleKind::Debris, pos);
            self.add(Speck {
                velocity,
                life,
                size,
                spin,
                color: colors[pick.min(colors.len() - 1)],
                gravity: 9.0,
                drag: 0.8,
                ..speck
            });
        }
    }

    fn flash(&mut self, pos: Vec2, color: Vec3, radius: f32, life: f32) {
        self.flashes.push(Flash {
            pos: pos.extend(1.0),
            color,
            radius,
            left: life,
            life,
        });
    }

    fn shake(&mut self, amount: f32) {
        self.trauma = (self.trauma + amount).min(1.0);
    }

    /// Reacts to an event. `machine` tells what the parts were at the start.
    pub fn event(&mut self, event: &SimEvent, machine: &Machine) {
        const WARM: Vec3 = vec3(1.0, 0.55, 0.18);
        const COLD: Vec3 = vec3(0.45, 0.72, 1.0);
        let kind_of = |part| machine.part(part).map(|p| p.kind);
        match *event {
            SimEvent::Impact {
                pos,
                a,
                b,
                strength,
                mass,
            } => {
                let metal = [a, b].iter().all(|m| *m == MaterialClass::Metal);
                if metal && strength > 4.0 {
                    self.sparks(pos, (strength as usize).min(10), 0.5 * strength, WARM);
                } else if strength > 2.2 && mass > 0.3 {
                    let count = 1 + (strength * 0.6) as usize;
                    self.smoke(pos, count.min(6), 0.7, 0.16, 0.55);
                }
                if mass > 5.0 && strength > 5.0 {
                    self.shake(0.02 * strength);
                }
            }
            SimEvent::BalloonPopped { pos, .. } => {
                let red = [vec3(0.85, 0.05, 0.06), vec3(0.65, 0.02, 0.04)];
                self.chips(pos, 16, 4.0, 0.16, &red);
                self.smoke(pos, 3, 0.8, 0.3, 0.8);
            }
            SimEvent::Explosion { pos, radius, .. } => {
                self.flash(pos, WARM * 90.0, radius * 4.0, 0.45);
                for _ in 0..26 {
                    let velocity = self.direction() * self.between(0.5, 1.0) * radius * 2.2;
                    let (life, size) = (self.between(0.25, 0.6), self.between(0.5, 1.1));
                    let speck = self.speck(ParticleKind::Fire, pos);
                    self.add(Speck {
                        velocity,
                        life,
                        size,
                        growth: 0.8,
                        color: WARM * 3.0,
                        drag: 3.5,
                        ..speck
                    });
                }
                self.smoke(pos, 22, radius * 1.4, 0.7, 0.16);
                self.sparks(pos, 46, radius * 4.5, WARM);
                self.shake(0.75);
            }
            SimEvent::PartShattered { part, pos } => match kind_of(part) {
                Some(PartKind::BrickWall) => {
                    let brick = [vec3(0.42, 0.13, 0.08), vec3(0.5, 0.2, 0.12)];
                    self.chips(pos, 34, 5.5, 0.2, &brick);
                    self.smoke(pos, 10, 1.8, 0.5, 0.45);
                }
                _ => {
                    let wood = [vec3(0.55, 0.32, 0.14), vec3(0.72, 0.48, 0.24)];
                    self.chips(pos, 30, 5.5, 0.18, &wood);
                    self.smoke(pos, 5, 1.4, 0.35, 0.5);
                }
            },
            SimEvent::CannonFired { pos, direction, .. } => {
                self.flash(pos, WARM * 35.0, 5.0, 0.22);
                for _ in 0..14 {
                    let speed = self.between(1.0, 5.0);
                    let aside = self.direction() * 0.6;
                    let life = self.between(0.6, 1.4);
                    let speck = self.speck(ParticleKind::Smoke, pos);
                    self.add(Speck {
                        velocity: direction.extend(0.0) * speed + aside,
                        life,
                        size: 0.3,
                        growth: 0.7,
                        color: Vec3::splat(0.5),
                        alpha: 0.5,
                        gravity: -0.4,
                        drag: 2.8,
                        ..speck
                    });
                }
                self.sparks(pos + direction * 0.2, 16, 5.0, WARM);
                self.shake(0.28);
            }
            SimEvent::RocketLaunched { pos, .. } => {
                self.smoke(pos, 12, 1.6, 0.4, 0.55);
                self.flash(pos, WARM * 14.0, 4.0, 0.3);
            }
            SimEvent::FuseLit { pos, .. } => self.sparks(pos, 14, 2.2, WARM),
            SimEvent::RopeCut { pos, .. } => {
                let fibre = [vec3(0.6, 0.45, 0.26), vec3(0.75, 0.6, 0.38)];
                self.chips(pos, 9, 1.6, 0.07, &fibre);
            }
            SimEvent::GearsJammed { pos, .. } => self.sparks(pos, 22, 3.5, WARM),
            SimEvent::GlovePunched { pos, .. } => self.smoke(pos, 4, 1.2, 0.2, 0.7),
            SimEvent::BellRung { pos, strength, .. } => {
                let golden = vec3(1.0, 0.75, 0.3);
                self.twinkle(pos, 4 + strength.min(6.0) as usize, golden);
            }
            SimEvent::MagnetCaught { pos, .. } => {
                self.sparks(pos, 7, 2.4, COLD);
                self.smoke(pos, 2, 0.6, 0.14, 0.6);
            }
            SimEvent::PowerChanged { part, pos, on } => {
                if on && kind_of(part) == Some(PartKind::Electromagnet) {
                    self.twinkle(pos, 5, COLD);
                }
            }
            SimEvent::LiftArrived { pos, top, .. } => {
                let count = if top { 1 } else { 4 };
                self.smoke(pos, count, 0.6, 0.18, 0.55);
            }
            SimEvent::TimerTicked { pos, left: 0, .. } => {
                self.twinkle(pos, 8, vec3(1.0, 0.75, 0.3));
            }
            SimEvent::CatMoodChanged { pos, mood, .. } => match mood {
                CatMood::Scared => self.smoke(pos - Vec2::Y * 0.4, 6, 1.1, 0.2, 0.6),
                CatMood::Pleased => self.twinkle(pos, 7, vec3(1.0, 0.35, 0.6)),
                _ => {}
            },
            _ => {}
        }
    }

    /// Small lights that drift away, for something nice.
    pub fn twinkle(&mut self, pos: Vec2, count: usize, color: Vec3) {
        for _ in 0..count {
            let velocity = self.direction() * self.between(0.5, 1.8);
            let (life, size) = (self.between(0.4, 1.0), self.between(0.10, 0.22));
            let speck = self.speck(ParticleKind::Glow, pos);
            self.add(Speck {
                velocity: velocity + Vec3::Y * 0.5,
                life,
                size,
                color: color * 2.0,
                drag: 1.5,
                ..speck
            });
        }
    }

    /// Paper shot up from the lower corners of an area.
    pub fn poppers(&mut self, lo: Vec2, hi: Vec2, count: usize) {
        let size = hi - lo;
        for i in 0..count {
            let left = i % 2 == 0;
            let pos = Vec2::new(if left { lo.x } else { hi.x }, lo.y);
            let side = if left { 1.0 } else { -1.0 };
            let velocity = vec3(
                side * self.between(0.15, 1.3) * size.x,
                self.between(0.9, 2.6) * size.y,
                self.between(-0.5, 1.0),
            );
            let (life, size) = (self.between(2.5, 4.5), self.between(0.11, 0.2));
            let spin = self.between(-7.0, 7.0);
            let color = self.paper();
            let speck = self.speck(ParticleKind::Debris, pos);
            self.add(Speck {
                pos: pos.extend(1.0),
                velocity,
                life,
                size,
                spin,
                color,
                gravity: 6.0,
                drag: 2.2,
                ..speck
            });
        }
    }

    /// Paper rain over an area given by its corners.
    pub fn confetti(&mut self, lo: Vec2, hi: Vec2, count: usize) {
        for _ in 0..count {
            let pos = Vec2::new(self.between(lo.x, hi.x), hi.y + self.between(-0.2, 2.5));
            let velocity = vec3(self.between(-0.8, 0.8), self.between(-1.5, 0.5), 0.0);
            let (life, size) = (self.between(3.0, 5.5), self.between(0.10, 0.19));
            let spin = self.between(-6.0, 6.0);
            let depth = self.between(0.4, 1.6);
            let color = self.paper();
            let speck = self.speck(ParticleKind::Debris, pos);
            self.add(Speck {
                pos: pos.extend(depth),
                velocity,
                life,
                size,
                spin,
                color,
                gravity: 2.6,
                drag: 1.6,
                ..speck
            });
        }
    }

    /// Trails of what moves under its own power. A fast rocket gets as many
    /// puffs as its way is long, so that the trail has no gaps.
    pub fn follow(&mut self, parts: &[PartView], dt: f32) {
        let before = std::mem::take(&mut self.trails);
        for view in parts {
            if view.kind == PartKind::RobotCat && view.power > 0.8 {
                self.raise_dust(view, &before, dt);
                continue;
            }
            if view.kind != PartKind::Rocket || !view.burning || view.pose < 1.0 {
                continue;
            }
            let down = Vec2::from_angle(view.angle - TAU / 4.0);
            let nozzle = view.pos + down * 0.75;
            let last = before.iter().find(|t| t.part == view.id);
            let (from, left) = last.map_or((nozzle, 0.0), |t| (t.nozzle, t.due));
            let fresh = from.distance(nozzle) / PUFF_GAP + PUFF_RATE * dt;
            let due = (left + fresh).min(MOST_PUFFS);
            for n in 1..=due as usize {
                // Those that were due first are the closest to the old place.
                let way = ((n as f32 - left) / fresh.max(1e-6)).clamp(0.0, 1.0);
                let at = from.lerp(nozzle, way);
                let first = self.specks.len();
                self.smoke(at, 1, 0.5, 0.28, 0.6);
                if n % 2 == 0 {
                    self.sparks(at, 1, 1.5, vec3(1.0, 0.6, 0.2));
                }
                // They are already as old as they would be.
                for speck in self.specks.iter_mut().skip(first) {
                    speck.advance((1.0 - way) * dt);
                }
            }
            self.trails.push(Trail {
                part: view.id,
                nozzle,
                due: due.fract(),
            });
        }
    }

    /// Little clouds where the wheels of a cat were.
    fn raise_dust(&mut self, view: &PartView, before: &[Trail], dt: f32) {
        let side = if view.flip { 1.0 } else { -1.0 };
        let paws = view.pos + Vec2::from_angle(view.angle).rotate(vec2(0.4 * side, -0.42));
        let last = before.iter().find(|t| t.part == view.id);
        let (from, mut due) = last.map_or((paws, 0.0), |t| (t.nozzle, t.due));
        let way = from.distance(paws);
        if way > DUST_SPEED * dt {
            due += way / DUST_GAP;
        }
        for _ in 0..(due as usize).min(3) {
            self.smoke(paws, 1, 0.35, 0.15, 0.62);
        }
        self.trails.push(Trail {
            part: view.id,
            nozzle: paws,
            due: due.fract(),
        });
    }

    pub fn update(&mut self, dt: f32) {
        self.clock += dt;
        self.trauma = (self.trauma - 1.7 * dt).max(0.0);
        for flash in &mut self.flashes {
            flash.left -= dt;
        }
        self.flashes.retain(|f| f.left > 0.0);
        for speck in &mut self.specks {
            speck.advance(dt);
            // Chips come to rest on the floor.
            if speck.kind == ParticleKind::Debris && speck.pos.y < 0.03 && speck.velocity.y < 0.0 {
                speck.pos.y = 0.03;
                speck.velocity *= vec3(0.5, -0.2, 0.5);
                speck.spin *= 0.5;
            }
        }
        self.specks.retain(|s| s.age < s.life);
    }

    /// Offset of the camera in metres.
    pub fn shake_offset(&self) -> Vec2 {
        let strength = 0.22 * self.trauma * self.trauma;
        Vec2::new(
            (self.clock * 71.0).sin() + (self.clock * 43.0).sin() * 0.6,
            (self.clock * 63.0).cos() + (self.clock * 37.0).sin() * 0.6,
        ) * strength
    }

    pub fn emit(&self, out: &mut Emit) {
        for speck in &self.specks {
            let t = speck.age / speck.life;
            let fade = match speck.kind {
                ParticleKind::Smoke => (1.0 - t) * (t * 9.0).min(1.0),
                ParticleKind::Debris => ((1.0 - t) * 5.0).min(1.0),
                _ => 1.0 - t * t,
            };
            out.particles.push(Particle {
                kind: speck.kind,
                position: speck.pos,
                velocity: speck.velocity,
                size: speck.size,
                rotation: speck.rotation,
                color: Vec4::from((speck.color, speck.alpha * fade)),
                seed: speck.seed,
            });
        }
        for flash in &self.flashes {
            let t = flash.left / flash.life;
            out.lights.push(PointLight {
                position: flash.pos,
                color: flash.color * t * t,
                radius: flash.radius,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::Placed;

    #[test]
    fn effects_end_by_themselves() {
        let mut effects = Effects::default();
        for _ in 0..40 {
            effects.event(
                &SimEvent::Explosion {
                    part: PartId(1),
                    pos: Vec2::ONE,
                    radius: 2.0,
                },
                &Machine::default(),
            );
        }
        effects.confetti(Vec2::ZERO, Vec2::splat(10.0), 200);
        assert!(effects.specks.len() <= MOST && !effects.is_idle());
        assert!(effects.shake_offset().length() < 0.6);
        for _ in 0..600 {
            effects.update(1.0 / 60.0);
            assert!(effects.specks.iter().all(|s| s.pos.is_finite()));
        }
        assert!(effects.is_idle());
        assert_eq!(effects.shake_offset(), Vec2::ZERO);
    }

    #[test]
    fn rocket_trails_have_no_gaps_at_any_speed_and_frame_rate() {
        let machine = Machine {
            parts: vec![Placed::new(1, PartKind::Rocket, 2.0, 2.0)],
            links: Vec::new(),
        };
        let rest = pf_core::sim::rest_views(&machine).0[0];
        for (speed, fps) in [(2.0, 60.0), (14.0, 60.0), (14.0, 20.0), (40.0, 30.0)] {
            let mut effects = Effects::default();
            let dt = 1.0 / fps;
            for frame in 0..(0.5 * fps) as usize {
                let view = PartView {
                    burning: true,
                    pose: 1.0,
                    pos: rest.pos + Vec2::Y * speed * dt * frame as f32,
                    ..rest
                };
                effects.follow(&[view], dt);
            }
            let smoke = effects.specks.iter();
            let smoke = smoke.filter(|s| s.kind == ParticleKind::Smoke);
            let mut heights: Vec<f32> = smoke.map(|s| s.pos.y).collect();
            heights.sort_by(f32::total_cmp);
            let gap = heights.windows(2).map(|w| w[1] - w[0]).fold(0.0, f32::max);
            assert!(gap < 0.22, "{gap} m at {speed} m/s and {fps} fps");
            assert!(effects.specks.len() < MOST / 2);
        }
    }

    #[test]
    fn a_rocket_that_is_held_back_smokes_too() {
        let machine = Machine {
            parts: vec![Placed::new(1, PartKind::Rocket, 2.0, 2.0)],
            links: Vec::new(),
        };
        let view = PartView {
            burning: true,
            pose: 1.0,
            ..pf_core::sim::rest_views(&machine).0[0]
        };
        let mut effects = Effects::default();
        for _ in 0..60 {
            effects.follow(&[view], 1.0 / 60.0);
        }
        assert!((15..60).contains(&effects.specks.len()));
        effects.follow(&[], 1.0 / 60.0);
        assert!(effects.trails.is_empty());
    }

    #[test]
    fn only_a_running_cat_raises_dust() {
        let machine = Machine {
            parts: vec![Placed::new(1, PartKind::RobotCat, 2.0, 0.45)],
            links: Vec::new(),
        };
        let rest = pf_core::sim::rest_views(&machine).0[0];
        for (speed, wanted) in [(0.0, 0..1), (2.6, 5..10)] {
            let mut effects = Effects::default();
            for frame in 0..60 {
                let view = PartView {
                    power: 1.0,
                    pos: rest.pos + Vec2::X * speed * frame as f32 / 60.0,
                    ..rest
                };
                effects.follow(&[view], 1.0 / 60.0);
            }
            assert!(wanted.contains(&effects.specks.len()));
            effects.follow(&[rest], 1.0 / 60.0);
            assert!(effects.trails.is_empty());
        }
    }

    #[test]
    fn gentle_contacts_raise_no_dust() {
        let mut effects = Effects::default();
        effects.event(
            &SimEvent::Impact {
                pos: Vec2::ZERO,
                a: MaterialClass::Wood,
                b: MaterialClass::Rubber,
                strength: 0.8,
                mass: 1.0,
            },
            &Machine::default(),
        );
        assert!(effects.is_idle());
    }
}
