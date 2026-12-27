//! Shafts, electricity, wind and everything else that keeps running.

use super::event::SimEvent;
use super::physics::{Medium, Surface};
use super::rotary::DRIVE_SPEED;
use super::{DT, Sim};
use crate::level::LinkKind;
use crate::math::approach;
use crate::part::PartKind;
use crate::shape;
use glam::Vec2;

/// Reach of a fan in metres.
pub(super) const WIND_REACH: f32 = 5.0;
/// Speed of the air right in front of a fan.
const WIND_SPEED: f32 = 9.0;
/// Share of its weight that it takes to get a thing rolling.
const ROLLING_RESISTANCE: f32 = 0.02;
/// Slowest shaft speed that makes a generator deliver.
const GENERATOR_SPEED: f32 = 0.3;
/// Weight the balloon can lift besides itself, in kg.
const BALLOON_LIFT: f32 = 0.4;
const BALLOON_CLIMB_SPEED: f32 = 1.5;
/// Conveyor belts move this fast per rad/s of their shaft: the rollers are
/// geared up so that goods travel at a useful speed.
const CONVEYOR_GEARING: f32 = 2.0;
pub(super) const HAMSTER_TIME: f32 = 15.0;
pub(super) const MOUSE_TIME: f32 = 10.0;
const MOUSE_SPEED: f32 = 2.0;
const MOUSE_WHEEL_RADIUS: f32 = 0.1;
pub(super) const ROCKET_BURN_TIME: f32 = 3.0;
const ROCKET_THRUST: f32 = 45.0;
const ROCKET_TOP_SPEED: f32 = 14.0;

impl Sim {
    /// Works out what runs, and updates speeds and animations.
    pub(super) fn run_machines(&mut self) {
        for part in &mut self.parts {
            if matches!(part.kind(), PartKind::HamsterWheel | PartKind::ToyMouse) {
                part.timer = (part.timer - DT).max(0.0);
            }
        }
        let drives = self.distribute_power();
        for part in self.rotary.step(&drives, DT) {
            let part = &self.parts[part];
            self.events.push(SimEvent::GearsJammed {
                part: part.placed.id,
                pos: part.pos,
            });
        }
        for index in 0..self.parts.len() {
            if self.parts[index].alive {
                self.run_part(index);
            }
        }
        self.run_magnets();
        self.run_cats();
        for link in self.links.iter_mut().flatten() {
            link.live =
                link.link.kind == LinkKind::Wire && self.parts[link.ends[1]].powered && link.alive;
        }
    }

    /// Finds the smallest consistent set of running machines, starting from
    /// the independent sources of energy. A loop such as a generator feeding
    /// the motor that turns it therefore never keeps itself going.
    /// Returns the shafts that are driven and their speeds.
    fn distribute_power(&mut self) -> Vec<(usize, f32)> {
        let count = self.parts.len();
        let wires: Vec<[usize; 2]> = self
            .links
            .iter()
            .flatten()
            .filter(|l| l.alive && l.link.kind == LinkKind::Wire)
            .map(|l| l.ends)
            .collect();
        let gusts = self.gusts();
        let mut powered = vec![false; count];
        let mut drives: Vec<(usize, f32)> = Vec::new();
        let mut turning = vec![false; self.rotary.train_count()];
        loop {
            // Shafts. Windmills need a fan that is running and has spun up.
            drives.clear();
            for (index, part) in self.parts.iter().enumerate() {
                let runs = match part.kind() {
                    PartKind::HamsterWheel => part.timer > 0.0,
                    PartKind::Motor => powered[index],
                    PartKind::Windmill => gusts.iter().any(|&(fan, mill)| {
                        mill == index && powered[fan] && self.parts[fan].power > 0.4
                    }),
                    _ => false,
                };
                if runs {
                    // Clockwise unless flipped.
                    drives.push((index, -DRIVE_SPEED * part.side()));
                }
            }
            for &(part, _) in &drives {
                if let Some(train) = self.rotary.train_of(part) {
                    turning[train] = !self.rotary.is_jammed(train, &drives);
                }
            }
            let delivers = |index: usize| {
                let part = &self.parts[index];
                part.alive
                    && match part.kind() {
                        PartKind::Outlet => true,
                        PartKind::Switch | PartKind::Button => part.on && powered[index],
                        PartKind::Timer => part.on,
                        PartKind::Generator => {
                            self.rotary.train_of(index).is_some_and(|t| turning[t])
                                && self.rotary.speed(index).abs() > GENERATOR_SPEED
                        }
                        PartKind::SolarPanel => self.is_sunlit(index, &powered),
                        _ => false,
                    }
            };
            let new: Vec<usize> = wires
                .iter()
                .filter(|[from, to]| !powered[*to] && delivers(*from))
                .map(|[_, to]| *to)
                .collect();
            if new.is_empty() {
                break;
            }
            for index in new {
                powered[index] = true;
            }
        }
        for index in 0..count {
            let lit =
                self.parts[index].kind() == PartKind::SolarPanel && self.is_sunlit(index, &powered);
            let part = &mut self.parts[index];
            part.powered = powered[index];
            if part.kind() == PartKind::SolarPanel {
                part.on = lit;
            }
        }
        drives
    }

