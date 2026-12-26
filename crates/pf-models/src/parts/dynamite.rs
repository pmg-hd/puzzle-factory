//! Three sticks of dynamite tied together.

use super::fire::Fuse;
use super::{PartModel, Stage};
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, Rng, Shape, along_y, at, rot_x, rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::Vec3;
use pf_core::PartKind;
use pf_core::shape;
use pf_scene::Material;
use std::f32::consts::{PI, TAU};

const STICK: f32 = 0.0965;
const SPACING: f32 = 0.196;
const TOP: f32 = 0.25;
const BOTTOM: f32 = -0.45;

pub struct Dynamite {
    sticks: Mesh,
    fuse: Fuse,
}

impl Dynamite {
    pub fn build(library: &mut Library) -> Self {
        let (tip, _) = shape::fuse(PartKind::Dynamite).expect("dynamite has a fuse");
        Self {
            sticks: library.mesh(sticks),
            fuse: Fuse::build(
                library,
                &[
                    Vec3::new(0.0, TOP - 0.02, 0.0),
                    Vec3::new(0.01, TOP + 0.045, 0.0),
                    Vec3::new(0.10, TOP + 0.075, 0.05),
                    Vec3::new(0.15, TOP + 0.125, 0.06),
                    Vec3::new(0.08, TOP + 0.155, 0.04),
                    tip.extend(0.0),
                ],
            ),
        }
    }
}

impl PartModel for Dynamite {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.sticks);
        self.fuse.emit(stage);
    }
}

fn sticks(b: &mut MeshBuilder) {
    let mut rng = Rng::new(4);
    // Waxed paper has a soft sheen.
    let paper = Material {
        texture: pf_scene::TextureId::Plaster,
        roughness: 0.7,
        clearcoat: 0.45,
        ..materials::matte(0xC4281C)
    };
    let middle = (TOP + BOTTOM) * 0.5;
    for i in 0..3 {
        let x = SPACING * (i as f32 - 1.0);
        b.place(
            at(x, middle, 0.0) * along_y() * rot_z(rng.range(0.0, TAU)),
            |b| {
                b.material(paper);
                b.uv_offset(rng.unit(), rng.unit());
                let half = (TOP - BOTTOM) * 0.5;
                let mark = b.mark();
                b.lathe(
                    &Curve::with_quality(
                        &[
                            (STICK * 0.8, -half, 0.0),
                            (STICK, -half, 0.018),
                            (STICK, half, 0.018),
                            (STICK * 0.8, half, 0.0),
                        ],
                        false,
                        3,
                    ),
                    28,
                );
                b.repaint(mark, |p, _, paint| {
                    let to_neighbour = ((p.x.abs() - 0.1).abs()).min(1.0);
                    paint.light = 0.55 + 0.45 * smoothstep(0.0, 0.05, to_neighbour);
                });
                // Ends folded in over a cardboard disc.
                b.material(materials::matte(0x9E2117));
                for side in [0.0, PI] {
                    b.place(rot_x(side) * at(0.0, 0.0, half), |b| {
                        b.surface(4, 48, true, |row, column| {
                            let t = row as f32 / 3.0;
                            let a = -TAU * column as f32 / 48.0;
                            let r = STICK * (0.82 - 0.56 * t);
                            let fold = if column % 4 < 2 { 0.0025 } else { -0.0025 };
                            Vec3::new(a.cos() * r, a.sin() * r, fold - 0.010 * t)
                        });
                    });
                }
                b.material(materials::matte(0xCDB88A));
                for side in [0.0, PI] {
                    b.place(rot_x(side) * at(0.0, 0.0, half - 0.009), |b| {
                        b.plate(&Curve::circle(STICK * 0.35, 16).into())
                    });
                }
            },
        );
    }
    b.uv_offset(0.0, 0.0);
    twine(b);
    label(b);
}

/// Two wraps of twine, three turns each.
fn twine(b: &mut MeshBuilder) {
    b.material(materials::rope(0xD8BE86));
    let reach = STICK + 0.007;
    for y in [0.13f32, -0.33] {
        for turn in 0..3 {
            let y = y + 0.021 * (turn as f32 - 1.0);
            let mut points = Vec::new();
            for i in 0..=8 {
                let a = PI * (i as f32 / 8.0 - 0.5);
                points.push(Vec3::new(SPACING + reach * a.cos(), y, -reach * a.sin()));
            }
            for i in 0..=8 {
                let a = PI * (i as f32 / 8.0 + 0.5);
                points.push(Vec3::new(-SPACING + reach * a.cos(), y, -reach * a.sin()));
            }
            b.sweep(
                &Curve::circle(0.0115, 7),
                &Path::closed(points),
                Default::default(),
            );
        }
    }
    // Bow in front.
    let front = reach + 0.012;
    for side in [-1.0f32, 1.0] {
        let p = |x: f32, y: f32, z: f32| Vec3::new(side * x - 0.2, 0.13 + y, front + z);
        b.tube(
            &Path::smooth(
                &[
                    p(0.0, 0.0, 0.0),
                    p(0.045, 0.035, 0.016),
                    p(0.082, 0.014, 0.018),
                    p(0.05, -0.012, 0.012),
                    p(0.0, 0.0, 0.004),
                ],
                false,
                5,
            ),
            0.009,
            7,
        );
        b.tube(
            &Path::smooth(
                &[
                    p(0.0, 0.0, 0.0),
                    p(0.02, -0.05, 0.012),
                    p(0.045, -0.10, 0.002),
                ],
                false,
                5,
            ),
            0.009,
            7,
        );
    }
    b.place(at(-0.2, 0.13, front + 0.006), |b| b.sphere(0.017, 4));
}

/// Paper label across the front.
fn label(b: &mut MeshBuilder) {
    let place = at(0.0, -0.10, STICK + 0.004);
    b.place(place, |b| {
        b.material(materials::matte(0xF1E6C8));
        let edge = Curve::rect(0.42, 0.2, 0.012);
        b.extrude(&edge.into(), Extrude::new(0.008, 0.002).steps(1));
        b.material(materials::matte(0x23201E));
        b.place(at(0.0, 0.0, 0.0052), |b| {
            let frame =
                Shape::new(Curve::rect(0.396, 0.176, 0.008)).hole(Curve::rect(0.38, 0.16, 0.004));
            b.plate(&frame);
            // T N T.
            let bar = 0.030;
            for x in [-0.115f32, 0.115] {
                b.place(at(x, 0.0, 0.0), |b| {
                    let t = Curve::polygon(&[
                        (-bar * 0.5, -0.055, 0.0),
                        (bar * 0.5, -0.055, 0.0),
                        (bar * 0.5, 0.055 - bar, 0.0),
                        (0.045, 0.055 - bar, 0.0),
                        (0.045, 0.055, 0.0),
                        (-0.045, 0.055, 0.0),
                        (-0.045, 0.055 - bar, 0.0),
                        (-bar * 0.5, 0.055 - bar, 0.0),
                    ]);
                    b.plate(&t.into());
                });
            }
            let n = Curve::polygon(&[
                (-0.044, -0.055, 0.0),
                (-0.016, -0.055, 0.0),
                (-0.016, 0.010, 0.0),
                (0.018, -0.055, 0.0),
                (0.044, -0.055, 0.0),
                (0.044, 0.055, 0.0),
                (0.016, 0.055, 0.0),
                (0.016, -0.010, 0.0),
                (-0.018, 0.055, 0.0),
                (-0.044, 0.055, 0.0),
            ]);
            b.plate(&n.into());
        });
    });
}
