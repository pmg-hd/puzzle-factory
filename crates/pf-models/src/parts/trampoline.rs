//! Mini trampoline whose mat and springs follow the simulated deflection.

use super::{PartModel, Stage};
use crate::kit::{Curve, MeshBuilder, Path, SweepOptions, at, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3};
use pf_scene::{Material, TextureId};
use std::f32::consts::PI;

const FRAME_X: f32 = 0.765;
const FRAME_Z: f32 = 0.45;
const FRAME_Y: f32 = 0.205;
const TUBE: f32 = 0.034;
const MAT_X: f32 = 0.62;
const MAT_Z: f32 = 0.32;
const MAT_Y: f32 = 0.235;

/// The mat bends, which a rigid transform cannot do, so it is prebuilt for a
/// range of deflections like the pages of a flip book.
const LOWEST: f32 = -0.30;
const STEP: f32 = 0.02;
const PAGES: usize = 23;

pub struct Trampoline {
    frame: Mesh,
    mats: Vec<Mesh>,
}

impl Trampoline {
    pub fn build(library: &mut Library) -> Self {
        let frame = library.mesh(frame);
        let mats = (0..PAGES)
            .map(|i| library.mesh(|b| mat(b, LOWEST + STEP * i as f32)))
            .collect();
        Self { frame, mats }
    }
}

impl PartModel for Trampoline {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.frame);
        let page = ((stage.view.pose - LOWEST) / STEP)
            .round()
            .clamp(0.0, PAGES as f32 - 1.0);
        stage.fixed(self.mats[page as usize]);
    }
}

fn frame(b: &mut MeshBuilder) {
    let (x, z) = (FRAME_X, FRAME_Z);
    let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    b.material(materials::enamel(0x1F5FAE));
    let ring = Path::bent(
        &[
            (p(-x, FRAME_Y, -z), 0.16),
            (p(x, FRAME_Y, -z), 0.16),
            (p(x, FRAME_Y, z), 0.16),
            (p(-x, FRAME_Y, z), 0.16),
        ],
        true,
        6,
    );
    b.sweep(&Curve::circle(TUBE, 12), &ring, SweepOptions::default());
    // Bent tube legs: one hoop on each side.
    b.material(materials::steel());
    let foot = -0.25 + 0.034;
    for side in [-1.0f32, 1.0] {
        let (top, low) = (side * 0.60, side * 0.70);
        let hoop = Path::bent(
            &[
                (p(top, FRAME_Y - 0.02, z), 0.0),
                (p(low, foot, z), 0.09),
                (p(low, foot, -z), 0.09),
                (p(top, FRAME_Y - 0.02, -z), 0.0),
            ],
            false,
            6,
        );
        b.tube(&hoop, 0.027, 10);
        // Sockets welded to the frame.
        b.material(materials::enamel(0x1F5FAE));
        for front in [-1.0f32, 1.0] {
            let down = (p(low, foot, 0.0) - p(top, FRAME_Y, 0.0)).normalize();
            let turn = Mat4::from_quat(glam::Quat::from_rotation_arc(Vec3::Z, down));
            b.place(
                at(top, FRAME_Y, front * z) * turn * at(0.0, 0.0, 0.055),
                |b| {
                    b.cylinder(0.036, 0.09, 0.006, 14);
                },
            );
        }
        // Rubber sleeves on the floor.
        b.material(materials::matte(0x202124));
        for front in [-1.0f32, 1.0] {
            b.place(at(low, foot, front * 0.24), |b| {
                b.ring(0.034, 0.02, 0.12, 0.01, 14)
            });
        }
        b.material(materials::steel());
    }
    // Cross braces between the hoops.
    for front in [-1.0f32, 1.0] {
        let y = -0.055;
        let reach = 0.60 + 0.10 * (FRAME_Y - y) / (FRAME_Y - foot);
        b.place(at(0.0, y, front * z) * crate::kit::along_x(), |b| {
            b.cylinder(0.018, 2.0 * reach, 0.003, 10);
        });
        for side in [-1.0f32, 1.0] {
            b.place(at(side * reach, y, front * (z + 0.022)), |b| {
                b.hex_bolt(0.020)
            });
        }
    }
    // Vinyl pads wrapped around the frame where people climb on.
    b.material(Material {
        clearcoat: 0.3,
        ..materials::matte(0xD8342B)
    });
    for front in [-1.0f32, 1.0] {
        let mark = b.mark();
        b.place(at(0.0, FRAME_Y, front * z) * crate::kit::along_x(), |b| {
            b.ring(TUBE + 0.013, TUBE - 0.004, 0.62, 0.012, 18);
        });
        b.repaint(mark, |q, n, paint| {
            // Seams every fifteen centimetres.
            let seam = ((q.x / 0.155).fract().abs() - 0.5).abs();
            paint.light = 0.85 + 0.15 * smoothstep(0.0, 0.1, seam) * n.y.max(0.0);
        });
    }
}

