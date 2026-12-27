//! Deterministic fixed-step simulation.

mod aim;
mod cat;
mod effects;
mod event;
mod goals;
mod lift;
mod light;
mod machines;
mod magnet;
mod physics;
mod ropes;
mod rotary;
mod snapshot;
mod timer;
mod view;

pub use aim::{Aim, aim, field};
pub use event::{MaterialClass, SimEvent};
pub use light::LightBeam;
pub use snapshot::{rest_link, rest_views};
pub use timer::{TIMER_DELAY, TIMER_POWERS, TIMER_TIME};
pub use view::{CatMood, GoalProgress, LinkView, PartView};

use crate::level::{Goal, Link, LinkKind, MAX_ROOM, Machine, Placed, Room};
use crate::math::{angle_between, unit_deg};
use crate::part::{PartId, PartKind};
use crate::route::guides;
use crate::shape;
use cat::Cat;
use glam::Vec2;
use goals::GoalState;
use light::Ray;
use physics::{Bodies, Physics, SUBSTEPS, Surface, Touch, pose_of};
use ropes::{End, Rope, RopeSolver};
use rotary::Rotary;
use std::collections::BTreeMap;

/// Simulation steps per second.
pub const STEPS_PER_SECOND: u32 = 120;
/// Duration of one simulation step in seconds.
pub const DT: f32 = 1.0 / STEPS_PER_SECOND as f32;

/// Most parts a simulation will contain; the rest of an absurdly large
/// machine is ignored.
const MAX_SIM_PARTS: usize = 1000;

/// State of one part. Fields that a kind has no use for stay at rest.
struct Part {
    placed: Placed,
    alive: bool,
    bodies: Bodies,
    pos: Vec2,
    /// Rotation as a unit vector and as an angle that never wraps around.
    rot: Vec2,
    angle: f32,
    /// Current orientation; the mouse turns around while running.
    flip: bool,

    spin: f32,
    power: f32,
    pose: f32,
    pose_speed: f32,

    /// Electricity arrives.
    powered: bool,
    /// Doing its thing: switch on, button pressed, flashlight on, lamp lit,
    /// motor turning, glove or scissors fired, trap sprung.
    on: bool,
    /// Counts down (running time) or up (time since triggered).
    timer: f32,
    /// Seconds the fuse has burnt, `None` while unlit.
    fuse: Option<f32>,
    /// Rocket: seconds of thrust so far.
    thrust: Option<f32>,
    /// Cannon ball: seconds until it can touch cannons.
    muzzle_time: f32,
    /// Has done what an `Activate` goal asks for.
    activated: bool,
    /// Time of the last impact sound and its strength.
    last_impact: (f32, f32),
    /// Parts already hit by the current punch.
    punched: Vec<usize>,
    /// Pressure on a button averaged over a few steps, in newtons.
    pressure: f32,
    /// Impulse that has pushed on it since the last step.
    pushed: f32,
    /// Electromagnet that holds it, seconds until one may catch it again, whether
    /// one is pulling, and how many newtons more than usual.
    held: Option<usize>,
    loose: f32,
    drawn: bool,
    strain: f32,
    /// Lift: seconds without getting any higher, and the end it arrived at last,
    /// `1` for the top.
    stalled: f32,
    end: i8,
    cat: Cat,
    /// Seconds that a cat keeps its paw on this mouse.
    caught: f32,
}

impl Part {
    fn kind(&self) -> PartKind {
        self.placed.kind
    }

    fn is_dynamic(&self) -> bool {
        self.placed.kind.def().dynamic
    }

    /// Maps a point of the local frame to its current place in the world.
    fn point(&self, local: Vec2) -> Vec2 {
        self.pos + self.direction(local)
    }

    fn direction(&self, local: Vec2) -> Vec2 {
        let local = if self.placed.flip {
            Vec2::new(-local.x, local.y)
        } else {
            local
        };
        crate::math::rotate(self.rot, local)
    }

