//! Inextensible ropes over frictionless pulleys.
//!
//! A rope limits the length of its path: `a`, around the wheels, to `b`. The
//! path's length changes by the velocities of its ends along the rope, so a
//! tight rope pulls both ends with the same tension, whatever is in between.
//!
//! The limit is a velocity constraint solved around every physics step:
//!
//! 1. *Before* the step the tension needed to hold the predicted motion is
//!    found and handed to rapier as a force, so that it balances gravity
//!    without error. The prediction includes loads that reached the bodies
//!    through contacts lately, such as a ball lying in a bucket.
//! 2. *After* the step any remaining stretching velocity is removed. This
//!    handles sudden loads.
//!
//! An end that arrives at a pulley gets stuck there like a knot, because it
//! fits neither through nor around the wheel.

use super::physics::{Physics, SUB_DT, pose_of, to_world};
use crate::math::{cross, spin_velocity};
use crate::route::{Guide, Route};
use crate::shape::PULLEY_RADIUS;
use glam::Vec2;
use rapier2d::prelude::{RigidBody, RigidBodyHandle};

/// Slack below which a rope counts as tight.
const TIGHT: f32 = 2e-3;
/// Sweeps over all ropes per solve; they matter for bodies on several ropes.
const SWEEPS: usize = 12;
/// Share of the excess length removed per step and the speed limit for it.
const CORRECTION: f32 = 0.15;
const MAX_CORRECTION_SPEED: f32 = 1.5;
/// How close the end of a rope gets to the centre of a pulley.
const STOP_DISTANCE: f32 = PULLEY_RADIUS + 0.12;

#[derive(Clone, Copy, Debug)]
pub(super) enum End {
    Fixed(Vec2),
    Body {
        handle: RigidBodyHandle,
        /// In the body's frame.
        local: Vec2,
        /// The body only turns around its origin.
        pivot: bool,
    },
}

pub(super) struct Rope {
    /// Index of the link.
    pub link: usize,
    pub ends: [End; 2],
    pub guides: Vec<Guide>,
    pub max_length: f32,
    pub route: Route,
    /// Impulse of the last solve.
    impulse: f32,
    /// Seconds spent in a flame.
    pub heat: f32,
    pub alive: bool,
    was_slack: bool,
    /// Closest that the ends get to the pulley next to them.
    stops: [f32; 2],
}

/// A slack rope was pulled tight with this speed.
pub(super) struct Jerk {
    pub link: usize,
    pub pos: Vec2,
    pub speed: f32,
}

impl Rope {
    pub fn new(link: usize, ends: [End; 2], guides: Vec<Guide>) -> Self {
        Self {
            link,
            ends,
            guides,
            max_length: 0.0,
            route: Route::default(),
            impulse: 0.0,
            heat: 0.0,
            alive: true,
            was_slack: false,
            stops: [STOP_DISTANCE; 2],
        }
    }

    /// Fixes the length of the rope to that of its path. Ends that are close
    /// to a pulley already may stay there.
    pub fn tighten(&mut self, physics: &Physics) {
        self.update_route(physics);
        self.max_length = self.route.length;
        for (i, guide) in [self.guides.first(), self.guides.last()]
            .into_iter()
            .enumerate()
        {
            if let (Some(guide), Some(end)) = (guide, self.end_pos(physics, i)) {
                self.stops[i] = STOP_DISTANCE.min(end.distance(guide.center));
            }
        }
    }

    fn end_pos(&self, physics: &Physics, end: usize) -> Option<Vec2> {
        match self.ends[end] {
            End::Fixed(pos) => Some(pos),
            End::Body { handle, local, .. } => {
                Some(to_world(pose_of(physics.body(handle)?), local))
            }
        }
    }

    pub fn update_route(&mut self, physics: &Physics) {
        let [a, b] = [0, 1].map(|i| self.end_pos(physics, i).unwrap_or_default());
        self.route = self.route.moved(a, &self.guides, b);
    }

    /// How much longer the rope is than its path; negative when stretched.
    pub fn slack(&self) -> f32 {
        self.max_length - self.route.length
    }
}

