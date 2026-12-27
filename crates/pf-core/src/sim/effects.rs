//! Bumps, triggers, fire and explosions.

use super::event::SimEvent;
use super::machines::{HAMSTER_TIME, MOUSE_TIME, ROCKET_BURN_TIME};
use super::physics::{Medium, ROOM, Tag, Touch, material};
use super::{DT, Sim};
use crate::level::Placed;
use crate::math::{left, point_segment_distance, segment_crossing, segment_distance, unit_deg};
use crate::part::{PartId, PartKind};
use crate::shape::{self, Role, Shape};
use glam::Vec2;

/// Slowest collision that is reported, and the pause between two sounds of
/// the same body.
const IMPACT_SPEED: f32 = 0.4;
const IMPACT_PAUSE: f32 = 0.1;
/// Slowest hit that counts as a bump.
const BUMP_SPEED: f32 = 0.3;
const RING_SPEED: f32 = 0.8;
/// Mass whose weight presses the button.
const BUTTON_LOAD: f32 = 0.3;

/// Trampoline: share of the speed that is returned, slowest landing that is
/// thrown back at all, and how fast it is thrown at least and at most.
const BOUNCE_RETURN: f32 = 0.96;
const BOUNCE_THRESHOLD: f32 = 0.25;
const BOUNCE_MIN: f32 = 3.0;
const BOUNCE_MAX: f32 = 18.0;

/// Punch: momentum in kg m/s and speed limit.
const PUNCH_IMPULSE: f32 = 35.0;
const PUNCH_SPEED: f32 = 9.0;
const PUNCH_TIME: f32 = 0.09;

/// Seconds a rope withstands a flame, and how close the flame must be.
const ROPE_BURN_TIME: f32 = 0.5;
const FLAME_RADIUS: f32 = 0.1;
/// Distance at which a flame lights a fuse.
const IGNITION_REACH: f32 = 0.3;

const BLAST_SPEED: f32 = 13.0;
const BLAST_IMPULSE: f32 = 55.0;
const DYNAMITE_RADIUS: f32 = 2.5;
const ROCKET_RADIUS: f32 = 1.2;
const CANNON_SPEED: f32 = 11.0;
/// How long a cannon ball is allowed to be inside the barrel.
const MUZZLE_TIME: f32 = 0.25;

/// Something hot along a line.
struct Flame {
    /// The candle or rocket.
    source: usize,
    line: [Vec2; 2],
}

pub(super) fn fuse_time(kind: PartKind) -> f32 {
    if kind == PartKind::Dynamite { 2.0 } else { 1.0 }
}

impl Sim {
    /// Two parts started touching.
    pub(super) fn on_touch(&mut self, touch: &Touch) {
        for (own, other) in [(touch.a, touch.b), (touch.b, touch.a)] {
            if own.part != ROOM && self.parts[own.part].alive {
                self.react(own, other, touch);
            }
        }
        self.report_impact(touch);
    }

    /// Reaction of the part `own` to being touched by `other`.
    fn react(&mut self, own: Tag, other: Tag, touch: &Touch) {
        let index = own.part;
        let speed = touch.speed;
        // Falling over does not count as a bump, being dropped does.
        let by_dynamic = self
            .parts
            .get(other.part)
            .is_some_and(|p| p.is_dynamic() || matches!(other.role, Role::Plank | Role::Tray));
        let hard = speed > BUMP_SPEED && (by_dynamic || speed > 2.0);
        match (self.parts[index].kind(), own.role) {
            (PartKind::Switch, Role::Paddle) if speed > 0.1 => self.toggle_switch(index),
            (PartKind::BoxingGlove, Role::TriggerPlate) if by_dynamic => self.fire_glove(index),
            (PartKind::Scissors, Role::Handles) if hard => self.snap_scissors(index),
            (PartKind::Bell, _) if speed > RING_SPEED => self.ring_bell(index, speed, touch.pos),
            (
                PartKind::HamsterWheel
                | PartKind::ToyMouse
                | PartKind::Flashlight
                | PartKind::Timer
                | PartKind::RobotCat,
                _,
            ) if hard => self.bump(index),
            (PartKind::Balloon, _) => {
                let sharp = self
                    .parts
                    .get(other.part)
                    .is_some_and(|p| p.kind() == PartKind::Tacks || other.role == Role::Blades);
                if sharp {
                    self.pop_balloon(index);
                }
            }
            (PartKind::Rocket, _) => {
                // The first moments are spent leaving the ground.
                let flying = self.parts[index].thrust.is_some_and(|t| t > 0.15);
                if flying && speed > 1.0 {
                    self.explode(index);
                }
            }
            _ => {}
        }
    }