    /// `+1`, or `-1` for flipped parts.
    fn side(&self) -> f32 {
        if self.placed.flip { -1.0 } else { 1.0 }
    }
}

/// A belt, wire or rope, with its ends as part indices.
struct LinkState {
    link: Link,
    ends: [usize; 2],
    alive: bool,
    live: bool,
}

/// A running machine.
pub struct Sim {
    room: Room,
    tick: u64,
    physics: Physics,
    parts: Vec<Part>,
    index: BTreeMap<PartId, usize>,
    next_id: u32,
    /// Indexed like the machine's links; invalid ones are `None`.
    links: Vec<Option<LinkState>>,
    ropes: RopeSolver,
    rotary: Rotary,
    surfaces: Vec<Surface>,
    rays: Vec<Ray>,
    beams: Vec<LightBeam>,
    goals: Vec<GoalState>,
    progress: Vec<GoalProgress>,
    solved: bool,
    activity: f32,
    events: Vec<SimEvent>,
    /// Places of bells and bangs since the last step.
    noises: Vec<Vec2>,
}

impl Sim {
    /// Builds the machine. Anything invalid in it is left out.
    pub fn new(room: &Room, machine: &Machine, goals: &[Goal]) -> Sim {
        let limit = |value: f32, max: f32, default: f32| {
            if value.is_finite() {
                value.clamp(1.0, max)
            } else {
                default
            }
        };
        let standard = Room::default();
        let room = Room {
            width: limit(room.width, 2.0 * MAX_ROOM.x, standard.width),
            height: limit(room.height, 2.0 * MAX_ROOM.y, standard.height),
            theme: room.theme,
            gravity: if room.gravity.is_finite() {
                room.gravity.clamp(-50.0, 50.0)
            } else {
                standard.gravity
            },
        };
        let mut sim = Sim {
            physics: Physics::new(&room),
            room,
            tick: 0,
            parts: Vec::new(),
            index: BTreeMap::new(),
            next_id: machine.next_id().0,
            links: Vec::new(),
            ropes: RopeSolver::default(),
            rotary: Rotary::default(),
            surfaces: Vec::new(),
            rays: Vec::new(),
            beams: Vec::new(),
            goals: goals.iter().map(GoalState::new).collect(),
            progress: vec![GoalProgress::default(); goals.len()],
            solved: false,
            activity: 0.0,
            events: Vec::new(),
            noises: Vec::new(),
        };
        for placed in &machine.parts {
            let usable = placed.pos.is_finite()
                && placed.pos.abs().max_element() < 1e4
                && placed.angle.is_finite()
                && placed.length.is_finite();
            if usable && !sim.index.contains_key(&placed.id) && sim.parts.len() < MAX_SIM_PARTS {
                sim.add_part(*placed);
            }
        }
        sim.bridge_conveyors();
        sim.add_links(machine);
        sim
    }

    fn add_part(&mut self, mut placed: Placed) -> usize {
        let index = self.parts.len();
        placed.length = match placed.kind.def().resize {
            Some(r) if placed.length > 0.0 => placed.length.clamp(r.min, r.max),
            _ => 0.0,
        };
        // Angles beyond a turn would lose precision.
        placed.angle %= 360.0;
        let bodies = self.physics.add_part(index, &placed);
        let mut part = Part {
            alive: true,
            bodies,
            pos: placed.pos,
            rot: unit_deg(placed.angle),
            angle: placed.angle.to_radians(),
            flip: placed.flip,
            placed,
            spin: 0.0,
            power: 0.0,
            pose: 0.0,
            pose_speed: 0.0,
            powered: false,
            on: false,
            timer: 0.0,
            fuse: None,
            thrust: None,
            muzzle_time: 0.0,
            activated: false,
            last_impact: (f32::NEG_INFINITY, 0.0),
            punched: Vec::new(),
            pressure: 0.0,
            pushed: 0.0,
            held: None,
            loose: 0.0,
            drawn: false,
            strain: 0.0,
            stalled: 0.0,
            end: -1,
            cat: Cat::default(),
            caught: 0.0,
        };
        if part.kind() == PartKind::Seesaw {
            part.pose = part.side() * shape::SEESAW_TILT;
        }
        self.index.insert(placed.id, index);
        self.parts.push(part);
        self.surfaces.push(Surface::Still);
        index
    }

