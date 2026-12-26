//! Wooden plank and ramp.

use super::{ByLength, Rigid};
use crate::kit::{Curve, Extrude, MeshBuilder, Rng, at, rot_z, smoothstep};
use crate::materials;
use crate::model::Library;
use glam::Vec3;
use pf_core::PartKind;

/// Darkens the end grain and the worn long edges of the boards added since
/// `mark`, which must run along `x`.
fn weather(b: &mut MeshBuilder, mark: usize, tone: f32) {
    b.repaint(mark, |_, n, paint| {
        let end = smoothstep(0.6, 0.95, n.x.abs());
        let edge = smoothstep(0.72, 0.9, n.y.abs().max(n.z.abs()));
        let tint = Vec3::new(1.0, 0.97, 0.93).lerp(Vec3::ONE, edge) * tone;
        paint.tint = tint.lerp(Vec3::new(0.62, 0.5, 0.4) * tone, end);
    });
}

pub fn wood_plank(library: &mut Library) -> ByLength {
    ByLength::build(PartKind::WoodPlank, library, |library, length| {
        library.mesh(|b| {
            let mut rng = Rng::new((length * 40.0) as u32);
            // Three boards side by side, clamped by a bolted batten at each end.
            const DEPTH: f32 = 0.24;
            for k in 0..3 {
                let mark = b.mark();
                let z = (k as f32 - 1.0) * DEPTH;
                let inset = if k == 2 { 0.0 } else { rng.range(0.0, 0.008) };
                b.material(materials::wood());
                b.uv_offset(rng.range(0.0, 5.0), rng.range(0.0, 5.0));
                b.place(at(0.0, 0.0, z), |b| {
                    b.rounded_box(Vec3::new(length - inset, 0.25, DEPTH - 0.006), 0.022, 2);
                });
                weather(b, mark, rng.range(0.9, 1.0));
            }
            b.uv_offset(0.0, 0.0);
            for side in [-1.0f32, 1.0] {
                let x = side * (length * 0.5 - 0.13);
                b.material(materials::steel());
                b.place(
                    at(x, 0.0, 1.5 * DEPTH - 0.004) * rot_z(rng.range(0.0, 1.0)),
                    |b| {
                        b.hex_bolt(0.042);
                    },
                );
            }
            b.material(materials::steel());
            // Long planks get another bolt every metre and a half.
            let bays = (length / 1.5).round().max(1.0) as usize;
            for i in 1..bays {
                let x = length * (i as f32 / bays as f32 - 0.5);
                b.place(at(x, 0.0, 1.5 * DEPTH - 0.004) * rot_z(0.4), |b| {
                    b.hex_bolt(0.034)
                });
            }
        })
    })
}

pub fn ramp(library: &mut Library) -> Rigid {
    const DECK: f32 = 0.075;
    const DEPTH: f32 = 0.9;
    let slope = (0.5f32).atan();
    let run = 5.0f32.sqrt();
    // Height of the deck's underside above the floor line at `x`.
    let under = |x: f32| -0.5 + (x + 1.0) * 0.5 - DECK / slope.cos();
    let foot = |y: f32| (y + 0.5 + DECK / slope.cos()) * 2.0 - 1.0;
    Rigid(library.mesh(|b| {
        let mut rng = Rng::new(5);
        // Deck boards, modelled flat with the tip at the origin.
        b.material(materials::wood());
        for k in 0..3 {
            let mark = b.mark();
            b.uv_offset(rng.range(0.0, 5.0), rng.range(0.0, 5.0));
            let cut = DECK / slope.tan();
            let rise = DECK * slope.tan();
            let outline = Curve::polygon(&[
                (0.0, 0.0, 0.012),
                (cut, -DECK, 0.012),
                (run - rise, -DECK, 0.012),
                (run, 0.0, 0.012),
            ]);
            let place = at(-1.0, -0.5, (k as f32 - 1.0) * DEPTH / 3.0) * rot_z(slope);
            b.place(place, |b| {
                b.extrude(&outline.into(), Extrude::new(DEPTH / 3.0 - 0.006, 0.012));
            });
            let tone = rng.range(0.9, 1.0);
            b.repaint(mark, |_, _, paint| paint.tint = Vec3::splat(tone));
        }
        // Frame members under the deck.
        let mut member = |b: &mut MeshBuilder, corners: &[(f32, f32)], upright: bool, z: f32| {
            let corners: Vec<_> = corners.iter().map(|&(x, y)| (x, y, 0.014)).collect();
            let mark = b.mark();
            b.uv_offset(rng.range(0.0, 5.0), rng.range(0.0, 5.0));
            b.place(at(0.0, 0.0, z), |b| {
                b.extrude(&Curve::polygon(&corners).into(), Extrude::new(0.14, 0.012));
            });
            if upright {
                b.remap_uv(mark, |p, n| {
                    glam::Vec2::new(p.y, if n.x.abs() > 0.5 { p.z } else { p.x })
                });
            }
            let tone = rng.range(0.78, 0.88);
            b.repaint(mark, |p, _, paint| {
                paint.tint = Vec3::new(1.0, 0.95, 0.9) * tone;
                paint.light = 0.55 + 0.45 * smoothstep(0.0, 0.07, under(p.x) - p.y);
            });
        };
        b.material(materials::wood());
        for z in [DEPTH * 0.5 - 0.085, -DEPTH * 0.5 + 0.085] {
            member(
                b,
                &[
                    (foot(-0.5) + 0.01, -0.5),
                    (1.0, -0.5),
                    (1.0, -0.39),
                    (foot(-0.39), -0.39),
                ],
                false,
                z,
            );
            member(
                b,
                &[
                    (0.88, -0.385),
                    (0.995, -0.385),
                    (0.995, under(0.995)),
                    (0.88, under(0.88)),
                ],
                true,
                z,
            );
            member(
                b,
                &[
                    (0.13, -0.385),
                    (0.24, -0.385),
                    (0.24, under(0.24)),
                    (0.13, under(0.13)),
                ],
                true,
                z,
            );
        }
        b.uv_offset(0.0, 0.0);
        // Painted infill panel, set back between the members.
        b.material(materials::enamel(0x2E7D78));
        let panel = Curve::polygon(&[
            (foot(-0.42), -0.42, 0.0),
            (0.95, -0.42, 0.0),
            (0.95, under(0.95), 0.0),
        ]);
        for (z, turn) in [(0.31, false), (-0.31, true)] {
            let mark = b.mark();
            let flat = crate::kit::Shape::new(panel.clone());
            b.place(at(0.0, 0.0, z), |b| {
                b.extrude(
                    &flat,
                    if turn {
                        Extrude::new(0.02, 0.0)
                    } else {
                        Extrude::new(0.02, 0.0).front_only()
                    },
                );
            });
            b.repaint(mark, |_, _, paint| paint.light = 0.8);
        }
        // Fixings.
        b.material(materials::steel());
        let front = DEPTH * 0.5 - 0.016;
        for (x, y) in [
            (0.937, -0.445),
            (0.185, -0.445),
            (-0.45, -0.445),
            (0.937, 0.33),
            (0.185, -0.06),
        ] {
            b.place(at(x, y, front) * rot_z(x * 9.0), |b| b.screw(0.024));
        }
    }))
}
