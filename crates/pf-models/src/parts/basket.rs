//! Goal basket: wicker with an open-work front, a ribbon and a rosette.

use super::Rigid;
use crate::kit::{Curve, Extrude, MeshBuilder, Path, Rng, SweepOptions, along_y, at, smoothstep};
use crate::materials;
use crate::model::Library;
use glam::{Mat4, Vec3};
use pf_scene::{Material, TextureId};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const BOTTOM: f32 = -0.55;
const TOP: f32 = 0.55;
/// The basket is oval: less deep than wide.
const DEPTH: f32 = 0.66;
/// Upper edge of the closed weave in front and lower edge of the rim band.
const LOW_BAND: f32 = -0.30;
const HIGH_BAND: f32 = 0.335;
/// Number of upright stakes.
const STAKES: usize = 26;

pub fn basket(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        let mut rng = Rng::new(5);
        weave(b, &mut rng);
        stakes(b, &mut rng);
        floor(b);
        rim(b);
        ribbon(b);
    }))
}

/// Radius along `x` at a height: the outer wall of the collision shape.
fn radius(y: f32) -> f32 {
    let t = (y - BOTTOM) / (TOP - BOTTOM);
    0.578 + 0.085 * t + 0.022 * (PI * t).sin()
}

fn on(angle: f32, r: f32, y: f32) -> Vec3 {
    Vec3::new(angle.cos() * r, y, angle.sin() * r * DEPTH)
}

/// How much an angle belongs to the front, where the basket is open.
fn is_front(angle: f32) -> bool {
    angle.sin() > 0.17
}

fn willow(rng: &mut Rng) -> Vec3 {
    let tone = rng.range(0.80, 1.0);
    Vec3::new(
        tone,
        tone * rng.range(0.90, 0.97),
        tone * rng.range(0.78, 0.88),
    )
}

fn cane(hex: u32) -> Material {
    Material {
        texture: TextureId::Rope,
        tint: materials::srgb(hex),
        roughness: 0.75,
        normal_strength: 0.6,
        clearcoat: 0.35,
        uv_scale: 3.0,
        ..Material::default()
    }
}

/// Horizontal rods that wind in and out between the stakes.
fn weave(b: &mut MeshBuilder, rng: &mut Rng) {
    b.material(cane(0xD9A35C));
    let pitch = 0.0452;
    let rows = ((TOP - 0.03 - BOTTOM) / pitch) as usize;
    let steps = STAKES * 2;
    let profile = Curve::ellipse(0.0135, 0.0228, 5);
    for row in 0..rows {
        let y = BOTTOM + 0.025 + pitch * row as f32;
        if (0.380..0.460).contains(&y) {
            // Behind the ribbon.
            continue;
        }
        let phase = if row % 2 == 0 { 0.0 } else { PI };
        let point = |i: usize| {
            let a = TAU * i as f32 / steps as f32;
            let wave = 0.0135 * (a * STAKES as f32 * 0.5 + phase + 0.3).sin();
            on(a, radius(y) - 0.004 + wave, y)
        };
        b.tint(willow(rng));
        b.uv_offset(rng.unit(), rng.unit());
        let mark = b.mark();
        if y < LOW_BAND || y > HIGH_BAND {
            let ring = Path::closed((0..steps).map(point));
            b.sweep(&profile, &ring, SweepOptions::default());
        } else {
            // Only the back: from the left stake of the opening to the right.
            let from = (0..steps)
                .rev()
                .take_while(|&i| !is_front(TAU * i as f32 / steps as f32))
                .last()
                .unwrap_or(0);
            let count = (0..steps)
                .filter(|&i| !is_front(TAU * i as f32 / steps as f32))
                .count();
            let strip = Path::open((0..count).map(|k| point((from + k) % steps)));
            b.sweep(
                &profile,
                &strip,
                SweepOptions {
                    twist: 0.0,
                    caps: true,
                },
            );
        }
        b.repaint(mark, |p, n, paint| {
            // Shade between the rods and inside.
            let out = Vec3::new(p.x, 0.0, p.z / (DEPTH * DEPTH)).normalize_or(Vec3::X);
            let outside = smoothstep(-0.3, 0.6, n.dot(out));
            let depth = smoothstep(BOTTOM, TOP, p.y);
            paint.light = (0.42 + 0.30 * depth) + (0.55 - 0.27 * depth) * outside;
            paint.light *= 0.72 + 0.28 * (1.0 - n.y.abs());
            // The far wall steps back behind the trellis and the contents.
            if p.z < 0.0 {
                paint.light *= 0.62 + 0.38 * outside;
                paint.tint *= Vec3::new(0.74, 0.66, 0.60).lerp(Vec3::ONE, outside);
            }
        });
    }
    b.clean();
    b.uv_offset(0.0, 0.0);
    // Two ropes of twisted willow edge the opening.
    b.material(cane(0xB97A3B));
    for y in [LOW_BAND - 0.002, HIGH_BAND + 0.004] {
        for strand in 0..2 {
            let line = Path::closed((0..72).map(|i| {
                let a = TAU * i as f32 / 72.0;
                let twist = a * 16.0 + PI * strand as f32;
                on(
                    a,
                    radius(y) + 0.004 + 0.012 * twist.cos(),
                    y + 0.012 * twist.sin(),
                )
            }));
            b.sweep(&Curve::circle(0.0135, 5), &line, SweepOptions::default());
        }
    }
}