    fn run_part(&mut self, index: usize) {
        let speed = self.rotary.speed(index);
        let velocity = if self.parts[index].kind() == PartKind::ToyMouse {
            self.body_velocity(index)
        } else {
            Vec2::ZERO
        };
        let part = &mut self.parts[index];
        let (id, pos) = (part.placed.id, part.pos);
        let kind = part.kind();
        let running = f32::from(part.timer > 0.0);
        match kind {
            PartKind::Lamp | PartKind::Fan | PartKind::Motor | PartKind::Electromagnet => {
                if part.on != part.powered {
                    part.on = part.powered;
                    self.events.push(SimEvent::PowerChanged {
                        part: id,
                        pos,
                        on: part.on,
                    });
                }
                part.activated |= part.on && (kind != PartKind::Motor || speed.abs() > 0.5);
                let rate = match kind {
                    PartKind::Lamp | PartKind::Electromagnet => 8.0,
                    _ => 1.5,
                };
                part.power = approach(part.power, f32::from(part.on), rate * DT);
                if kind == PartKind::Fan {
                    part.spin += 25.0 * part.power * DT;
                }
            }
            PartKind::Flashlight => {
                part.power = approach(part.power, f32::from(part.on), 10.0 * DT);
            }
            PartKind::Mirror => {
                part.power = approach(part.power, f32::from(part.on), 8.0 * DT);
            }
            PartKind::Lift => self.run_lift(index, speed),
            PartKind::Timer => self.run_timer(index),
            PartKind::SolarPanel => {
                part.activated |= part.on;
                part.power = approach(part.power, f32::from(part.on), 3.0 * DT);
            }
            PartKind::Generator => {
                let output = (speed.abs() / DRIVE_SPEED).min(1.0);
                part.power = approach(part.power, output, 3.0 * DT);
                part.activated |= speed.abs() > GENERATOR_SPEED;
            }
            PartKind::HamsterWheel => {
                part.power = approach(part.power, running, 2.0 * DT);
                part.activated |= part.timer > 0.0;
            }
            PartKind::Windmill => {
                part.power = approach(part.power, (speed.abs() / DRIVE_SPEED).min(1.0), 2.0 * DT);
                part.activated |= speed.abs() > 0.3;
            }
            PartKind::SmallGear | PartKind::LargeGear => {
                part.activated |= speed.abs() > 0.3;
                let radius = shape::gear_radius(kind).unwrap_or(0.0);
                self.surfaces[index] = Surface::Clockwise(-speed * radius);
            }
            PartKind::Conveyor => {
                part.activated |= speed.abs() > 0.3;
                let rollers = speed * CONVEYOR_GEARING;
                self.surfaces[index] = Surface::Clockwise(-rollers * shape::CONVEYOR_RADIUS);
                part.spin += rollers * DT;
            }
            PartKind::ToyMouse => {
                let runs = part.timer > 0.0;
                part.activated |= runs;
                part.caught = (part.caught - DT).max(0.0);
                part.power = approach(part.power, running, 4.0 * DT);
                let heading = part.rot * if part.flip { -1.0 } else { 1.0 };
                let along = velocity.dot(heading);
                // Blocked for a while: turn around.
                part.pose_speed = if runs && along < 0.25 {
                    part.pose_speed + DT
                } else {
                    0.0
                };
                if part.pose_speed > 0.35 {
                    part.pose_speed = 0.0;
                    part.flip = !part.flip;
                }
                self.surfaces[index] = if runs {
                    let up = crate::math::left(part.rot);
                    Surface::Wheels {
                        heading,
                        up,
                        speed: MOUSE_SPEED,
                    }
                } else {
                    Surface::Still
                };
                // Rolling to the right turns the wheels clockwise.
                part.spin -= velocity.dot(part.rot) / MOUSE_WHEEL_RADIUS * DT;
            }
            _ => {}
        }
        if kind != PartKind::Conveyor {
            self.parts[index].spin += speed * DT;
        }
        if kind == PartKind::HamsterWheel {
            self.surfaces[index] = Surface::Clockwise(-speed * 0.8);
        }
    }

    /// Pairs of fans and the windmills they can blow on.
    fn gusts(&self) -> Vec<(usize, usize)> {
        let mut gusts = Vec::new();
        for (mill, part) in self.parts.iter().enumerate() {
            if part.kind() == PartKind::Windmill {
                for fan in 0..self.parts.len() {
                    if self.parts[fan].kind() == PartKind::Fan
                        && self.wind(fan, mill, part.pos).is_some()
                    {
                        gusts.push((fan, mill));
                    }
                }
            }
        }
        gusts
    }

