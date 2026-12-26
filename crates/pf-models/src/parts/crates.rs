//! Wooden crate and domino.

use super::Rigid;
use crate::kit::{
    Curve, Extrude, MeshBuilder, Rng, Shape, along_x, at, rot_x, rot_y, rot_z, smoothstep,
};
use crate::materials;
use crate::model::Library;
use glam::{Mat4, Vec3};
use pf_scene::Material;
use std::f32::consts::{FRAC_PI_2, PI};

/// Half the edge of the crate.
const HALF: f32 = 0.4;

/// Nailed crate with steel corners.
pub fn wooden_crate(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        let mut rng = Rng::new(21);
        // Darkness behind the gaps between the boards.
        b.material(materials::matte(0x1D130C));
        b.light(0.25);
        b.rounded_box(Vec3::splat(2.0 * HALF - 0.07), 0.004, 1);
        b.clean();
        let sides = [0.0, FRAC_PI_2, PI, -FRAC_PI_2].map(rot_y);
        let ends = [rot_x(-FRAC_PI_2), rot_x(FRAC_PI_2)];
        // Crates only turn in the plane of the machine: nobody sees the back.
        let seen = [sides[0], sides[1], sides[3]];
        for (i, side) in seen.into_iter().chain(ends).enumerate() {
            b.place(side, |b| face(b, &mut rng, i % 2 == 0));
        }
        for side in sides {
            b.place(side, corners);
        }
    }))
}

/// One side of the crate, facing `+z`.
fn face(b: &mut MeshBuilder, rng: &mut Rng, rising: bool) {
    b.material(materials::wood());
    let board = |b: &mut MeshBuilder, rng: &mut Rng, size: Vec3, place: Mat4, shade: f32| {
        b.uv_offset(rng.range(0.0, 3.0), rng.range(0.0, 3.0));
        let tone = shade * rng.range(0.86, 1.0);
        b.tint(Vec3::new(tone, tone * rng.range(0.92, 0.98), tone * 0.90));
        b.place(place, |b| b.rounded_box(size, 0.006, 1));
    };
    // Sunken boards.
    let count = 5;
    let pitch = (2.0 * HALF - 0.05) / count as f32;
    b.light(0.88);
    for i in 0..count {
        let y = pitch * (i as f32 - (count - 1) as f32 * 0.5);
        let size = Vec3::new(2.0 * HALF - 0.05, pitch - 0.009, 0.022);
        board(b, rng, size, at(0.0, y, HALF - 0.034), 0.80);
    }
    b.light(1.0);
    // Frame and diagonal on top of them.
    let width = 0.108;
    let inner = 2.0 * (HALF - width);
    let top = HALF - 0.0125;
    let diagonal = if rising { 1.0 } else { -1.0 };
    let length = inner * std::f32::consts::SQRT_2 + 0.01;
    board(
        b,
        rng,
        Vec3::new(length, width * 0.88, 0.022),
        at(0.0, 0.0, top - 0.003) * rot_z(diagonal * PI / 4.0),
        0.92,
    );
    for y in [-1.0f32, 1.0] {
        let place = at(0.0, y * (HALF - width * 0.5), top);
        board(
            b,
            rng,
            Vec3::new(2.0 * HALF - 0.004, width, 0.025),
            place,
            1.0,
        );
    }
    for x in [-1.0f32, 1.0] {
        let place = at(x * (HALF - width * 0.5 - 0.001), 0.0, top) * rot_z(FRAC_PI_2);
        board(b, rng, Vec3::new(inner - 0.004, width, 0.025), place, 1.0);
    }
    b.clean();
    b.uv_offset(0.0, 0.0);
    // Nails.
    b.material(materials::dark_steel());
    for (x, y) in [
        (-0.13f32, -0.345f32),
        (0.13, -0.345),
        (-0.13, 0.345),
        (0.13, 0.345),
    ] {
        for (x, y) in [(x, y), (y, x)] {
            b.place(at(x, y, HALF - 0.001), |b| b.dome(0.0085, 0.003, 2, 8));
        }
    }
}