fn stakes(b: &mut MeshBuilder, rng: &mut Rng) {
    b.material(cane(0xC68B48));
    for i in 0..STAKES {
        let a = TAU * (i as f32 + 0.5) / STAKES as f32;
        b.tint(willow(rng));
        if !is_front(a) {
            let line = (0..=4).map(|k| {
                let y = BOTTOM + 0.01 + (TOP - 0.03 - BOTTOM) * k as f32 / 4.0;
                on(a, radius(y) - 0.004, y)
            });
            b.tube(&Path::open(line), 0.0145, 5);
        }
    }
    // Open-work front: slim pairs of stakes that cross like a trellis.
    b.material(cane(0xF2C98A));
    let (from, to) = (0.20f32, PI - 0.20);
    let count = 7;
    let step = (to - from) / count as f32;
    for i in 0..count {
        for direction in [-1.0f32, 1.0] {
            let start = from + step * (i as f32 + 0.5 - 0.5 * direction);
            b.tint(willow(rng));
            let line = (0..=6).map(|k| {
                let t = k as f32 / 6.0;
                let y = LOW_BAND - 0.02 + (HIGH_BAND - LOW_BAND + 0.04) * t;
                on(
                    start + direction * step * t,
                    radius(y) + 0.007 * direction,
                    y,
                )
            });
            b.tube(&Path::open(line), 0.0115, 5);
        }
    }
    b.clean();
}

fn floor(b: &mut MeshBuilder) {
    // Linen cushion on a wicker base: soft ground for whatever drops in.
    let flat = Mat4::from_scale(Vec3::new(1.0, 1.0, DEPTH));
    b.material(materials::felt(0xEFE4CC));
    let mark = b.mark();
    b.place(at(0.0, -0.495, 0.0) * flat * along_y(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.570, -0.03, 0.0),
                    (0.565, 0.018, 0.025),
                    (0.40, 0.024, 0.2),
                    (0.0, 0.022, 0.0),
                ],
                false,
                4,
            ),
            36,
        );
    });
    b.repaint(mark, |p, _, paint| {
        let r = Vec3::new(p.x, 0.0, p.z / DEPTH).length();
        paint.light = 0.42 + 0.38 * smoothstep(0.57, 0.25, r);
    });
    b.material(cane(0x9A6431));
    b.light(0.5);
    b.place(
        at(0.0, BOTTOM + 0.012, 0.0) * flat * Mat4::from_rotation_x(FRAC_PI_2),
        |b| b.plate(&Curve::circle(0.575, 40).into()),
    );
    b.clean();
}

