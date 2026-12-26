//! Tailor's shears that snap shut.

use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Path, Shape, at, rot_x, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Vec2, Vec3};
use pf_scene::Material;
use std::f32::consts::PI;

/// Angle of each half from the centre line while open.
const OPEN: f32 = 0.455;
const RED: u32 = 0xC8281E;

pub struct Scissors {
    /// The half whose blade points up while open, and the other one.
    halves: [Mesh; 2],
    pivot: Mesh,
}

impl Scissors {
    pub fn build(library: &mut Library) -> Self {
        Self {
            halves: [
                library.mesh(|b| {
                    b.place(at(0.0, 0.0, 0.021), half);
                }),
                library.mesh(|b| {
                    b.place(rot_x(PI) * at(0.0, 0.0, 0.021), half);
                }),
            ],
            pivot: library.mesh(|b| {
                b.material(materials::brass());
                for side in [0.0, PI] {
                    b.place(rot_x(side), |b| {
                        b.lathe(
                            &Curve::with_quality(
                                &[
                                    (0.062, 0.036, 0.0),
                                    (0.062, 0.052, 0.006),
                                    (0.046, 0.058, 0.006),
                                    (0.042, 0.074, 0.010),
                                    (0.0, 0.078, 0.0),
                                ],
                                false,
                                3,
                            ),
                            28,
                        );
                        b.material(materials::matte(0x3A2A18));
                        b.place(at(0.0, 0.0, 0.0785) * rot_z(0.5), |b| {
                            b.plate(&Curve::rect(0.062, 0.010, 0.0).into())
                        });
                        b.material(materials::brass());
                    });
                }
                // Standoff that carries the shears in front of the wall.
                b.material(materials::dark_steel());
                b.place(at(0.0, 0.0, -0.36), |b| b.cylinder(0.040, 0.62, 0.006, 18));
            }),
        }
    }
}

impl PartModel for Scissors {
    fn emit(&self, stage: &mut Stage) {
        let angle = OPEN * (1.0 - stage.view.pose.clamp(0.0, 1.0));
        stage.mesh(self.halves[0], rot_z(angle));
        stage.mesh(self.halves[1], rot_z(-angle));
        stage.fixed(self.pivot);
    }
}

/// One half along `x`, blade forward with its edge at `y = 0` looking down.
fn half(b: &mut MeshBuilder) {
    // Blade: flat back, hollow-ground towards the edge.
    b.material(Material {
        roughness: 0.95,
        metallic: 0.8,
        ..materials::steel()
    });
    let spine = |t: f32| {
        let taper = 1.0 - smoothstep(0.55, 1.0, t);
        0.018 + 0.066 * (0.35 * (1.0 - t) + 0.65 * taper)
    };
    let (rows, reach) = (15, 0.665f32);
    let row = |i: usize| i as f32 / (rows - 1) as f32;
    // Cross-section from the edge over the ground face to the spine and back.
    let section = |t: f32| {
        let (low, high) = (-0.022 * (1.0 - t), spine(t));
        let thick = 0.030 * (1.0 - 0.45 * t);
        [
            Vec2::new(low, -0.014),
            Vec2::new(low + (high - low) * 0.42, -0.014 + thick * 0.95),
            Vec2::new(high - 0.006, -0.014 + thick),
            Vec2::new(high, -0.014 + thick * 0.7),
            Vec2::new(high, -0.014),
        ]
    };
    for k in 0..5 {
        // Facets stay crisp, as every one has its own vertices.
        b.surface(rows, 2, false, |r, c| {
            let t = row(r);
            let p = section(t)[(k + 1 - c) % 5];
            Vec3::new(-0.02 + reach * t, p.x, p.y)
        });
    }
    let tip = section(1.0).map(|p| (p.x, p.y, 0.0));
    b.place(
        at(-0.02 + reach, 0.0, 0.0)
            * glam::Mat4::from_cols(
                Vec3::Y.extend(0.0),
                Vec3::Z.extend(0.0),
                Vec3::X.extend(0.0),
                Vec3::ZERO.extend(1.0),
            ),
        |b| b.plate(&Curve::polygon(&tip).into()),
    );
    // Ricasso around the pivot and the forged shank.
    let shank = Curve::polygon(&[
        (0.10, -0.030, 0.01),
        (0.12, 0.072, 0.02),
        (0.02, 0.082, 0.05),
        (-0.10, 0.045, 0.05),
        (-0.27, -0.028, 0.03),
        (-0.27, -0.072, 0.01),
        (-0.10, -0.058, 0.08),
        (0.0, -0.062, 0.05),
    ]);
    b.extrude(&shank.into(), Extrude::new(0.034, 0.008));
    // Enamelled bow for the fingers.
    b.material(materials::lacquer(RED));
    let bow = |rx: f32, ry: f32, n: usize| Curve::ellipse(rx, ry, n).moved(-0.468, -0.082);
    let ring = Shape::new(bow(0.176, 0.098, 48)).hole(bow(0.118, 0.052, 40));
    b.extrude(&ring, Extrude::new(0.052, 0.020).steps(4));
    b.place(at(0.0, 0.0, 0.0), |b| {
        b.sweep(
            &Curve::rect(0.044, 0.050, 0.014),
            &Path::smooth(
                &[
                    Vec3::new(-0.335, -0.065, 0.0),
                    Vec3::new(-0.27, -0.050, 0.0),
                    Vec3::new(-0.20, -0.028, 0.0),
                ],
                false,
                4,
            ),
            crate::kit::SweepOptions {
                twist: 0.0,
                caps: true,
            },
        );
    });
}