/// Velocity of a body while the ropes are being solved.
struct State {
    handle: RigidBodyHandle,
    com: Vec2,
    inv_mass: f32,
    inv_inertia: f32,
    linear: Vec2,
    angular: f32,
}

/// Velocity change of a body that the ropes and gravity do not explain.
struct Load {
    handle: RigidBodyHandle,
    recent: [(Vec2, f32); 3],
    /// Velocity expected after the current step.
    expected: (Vec2, f32),
}

/// A rope end at a pulley.
struct Stop {
    pull: Pull,
    /// Slowest allowed speed along `pull.dir`.
    speed: f32,
    impulse: f32,
}

#[derive(Default)]
pub(super) struct RopeSolver {
    pub ropes: Vec<Rope>,
    states: Vec<State>,
    loads: Vec<Load>,
}

/// One end of a rope during a solve.
#[derive(Clone, Copy)]
struct Pull {
    state: usize,
    dir: Vec2,
    arm: Vec2,
    inv_mass: f32,
    inv_inertia: f32,
}

impl RopeSolver {
    /// Solves for the coming step and adds the tension to the bodies' forces.
    pub fn before_step(&mut self, physics: &mut Physics) -> Vec<Jerk> {
        if !self.collect(physics) {
            return Vec::new();
        }
        // Predict the velocities at the end of the step.
        let gravity = physics.world.gravity;
        for state in &mut self.states {
            let Some(body) = physics.body(state.handle) else {
                continue;
            };
            let accel = gravity * body.gravity_scale() + body.user_force() * state.inv_mass;
            state.linear += accel * SUB_DT;
            state.angular += body.user_torque() * state.inv_inertia * SUB_DT;
            if let Some(load) = self.loads.iter_mut().find(|l| l.handle == state.handle) {
                load.expected = (state.linear, state.angular);
                let (linear, angular) = load.steady();
                state.linear += linear;
                state.angular += angular;
            }
        }
        let pulls = self.pulls(physics);
        let mut stops = self.stops(&pulls);
        let predicted: Vec<(Vec2, f32)> =
            self.states.iter().map(|s| (s.linear, s.angular)).collect();
        let limits: Vec<f32> = self
            .ropes
            .iter()
            .map(|rope| {
                let slack = rope.slack();
                if slack > 0.0 {
                    slack / SUB_DT
                } else {
                    (slack * CORRECTION / SUB_DT).max(-MAX_CORRECTION_SPEED)
                }
            })
            .collect();
        let jerks = self.jerks(&pulls);
        self.relax(&pulls, &limits, &mut stops);
        for (state, before) in self.states.iter().zip(predicted) {
            let (linear, angular) = (state.linear - before.0, state.angular - before.1);
            if let Some(body) = physics.body_mut(state.handle) {
                if state.inv_mass > 0.0 {
                    body.add_force(linear / (state.inv_mass * SUB_DT), true);
                }
                if state.inv_inertia > 0.0 {
                    body.add_torque(angular / (state.inv_inertia * SUB_DT), true);
                }
            }
            if let Some(load) = self.loads.iter_mut().find(|l| l.handle == state.handle) {
                load.expected.0 += linear;
                load.expected.1 += angular;
            }
        }
        jerks
    }

    /// Removes the stretching velocity that the step left.
    pub fn after_step(&mut self, physics: &mut Physics) -> Vec<Jerk> {
        if !self.collect(physics) {
            return Vec::new();
        }
        for state in &self.states {
            if let Some(load) = self.loads.iter_mut().find(|l| l.handle == state.handle) {
                let change = (
                    state.linear - load.expected.0,
                    state.angular - load.expected.1,
                );
                load.recent.rotate_right(1);
                load.recent[0] = change;
            }
        }
        let pulls = self.pulls(physics);
        let jerks = self.jerks(&pulls);
        let limits: Vec<f32> = self
            .ropes
            .iter()
            .map(|rope| (rope.slack() - TIGHT).max(0.0) / SUB_DT)
            .collect();
        let mut stops = self.stops(&pulls);
        self.relax(&pulls, &limits, &mut stops);
        for state in &self.states {
            if let Some(body) = physics.body_mut(state.handle) {
                body.set_linvel(state.linear, true);
                body.set_angvel(state.angular, true);
            }
        }
        jerks
    }