    /// Closes the notch between the rounded end of a conveyor and whatever
    /// goes on at the same height, where balls would be trapped otherwise.
    fn bridge_conveyors(&mut self) {
        const LEVEL: f32 = 0.03;
        const GAP: f32 = 0.15;
        let fixed: Vec<(usize, Placed)> = self
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.is_dynamic())
            .map(|(i, p)| (i, p.placed))
            .collect();
        for (index, conveyor) in &fixed {
            if conveyor.kind != PartKind::Conveyor {
                continue;
            }
            let half = conveyor.size().x * 0.5;
            for side in [-1.0f32, 1.0] {
                let end = conveyor.pos + Vec2::new(side * half, shape::CONVEYOR_RADIUS);
                let goes_on = fixed.iter().any(|(other, placed)| {
                    if other == index || placed.pos.distance(end) > placed.size().length() {
                        false
                    } else if placed.kind == PartKind::Conveyor {
                        let start = placed.pos.x - side * placed.size().x * 0.5;
                        (placed.pos.y - conveyor.pos.y).abs() < LEVEL
                            && (start - end.x).abs() <= GAP
                    } else {
                        let inside = |x: f32, y: f32| {
                            let point = end + Vec2::new(side * x, y);
                            crate::edit::outline(placed)
                                .iter()
                                .any(|s| s.signed_distance(point) <= 0.0)
                        };
                        inside(GAP, -LEVEL) && !inside(GAP, LEVEL) && !inside(0.0, LEVEL)
                    }
                });
                if goes_on {
                    self.physics.add_conveyor_plate(
                        self.parts[*index].bodies.main,
                        *index,
                        half,
                        side,
                    );
                }
            }
        }
    }

    fn add_links(&mut self, machine: &Machine) {
        // Accept links one by one so that an invalid one does not hide a
        // later valid one.
        let mut accepted = Machine {
            parts: self.parts.iter().map(|p| p.placed).collect(),
            links: Vec::new(),
        };
        for (index, link) in machine.links.iter().enumerate() {
            let ends = [self.part_index(link.a.part), self.part_index(link.b.part)];
            let valid = index < MAX_SIM_PARTS
                && crate::edit::check_link(&accepted, &accepted.links, link).is_ok()
                && link.via.iter().all(|s| self.part_index(s.part).is_some());
            let state = match ends {
                [Some(a), Some(b)] if valid => {
                    accepted.links.push(link.clone());
                    Some(LinkState {
                        link: link.clone(),
                        ends: [a, b],
                        alive: true,
                        live: false,
                    })
                }
                _ => None,
            };
            if state.is_some() && link.kind == LinkKind::Rope {
                self.add_rope(index, link);
            }
            self.links.push(state);
        }
        let placed: Vec<Placed> = self.parts.iter().map(|p| p.placed).collect();
        let belts: Vec<_> = self
            .links
            .iter()
            .flatten()
            .map(|l| (l.link.clone(), l.ends))
            .collect();
        self.rotary = Rotary::new(&placed, &belts);
    }

    fn add_rope(&mut self, index: usize, link: &Link) {
        let end = |socket: crate::level::SocketRef| -> Option<(End, Vec2)> {
            let part = &self.parts[self.part_index(socket.part)?];
            let pos = crate::edit::rest_socket_pos(&part.placed, socket.socket)?;
            let (handle, pivot) = match part.bodies.plank {
                Some(plank) => (plank, true),
                None if part.is_dynamic() => (part.bodies.main, false),
                None => return Some((End::Fixed(pos), pos)),
            };
            let (origin, rot) = pose_of(self.physics.body(handle)?);
            let local = crate::math::unrotate(rot, pos - origin);
            Some((
                End::Body {
                    handle,
                    local,
                    pivot,
                },
                pos,
            ))
        };
        let (Some((a, pos_a)), Some((b, pos_b))) = (end(link.a), end(link.b)) else {
            return;
        };
        let centers: Vec<Vec2> = link
            .via
            .iter()
            .filter_map(|s| {
                let part = &self.parts[self.part_index(s.part)?];
                crate::edit::rest_socket_pos(&part.placed, s.socket)
            })
            .collect();
        let guides = guides(pos_a, &centers, pos_b);
        let mut rope = Rope::new(index, [a, b], guides);
        rope.tighten(&self.physics);
        self.ropes.ropes.push(rope);
    }

    fn part_index(&self, id: PartId) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// Advances the simulation by [`DT`].
    pub fn step(&mut self) {
        self.tick += 1;
        self.run_machines();
        let forces = self.forces();
        let mut touches = Vec::new();
        for _ in 0..SUBSTEPS {
            self.substep(&forces, &mut touches);
        }
        self.read_poses();
        self.turn_pulleys();
        for touch in &touches {
            self.on_touch(touch);
        }
        self.run_triggers();
        self.run_fire();
        self.run_light();
        self.check_goals();
        self.measure_activity();
    }

    fn substep(&mut self, forces: &[(Vec2, f32)], touches: &mut Vec<Touch>) {
        for (part, (force, torque)) in self.parts.iter().zip(forces) {
            let handles = [
                part.is_dynamic().then_some(part.bodies.main),
                part.bodies.plank,
            ];
            for handle in handles.into_iter().flatten() {
                if let Some(body) = self.physics.body_mut(handle) {
                    body.reset_forces(true);
                    body.reset_torques(true);
                    if part.bodies.plank.is_none() {
                        body.add_force(*force, true);
                        body.add_torque(*torque, true);
                    }
                }
            }
        }
        let mut jerks = self.ropes.before_step(&mut self.physics);
        let new = self.physics.step(&self.surfaces);
        jerks.extend(self.ropes.after_step(&mut self.physics));
        self.feel_buttons();
        for jerk in jerks.iter().filter(|j| j.speed > 0.5) {
            self.events.push(SimEvent::RopeTaut {
                link: jerk.link,
                pos: jerk.pos,
                strength: jerk.speed,
            });
        }
        for touch in &new {
            self.bounce_on_trampoline(touch);
        }
        touches.extend(new);
    }

    /// Lets the wheels follow the ropes that run over them. This is only for
    /// show: the ropes themselves treat pulleys as frictionless.
    fn turn_pulleys(&mut self) {
        for rope in &mut self.ropes.ropes {
            let angle = rope.roll();
            let Some(link) = self.links[rope.link].as_ref().filter(|_| angle != 0.0) else {
                continue;
            };
            // The same filter as in `add_rope` keeps wheels and guides in step.
            let wheels = link.link.via.iter().filter_map(|s| self.index.get(&s.part));
            for (&wheel, guide) in wheels.zip(&rope.guides) {
                self.parts[wheel].spin += guide.side * angle;
            }
        }
    }

    /// Copies the poses out of the physics world. Bodies that got outside the
    /// room, which only very violent machines manage, are put back.
    fn read_poses(&mut self) {
        let size = Vec2::new(self.room.width, self.room.height);
        for part in self.parts.iter_mut().filter(|p| p.alive) {
            if let Some(plank) = part.bodies.plank.and_then(|h| self.physics.body(h)) {
                part.pose = angle_between(part.rot, pose_of(plank).1);
                continue;
            }
            if let Some(tray) = part.bodies.tray.and_then(|(h, _)| self.physics.body(h)) {
                let height = part.placed.size().y;
                let lowest = part.pos.y + shape::lift_rest(height).y;
                part.pose = (tray.translation().y - lowest).clamp(0.0, shape::lift_travel(height));
                continue;
            }
            if !part.is_dynamic() {
                continue;
            }
            let Some(body) = self.physics.body_mut(part.bodies.main) else {
                continue;
            };
            let (pos, rot) = pose_of(body);
            let sound = pos.is_finite() && rot.is_finite() && body.linvel().is_finite();
            if !sound {
                body.set_translation(part.pos, true);
                body.set_linvel(Vec2::ZERO, true);
                body.set_angvel(0.0, true);
                continue;
            }
            let inside = pos.clamp(Vec2::ZERO, size);
            if inside != pos {
                let margin = part.placed.size().min_element() * 0.5;
                let safe = pos.clamp(
                    Vec2::splat(margin).min(size * 0.5),
                    (size - margin).max(size * 0.5),
                );
                body.set_translation(safe, true);
                body.set_linvel(Vec2::ZERO, true);
            }
            part.pos = inside;
            part.angle += angle_between(part.rot, rot);
            part.rot = rot;
        }
    }

    /// Notifications since the last call.
    pub fn drain_events(&mut self) -> impl Iterator<Item = SimEvent> + '_ {
        self.events.drain(..)
    }

    pub fn goals(&self) -> &[GoalProgress] {
        &self.progress
    }

    /// Whether all goals have been met.
    pub fn solved(&self) -> bool {
        self.solved
    }

    /// Seconds simulated so far.
    pub fn time(&self) -> f32 {
        (self.tick as f64 / f64::from(STEPS_PER_SECOND)) as f32
    }

    /// Smoothed measure from 0 to 1 of how much is going on, for the music.
    pub fn activity(&self) -> f32 {
        self.activity
    }

    /// Visible beams of flashlights and magnifiers.
    pub fn light_beams(&self) -> &[LightBeam] {
        &self.beams
    }

    /// Id that a part had in the machine, or got when it appeared later.
    pub fn contains(&self, id: PartId) -> bool {
        self.part_index(id).is_some_and(|i| self.parts[i].alive)
    }

    fn body_velocity(&self, part: usize) -> Vec2 {
        self.physics
            .body(self.parts[part].bodies.main)
            .map_or(Vec2::ZERO, |b| b.linvel())
    }

    fn body_mass(&self, part: usize) -> f32 {
        self.physics
            .body(self.parts[part].bodies.main)
            .map_or(1.0, |b| b.mass().max(1e-3))
    }

    fn push(&mut self, part: usize, velocity_change: Vec2) {
        self.knock_loose(part, velocity_change);
        if self.parts[part].is_dynamic()
            && let Some(body) = self.physics.body_mut(self.parts[part].bodies.main)
        {
            let velocity = body.linvel() + velocity_change;
            body.set_linvel(velocity, true);
        }
    }

    fn measure_activity(&mut self) {
        let mut motion = 0.0;
        let mut busy = 0.0;
        for part in self.parts.iter().filter(|p| p.alive) {
            if part.is_dynamic()
                && let Some(body) = self.physics.body(part.bodies.main)
            {
                // The square root keeps heavy parts from drowning the rest.
                motion += body.kinetic_energy().max(0.0).sqrt();
            }
            busy += part.power.clamp(0.0, 1.0) * 0.5
                + if part.fuse.is_some() && part.kind() != PartKind::Cannon {
                    2.0
                } else {
                    0.0
                };
        }
        for part in 0..self.parts.len() {
            busy += (self.rotary.speed(part).abs() * 0.1).min(0.4);
        }
        let total = motion * 0.25 + busy;
        let target = total / (total + 3.0);
        let rate = if target > self.activity { 3.0 } else { 0.8 };
        self.activity += (target - self.activity) * rate * DT;
    }
}