/// Braided rim: three thick strands that pass over each other.
fn rim(b: &mut MeshBuilder) {
    b.material(cane(0xC07F3C));
    let y = TOP - 0.036;
    for strand in 0..3 {
        b.tint(Vec3::splat([1.0, 0.86, 0.93][strand]));
        let line = Path::closed((0..90).map(|i| {
            let a = TAU * i as f32 / 90.0;
            let phase = a * 11.0 + TAU * strand as f32 / 3.0;
            on(
                a,
                radius(y) + 0.004 + 0.021 * phase.sin(),
                y + 0.012 * (2.0 * phase).sin(),
            )
        }));
        b.sweep(&Curve::circle(0.0175, 5), &line, SweepOptions::default());
    }
    b.clean();
}

fn ribbon(b: &mut MeshBuilder) {
    let satin = Material {
        texture: TextureId::Felt,
        tint: materials::srgb(0xD12A2A),
        roughness: 0.55,
        clearcoat: 0.4,
        normal_strength: 0.3,
        uv_scale: 3.0,
        ..Material::default()
    };
    b.material(satin);
    // Band around the upper weave.
    let y = 0.420;
    let band = Path::closed((0..72).map(|i| {
        let a = TAU * i as f32 / 72.0;
        on(a, radius(y) + 0.027 + 0.002 * (a * 9.0).sin(), y)
    }));
    b.sweep(
        &Curve::rect(0.007, 0.092, 0.0),
        &band,
        SweepOptions::default(),
    );
    // Tails and pleated rosette in front.
    let front = (radius(y) + 0.031) * DEPTH;
    for side in [-1.0f32, 1.0] {
        let tail = Curve::polygon(&[
            (-0.036, 0.0, 0.004),
            (-0.036, -0.225, 0.004),
            (0.0, -0.190, 0.004),
            (0.036, -0.225, 0.004),
            (0.036, 0.0, 0.004),
        ]);
        b.place(
            at(side * 0.022, y - 0.03, front + 0.012)
                * crate::kit::rot_z(side * 0.24)
                * crate::kit::rot_x(0.07),
            |b| b.extrude(&tail.into(), Extrude::new(0.008, 0.002).steps(1)),
        );
    }
    b.place(at(0.0, y, front + 0.018), |b| {
        let pleats = 18;
        let mark = b.mark();
        b.surface(4, pleats * 2, true, |row, column| {
            let t = row as f32 / 3.0;
            let a = -TAU * column as f32 / (pleats * 2) as f32;
            let fold = if column % 2 == 0 { 1.0 } else { -1.0 };
            let r = 0.128 - 0.080 * t + 0.003 * fold;
            Vec3::new(
                a.cos() * r,
                a.sin() * r,
                0.004 + 0.022 * t + 0.0085 * fold * (1.0 - 0.6 * t),
            )
        });
        b.repaint(mark, |_, n, paint| paint.light = 0.62 + 0.38 * n.z.max(0.0));
        b.material(materials::brass());
        b.place(at(0.0, 0.0, 0.022), |b| b.cylinder(0.070, 0.022, 0.008, 32));
        b.material(materials::lacquer(0xFFF6DC));
        b.place(at(0.0, 0.0, 0.0335), |b| {
            b.plate(&Curve::circle(0.054, 28).into())
        });
        b.material(materials::lacquer(0xE9A514));
        let star: [(f32, f32, f32); 10] = std::array::from_fn(|i| {
            let a = FRAC_PI_2 + TAU * i as f32 / 10.0;
            let r = if i % 2 == 0 { 0.048 } else { 0.0215 };
            (a.cos() * r, a.sin() * r, 0.003)
        });
        b.place(at(0.0, 0.0, 0.037), |b| {
            b.extrude(
                &Curve::polygon(&star).into(),
                Extrude::new(0.008, 0.0025).front_only(),
            )
        });
    });
}
