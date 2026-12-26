//! Electric desk fan with a wire cage.

use super::common::{indicator, jack};
use super::{PartModel, Stage};
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, along_x, along_y, at, rot_x, rot_y, rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec2, Vec3};
use pf_core::PartKind;
use pf_core::shape::FAN_HUB;
use pf_scene::Material;
use std::f32::consts::TAU;

const MINT: u32 = 0x5FB8A6;
/// The head looks forward and half-way to the viewer, so that the cage reads
/// as a circle and the direction of the wind can still be told.
const HEAD_TURN: f32 = 0.56;
const CAGE: f32 = 0.482;
const BASE_TOP: f32 = -0.62;
const LAMP: Vec3 = Vec3::new(0.27, -0.60, 0.17);

pub struct Fan {
    stand: Mesh,
    cage: Mesh,
    blades: Mesh,
    lamp: Mesh,
}

impl Fan {
    pub fn build(library: &mut Library) -> Self {
        Self {
            stand: library.mesh(|b| {
                stand(b);
                b.place(head(), motor);
            }),
            cage: library.mesh(|b| {
                b.place(head(), cage);
            }),
            blades: library.mesh(blades),
            lamp: library.mesh(|b| {
                b.place(lamp_frame(), |b| indicator(b, 0xFFA02E, 0.024));
            }),
        }
    }
}

impl PartModel for Fan {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power.clamp(0.0, 1.0);
        stage.fixed(self.stand);
        // Clockwise seen from the front of the fan.
        stage.mesh(self.blades, head() * rot_z(-stage.spin()));
        stage.fixed(self.cage);
        stage.fixed(self.lamp).glow = power;
        stage.light(
            LAMP + Vec3::new(0.0, 0.08, 0.08),
            Vec3::new(0.5, 0.25, 0.05) * power,
            0.5,
        );
    }
}

/// Hub of the blades with `+z` as the direction of the wind.
fn head() -> Mat4 {
    Mat4::from_translation(FAN_HUB.extend(-0.02)) * rot_y(HEAD_TURN)
}

fn lamp_frame() -> Mat4 {
    Mat4::from_translation(LAMP) * rot_x(-1.0)
}

fn stand(b: &mut MeshBuilder) {
    let paint = materials::enamel(MINT);
    b.material(paint);
    // Oval foot with a domed top.
    let foot = [
        (0.0f32, -0.745f32),
        (0.400, -0.745),
        (0.410, -0.700),
        (0.375, -0.655),
        (0.26, -0.628),
        (0.10, BASE_TOP + 0.012),
        (0.0, BASE_TOP + 0.02),
    ];
    let profile = Curve::with_quality(
        &[
            (foot[0].0, foot[0].1, 0.0),
            (foot[1].0, foot[1].1, 0.01),
            (foot[2].0, foot[2].1, 0.03),
            (foot[3].0, foot[3].1, 0.05),
            (foot[4].0, foot[4].1, 0.2),
            (foot[5].0, foot[5].1, 0.2),
            (foot[6].0, foot[6].1, 0.0),
        ],
        false,
        3,
    );
    b.place(
        Mat4::from_scale(Vec3::new(1.0, 1.0, 0.80)) * along_y(),
        |b| b.lathe(&profile, 44),
    );
    b.material(materials::chrome());
    b.place(
        at(0.0, -0.722, 0.0) * Mat4::from_scale(Vec3::new(1.0, 1.0, 0.80)) * along_y(),
        |b| b.torus(0.405, 0.0085, 56, 6),
    );
    // Neck: a chromed tube in a painted collar.
    b.place(at(0.0, -0.44, -0.16) * rot_x(-0.12) * along_y(), |b| {
        b.cylinder(0.040, 0.48, 0.004, 20)
    });
    b.material(paint);
    b.place(at(0.0, -0.60, -0.14) * along_y(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.13, -0.04, 0.0),
                    (0.075, 0.02, 0.05),
                    (0.062, 0.10, 0.008),
                    (0.04, 0.10, 0.0),
                ],
                false,
                4,
            ),
            28,
        );
    });
    // Socket on a small housing of its own.
    let socket = PartKind::Fan.def().sockets[0].pos;
    b.place(at(socket.x + 0.015, socket.y, 0.23), |b| {
        b.rounded_box(Vec3::new(0.19, 0.18, 0.27), 0.035, 3)
    });
    b.place(at(socket.x + 0.01, socket.y, 0.364), |b| jack(b, false));
    // Speed buttons like piano keys, and the lamp above.
    b.material(materials::lacquer(0xF4EFE2));
    for i in 0..3 {
        b.place(
            at(-0.10 + 0.075 * i as f32, -0.640, 0.215) * rot_x(0.42),
            |b| b.rounded_box(Vec3::new(0.058, 0.03, 0.075), 0.009, 1),
        );
    }
}