    /// Velocity of the air that a fan at full speed sends to `target` at
    /// `pos`, or `None` when it does not get there.
    fn wind(&self, fan: usize, target: usize, pos: Vec2) -> Option<Vec2> {
        let hub = self.parts[fan].point(shape::FAN_HUB);
        let facing = self.parts[fan].direction(Vec2::X);
        let offset = pos - hub;
        let along = offset.dot(facing);
        let across = (offset - facing * along).length();
        if !(0.0..WIND_REACH).contains(&along) || across > shape::FAN_RADIUS + 0.15 * along + 0.1 {
            return None;
        }
        let distance = offset.length();
        if distance > 1e-3 {
            let hit = self.cast(
                hub,
                offset / distance,
                distance,
                &[fan, target],
                Medium::Wind,
            );
            if hit.is_some() {
                return None;
            }
        }
        Some(facing * WIND_SPEED * (1.0 - along / (WIND_REACH + 1.0)))
    }

    /// Force and torque on every part for the coming step.
    pub(super) fn forces(&mut self) -> Vec<(Vec2, f32)> {
        let fans: Vec<usize> = (0..self.parts.len())
            .filter(|i| self.parts[*i].kind() == PartKind::Fan && self.parts[*i].power > 0.02)
            .collect();
        let magnets = self.magnets();
        let mut forces = vec![(Vec2::ZERO, 0.0); self.parts.len()];
        for index in 0..self.parts.len() {
            if !self.parts[index].alive || !self.parts[index].is_dynamic() {
                continue;
            }
            let velocity = self.body_velocity(index);
            let mass = self.body_mass(index);
            let gravity = self.room.gravity;
            let (mut force, mut torque) = (Vec2::ZERO, 0.0);
            for &fan in &fans {
                if let Some(wind) = self.wind(fan, index, self.parts[index].pos) {
                    let wind = wind * self.parts[fan].power;
                    let slip = wind - velocity * 0.5;
                    let size = self.parts[index].placed.size().y;
                    // Heavy things have a lot of friction to overcome.
                    let grip = 1.0 / (1.0 + mass * mass * 0.25);
                    force += slip * slip.length() * 0.35 * size * size * grip;
                }
            }
            // Nor does a draught get a bowling ball rolling.
            if force.length() < ROLLING_RESISTANCE * mass * gravity.abs() {
                force = Vec2::ZERO;
            }
            force += self.attract(&magnets, index, velocity);
            let part = &self.parts[index];
            match part.kind() {
                PartKind::Balloon => {
                    let lift = BALLOON_LIFT * gravity;
                    force.y += lift;
                    let drag = lift.abs().max(0.5) / (BALLOON_CLIMB_SPEED * BALLOON_CLIMB_SPEED);
                    // Implicit, because the drag is large for the mass.
                    let slowed =
                        velocity * (-1.0 + 1.0 / (1.0 + drag * velocity.length() * DT / mass));
                    force += slowed * mass / DT;
                    // Light gas on top, knot at the bottom.
                    torque -= part.rot.y * 0.05;
                }
                PartKind::Rocket if part.thrust.is_some_and(|t| t < ROCKET_BURN_TIME) => {
                    let up = crate::math::left(part.rot);
                    let drag =
                        ROCKET_THRUST / (ROCKET_TOP_SPEED * ROCKET_TOP_SPEED) * velocity.length();
                    force += up * ROCKET_THRUST - velocity * drag;
                    // Fins keep it flying straight.
                    let spin = self
                        .physics
                        .body(part.bodies.main)
                        .map_or(0.0, |body| body.angvel());
                    torque -= spin * 2.0;
                }
                PartKind::ToyMouse => {
                    // Weighted so that it ends up on its wheels again.
                    let lean = libm::atan2f(part.rot.y, part.rot.x);
                    if lean.abs() > 1.0 {
                        torque -= lean.signum() * 2.0;
                    }
                }
                PartKind::RobotCat => torque += self.balance_cat(index),
                _ => {}
            }
            forces[index] = (force, torque);
        }
        forces
    }

    /// First thing in the way from `origin` along `dir`.
    pub(super) fn cast(
        &self,
        origin: Vec2,
        dir: Vec2,
        reach: f32,
        ignore: &[usize],
        medium: Medium,
    ) -> Option<(usize, f32)> {
        let is_glass = |part: usize| {
            self.parts
                .get(part)
                .is_some_and(|p| matches!(p.kind(), PartKind::Pipe | PartKind::PipeElbow))
        };
        self.physics
            .cast(origin, dir, reach, ignore, medium, &is_glass)
    }

    /// Whether nothing blocks the straight line between two points.
    pub(super) fn clear(&self, from: Vec2, to: Vec2, ignore: &[usize], medium: Medium) -> bool {
        let offset = to - from;
        let distance = offset.length();
        distance < 1e-3
            || self
                .cast(from, offset / distance, distance, ignore, medium)
                .is_none()
    }
}
