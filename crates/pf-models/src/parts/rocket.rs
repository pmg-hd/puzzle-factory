//! Tin toy rocket.

use super::fire::{Fuse, flame, flicker};
use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, along_y, at, rot_y, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3, Vec4};
use pf_core::PartKind;
use pf_core::shape;
use pf_scene::{Particle, ParticleKind};
use std::f32::consts::TAU;

const RED: u32 = 0xD2301F;
const CREAM: u32 = 0xF3EBDA;
const BLUE: u32 = 0x1F6FB2;

/// Radius of the hull at some heights; the outline the simulation uses is a
/// little wider at the fins.
const HULL: [(f32, f32); 9] = [
    (0.105, -0.545),
    (0.135, -0.46),
    (0.160, -0.30),
    (0.172, -0.10),
    (0.174, 0.08),
    (0.166, 0.24),
    (0.148, 0.36),
    (0.098, 0.52),
    (0.0, 0.70),
];

pub struct Rocket {
    body: Mesh,
    fuse: Fuse,
}

impl Rocket {
    pub fn build(library: &mut Library) -> Self {
        let (tip, _) = shape::fuse(PartKind::Rocket).expect("rockets have a fuse");
        Self {
            body: library.mesh(body),
            fuse: Fuse::build(
                library,
                &[
                    Vec3::new(0.0, -0.57, 0.02),
                    Vec3::new(0.015, -0.625, 0.055),
                    Vec3::new(0.06, -0.665, 0.10),
                    Vec3::new(0.055, -0.685, 0.12),
                    Vec3::new(0.01, -0.68, 0.11),
                    tip.extend(0.09),
                ],
            ),
        }
    }
}

impl PartModel for Rocket {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.body);
        self.fuse.emit(stage);
        if stage.view.burning && stage.view.pose >= 1.0 {
            exhaust(stage);
        }
    }
}

fn exhaust(stage: &mut Stage) {
    let time = stage.time();
    let nozzle = shape::ROCKET_NOZZLE.extend(0.0);
    let down = stage.direction(Vec3::NEG_Y);
    let bright = flicker(time * 2.5, 1.0);
    let hot = Vec4::new(2.6, 2.3, 2.0, 1.0);
    flame(
        stage,
        nozzle + Vec3::Y * 0.05,
        down,
        0.95 * bright,
        Vec4::new(1.7, 1.4, 1.2, 0.9),
        0.31,
    );
    for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        let spread = stage.direction(Vec3::new(0.16 * side, -1.0, 0.0).normalize());
        let height = (0.62 + 0.08 * side) * flicker(time * 3.0, 7.0 * side);
        flame(
            stage,
            nozzle + Vec3::Y * 0.04,
            spread,
            height,
            hot,
            0.13 + 0.5 * i as f32,
        );
    }
    let origin = stage.point(nozzle);
    stage.particle(Particle {
        kind: ParticleKind::Glow,
        position: origin + down * 0.12,
        velocity: Vec3::ZERO,
        size: 1.1 * bright,
        rotation: 0.0,
        color: Vec4::new(1.6, 0.75, 0.22, 0.7),
        seed: 0.2,
    });
    // Puffs that swell and thin out behind the flame.
    const PUFFS: usize = 7;
    for i in 0..PUFFS {
        let clock = time * 2.2 + i as f32 / PUFFS as f32;
        let (round, age) = (clock.floor(), clock.fract());
        let seed = (round * 0.618 + i as f32 * 0.377).fract().abs();
        let drift = Vec3::new(seed - 0.5, 0.35 * age, 0.0) * 0.35 * age;
        stage.particle(Particle {
            kind: ParticleKind::Smoke,
            position: origin + down * (0.45 + 1.0 * age) + drift - Vec3::Z * 0.05,
            velocity: down * 0.8,
            size: 0.22 + 0.55 * age,
            rotation: seed * TAU + age,
            color: Vec4::new(0.75, 0.72, 0.70, 0.55 * (1.0 - age) * (age * 8.0).min(1.0)),
            seed,
        });
    }
    stage.light(
        nozzle + Vec3::new(0.0, -0.2, 0.2),
        Vec3::new(3.4, 1.7, 0.55) * bright,
        3.0,
    );
}

/// Radius of the hull at a height.
fn hull(y: f32) -> f32 {
    let i = HULL
        .windows(2)
        .position(|w| y <= w[1].1)
        .unwrap_or(HULL.len() - 2);
    let [a, b] = [HULL[i], HULL[i + 1]];
    a.0 + (b.0 - a.0) * ((y - a.1) / (b.1 - a.1)).clamp(0.0, 1.0)
}

