//! Windmill with six painted sheet-metal sails.

use super::common::belt_pulley;
use super::{PartModel, Stage};
use crate::kit::{Curve, MeshBuilder, Path, along_y, at, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat3, Vec3};
use std::f32::consts::TAU;

const RADIUS: f32 = 0.88;
const SAILS: usize = 6;

pub struct Windmill {
    mast: Mesh,
    rotor: Mesh,
    pulley: Mesh,
}

impl Windmill {
    pub fn build(library: &mut Library) -> Self {
        Self {
            mast: library.mesh(mast),
            rotor: library.mesh(rotor),
            pulley: belt_pulley(library, 0.12),
        }
    }
}

impl PartModel for Windmill {
    fn emit(&self, stage: &mut Stage) {
        let spin = rot_z(stage.spin());
        stage.fixed(self.mast);
        stage.mesh(self.rotor, spin);
        stage.mesh(self.pulley, spin);
    }
}

/// Point on a sail: `t` runs from root to tip and `s` across, from -1 at the
/// leading to 1 at the trailing edge.
fn sail(t: f32, s: f32) -> Vec3 {
    let r = 0.13 + (RADIUS - 0.145) * t;
    // Narrow root, broad shoulder, rounded tip.
    let shoulder = smoothstep(0.0, 0.3, t);
    let tip = (1.0 - ((t - 0.86) / 0.14).max(0.0).powi(2)).max(0.0).sqrt();
    let chord = (0.05 + 0.17 * shoulder) * (0.35 + 0.65 * tip);
    let pitch = 0.75 - 0.4 * t;
    // Sheet rolled into a shallow scoop.
    let bow = 0.045 * shoulder * (1.0 - s * s);
    let local = Vec3::new(0.0, s * chord + 0.03 * shoulder, bow);
    // Wind from the front drives the wheel clockwise.
    Vec3::new(r, 0.0, 0.02) + Mat3::from_rotation_x(pitch) * local
}

fn rotor(b: &mut MeshBuilder) {
    let (rows, columns) = (13, 9);
    for i in 0..SAILS {
        let color = if i % 2 == 0 { 0xC9302A } else { 0xEFE6D2 };
        b.place(rot_z(TAU * i as f32 / SAILS as f32), |b| {
            b.material(materials::enamel(color));
            let mark = b.mark();
            let thickness = 0.008;
            let grid = |r: usize, c: usize| {
                (
                    r as f32 / (rows - 1) as f32,
                    2.0 * c as f32 / (columns - 1) as f32 - 1.0,
                )
            };
            for side in [1.0f32, -1.0] {
                b.surface(rows, columns, false, |r, c| {
                    let (t, s) = grid(r, c);
                    let s = s * side;
                    sail(t, s) - Vec3::Z * (thickness * 0.5) * side
                });
            }
            b.repaint(mark, |p, _, paint| {
                let r = p.truncate().length();
                paint.light = 0.6 + 0.4 * smoothstep(0.16, 0.34, r);
            });
            // Rolled bead around the edge gives the sheet its thickness.
            let mut edge = Vec::new();
            for k in 0..rows {
                edge.push(sail(k as f32 / (rows - 1) as f32, -1.0));
            }
            for k in 1..columns - 1 {
                edge.push(sail(1.0, 2.0 * k as f32 / (columns - 1) as f32 - 1.0));
            }
            for k in (0..rows).rev() {
                edge.push(sail(k as f32 / (rows - 1) as f32, 1.0));
            }
            b.tube(&Path::open(edge), 0.0085, 6);
            // Steel spar behind the sail with two bolts through it.
            b.material(materials::steel());
            let spar = [0.0f32, 0.35, 0.72].map(|t| sail(t, 0.0) - Vec3::Z * 0.022);
            b.tube(
                &Path::open(std::iter::once(Vec3::new(0.05, 0.0, 0.0)).chain(spar)),
                0.013,
                8,
            );
            for t in [0.12f32, 0.40] {
                let normal =
                    (sail(t, 0.2) - sail(t, -0.2)).cross(sail(t - 0.05, 0.0) - sail(t + 0.05, 0.0));
                let turn = glam::Quat::from_rotation_arc(Vec3::Z, normal.normalize());
                let turn = if normal.z < 0.0 {
                    glam::Quat::from_rotation_arc(Vec3::Z, -normal.normalize())
                } else {
                    turn
                };
                let place =
                    glam::Mat4::from_translation(sail(t, 0.0)) * glam::Mat4::from_quat(turn);
                b.place(place, |b| b.rivet(0.015));
            }
        });
    }
    // Hub casting.
    b.material(materials::cast_iron());
    b.lathe(
        &Curve::with_quality(
            &[
                (0.0, -0.09, 0.0),
                (0.12, -0.09, 0.02),
                (0.145, 0.0, 0.05),
                (0.12, 0.10, 0.03),
                (0.06, 0.14, 0.02),
                (0.0, 0.14, 0.0),
            ],
            false,
            3,
        ),
        36,
    );
}

fn mast(b: &mut MeshBuilder) {
    // Lattice tower behind the sails.
    let paint = materials::enamel(0x4C6B78);
    b.material(paint);
    let (top, bottom) = (-0.10f32, -0.86f32);
    let corner = |y: f32, side: f32, front: f32| {
        let t = (top - y) / (top - bottom);
        Vec3::new(
            side * (0.09 + 0.24 * t),
            y,
            -0.36 + front * (0.05 + 0.10 * t),
        )
    };
    for side in [-1.0f32, 1.0] {
        for front in [-1.0f32, 1.0] {
            b.tube(
                &Path::open([corner(top, side, front), corner(bottom, side, front)]),
                0.018,
                8,
            );
        }
    }
    let levels = [-0.16f32, -0.38, -0.62, -0.84];
    for pair in levels.windows(2) {
        for front in [-1.0f32, 1.0] {
            let c = |y: f32, s: f32| corner(y, s, front);
            b.tube(&Path::open([c(pair[0], -1.0), c(pair[1], 1.0)]), 0.010, 6);
            b.tube(&Path::open([c(pair[0], 1.0), c(pair[1], -1.0)]), 0.010, 6);
            b.tube(&Path::open([c(pair[0], -1.0), c(pair[0], 1.0)]), 0.012, 6);
        }
    }
    b.material(materials::cast_iron());
    b.place(at(0.0, -0.875, -0.36), |b| {
        b.rounded_box(Vec3::new(0.76, 0.045, 0.40), 0.014, 2)
    });
    b.material(materials::steel());
    for x in [-0.33f32, 0.33] {
        for z in [-0.22f32, -0.50] {
            b.place(at(x, -0.853, z) * along_y(), |b| b.hex_bolt(0.018));
        }
    }
    // Bearing head.
    b.material(paint);
    b.place(at(0.0, 0.0, -0.30), |b| b.cylinder(0.115, 0.32, 0.03, 32));
    b.place(at(0.0, -0.08, -0.36), |b| {
        b.rounded_box(Vec3::new(0.24, 0.10, 0.20), 0.02, 2)
    });
    b.material(materials::steel());
    b.place(at(0.0, 0.0, -0.12), |b| b.cylinder(0.05, 0.10, 0.006, 20));
    b.place(at(0.0, 0.118, -0.32) * along_y(), |b| b.hex_bolt(0.02));
}