/// Motor behind the blades.
fn motor(b: &mut MeshBuilder) {
    b.material(materials::enamel(MINT));
    b.lathe(
        &Curve::with_quality(
            &[
                (0.0, -0.37, 0.0),
                (0.075, -0.365, 0.05),
                (0.135, -0.28, 0.08),
                (0.142, -0.13, 0.03),
                (0.10, -0.085, 0.02),
                (0.0, -0.085, 0.0),
            ],
            false,
            3,
        ),
        32,
    );
    b.material(materials::chrome());
    b.place(at(0.0, 0.0, -0.145), |b| b.torus(0.142, 0.008, 36, 6));
    b.material(materials::steel());
    b.place(at(0.0, 0.0, -0.05), |b| b.cylinder(0.018, 0.12, 0.003, 12));
    // Ventilation slots.
    b.material(materials::matte(0x23302D));
    b.around(14, |b, _| {
        b.place(at(0.1385, 0.0, -0.205) * along_x(), |b| {
            b.place(at(0.0, 0.0, 0.002), |b| {
                b.plate(&Curve::rect(0.075, 0.016, 0.0075).into())
            });
        });
    });
}

/// Radius over depth of the front wires of the cage.
const FRONT_WIRE: [(f32, f32); 6] = [
    (0.070, 0.135),
    (0.20, 0.128),
    (0.33, 0.100),
    (0.436, 0.058),
    (0.468, 0.022),
    (CAGE, 0.0),
];

fn cage(b: &mut MeshBuilder) {
    let wire = Material {
        roughness: 0.5,
        ..materials::chrome()
    };
    b.material(wire);
    // Wires bow out in front and behind the blades and meet at the rim.
    let bow = |side: f32| {
        Path::smooth(
            &FRONT_WIRE.map(|(r, z)| Vec3::new(r, 0.0, z * side)),
            false,
            2,
        )
    };
    b.around(26, |b, _| b.tube(&bow(1.0), 0.0068, 5));
    b.around(12, |b, _| b.tube(&bow(-0.85), 0.0060, 4));
    b.place(at(0.0, 0.0, 0.116), |b| b.torus(0.265, 0.0065, 48, 5));
    b.torus(CAGE, 0.0165, 56, 6);
    // Badge in the middle.
    b.material(materials::enamel(0xD9402B));
    b.place(at(0.0, 0.0, 0.128), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, -0.006, 0.0),
                    (0.074, -0.006, 0.004),
                    (0.074, 0.010, 0.008),
                    (0.0, 0.020, 0.0),
                ],
                false,
                3,
            ),
            32,
        );
        b.material(materials::chrome());
        b.place(at(0.0, 0.0, 0.004), |b| b.torus(0.075, 0.006, 32, 6));
        b.place(at(0.0, 0.0, 0.016), |b| {
            b.around(3, |b, _| {
                let blade = Curve::polygon(&[
                    (0.0, -0.007, 0.003),
                    (0.05, -0.016, 0.012),
                    (0.05, 0.010, 0.012),
                    (0.0, 0.007, 0.003),
                ]);
                b.extrude(
                    &blade.into(),
                    Extrude::new(0.008, 0.002).steps(1).front_only(),
                );
            })
        });
    });
}

/// Three broad cream blades around `z`.
fn blades(b: &mut MeshBuilder) {
    b.material(materials::chrome());
    b.lathe(
        &Curve::with_quality(
            &[
                (0.0, -0.05, 0.0),
                (0.075, -0.05, 0.008),
                (0.078, 0.02, 0.02),
                (0.05, 0.062, 0.03),
                (0.0, 0.070, 0.0),
            ],
            false,
            4,
        ),
        28,
    );
    let (rows, columns) = (9, 9);
    // Paddle outline in polar coordinates, pitched like a propeller.
    let point = |t: f32, s: f32| {
        let r = 0.06 + 0.368 * t;
        let lobe = 0.30 + 0.38 * smoothstep(0.0, 0.55, t) - 0.10 * smoothstep(0.7, 1.0, t);
        let round = (1.0 - (t.max(0.72) - 0.72).powi(2) * 9.5).max(0.05);
        let a = s * lobe * round + 0.30 * t;
        let p = Vec2::from_angle(a) * r;
        p.extend(-s * (0.055 - 0.012 * t))
    };
    for i in 0..3 {
        b.material(materials::lacquer(if i == 0 { 0xE8583A } else { 0xF6EDD8 }));
        let mark = b.mark();
        b.place(rot_z(TAU * i as f32 / 3.0), |b| {
            for side in [1.0f32, -1.0] {
                b.surface(rows, columns, false, |r, c| {
                    let t = r as f32 / (rows - 1) as f32;
                    let s = (2.0 * c as f32 / (columns - 1) as f32 - 1.0) * side;
                    point(t, s) - Vec3::Z * 0.004 * side
                });
            }
            // Folded edge.
            let mut edge = Vec::new();
            for k in 0..rows {
                edge.push(point(k as f32 / (rows - 1) as f32, -1.0));
            }
            for k in 1..columns - 1 {
                edge.push(point(1.0, 2.0 * k as f32 / (columns - 1) as f32 - 1.0));
            }
            for k in (0..rows).rev() {
                edge.push(point(k as f32 / (rows - 1) as f32, 1.0));
            }
            b.tube(&Path::open(edge), 0.0055, 6);
        });
        b.repaint(mark, |p, _, paint| {
            paint.light = 0.6 + 0.4 * smoothstep(0.08, 0.2, p.truncate().length());
        });
    }
}
