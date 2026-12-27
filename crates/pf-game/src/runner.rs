//! Runs the simulation in fixed steps and smooths what is drawn in between.

use glam::Vec2;
use pf_core::level::Room;
use pf_core::sim::{DT, GoalProgress};
use pf_core::{Goal, LightBeam, LinkView, Machine, PartView, Sim, SimEvent};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

/// After a hiccup the machine rather loses time than stutters on.
const MOST_STEPS: u32 = 48;

pub struct Runner {
    sim: Sim,
    before: Vec<PartView>,
    now: Vec<PartView>,
    links_before: Vec<(usize, LinkView)>,
    links_now: Vec<(usize, LinkView)>,
    /// Time that has not been simulated yet, below one step.
    rest: f32,
    /// How fast time passes, 1 is real time.
    pub speed: f32,
}

impl Runner {
    pub fn new(room: &Room, machine: &Machine, goals: &[Goal]) -> Self {
        let sim = Sim::new(room, machine, goals);
        let now: Vec<PartView> = sim.parts().collect();
        let links_now: Vec<(usize, LinkView)> = sim.links().collect();
        Self {
            before: now.clone(),
            now,
            links_before: links_now.clone(),
            links_now,
            sim,
            rest: 0.0,
            speed: 1.0,
        }
    }

    pub fn sim(&self) -> &Sim {
        &self.sim
    }

    pub fn goals(&self) -> &[GoalProgress] {
        self.sim.goals()
    }

    pub fn update(&mut self, dt: f32) -> Vec<SimEvent> {
        self.rest += (dt * self.speed).max(0.0);
        let mut steps = 0;
        while self.rest >= DT {
            self.rest -= DT;
            steps += 1;
            if steps == MOST_STEPS {
                self.rest = 0.0;
            }
            // Only the last two states are ever drawn.
            if self.rest < DT {
                self.before.clear();
                self.before.extend(self.sim.parts());
                self.links_before = self.sim.links().collect();
            }
            self.sim.step();
        }
        if steps > 0 {
            self.now.clear();
            self.now.extend(self.sim.parts());
            self.links_now = self.sim.links().collect();
        }
        self.sim.drain_events().collect()
    }

    /// Parts at the moment that is on screen, between the last two steps.
    pub fn parts(&self) -> Vec<PartView> {
        let t = self.rest / DT;
        let before: HashMap<_, _> = self.before.iter().map(|view| (view.id, view)).collect();
        self.now
            .iter()
            .map(|now| {
                before
                    .get(&now.id)
                    .map_or(*now, |before| blend(before, now, t))
            })
            .collect()
    }

    pub fn links(&self) -> Vec<LinkView> {
        let t = self.rest / DT;
        self.links_now
            .iter()
            .map(|(index, now)| {
                let before = self.links_before.iter().find(|(i, _)| i == index);
                match before {
                    Some((_, before)) if before.points.len() == now.points.len() => LinkView {
                        points: before
                            .points
                            .iter()
                            .zip(&now.points)
                            .map(|(a, b)| a.lerp(*b, t))
                            .collect(),
                        state: before.state + (now.state - before.state) * t,
                        ..now.clone()
                    },
                    _ => now.clone(),
                }
            })
            .collect()
    }

    pub fn beams(&self) -> &[LightBeam] {
        self.sim.light_beams()
    }

    /// Fraction of the goals that are met.
    pub fn progress(&self) -> f32 {
        let goals = self.goals();
        goals.iter().filter(|g| g.met).count() as f32 / goals.len().max(1) as f32
    }
}

fn blend(a: &PartView, b: &PartView, t: f32) -> PartView {
    // Something that jumped, such as a ball leaving a cannon, must not streak.
    const JUMP: f32 = 1.0;
    if a.pos.distance(b.pos) > JUMP {
        return *b;
    }
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let turn = (b.angle - a.angle + PI).rem_euclid(TAU) - PI;
    PartView {
        pos: Vec2::lerp(a.pos, b.pos, t),
        angle: a.angle + turn * t,
        spin: mix(a.spin, b.spin),
        power: mix(a.power, b.power),
        // The sign tells whether a fuse is lit.
        // That of the cat is one mood or another.
        pose: if a.pose < 0.0 || b.pose < 0.0 && b.burning || b.mood().is_some() {
            b.pose
        } else {
            mix(a.pose, b.pose)
        },
        ..*b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{PartKind, Placed};

    fn falling_ball() -> Runner {
        let machine = Machine {
            parts: vec![Placed::new(1, PartKind::SteelBall, 5.0, 8.0)],
            links: Vec::new(),
        };
        Runner::new(&Room::default(), &machine, &[])
    }

    #[test]
    fn frames_of_any_length_show_smooth_movement() {
        let mut runner = falling_ball();
        let mut last = runner.parts()[0].pos.y;
        let mut speed = 0.0;
        for _ in 0..100 {
            // 144 Hz does not divide into steps of 120 Hz.
            runner.update(1.0 / 144.0);
            let y = runner.parts()[0].pos.y;
            assert!(y <= last + 1e-5);
            let now = last - y;
            assert!(now - speed < 0.01 && speed - now < 0.004, "{speed} {now}");
            (last, speed) = (y, now);
        }
        assert!((runner.sim().time() - 100.0 / 144.0).abs() < 0.02);
    }

    #[test]
    fn time_can_run_faster_but_not_forever() {
        let (mut normal, mut fast) = (falling_ball(), falling_ball());
        fast.speed = 4.0;
        for _ in 0..40 {
            normal.update(0.005);
            fast.update(0.005);
        }
        assert!(fast.sim().time() > 3.5 * normal.sim().time());
        let before = normal.sim().time();
        normal.update(1000.0);
        assert!(normal.sim().time() - before < 1.0);
        normal.update(f32::NAN);
    }

    #[test]
    fn angles_take_the_short_way() {
        let runner = falling_ball();
        let view = runner.parts()[0];
        let (a, b) = (
            PartView { angle: 3.1, ..view },
            PartView {
                angle: -3.1,
                ..view
            },
        );
        let middle = blend(&a, &b, 0.5).angle;
        assert!((middle.abs() - PI).abs() < 0.05, "{middle}");
    }
}