fn mat(b: &mut MeshBuilder, sag: f32) {
    // Weight lands near the middle: the fabric hangs in a smooth bowl.
    let height = |x: f32, z: f32| {
        let bowl = |t: f32| (0.5 + 0.5 * (PI * t.clamp(-1.0, 1.0)).cos()).powf(0.75);
        MAT_Y + sag * (0.12 + 0.88 * bowl(x / (MAT_X * 1.12)) * bowl(z / (MAT_Z * 1.5)))
    };
    let point = |u: f32, v: f32, lift: f32| {
        // Slightly rounded rectangle.
        let (x, z) = (u * MAT_X, v * MAT_Z);
        let pull = 0.04 * (u * u * v * v);
        Vec3::new(
            x * (1.0 - pull),
            height(x, z) + lift,
            z * (1.0 - pull * 2.0),
        )
    };
    let weave = Material {
        texture: TextureId::Felt,
        uv_scale: 6.0,
        ..materials::matte(0x24262B)
    };
    let (rows, columns) = (9, 21);
    let uv = |r: usize, c: usize| {
        let t = |i: usize, n: usize| 2.0 * i as f32 / (n - 1) as f32 - 1.0;
        (t(c, columns), t(r, rows))
    };
    b.material(weave);
    for lift in [0.007f32, -0.007] {
        let mark = b.mark();
        b.surface(rows, columns, false, |r, c| {
            let (u, v) = uv(r, c);
            // Row order decides which way the normals point.
            point(u, if lift > 0.0 { -v } else { v }, lift)
        });
        b.repaint(mark, |p, _, paint| {
            // Stitched border and a target mark in the middle.
            let edge = (p.x.abs() / MAT_X).max(p.z.abs() / MAT_Z);
            if edge > 0.88 {
                paint.tint = Vec3::splat(0.55);
            }
        });
    }
    // Hem closing the edge.
    let mut rim = Vec::new();
    let n = 14;
    for (from, to) in [
        ((-1.0, 1.0), (1.0, 1.0)),
        ((1.0, 1.0), (1.0, -1.0)),
        ((1.0, -1.0), (-1.0, -1.0)),
        ((-1.0, -1.0), (-1.0, 1.0)),
    ] {
        for i in 0..n {
            let t = i as f32 / n as f32;
            let (from, to): ((f32, f32), (f32, f32)) = (from, to);
            rim.push(point(
                from.0 + (to.0 - from.0) * t,
                from.1 + (to.1 - from.1) * t,
                0.0,
            ));
        }
    }
    b.material(materials::matte(0xD6D8DC));
    b.sweep(
        &Curve::circle(0.013, 6),
        &Path::closed(rim),
        SweepOptions::default(),
    );

    // Coil springs, modelled as ribbed rods.
    b.material(materials::chrome());
    let mut spring = |from: Vec3, to: Vec3| {
        let length = from.distance(to);
        let turn = glam::Quat::from_rotation_arc(Vec3::Z, (to - from) / length);
        let coils = 7;
        let points: Vec<(f32, f32)> = (0..=coils * 2)
            .map(|i| {
                let r = if i % 2 == 0 { 0.0075 } else { 0.0125 };
                (r, length * i as f32 / (coils * 2) as f32)
            })
            .collect();
        b.place(Mat4::from_translation(from) * Mat4::from_quat(turn), |b| {
            b.lathe(&Curve::smooth(&points, false, 1), 6);
        });
    };
    for i in 0..9 {
        let u = -0.88 + 0.22 * i as f32;
        for v in [-1.0f32, 1.0] {
            spring(
                point(u, v, 0.0),
                Vec3::new(u * FRAME_X * 0.93, FRAME_Y + 0.015, v * (FRAME_Z - 0.025)),
            );
        }
    }
    for i in 0..4 {
        let v = -0.72 + 0.48 * i as f32;
        for u in [-1.0f32, 1.0] {
            spring(
                point(u, v, 0.0),
                Vec3::new(u * (FRAME_X - 0.025), FRAME_Y + 0.015, v * FRAME_Z * 0.85),
            );
        }
    }
}