    fn bump(&mut self, index: usize) {
        let part = &mut self.parts[index];
        let (id, pos) = (part.placed.id, part.pos);
        let resting = part.timer <= 0.0;
        match part.kind() {
            PartKind::HamsterWheel => {
                part.timer = HAMSTER_TIME;
                if resting {
                    self.events.push(SimEvent::HamsterStarted { part: id, pos });
                }
            }
            // Running into things does not wind it up again, nor does the cat that
            // has just caught it.
            PartKind::ToyMouse if resting && part.caught <= 0.0 => {
                part.timer = MOUSE_TIME;
                part.pose_speed = 0.0;
                self.events.push(SimEvent::MouseStarted { part: id, pos });
            }
            PartKind::Timer if resting => self.start_timer(index),
            PartKind::RobotCat => self.wake_cat(index),
            PartKind::Flashlight if !part.on => {
                part.on = true;
                part.activated = true;
                self.events.push(SimEvent::PowerChanged {
                    part: id,
                    pos,
                    on: true,
                });
            }
            _ => {}
        }
    }

    fn report_impact(&mut self, touch: &Touch) {
        if touch.speed < IMPACT_SPEED || touch.normal == Vec2::ZERO {
            return;
        }
        let now = self.time();
        let mut mass = f32::INFINITY;
        let mut muted = false;
        for tag in [touch.a, touch.b] {
            let Some(part) = self.parts.get(tag.part) else {
                continue;
            };
            // Popped or trampolined: these have their own events.
            muted |= !part.alive || tag.role == Role::Mat;
            if part.is_dynamic() {
                mass = mass.min(super::physics::mass(part.kind()));
                let (last, strength) = part.last_impact;
                muted |= now - last < IMPACT_PAUSE && touch.speed < 2.0 * strength;
            }
        }
        if muted {
            return;
        }
        for tag in [touch.a, touch.b] {
            if let Some(part) = self.parts.get_mut(tag.part) {
                part.last_impact = (now, touch.speed);
            }
        }
        let class = |tag: Tag| {
            self.parts
                .get(tag.part)
                .map_or(super::MaterialClass::Wood, |p| material(p.kind()).class)
        };
        let (a, b) = (class(touch.a), class(touch.b));
        self.events.push(SimEvent::Impact {
            pos: touch.pos,
            a: a.min(b),
            b: a.max(b),
            strength: touch.speed,
            mass: if mass.is_finite() {
                mass
            } else {
                super::physics::mass(PartKind::Seesaw)
            },
        });
    }

    /// Throws a body that lands on a trampoline back.
    pub(super) fn bounce_on_trampoline(&mut self, touch: &Touch) {
        // `normal` points from the mat to the body.
        let (mat, body, normal) = if touch.a.role == Role::Mat {
            (touch.a.part, touch.b.part, touch.normal)
        } else if touch.b.role == Role::Mat {
            (touch.b.part, touch.a.part, -touch.normal)
        } else {
            return;
        };
        let up = left(self.parts[mat].rot);
        let Some(target) = self.parts.get(body) else {
            return;
        };
        if !target.is_dynamic() || normal.dot(up) < 0.7 || touch.speed < BOUNCE_THRESHOLD {
            return;
        }
        let speed = (touch.speed * BOUNCE_RETURN).clamp(BOUNCE_MIN, BOUNCE_MAX);
        let handle = target.bodies.main;
        if let Some(body) = self.physics.body_mut(handle) {
            let velocity = body.linvel();
            body.set_linvel(velocity + up * (speed - velocity.dot(up)), true);
        }
        let part = &mut self.parts[mat];
        part.activated = true;
        part.pose_speed = -(0.6 * touch.speed).min(3.0);
        let id = part.placed.id;
        self.events.push(SimEvent::TrampolineBounce {
            part: id,
            pos: touch.pos,
            strength: touch.speed,
        });
    }

