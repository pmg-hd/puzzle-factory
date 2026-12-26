//! Thumbtacks pushed through a strip of cork, points up.

use super::Rigid;
use crate::kit::{Curve, Rng, along_y, at, noise, rot_x, rot_z, smoothstep};
use crate::materials;
use crate::model::Library;
use glam::Vec3;
use pf_scene::Material;

const BOTTOM: f32 = -0.15;
const CORK_TOP: f32 = -0.045;
const POINT: f32 = 0.147;

pub fn tacks(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        // Cork: coarse grains painted over a matte block.
        let mark = b.mark();
        b.material(Material {
            normal_strength: 1.6,
            ..materials::matte(0xC98F55)
        });
        let size = Vec3::new(0.80, CORK_TOP - BOTTOM - 0.012, 0.44);
        let middle = (CORK_TOP + BOTTOM + 0.012) * 0.5;
        cork(b, size, middle);
        b.repaint(mark, |p, _, paint| {
            let grain = noise(p * 46.0 + 3.0) + 0.6 * noise(p * 90.0);
            let dark = smoothstep(0.35, 0.75, grain);
            paint.tint = Vec3::ONE.lerp(Vec3::new(0.42, 0.33, 0.27), dark);
            paint.light = 0.85 + 0.15 * smoothstep(-0.14, -0.06, p.y);
        });
        // Painted steel tray under it.
        b.material(materials::enamel(0xB8352A));
        b.place(at(0.0, BOTTOM + 0.016, 0.0), |b| {
            b.rounded_box(Vec3::new(0.80, 0.032, 0.47), 0.008, 2)
        });
        let mut rng = Rng::new(7);
        for row in 0..3 {
            let count = if row == 1 { 5 } else { 6 };
            for i in 0..count {
                let x = 0.126 * (i as f32 - (count - 1) as f32 * 0.5) + rng.jitter(0.008);
                let z = 0.145 * (row as f32 - 1.0) + rng.jitter(0.008);
                let lean = rot_z(rng.jitter(0.06)) * rot_x(rng.jitter(0.06));
                b.place(at(x, CORK_TOP, z) * lean * along_y(), tack);
            }
        }
    }))
}

/// Slab with enough vertices to carry the painted grain.
fn cork(b: &mut crate::kit::MeshBuilder, size: Vec3, y: f32) {
    let half = size * 0.5;
    let mut face = |normal: Vec3, u: Vec3, v: Vec3, columns: usize, rows: usize| {
        b.grid(rows + 1, columns + 1, |r, c| {
            let (s, t) = (
                2.0 * c as f32 / columns as f32 - 1.0,
                2.0 * r as f32 / rows as f32 - 1.0,
            );
            let p = (normal + u * s + v * t) * half;
            let uv = glam::Vec2::new(s * half.dot(u.abs()), t * half.dot(v.abs()));
            (p + Vec3::Y * y, normal, uv)
        });
    };
    face(Vec3::Z, Vec3::X, Vec3::Y, 48, 5);
    face(Vec3::Y, Vec3::X, Vec3::NEG_Z, 40, 16);
    face(Vec3::X, Vec3::NEG_Z, Vec3::Y, 12, 4);
    face(Vec3::NEG_X, Vec3::Z, Vec3::Y, 12, 4);
}

/// One tack standing on `z = 0`: brass collar and a bright steel point.
fn tack(b: &mut crate::kit::MeshBuilder) {
    b.material(materials::brass());
    b.lathe(
        &Curve::with_quality(
            &[
                (0.050, -0.002, 0.0),
                (0.052, 0.010, 0.006),
                (0.036, 0.024, 0.014),
                (0.020, 0.034, 0.006),
                (0.0, 0.036, 0.0),
            ],
            false,
            3,
        ),
        18,
    );
    b.material(materials::chrome());
    let length = POINT - CORK_TOP;
    b.lathe(
        &Curve::open(&[
            (0.0145, 0.03, 0.0),
            (0.0115, length * 0.62, 0.0),
            (0.0008, length, 0.0),
        ]),
        10,
    );
}