    /// Finds the ropes that are about to be pulled tight after being slack,
    /// and prepares all of them for being solved.
    fn jerks(&mut self, pulls: &[[Option<Pull>; 2]]) -> Vec<Jerk> {
        let mut jerks = Vec::new();
        for (rope, pull) in self.ropes.iter_mut().zip(pulls) {
            rope.impulse = 0.0;
            if !rope.alive {
                continue;
            }
            let slack = rope.slack();
            let speed = stretch_speed(pull, &self.states);
            if rope.was_slack && slack - TIGHT < speed * SUB_DT {
                rope.was_slack = false;
                jerks.push(Jerk {
                    link: rope.link,
                    pos: rope.route.spans.first().map_or(Vec2::ZERO, |s| s[0]),
                    speed,
                });
            } else if slack > 0.03 {
                rope.was_slack = true;
            }
        }
        jerks
    }

    /// Reads the bodies on ropes. Returns false when there are none.
    fn collect(&mut self, physics: &Physics) -> bool {
        self.states.clear();
        for rope in self.ropes.iter_mut().filter(|r| r.alive) {
            rope.update_route(physics);
            for end in rope.ends {
                let End::Body { handle, .. } = end else {
                    continue;
                };
                if self.states.iter().any(|s| s.handle == handle) {
                    continue;
                }
                let Some(body) = physics.body(handle) else {
                    continue;
                };
                self.states.push(state(handle, body));
                if !self.loads.iter().any(|l| l.handle == handle) {
                    self.loads.push(Load {
                        handle,
                        recent: Default::default(),
                        expected: Default::default(),
                    });
                }
            }
        }
        !self.states.is_empty()
    }

    fn pulls(&self, physics: &Physics) -> Vec<[Option<Pull>; 2]> {
        self.ropes
            .iter()
            .map(|rope| {
                let dirs = [rope.route.dir_a, rope.route.dir_b];
                std::array::from_fn(|i| {
                    let End::Body {
                        handle,
                        local,
                        pivot,
                    } = rope.ends[i]
                    else {
                        return None;
                    };
                    if !rope.alive {
                        return None;
                    }
                    let index = self.states.iter().position(|s| s.handle == handle)?;
                    let state = &self.states[index];
                    let pose = pose_of(physics.body(handle)?);
                    let mut pull = Pull {
                        state: index,
                        dir: dirs[i],
                        arm: to_world(pose, local) - state.com,
                        inv_mass: state.inv_mass,
                        inv_inertia: state.inv_inertia,
                    };
                    if pivot {
                        pull.arm = to_world(pose, local) - pose.0;
                        pull.inv_mass = 0.0;
                        // A plank at its stop cannot turn any further.
                        let tilt = crate::shape::SEESAW_TILT - 0.004;
                        let angle = libm::atan2f(pose.1.y, pose.1.x);
                        if cross(pull.arm, pull.dir) * angle > 0.0 && angle.abs() > tilt {
                            pull.inv_inertia = 0.0;
                        }
                    }
                    Some(pull)
                })
            })
            .collect()
    }

    /// Limits for the ends that have a pulley next to them.
    fn stops(&self, pulls: &[[Option<Pull>; 2]]) -> Vec<Stop> {
        let mut stops = Vec::new();
        for (rope, pull) in self.ropes.iter().zip(pulls) {
            let guides = [rope.guides.first(), rope.guides.last()];
            for i in 0..2 {
                let (Some(pull), Some(guide)) = (pull[i], guides[i]) else {
                    continue;
                };
                let offset = self.states[pull.state].com + pull.arm - guide.center;
                let gap = offset.length() - rope.stops[i];
                // Far away: cannot arrive within this step.
                if gap > 0.5 {
                    continue;
                }
                let speed = if gap > 0.0 {
                    -gap / SUB_DT
                } else {
                    (-gap * CORRECTION / SUB_DT).min(MAX_CORRECTION_SPEED)
                };
                // The knot holds against the rope and against the wheel.
                for (dir, speed) in [
                    (-pull.dir, speed.min(0.0)),
                    (offset.normalize_or(-pull.dir), speed),
                ] {
                    stops.push(Stop {
                        pull: Pull { dir, ..pull },
                        speed,
                        impulse: 0.0,
                    });
                }
            }
        }
        stops
    }