fn body(b: &mut MeshBuilder) {
    let line = Curve::smooth(&HULL, false, 4);
    let part = |from: f32, to: f32| Curve {
        points: line
            .points
            .iter()
            .filter(|p| p.pos.y >= from - 1e-4 && p.pos.y <= to + 1e-4)
            .copied()
            .collect(),
        closed: false,
    };
    b.place(along_y(), |b| {
        b.material(materials::enamel(CREAM));
        let mark = b.mark();
        b.lathe(&part(-0.545, 0.36), 40);
        b.repaint(mark, |p, _, paint| {
            paint.light = 0.75 + 0.25 * smoothstep(-0.55, -0.3, p.y);
        });
        b.material(materials::lacquer(RED));
        b.lathe(&part(0.36, 0.70), 40);
        // Pressed seams between the tin sheets.
        b.material(materials::chrome());
        for y in [0.36f32, -0.17] {
            b.place(at(0.0, 0.0, y), |b| b.torus(hull(y), 0.0085, 40, 6));
        }
        // Printed chequered band.
        for i in 0..32 {
            let color = if i % 2 == 0 { 0xF7F2E6 } else { 0x202226 };
            b.material(materials::enamel(color));
            for row in 0..2 {
                let y = -0.155 + 0.045 * row as f32;
                let turn = TAU * (i as f32 + row as f32) / 32.0;
                let edge = Curve::open(&[
                    (hull(y) + 0.0035, y, 0.0),
                    (hull(y + 0.045) + 0.0035, y + 0.045, 0.0),
                ]);
                b.lathe_arc(&edge, 2, turn, turn + TAU / 32.0);
            }
        }
        // Blue band under the nose.
        b.material(materials::enamel(BLUE));
        let band = |from: f32, to: f32| {
            Curve::open(&[(hull(from) + 0.003, from, 0.0), (hull(to) + 0.003, to, 0.0)])
        };
        b.lathe(&band(0.275, 0.345), 40);
        // Nozzle: a copper bell, dark inside.
        b.material(materials::copper());
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.070, -0.645, 0.0),
                    (0.092, -0.65, 0.004),
                    (0.098, -0.645, 0.004),
                    (0.078, -0.58, 0.05),
                    (0.085, -0.53, 0.02),
                ],
                false,
                3,
            ),
            28,
        );
        b.material(materials::matte(0x1A1716));
        b.place(
            at(0.0, 0.0, -0.63) * Mat4::from_rotation_x(std::f32::consts::PI),
            |b| b.plate(&Curve::circle(0.082, 24).into()),
        );
        // Antenna tip.
        b.material(materials::chrome());
        b.place(at(0.0, 0.0, 0.695), |b| b.sphere(0.014, 3));
    });
    // Fins, pressed from sheet and riveted on.
    let fin = Curve::polygon(&[
        (0.10, -0.52, 0.0),
        (0.165, -0.60, 0.05),
        (0.205, -0.70, 0.012),
        (0.25, -0.70, 0.012),
        (0.25, -0.50, 0.10),
        (0.19, -0.30, 0.10),
        (0.158, -0.20, 0.0),
        (0.14, -0.20, 0.0),
    ]);
    for i in 0..4 {
        b.place(rot_y(TAU * i as f32 / 4.0), |b| {
            b.material(materials::lacquer(RED));
            b.extrude(&fin.clone().into(), Extrude::new(0.024, 0.006));
            b.material(materials::steel());
            for (x, y) in [(0.175f32, -0.33f32), (0.17, -0.44)] {
                for side in [0.0, std::f32::consts::PI] {
                    b.place(at(x, y, 0.0) * rot_y(side) * at(0.0, 0.0, 0.012), |b| {
                        b.rivet(0.010)
                    });
                }
            }
        });
    }
    // Porthole with a small pilot light of sky behind the glass.
    let y = 0.115;
    b.place(at(0.0, y, hull(y) - 0.006), |b| {
        b.material(materials::brass());
        b.ring(0.082, 0.056, 0.034, 0.009, 32);
        b.material(materials::steel());
        b.around(8, |b, _| {
            b.place(at(0.069, 0.0, 0.016), |b| b.rivet(0.0065));
        });
        b.material(materials::lacquer(0x5FB4E8));
        b.dome(0.058, 0.014, 4, 24);
        b.material(materials::enamel(0xF7FAFF));
        b.place(rot_z(0.7) * at(0.0, 0.030, 0.0125), |b| {
            b.place(Mat4::from_scale(Vec3::new(1.0, 0.4, 0.3)), |b| {
                b.sphere(0.017, 3)
            });
        });
    });
}
