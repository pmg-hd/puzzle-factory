//! Kitchen timer: a tin clock with a bell in the middle of its dial.
//!
//! The ring on the dial has one lamp for each second. They go out one by one:
//! first the amber ones, while the clock only ticks, then the green ones, while it
//! gives power.

use super::common::{indicator, jack};
use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, at, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec2, Vec3};
use pf_core::sim::{TIMER_POWERS, TIMER_TIME};
use pf_scene::{Material, TextureId};
use std::f32::consts::TAU;

/// Centre of the dial, at the height of its face.
const DIAL: Vec3 = Vec3::new(0.0, 0.05, 0.17);
const RADIUS: f32 = 0.45;
/// Where the lamps are.
const RING: (f32, f32) = (0.262, 0.352);
const BELL: f32 = 0.115;
/// Joint of the hammer, relative to the dial.
const HAMMER: Vec3 = Vec3::new(0.115, -0.205, 0.05);
/// Part of the dial over which it rings when it switches on, and at the end.
const CHIME: f32 = 0.05;

const TIN: u32 = 0x1F9C94;

pub struct Timer {
    // What a finer model may replace.
    body: Mesh,
    hand: Mesh,
    hammer: Mesh,
    // What shows the state.
    waiting: Mesh,
    working: Mesh,
    lamp: Mesh,
}

impl Timer {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(body),
            hand: library.mesh(hand),
            hammer: library.mesh(hammer),
            waiting: library.mesh(|b| second(b, 0xFFA51E)),
            working: library.mesh(|b| second(b, 0x55E03C)),
            lamp: library.mesh(|b| {
                b.place(at(-0.262, -0.4, 0.243), |b| indicator(b, 0x7CE05A, 0.03));
            }),
        }
    }
}

/// How the clock moves in a state.
struct Motion {
    /// Turn of the hand, counter-clockwise from the top.
    hand: f32,
    /// How hard it rings, from 0 to 1.
    ringing: f32,
    body: Mat4,
    hammer: f32,
}

impl Motion {
    fn new(left: f32, power: f32, time: f32) -> Self {
        // It rings when the power comes and when it goes.
        let chime = |from: f32| {
            let gone = (from - left) / CHIME;
            if (0.0..1.0).contains(&gone) {
                1.0 - gone * gone
            } else {
                0.0
            }
        };
        let last = if left > 0.0 { chime(CHIME) } else { power };
        let ringing = chime(TIMER_POWERS).max(last);
        // It rocks a little with every tick.
        let seconds = left * TIMER_TIME;
        let tick = (seconds.fract() - 0.82).max(0.0) / 0.18;
        let side = if (seconds as u32).is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let rock = 0.012 * side * tick * (time * 40.0).cos().abs();
        let shake = 0.014 * ringing * (time * 71.0).sin();
        // Its foot stays where it is.
        let foot = Vec3::new(0.0, -0.5, 0.0);
        let body = Mat4::from_translation(foot)
            * rot_z(if left > 0.0 { rock } else { 0.0 } + shake)
            * Mat4::from_translation(-foot);
        Self {
            hand: left * TAU,
            ringing,
            body,
            hammer: 0.2 * ringing * (0.5 + 0.5 * (time * 83.0).sin()),
        }
    }
}

impl PartModel for Timer {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power.clamp(0.0, 1.0);
        let left = stage.view.pose.clamp(0.0, 1.0);
        let motion = Motion::new(left, power, stage.time());
        let root = motion.body;
        let dial = root * Mat4::from_translation(DIAL);
        stage.mesh(self.body, root);
        stage.mesh(self.hand, dial * rot_z(motion.hand));
        let hammer = dial * Mat4::from_translation(HAMMER) * rot_z(motion.hammer);
        stage.mesh(self.hammer, hammer);