    /// Projected Gauss-Seidel: keeps every rope's stretching speed below its
    /// limit with impulses that only ever pull.
    fn relax(&mut self, pulls: &[[Option<Pull>; 2]], limits: &[f32], stops: &mut [Stop]) {
        for sweep in 0..SWEEPS {
            let mut largest = 0.0f32;
            for ((rope, pull), limit) in self.ropes.iter_mut().zip(pulls).zip(limits) {
                let inverse: f32 = pull.iter().flatten().map(Pull::inverse_mass).sum();
                if !rope.alive || inverse < 1e-6 {
                    continue;
                }
                let excess = stretch_speed(pull, &self.states) - limit;
                let impulse = (rope.impulse + excess / inverse).max(0.0);
                let change = impulse - rope.impulse;
                rope.impulse = impulse;
                largest = largest.max((change * inverse).abs());
                for end in pull.iter().flatten() {
                    end.apply(change, &mut self.states);
                }
            }
            for stop in stops.iter_mut() {
                let inverse = stop.pull.inverse_mass();
                if inverse < 1e-6 {
                    continue;
                }
                let missing = stop.speed - stop.pull.speed(&self.states);
                let impulse = (stop.impulse + missing / inverse).max(0.0);
                let change = impulse - stop.impulse;
                stop.impulse = impulse;
                largest = largest.max((change * inverse).abs());
                stop.pull.apply(change, &mut self.states);
            }
            if sweep > 0 && largest < 1e-6 {
                break;
            }
        }
    }
}

impl Load {
    /// The part of the recent disturbances that was there in every step, so
    /// that impacts are not mistaken for weight.
    fn steady(&self) -> (Vec2, f32) {
        let common = |values: [f32; 3]| {
            let (low, high) = values
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            if low > 0.0 {
                low
            } else if high < 0.0 {
                high
            } else {
                0.0
            }
        };
        let [a, b, c] = self.recent;
        (
            Vec2::new(common([a.0.x, b.0.x, c.0.x]), common([a.0.y, b.0.y, c.0.y])),
            common([a.1, b.1, c.1]),
        )
    }
}

fn state(handle: RigidBodyHandle, body: &RigidBody) -> State {
    let props = body.mass_properties();
    State {
        handle,
        com: body.center_of_mass(),
        inv_mass: props.effective_inv_mass.x,
        inv_inertia: props.effective_world_inv_inertia,
        linear: body.linvel(),
        angular: body.angvel(),
    }
}

impl Pull {
    /// Speed along `dir` that a unit impulse causes.
    fn inverse_mass(&self) -> f32 {
        let lever = cross(self.arm, self.dir);
        self.inv_mass + lever * lever * self.inv_inertia
    }

    fn speed(&self, states: &[State]) -> f32 {
        let state = &states[self.state];
        let linear = if self.inv_mass > 0.0 {
            state.linear
        } else {
            Vec2::ZERO
        };
        (linear + spin_velocity(state.angular, self.arm)).dot(self.dir)
    }

    fn apply(&self, impulse: f32, states: &mut [State]) {
        let state = &mut states[self.state];
        state.linear += self.dir * (impulse * self.inv_mass);
        state.angular += cross(self.arm, self.dir) * impulse * self.inv_inertia;
    }
}

/// How fast the path of the rope gets longer.
fn stretch_speed(pull: &[Option<Pull>; 2], states: &[State]) -> f32 {
    -pull
        .iter()
        .flatten()
        .map(|end| end.speed(states))
        .sum::<f32>()
}
