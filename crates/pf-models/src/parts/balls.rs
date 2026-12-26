//! Bowling ball, basketball, tennis ball and steel ball. Balls only ever roll
//! around `z`, so their most recognisable side faces the player.

use super::Rigid;
use crate::kit::{Curve, Paint, Shell, noise, rot_x, smoothstep};
use crate::materials;
use crate::model::Library;
use glam::{Mat4, Quat, Vec3};
use pf_scene::{Material, TextureId};
use std::f32::consts::TAU;

/// Piecewise linear function through sorted `(x, y)` points, smoothed between
/// them and constant outside.
fn ramp(points: &[(f32, f32)], x: f32) -> f32 {
    let next = points.iter().position(|p| p.0 > x);
    match next {
        Some(0) => points[0].1,
        None => points[points.len() - 1].1,
        Some(i) => {
            let (a, b) = (points[i - 1], points[i]);
            a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0)
        }
    }
}

pub fn bowling_ball(library: &mut Library) -> Rigid {
    const R: f32 = 0.42;
    const HOLE: f32 = 0.047;
    // Two fingers and a thumb, turned a little towards the player.
    let aim = Quat::from_rotation_y(0.22) * Quat::from_rotation_x(-0.38);
    let holes = [(-0.15f32, 0.16f32), (0.15, 0.16), (0.0, -0.17)]
        .map(|(x, y)| aim * Vec3::new(x, y, 1.0).normalize());
    let distance = |d: Vec3| {
        let nearest = holes.iter().map(|h| h.dot(d)).fold(-1.0, f32::max);
        nearest.min(1.0).acos() * R
    };
    let lip = 0.016;
    let relief = |d: f32| {
        // Quarter circle rolling into the hole.
        let t = ((HOLE + lip - d) / lip).clamp(0.0, 1.0);
        -lip * (1.0 - (1.0 - t * t).sqrt())
    };
    let levels = [0.0f32, 0.45, 0.8, 0.97].map(|t| HOLE + lip * (1.0 - t));
    let ball = Material {
        tint: [1.0; 3],
        roughness: 0.45,
        clearcoat: 1.0,
        ..materials::lacquer(0xFFFFFF)
    };
    let swirl = |d: Vec3| {
        let q = d * 1.9;
        let warp = Vec3::new(noise(q + 7.0), noise(q + 19.0), noise(q + 31.0));
        let bands = noise(q * 1.05 + warp * 1.2);
        let deep = Vec3::from(materials::srgb(0x0B1E57));
        let blue = Vec3::from(materials::srgb(0x1E63B8));
        let pale = Vec3::from(materials::srgb(0x7FC4E8));
        let color = deep.lerp(blue, smoothstep(-0.45, 0.25, bands));
        color.lerp(pale, 0.75 * smoothstep(0.22, 0.6, bands))
    };
    Rigid(library.mesh(|b| {
        b.shell(
            &Shell {
                radius: R,
                steps: 28,
                levels: &levels,
                lines: &[&distance],
                relief: &relief,
            },
            |d| (d > HOLE + lip * 0.03).then_some(ball),
            |dir, d| Paint {
                tint: swirl(dir),
                light: ramp(&[(HOLE, 0.45), (HOLE + lip, 1.0)], d),
            },
        );
        // Drilled holes: a tube and a floor, fading to black.
        b.material(materials::plastic(0x20242C));
        for hole in holes {
            let turn = Mat4::from_quat(Quat::from_rotation_arc(Vec3::Z, hole));
            let top = (R - lip) * (HOLE / R).cos() + 0.002;
            let wall = Curve::open(&[(HOLE * 1.02, top, 0.0), (HOLE * 1.02, top - 0.1, 0.0)]);
            let mark = b.mark();
            b.place(turn, |b| {
                b.lathe(&wall, 20);
                b.lathe(
                    &Curve::open(&[(HOLE * 1.02, top - 0.1, 0.0), (0.0, top - 0.1, 0.0)]),
                    20,
                );
            });
            b.repaint(mark, |p, _, paint| {
                paint.light = 0.02 + 0.5 * smoothstep(top - 0.09, top, p.dot(hole));
            });
        }
    }))
}