        let count = TIMER_TIME.round() as usize;
        for i in 0..count {
            let share = (i as f32 + 0.5) / count as f32;
            let works = share < TIMER_POWERS;
            let mesh = if works { self.working } else { self.waiting };
            let lit = (left * count as f32 - i as f32).clamp(0.0, 1.0);
            // The green ones wait until it is their turn.
            let bright = if works { 0.22 + 0.78 * power } else { 1.0 };
            stage.mesh(mesh, dial * rot_z(share * TAU)).glow = lit * bright;
        }
        stage.mesh(self.lamp, root).glow = power;
        let color = if power > 0.0 {
            Vec3::new(0.06, 0.3, 0.05) * power
        } else {
            Vec3::new(0.24, 0.12, 0.02) * (left * 30.0).min(1.0)
        };
        let light = DIAL + Vec3::Z * 0.35;
        stage.light(light, color * (1.0 + motion.ringing), 0.9);
    }
}

/// Clock on its foot.
fn body(b: &mut MeshBuilder) {
    let tin = materials::enamel(TIN);
    b.material(tin);
    b.place(at(DIAL.x, DIAL.y, 0.0), |b| {
        // Drum, open towards the dial.
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, -0.21, 0.0),
                    (0.40, -0.21, 0.05),
                    (RADIUS, -0.13, 0.05),
                    (RADIUS, 0.13, 0.02),
                    (0.43, 0.15, 0.0),
                ],
                false,
                3,
            ),
            56,
        );
        b.material(Material {
            texture: TextureId::Smooth,
            roughness: 0.5,
            ..materials::brass()
        });
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.44, 0.13, 0.0),
                    (0.452, 0.15, 0.01),
                    (0.445, 0.205, 0.015),
                    (0.405, 0.215, 0.015),
                    (0.385, 0.165, 0.0),
                ],
                false,
                3,
            ),
            56,
        );
        b.material(materials::enamel(0xF6F0DF));
        let mark = b.mark();
        b.place(at(0.0, 0.0, DIAL.z), |b| {
            b.lathe(&Curve::open(&[(0.40, 0.0, 0.0), (0.09, 0.0, 0.0)]), 48)
        });
        b.repaint(mark, |p, _, paint| {
            let r = p.truncate().distance(DIAL.truncate());
            paint.light = 1.0 - 0.45 * smoothstep(0.34, 0.40, r);
        });
        // Marks between the lamps, longer ones at the quarters.
        b.material(materials::matte(0x2A2B30));
        for i in 0..12 {
            let long = if i % 3 == 0 { 0.034 } else { 0.018 };
            let place = at(0.0, 0.0, DIAL.z + 0.0015) * rot_z(TAU * i as f32 / 12.0);
            b.place(place * at(0.0, 0.379 - 0.5 * long, 0.0), |b| {
                b.plate(&Curve::rect(0.011, long, 0.0).into())
            });
        }
        // Trough of the lamps.
        b.place(at(0.0, 0.0, DIAL.z + 0.001), |b| {
            let (inner, outer) = (RING.0 - 0.008, RING.1 + 0.004);
            b.lathe(&Curve::open(&[(outer, 0.0, 0.0), (inner, 0.0, 0.0)]), 48)
        });
        // The bell and its screw.
        b.material(Material {
            texture: TextureId::Smooth,
            roughness: 0.35,
            ..materials::brass()
        });
        b.place(at(0.0, 0.0, DIAL.z + 0.05), |b| {
            b.lathe(
                &Curve::with_quality(
                    &[
                        (BELL - 0.012, 0.0, 0.0),
                        (BELL, 0.002, 0.004),
                        (BELL * 0.93, 0.045, 0.03),
                        (BELL * 0.5, 0.082, 0.05),
                        (0.0, 0.088, 0.0),
                    ],
                    false,
                    4,
                ),
                32,
            );
        });
        b.material(materials::dark_steel());
        b.place(at(0.0, 0.0, DIAL.z + 0.03), |b| {
            b.cylinder(0.06, 0.06, 0.0, 14)
        });
        b.place(at(0.0, 0.0, DIAL.z + 0.137), |b| b.screw(0.019));
    });
    // Foot with sloping shoulders.
    b.material(tin);
    let foot = Curve::polygon(&[
        (-0.35, -0.478, 0.02),
        (0.35, -0.478, 0.02),
        (0.35, -0.315, 0.05),
        (0.22, -0.20, 0.03),
        (-0.22, -0.20, 0.03),
        (-0.35, -0.315, 0.05),
    ]);
    b.place(at(0.0, 0.0, -0.055), |b| {
        b.extrude(&foot.into(), Extrude::new(0.37, 0.016))
    });
    // Lower in front, where it must not hide the dial.
    b.place(at(0.0, -0.398, 0.1), |b| {
        b.rounded_box(Vec3::new(0.7, 0.16, 0.28), 0.024, 2)
    });
    b.material(materials::rubber(0x26272B));
    for x in [-0.27f32, 0.27] {
        b.place(at(x, -0.489, 0.0), |b| {
            b.rounded_box(Vec3::new(0.12, 0.024, 0.42), 0.006, 1)
        });
    }
    b.place(at(0.3, -0.4, 0.24), |b| jack(b, true));
    b.material(materials::steel());
    b.place(at(0.0, -0.44, 0.24), |b| {
        for x in [-0.09f32, 0.09] {
            b.place(at(x, 0.0, 0.0), |b| b.screw(0.016));
        }
    });
}