    fn toggle_switch(&mut self, index: usize) {
        let part = &mut self.parts[index];
        if part.timer > 0.0 {
            return;
        }
        part.timer = 0.3;
        part.on = !part.on;
        part.activated |= part.on;
        let event = SimEvent::SwitchToggled {
            part: part.placed.id,
            pos: part.pos,
            on: part.on,
        };
        self.events.push(event);
    }

    fn ring_bell(&mut self, index: usize, strength: f32, pos: Vec2) {
        let part = &mut self.parts[index];
        if part.timer > 0.0 {
            return;
        }
        part.timer = 0.15;
        part.activated = true;
        let side = if pos.x < part.pos.x { 1.0 } else { -1.0 };
        part.pose_speed += side * strength.min(6.0) * 0.8;
        self.events.push(SimEvent::BellRung {
            part: part.placed.id,
            pos,
            strength,
        });
        self.make_noise(self.parts[index].pos);
    }

    fn fire_glove(&mut self, index: usize) {
        let part = &mut self.parts[index];
        if part.on {
            return;
        }
        part.on = true;
        part.activated = true;
        part.timer = 0.0;
        let event = SimEvent::GlovePunched {
            part: part.placed.id,
            pos: part.pos,
        };
        self.events.push(event);
    }

    fn snap_scissors(&mut self, index: usize) {
        let part = &mut self.parts[index];
        if part.on {
            return;
        }
        part.on = true;
        part.activated = true;
        let (body, flip) = (part.bodies.main, part.placed.flip);
        self.events.push(SimEvent::ScissorsSnapped {
            part: self.parts[index].placed.id,
            pos: self.parts[index].pos,
        });
        self.physics.close_blades(body, index, flip);

        let [lo, hi] = shape::SCISSORS_CUT;
        let part = &self.parts[index];
        let area = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)].map(|p| part.point(p));
        let area = if part.placed.flip {
            let [a, b, c, d] = area;
            Shape::Polygon(vec![d, c, b, a])
        } else {
            Shape::Polygon(area.to_vec())
        };
        self.cut_ropes(|a, b| {
            // Sample the segment; it is short compared to the blades.
            let steps = (a.distance(b) / 0.05).ceil().clamp(1.0, 400.0) as usize;
            (0..=steps)
                .map(|i| a.lerp(b, i as f32 / steps as f32))
                .find(|p| area.signed_distance(*p) <= 0.0)
        });
        for other in self.balloons() {
            let (center, radius) = self.balloon_circle(other);
            if area.signed_distance(center) < radius {
                self.pop_balloon(other);
            }
        }
    }

    /// Cuts every rope with a segment for which `touches` returns a point.
    fn cut_ropes(&mut self, touches: impl Fn(Vec2, Vec2) -> Option<Vec2>) {
        for index in 0..self.ropes.ropes.len() {
            if !self.ropes.ropes[index].alive {
                continue;
            }
            let hit = self
                .rope_points(index)
                .windows(2)
                .find_map(|w| touches(w[0], w[1]));
            if let Some(pos) = hit {
                self.cut_rope(index, pos);
            }
        }
    }

    fn cut_rope(&mut self, index: usize, pos: Vec2) {
        let link = self.ropes.ropes[index].link;
        self.events.push(SimEvent::RopeCut { link, pos });
        self.remove_link(link);
    }

    /// Current shape of a rope.
    pub(super) fn rope_points(&self, index: usize) -> Vec<Vec2> {
        let rope = &self.ropes.ropes[index];
        rope.route.polyline(rope.slack().max(0.0), 0.03)
    }

    fn remove_link(&mut self, link: usize) {
        if let Some(rope) = self.ropes.ropes.iter_mut().find(|r| r.link == link) {
            rope.alive = false;
        }
        if let Some(Some(state)) = self.links.get_mut(link)
            && state.alive
        {
            state.alive = false;
            let kind = state.link.kind;
            self.events.push(SimEvent::LinkRemoved { link, kind });
        }
    }

    /// Takes a part and its links out of the machine.
    fn destroy(&mut self, index: usize) {
        if !self.parts[index].alive {
            return;
        }
        self.parts[index].alive = false;
        let id = self.parts[index].placed.id;
        self.physics
            .world
            .remove_body(self.parts[index].bodies.main);
        for link in 0..self.links.len() {
            if self.links[link]
                .as_ref()
                .is_some_and(|l| l.alive && l.link.touches(id))
            {
                self.remove_link(link);
            }
        }
    }

    fn balloons(&self) -> Vec<usize> {
        (0..self.parts.len())
            .filter(|i| self.parts[*i].alive && self.parts[*i].kind() == PartKind::Balloon)
            .collect()
    }

    fn balloon_circle(&self, index: usize) -> (Vec2, f32) {
        let size = self.parts[index].placed.size();
        let radius = size.x * 0.5;
        (
            self.parts[index].point(Vec2::new(0.0, size.y * 0.5 - radius)),
            radius,
        )
    }

    fn pop_balloon(&mut self, index: usize) {
        if self.parts[index].alive {
            let part = self.parts[index].placed.id;
            let pos = self.balloon_circle(index).0;
            self.events.push(SimEvent::BalloonPopped { part, pos });
            self.destroy(index);
        }
    }

    /// Buttons, gloves and spring animations.
    pub(super) fn run_triggers(&mut self) {
        for index in 0..self.parts.len() {
            if !self.parts[index].alive {
                continue;
            }
            match self.parts[index].kind() {
                PartKind::Button => self.run_button(index),
                PartKind::BoxingGlove if self.parts[index].on => self.run_glove(index),
                PartKind::Switch => {
                    let part = &mut self.parts[index];
                    part.timer = (part.timer - DT).max(0.0);
                    part.pose += (f32::from(part.on) - part.pose) * (18.0 * DT);
                }
                PartKind::Scissors => {
                    let part = &mut self.parts[index];
                    if part.on {
                        part.pose = (part.pose + 14.0 * DT).min(1.0);
                    }
                }
                PartKind::Trampoline => self.swing(index, 900.0, 9.0),
                PartKind::Bell => {
                    self.parts[index].timer = (self.parts[index].timer - DT).max(0.0);
                    self.swing(index, 90.0, 2.0);
                }
                _ => {}
            }
        }
    }

    /// Damped oscillation of `pose` around zero.
    fn swing(&mut self, index: usize, stiffness: f32, damping: f32) {
        let part = &mut self.parts[index];
        part.pose_speed -= (part.pose * stiffness + part.pose_speed * damping) * DT;
        part.pose += part.pose_speed * DT;
        if part.pose.abs() < 1e-5 && part.pose_speed.abs() < 1e-4 {
            (part.pose, part.pose_speed) = (0.0, 0.0);
        }
    }

    /// Adds up what pushed on the buttons during a physics step.
    pub(super) fn feel_buttons(&mut self) {
        for part in &mut self.parts {
            if part.kind() == PartKind::Button {
                let normal = left(part.rot);
                part.pushed += self
                    .physics
                    .pressure(part.bodies.main, Role::ButtonCap, normal);
            }
        }
    }

    fn run_button(&mut self, index: usize) {
        let part = &mut self.parts[index];
        let load = std::mem::take(&mut part.pushed) / DT;
        // Averaging lets the button ignore light taps but feel a good hit.
        part.pressure += (load.min(200.0) - part.pressure) * 0.13;
        let limit = BUTTON_LOAD * 9.81 * if part.on { 0.5 } else { 0.95 };
        let pressed = part.pressure > limit;
        if pressed != part.on {
            part.on = pressed;
            part.activated |= pressed;
            let event = SimEvent::ButtonChanged {
                part: part.placed.id,
                pos: part.pos,
                pressed,
            };
            self.events.push(event);
        }
        part.pose += (f32::from(part.on) - part.pose) * (25.0 * DT);
    }

    fn run_glove(&mut self, index: usize) {
        let part = &mut self.parts[index];
        part.timer += DT;
        let time = part.timer;
        // Shoots out, rests a moment and is pulled back slowly.
        part.pose = if time < PUNCH_TIME {
            time / PUNCH_TIME
        } else {
            (1.0 - (time - 0.3).max(0.0) / 0.7).max(0.0)
        };
        if time > PUNCH_TIME + DT {
            return;
        }
        let extension = part.pose.min(1.0) * shape::GLOVE_REACH;
        let facing = self.parts[index].direction(Vec2::X);
        let rest = self.parts[index].point(shape::GLOVE_CENTER);
        // Walls stop the punch.
        let reach = extension + shape::GLOVE_RADIUS;
        let wall = self.cast(rest, facing, reach, &[index], Medium::Wind);
        let extension = wall.map_or(extension, |w| (w.1 - shape::GLOVE_RADIUS).max(0.0));
        if let Some((hit, _)) = wall
            && hit != ROOM
        {
            self.punch(index, hit, facing);
        }
        let center = rest + facing * extension;
        for other in 0..self.parts.len() {
            if other != index
                && self.parts[other].alive
                && self.parts[other].is_dynamic()
                && self.distance(other, center) < shape::GLOVE_RADIUS + 0.03
            {
                self.punch(index, other, facing);
            }
        }
    }

    fn punch(&mut self, glove: usize, target: usize, facing: Vec2) {
        if self.parts[glove].punched.contains(&target) {
            return;
        }
        self.parts[glove].punched.push(target);
        let tag = Tag {
            part: target,
            role: Role::Solid,
        };
        if self.parts[target].is_dynamic() {
            let speed = (PUNCH_IMPULSE / self.body_mass(target)).min(PUNCH_SPEED);
            let current = self.body_velocity(target).dot(facing);
            self.push(target, facing * (speed - current).max(0.0));
        }
        self.hit_part(tag.part);
    }

    /// A hard hit that is not a contact of two bodies.
    fn hit_part(&mut self, index: usize) {
        match self.parts[index].kind() {
            PartKind::Switch => self.toggle_switch(index),
            PartKind::Scissors => self.snap_scissors(index),
            PartKind::Bell => self.ring_bell(index, 4.0, self.parts[index].pos),
            _ => self.bump(index),
        }
    }

    /// Distance from a point to the surface of a part.
    pub(super) fn distance(&self, index: usize, point: Vec2) -> f32 {
        let part = &self.parts[index];
        let mut local = crate::math::unrotate(part.rot, point - part.pos);
        local.x *= part.side();
        let lifted = Vec2::new(0.0, part.pose);
        shape::pieces(part.kind(), part.placed.length)
            .iter()
            .map(|p| match p.role {
                Role::Tray => p.shape.signed_distance(local - lifted),
                _ => p.shape.signed_distance(local),
            })
            .fold(f32::INFINITY, f32::min)
    }

    /// Flames, focused light, fuses and what they set off.
    pub(super) fn run_fire(&mut self) {
        self.release_balls();
        let mut flames: Vec<Flame> = Vec::new();
        for (source, part) in self.parts.iter().enumerate().filter(|(_, p)| p.alive) {
            match part.kind() {
                PartKind::Candle => {
                    let wick = part.point(shape::CANDLE_WICK);
                    let line = [wick, wick + Vec2::new(0.0, shape::FLAME_HEIGHT)];
                    flames.push(Flame { source, line });
                }
                PartKind::Rocket if part.thrust.is_some_and(|t| t < ROCKET_BURN_TIME) => {
                    let nozzle = part.point(shape::ROCKET_NOZZLE);
                    let line = [nozzle, nozzle + part.direction(Vec2::new(0.0, -0.6))];
                    flames.push(Flame { source, line });
                }
                _ => {}
            }
        }
        let beams: Vec<([Vec2; 2], Option<usize>)> = self
            .rays
            .iter()
            .filter(|ray| self.parts[ray.source].on)
            .filter_map(|ray| {
                ray.beam
                    .filter(|b| b.focused)
                    .map(|b| ([b.from, b.to], ray.hit))
            })
            .collect();
        if !flames.is_empty() || !beams.is_empty() {
            self.ignite(&flames, &beams);
            self.burn_ropes(&flames, &beams);
        }
        self.burn_fuses();
    }

    fn ignite(&mut self, flames: &[Flame], beams: &[([Vec2; 2], Option<usize>)]) {
        for index in 0..self.parts.len() {
            let part = &self.parts[index];
            if !part.alive {
                continue;
            }
            if part.kind() == PartKind::Balloon {
                let (center, radius) = self.balloon_circle(index);
                let burnt = flames
                    .iter()
                    .any(|f| point_segment_distance(center, f.line) < radius + 0.5 * FLAME_RADIUS)
                    || beams.iter().any(|(b, hit)| {
                        *hit == Some(index) || point_segment_distance(center, *b) < radius
                    });
                if burnt {
                    self.pop_balloon(index);
                }
            } else if let Some((tip, radius)) = shape::fuse(part.kind())
                && part.fuse.is_none()
            {
                let tip = part.point(tip);
                // Paper burns wherever the flame gets to it.
                let paper = part.kind() != PartKind::Cannon;
                let lit = flames.iter().any(|f| {
                    let [low, high] = f.line;
                    let licks = |p: Vec2| self.distance(index, p) < IGNITION_REACH;
                    point_segment_distance(tip, f.line) < IGNITION_REACH + FLAME_RADIUS + radius
                        || paper && [low, low.midpoint(high), high].into_iter().any(licks)
                }) || beams.iter().any(|(b, hit)| {
                    *hit == Some(index) || point_segment_distance(tip, *b) < radius + 0.05
                });
                if lit {
                    self.light_fuse(index);
                }
            }
        }
    }

    fn light_fuse(&mut self, index: usize) {
        let part = &mut self.parts[index];
        let Some((tip, _)) = shape::fuse(part.kind()) else {
            return;
        };
        if part.fuse.is_none() && part.alive {
            part.fuse = Some(0.0);
            part.activated = true;
            let event = SimEvent::FuseLit {
                part: part.placed.id,
                pos: part.point(tip),
            };
            self.events.push(event);
        }
    }

    fn burn_ropes(&mut self, flames: &[Flame], beams: &[([Vec2; 2], Option<usize>)]) {
        for index in 0..self.ropes.ropes.len() {
            if !self.ropes.ropes[index].alive {
                continue;
            }
            let points = self.rope_points(index);
            let ends = self.links[self.ropes.ropes[index].link]
                .as_ref()
                .map(|l| l.ends);
            let hot = points.windows(2).find_map(|w| {
                let rope = [w[0], w[1]];
                let flame = flames
                    .iter()
                    // Rockets are made to tow things.
                    .filter(|f| !ends.is_some_and(|ends| ends.contains(&f.source)))
                    .any(|f| segment_distance(f.line, rope) < FLAME_RADIUS);
                let beam = beams
                    .iter()
                    .any(|(b, _)| segment_crossing(*b, rope).is_some());
                (flame || beam).then(|| w[0].midpoint(w[1]))
            });
            let rope = &mut self.ropes.ropes[index];
            match hot {
                Some(pos) => {
                    rope.heat += DT;
                    if rope.heat >= ROPE_BURN_TIME {
                        self.cut_rope(index, pos);
                    }
                }
                None => rope.heat = (rope.heat - DT).max(0.0),
            }
        }
    }

    fn burn_fuses(&mut self) {
        for index in 0..self.parts.len() {
            let part = &mut self.parts[index];
            if !part.alive {
                continue;
            }
            if let Some(time) = part.thrust.as_mut() {
                *time += DT;
                let (time, body) = (*time, part.bodies.main);
                // Spent and lying still somewhere: burst anyway.
                let slow = self
                    .physics
                    .body(body)
                    .is_none_or(|b| b.linvel().length_squared() < 0.01);
                if time > ROCKET_BURN_TIME && slow || time > 15.0 {
                    self.explode(index);
                }
                continue;
            }
            let kind = part.kind();
            let limit = fuse_time(kind);
            let Some(time) = part.fuse.as_mut().filter(|t| **t < limit) else {
                continue;
            };
            *time += DT;
            if *time < limit {
                continue;
            }
            *time = limit;
            match kind {
                PartKind::Dynamite => self.explode(index),
                PartKind::Rocket => {
                    part.thrust = Some(0.0);
                    let event = SimEvent::RocketLaunched {
                        part: part.placed.id,
                        pos: part.pos,
                    };
                    self.events.push(event);
                }
                _ => self.fire_cannon(index),
            }
        }
    }

    fn fire_cannon(&mut self, index: usize) {
        let part = &self.parts[index];
        let direction = part
            .direction(unit_deg(shape::CANNON_ELEVATION))
            .normalize_or(Vec2::X);
        let muzzle = part.point(shape::cannon_muzzle());
        let id = part.placed.id;
        self.events.push(SimEvent::CannonFired {
            part: id,
            pos: muzzle,
            direction,
        });
        let radius = PartKind::SteelBall.def().size.x * 0.5;
        // Something right in front of the muzzle must stop the ball or be
        // pushed away by it, so the ball starts on this side of it.
        let size = Vec2::new(self.room.width, self.room.height);
        let free_at = |pos: Vec2| {
            pos == pos.clamp(Vec2::splat(radius), size - radius)
                && (0..self.parts.len()).all(|other| {
                    other == index
                        || !self.parts[other].alive
                        || self.distance(other, pos) >= radius
                })
        };
        let deepest = shape::CANNON_BARREL_FRONT * 0.5;
        let pos = (0..)
            .map(|i| radius + 0.02 - 0.05 * i as f32)
            .take_while(|ahead| *ahead > -deepest)
            .map(|ahead| muzzle + direction * ahead)
            .find(|pos| free_at(*pos))
            .unwrap_or(muzzle - direction * deepest);
        // Ids may be exhausted in a hostile level; then nothing comes out.
        let free = PartId(self.next_id);
        if self.index.contains_key(&free) || self.parts.len() >= 2 * super::MAX_SIM_PARTS {
            return;
        }
        self.next_id = self.next_id.wrapping_add(1);
        let ball = self.add_part(Placed {
            id: free,
            kind: PartKind::SteelBall,
            pos,
            angle: 0.0,
            flip: false,
            length: 0.0,
        });
        self.push(ball, direction * CANNON_SPEED);
        self.parts[ball].muzzle_time = MUZZLE_TIME;
        self.physics.set_ghost(self.parts[ball].bodies.main, true);
    }

    /// Lets cannon balls touch cannons once they have left the barrel.
    fn release_balls(&mut self) {
        for part in self.parts.iter_mut().filter(|p| p.muzzle_time > 0.0) {
            part.muzzle_time -= DT;
            if part.muzzle_time <= 0.0 {
                self.physics.set_ghost(part.bodies.main, false);
            }
        }
    }

    fn explode(&mut self, index: usize) {
        let part = &self.parts[index];
        if !part.alive {
            return;
        }
        let radius = if part.kind() == PartKind::Dynamite {
            DYNAMITE_RADIUS
        } else {
            ROCKET_RADIUS
        };
        let center = part.pos;
        self.events.push(SimEvent::Explosion {
            part: part.placed.id,
            pos: center,
            radius,
        });
        self.make_noise(center);
        self.destroy(index);

        // Push first, so that walls which are about to break still shield.
        let mut broken = Vec::new();
        for other in 0..self.parts.len() {
            if !self.parts[other].alive {
                continue;
            }
            let distance = self.distance(other, center).max(0.0);
            if distance >= radius {
                continue;
            }
            let pos = self.parts[other].pos;
            let shielded = !self.clear(center, pos, &[index, other], Medium::Wind);
            let kind = self.parts[other].kind();
            if self.parts[other].is_dynamic() {
                let strength = (1.0 - distance / radius) * if shielded { 0.3 } else { 1.0 };
                let speed = (BLAST_IMPULSE / self.body_mass(other)).min(BLAST_SPEED) * strength;
                // Things on the ground should fly rather than slide.
                let away = (pos - center + Vec2::new(0.0, 0.25)).normalize_or(Vec2::Y);
                self.push(other, away * speed);
            }
            match kind {
                PartKind::Balloon => self.pop_balloon(other),
                PartKind::WoodPlank | PartKind::BrickWall | PartKind::Crate | PartKind::Domino => {
                    broken.push(other)
                }
                PartKind::Dynamite | PartKind::Rocket | PartKind::Cannon => {
                    self.light_fuse(other);
                }
                PartKind::HamsterWheel
                | PartKind::ToyMouse
                | PartKind::Flashlight
                | PartKind::Timer
                    if !shielded =>
                {
                    self.bump(other);
                }
                _ => {}
            }
        }
        for other in broken {
            let part = &self.parts[other];
            self.events.push(SimEvent::PartShattered {
                part: part.placed.id,
                pos: part.pos,
            });
            self.destroy(other);
        }
        self.cut_ropes(|a, b| {
            let near = point_segment_distance(center, [a, b]) < 0.8 * radius;
            near.then(|| a.midpoint(b))
        });
    }
}