pub fn basketball(library: &mut Library) -> Rigid {
    const R: f32 = 0.4;
    // Seams: two great circles and a pair of curves bowing away from the
    // vertical one, turned so that all of them show.
    let turn = Quat::from_euler(glam::EulerRot::XYZ, 0.28, 0.42, 0.2).inverse();
    let vertical = |d: Vec3| (turn * d).x.clamp(-1.0, 1.0).asin() * R;
    let level = |d: Vec3| (turn * d).y.clamp(-1.0, 1.0).asin() * R;
    let bow = |d: Vec3, side: f32| {
        let p = turn * d;
        (p.x * side - 0.5 - 0.28 * p.y * p.y) / 1.05 * R
    };
    const W: f32 = 0.0075;
    let profile = [(0.0, -0.007), (W, -0.0062), (W + 0.007, 0.0)];
    let relief = move |d: f32| ramp(&profile, d);
    let skin = Material {
        texture: TextureId::Leather,
        tint: materials::srgb(0xD9651E),
        uv_scale: 2.0,
        ..Material::default()
    };
    Rigid(library.mesh(|b| {
        b.shell(
            &Shell {
                radius: R,
                steps: 18,
                levels: &[W, W + 0.007],
                lines: &[&vertical, &level, &|d| bow(d, 1.0), &|d| bow(d, -1.0)],
                relief: &relief,
            },
            |d| {
                Some(if d < W {
                    materials::matte(0x1A1614)
                } else {
                    skin
                })
            },
            |dir, d| {
                // Handling polishes and darkens the leather unevenly.
                let wear = 0.94 + 0.06 * noise(dir * 3.0);
                Paint {
                    tint: Vec3::new(wear, wear * 0.98, wear * 0.96),
                    light: ramp(&[(0.0, 0.55), (W + 0.012, 1.0)], d),
                }
            },
        );
    }))
}

pub fn tennis_ball(library: &mut Library) -> Rigid {
    const R: f32 = 0.2;
    // The classic closed seam, sampled densely.
    let seam: Vec<Vec3> = (0..160)
        .map(|i| {
            let t = TAU * i as f32 / 160.0;
            let (a, b) = (0.78, 0.22);
            Vec3::new(
                a * t.cos() + b * (3.0 * t).cos(),
                a * t.sin() - b * (3.0 * t).sin(),
                2.0 * (a * b).sqrt() * (2.0 * t).sin(),
            )
            .normalize()
        })
        .collect();
    let turn = Quat::from_euler(glam::EulerRot::XYZ, 0.55, 0.75, 0.35).inverse();
    let distance = move |d: Vec3| {
        let p = turn * d;
        let (nearest, dot) = (0..seam.len())
            .map(|i| (i, seam[i].dot(p)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .expect("the seam has points");
        // The seam's tangent tells on which side of it the point lies.
        let n = seam.len();
        let along = seam[(nearest + 1) % n] - seam[(nearest + n - 1) % n];
        let side = seam[nearest].cross(along).dot(p).signum();
        dot.min(1.0).acos() * R * side
    };
    const W: f32 = 0.0075;
    let profile = [(0.0, -0.0035), (W, -0.0032), (W + 0.004, 0.0)];
    Rigid(library.mesh(|b| {
        b.shell(
            &Shell {
                radius: R,
                steps: 18,
                levels: &[W, W + 0.004],
                lines: &[&distance],
                relief: &|d| ramp(&profile, d),
            },
            |d| {
                Some(if d < W {
                    materials::matte(0xE9EADF)
                } else {
                    materials::felt(0xCFE53A)
                })
            },
            |dir, d| Paint {
                tint: Vec3::splat(0.93 + 0.07 * noise(dir * 4.0)),
                light: ramp(&[(0.0, 0.8), (W, 0.7), (W + 0.01, 1.0)], d),
            },
        );
    }))
}

pub fn steel_ball(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        b.material(Material {
            roughness: 0.22,
            normal_strength: 0.25,
            ..materials::chrome()
        });
        b.place(rot_x(0.4), |b| b.sphere(0.25, 14));
        // Faint handling marks give the reflections something to break on.
        b.repaint(0, |p, _, paint| {
            let n = noise(p * 9.0) * 0.5 + noise(p * 23.0) * 0.5;
            paint.tint = Vec3::splat(0.93 + 0.07 * n);
        });
    }))
}

#[cfg(test)]
mod tests {
    use super::ramp;

    #[test]
    fn ramp_interpolates_and_clamps() {
        let points = [(0.0, 1.0), (1.0, 3.0)];
        assert_eq!(ramp(&points, -1.0), 1.0);
        assert_eq!(ramp(&points, 0.5), 2.0);
        assert_eq!(ramp(&points, 2.0), 3.0);
    }
}