/// Points up, on a ring around the bell.
fn hand(b: &mut MeshBuilder) {
    b.material(materials::enamel(0xD42A2A));
    b.place(at(0.0, 0.0, 0.024), |b| {
        b.ring(BELL + 0.032, BELL + 0.006, 0.014, 0.004, 32);
        let arrow = Curve::polygon(&[
            (-0.04, BELL + 0.022, 0.005),
            (0.04, BELL + 0.022, 0.005),
            (0.014, 0.27, 0.005),
            (0.006, 0.352, 0.002),
            (-0.006, 0.352, 0.002),
            (-0.014, 0.27, 0.005),
        ]);
        b.extrude(&arrow.into(), Extrude::new(0.013, 0.002).steps(1));
    });
}

/// Turns around the origin and rests just beside the bell.
fn hammer(b: &mut MeshBuilder) {
    b.material(materials::dark_steel());
    b.place(at(0.0, 0.0, -0.02), |b| b.cylinder(0.02, 0.06, 0.005, 14));
    let way = Vec2::new(-0.012, 0.105);
    b.place(at(0.5 * way.x, 0.5 * way.y, 0.012), |b| {
        b.rounded_box(Vec3::new(0.012, way.y, 0.008), 0.002, 1)
    });
    b.material(materials::steel());
    b.place(at(way.x, way.y, 0.012), |b| b.sphere(0.021, 3));
}

/// Lamp for one second of the ring, at the top of the dial.
fn second(b: &mut MeshBuilder, color: u32) {
    const STEPS: usize = 5;
    let glass = materials::srgb(color);
    b.material(Material {
        // Dark while it is off, so that nobody has to guess.
        tint: glass.map(|c| 0.03 + 0.28 * c),
        roughness: 0.45,
        ..materials::lamp(color, 2.2)
    });
    let half = 0.5 * TAU / TIMER_TIME - 0.045;
    let arc = |radius: f32, from: f32, to: f32| {
        (0..STEPS).map(move |i| {
            let a = 0.25 * TAU + from + (to - from) * i as f32 / (STEPS - 1) as f32;
            Vec2::from_angle(a) * radius
        })
    };
    let corners: Vec<_> = arc(RING.1, -half, half)
        .chain(arc(RING.0, half, -half))
        .map(|p| (p.x, p.y, 0.0))
        .collect();
    b.place(at(0.0, 0.0, 0.006), |b| {
        b.extrude(
            &Curve::polygon(&corners).into(),
            Extrude::new(0.012, 0.0).front_only(),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rings_when_the_power_comes_and_goes() {
        let ringing = |left: f32, power: f32| Motion::new(left, power, 1.0).ringing;
        assert_eq!(ringing(0.0, 0.0), 0.0);
        assert_eq!(ringing(0.9, 0.0), 0.0);
        assert!(ringing(TIMER_POWERS - 0.01, 0.5) > 0.9);
        assert_eq!(ringing(0.4, 1.0), 0.0);
        assert!(ringing(0.01, 1.0) > 0.2 && ringing(0.0, 0.7) > 0.5);
    }
}