/// Folded steel angles on the vertical edge at `+x +z` and their rivets.
fn corners(b: &mut MeshBuilder) {
    for y in [-1.0f32, 1.0] {
        b.place(at(0.0, y * (HALF - 0.062), 0.0), |b| {
            b.material(materials::steel());
            let fold = 0.115;
            let angle = Curve::polygon(&[
                (HALF - fold, HALF + 0.004, 0.0015),
                (HALF - fold, HALF - 0.002, 0.0015),
                (HALF - 0.004, HALF - 0.004, 0.0),
                (HALF - 0.002, HALF - fold, 0.0015),
                (HALF + 0.004, HALF - fold, 0.0015),
                (HALF + 0.004, HALF + 0.004, 0.008),
            ]);
            // The profile lies in the floor plane; its `y` becomes depth.
            let up = Mat4::from_cols(
                Vec3::X.extend(0.0),
                Vec3::Z.extend(0.0),
                Vec3::Y.extend(0.0),
                Vec3::ZERO.extend(1.0),
            );
            b.place(up, |b| {
                b.extrude(&angle.into(), Extrude::new(0.124, 0.0015).steps(1))
            });
            for dy in [-0.034f32, 0.034] {
                b.place(at(HALF - 0.075, dy, HALF + 0.004), |b| b.rivet(0.012));
                b.place(at(HALF + 0.004, dy, HALF - 0.075) * along_x(), |b| {
                    b.rivet(0.012)
                });
            }
        });
    }
}

/// Ivory domino, seen from its narrow side in the game.
pub fn domino(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        let ivory = Material {
            tint: materials::srgb(0xF4EAD2),
            roughness: 0.7,
            clearcoat: 0.8,
            ..Material::default()
        };
        let ebony = Material {
            tint: materials::srgb(0x4A2A1E),
            roughness: 0.75,
            clearcoat: 0.7,
            ..Material::default()
        };
        let depth = 0.52;
        // Ivory face glued to an ebony back, as in good old sets.
        let half = |b: &mut MeshBuilder, from: f32, to: f32| {
            b.place(at((from + to) * 0.5, 0.0, 0.0), |b| {
                b.rounded_box(Vec3::new(to - from, 1.0, depth), 0.020, 3)
            });
        };
        b.material(ebony);
        half(b, -0.10, -0.03);
        b.material(ivory);
        half(b, -0.052, 0.10);
        // Brass pins hold both together.
        b.material(materials::brass());
        b.place(at(0.1, 0.0, 0.0) * along_x(), |b| {
            b.dome(0.030, 0.008, 3, 20)
        });
        let spots = |b: &mut MeshBuilder, pips: &[(f32, f32)], radius: f32| {
            for &(x, y) in pips {
                b.place(at(x, y, 0.0), |b| pip(b, radius));
            }
        };
        // Pips on the broad face: six and four.
        b.place(at(0.1008, 0.0, 0.0) * along_x(), |b| {
            b.material(ebony);
            b.plate(&Curve::rect(0.42, 0.014, 0.005).into());
            let six = [
                (-0.13, 0.11),
                (-0.13, 0.24),
                (-0.13, 0.37),
                (0.13, 0.11),
                (0.13, 0.24),
                (0.13, 0.37),
            ];
            let four = [(-0.13, -0.37), (-0.13, -0.12), (0.13, -0.37), (0.13, -0.12)];
            spots(b, &six, 0.045);
            spots(b, &four, 0.045);
        });
        // The narrow side has pips as well, or it would be a plain slab.
        b.place(at(0.024, 0.0, depth * 0.5 + 0.0008), |b| {
            b.material(ebony);
            b.plate(&Curve::rect(0.115, 0.012, 0.005).into());
            spots(b, &[(0.0, 0.12), (0.0, 0.245), (0.0, 0.37)], 0.034);
            spots(b, &[(0.0, -0.16), (0.0, -0.33)], 0.034);
        });
    }))
}

/// Dark, slightly hollow spot on a face at `z = 0`.
fn pip(b: &mut MeshBuilder, radius: f32) {
    let mark = b.mark();
    b.plate(&Shape::new(Curve::circle(radius, 20)));
    let middle = b.mark();
    b.repaint(mark, |_, _, paint| paint.light = 0.9);
    b.place(at(0.0, 0.0, 0.0006), |b| {
        b.lathe(
            &Curve::open(&[(0.0, 0.0, 0.0), (radius * 0.62, 0.001, 0.0)]).reversed(),
            16,
        )
    });
    b.repaint(middle, |_, _, paint| {
        paint.light = 0.45 + 0.1 * smoothstep(0.0, 1.0, radius);
    });
}
