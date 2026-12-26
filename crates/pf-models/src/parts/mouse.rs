//! Clockwork tin mouse.

use super::{PartModel, Stage};
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, Shape, along_y, at, rot_x, rot_y, rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3};
use pf_scene::{Material, TextureId};
use std::f32::consts::{PI, TAU};

/// Radius of the wheels; the simulation turns them at this size.
const WHEEL: f32 = 0.085;
const AXLES: [f32; 2] = [-0.175, 0.150];
const GROUND: f32 = -0.225;
const KEY: Vec3 = Vec3::new(-0.095, 0.105, 0.0);

pub struct ToyMouse {
    body: Mesh,
    wheels: Mesh,
    key: Mesh,
    tail: Mesh,
}

impl ToyMouse {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(body),
            wheels: library.mesh(wheels),
            key: library.mesh(key),
            tail: library.mesh(tail),
        }
    }
}

impl PartModel for ToyMouse {
    fn emit(&self, stage: &mut Stage) {
        let running = stage.view.power.clamp(0.0, 1.0);
        let spin = stage.spin();
        let rattle = 0.006 * running * (stage.time() * 47.0).sin();
        stage.mesh(self.body, at(0.0, rattle, 0.0));
        for x in AXLES {
            stage.mesh(self.wheels, at(x, GROUND + WHEEL, 0.0) * rot_z(spin));
        }
        // The spring unwinds while the wheels turn.
        let key = Mat4::from_translation(KEY + Vec3::Y * rattle) * rot_z(0.10);
        stage.mesh(self.key, key * rot_y(0.5 + spin * 0.22));
        let wag = 0.22 * running * (stage.time() * 13.0).sin();
        stage.mesh(self.tail, at(-0.285, -0.075 + rattle, 0.0) * rot_y(wag));
    }
}

/// Outline of the back: height and half width over `x`.
const BACK: [(f32, f32, f32); 10] = [
    (-0.300, -0.075, 0.010),
    (-0.285, 0.000, 0.075),
    (-0.235, 0.070, 0.125),
    (-0.140, 0.122, 0.155),
    (-0.030, 0.130, 0.162),
    (0.080, 0.098, 0.148),
    (0.180, 0.042, 0.118),
    (0.270, -0.018, 0.080),
    (0.345, -0.066, 0.046),
    (0.385, -0.098, 0.010),
];
/// Lower edge of the tin body.
const SKIRT: f32 = -0.150;

fn body(b: &mut MeshBuilder) {
    let tin = Material {
        texture: TextureId::Enamel,
        roughness: 0.75,
        clearcoat: 0.8,
        ..materials::enamel(0x8FA3B5)
    };
    b.material(tin);
    // Half shell drawn from a blank: rows from tail to nose, columns from the
    // far edge over the back to the near edge.
    let height = Curve::smooth(&BACK.map(|(x, y, _)| (x, y)), false, 3);
    let width = Curve::smooth(&BACK.map(|(x, _, w)| (x, w)), false, 3);
    let (rows, columns) = (height.points.len(), 21);
    let skin = |row: usize, column: usize| {
        let (h, w) = (height.points[row].pos, width.points[row].pos);
        let t = 1.0 - column as f32 / (columns - 1) as f32;
        // The lowest quarter on each side hangs straight down.
        let (s, c) = (PI * ((t - 0.12) / 0.76).clamp(0.0, 1.0)).sin_cos();
        let shoulder = SKIRT + (h.y - SKIRT) * 0.36;
        let drop = (1.0 - t / 0.12).max(0.0) + (1.0 - (1.0 - t) / 0.12).max(0.0);
        let y = shoulder + (h.y - shoulder) * s.max(0.0).powf(0.9) - (shoulder - SKIRT) * drop;
        Vec3::new(h.x, y, w.y * c)
    };
    let mark = b.mark();
    b.surface(rows, columns, false, skin);
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.72 + 0.28 * smoothstep(SKIRT, -0.05, p.y);
    });
    // Rolled hem.
    let edge: Vec<Vec3> = (0..rows)
        .map(|r| skin(r, 0))
        .chain((0..rows).rev().map(|r| skin(r, columns - 1)))
        .collect();
    b.material(materials::chrome());
    b.sweep(
        &Curve::circle(0.0085, 6),
        &Path::closed(edge),
        Default::default(),
    );
    // Chassis plate with the axle bearings.
    b.material(materials::dark_steel());
    b.place(at(-0.01, SKIRT + 0.008, 0.0), |b| {
        b.rounded_box(Vec3::new(0.52, 0.016, 0.20), 0.004, 1)
    });
    // Rivets that hold it.
    b.material(materials::steel());
    for x in [-0.225f32, 0.055] {
        for z in [-1.0f32, 1.0] {
            b.place(
                at(x, -0.078, z * width_at(x)) * rot_y(if z > 0.0 { 0.0 } else { PI }),
                |b| b.rivet(0.0125),
            );
        }
    }
    face(b);
}

fn width_at(x: f32) -> f32 {
    let i = BACK
        .windows(2)
        .position(|w| x <= w[1].0)
        .unwrap_or(BACK.len() - 2);
    let (a, c) = (BACK[i], BACK[i + 1]);
    a.2 + (c.2 - a.2) * (x - a.0) / (c.0 - a.0)
}

fn face(b: &mut MeshBuilder) {
    // Big round ears of thin tin, dished and pink inside.
    for z in [-1.0f32, 1.0] {
        let ear = at(0.115, 0.128, z * 0.082)
            * rot_y(z * 0.42 + if z < 0.0 { PI } else { 0.0 })
            * rot_x(-0.22);
        b.place(ear, |b| {
            b.material(materials::enamel(0x8FA3B5));
            b.cylinder(0.078, 0.016, 0.007, 30);
            b.material(materials::lacquer(0xEE9AA0));
            for side in [0.0, PI] {
                b.place(rot_y(side) * at(0.0, 0.0, 0.0078), |b| {
                    b.dome(0.058, 0.005, 3, 26)
                });
            }
        });
    }
    // Eyes: black glass beads in white rings.
    for z in [-1.0f32, 1.0] {
        let out = Vec3::new(0.52, 0.48, z).normalize();
        let place = Mat4::from_translation(Vec3::new(0.232, 0.004, z * 0.074))
            * Mat4::from_quat(glam::Quat::from_rotation_arc(Vec3::Z, out));
        b.place(place, |b| {
            b.material(materials::lacquer(0xFAF6EC));
            b.dome(0.033, 0.010, 3, 20);
            b.material(materials::lacquer(0x141214));
            b.place(at(0.0, 0.0, 0.007), |b| b.dome(0.021, 0.012, 4, 18));
            b.material(materials::enamel(0xFFFFFF));
            b.place(at(0.006, 0.008, 0.0165), |b| b.sphere(0.0048, 2));
        });
    }
    // Nose and whiskers.
    b.material(materials::lacquer(0xE4584F));
    b.place(at(0.378, -0.092, 0.0), |b| b.sphere(0.024, 5));
    b.material(materials::chrome());
    for z in [-1.0f32, 1.0] {
        for k in 0..3 {
            let k = k as f32 - 1.0;
            let from = Vec3::new(0.330, -0.082 + 0.008 * k, z * 0.040);
            let to = from + Vec3::new(-0.045, 0.030 * k + 0.012, z * 0.115);
            b.tube(&Path::open([from, to]), 0.0032, 4);
        }
    }
}

/// Two wheels on their axle.
fn wheels(b: &mut MeshBuilder) {
    for z in [-1.0f32, 1.0] {
        b.place(at(0.0, 0.0, z * 0.165), |b| {
            b.material(materials::rubber(0x26282B));
            b.ring(WHEEL, 0.060, 0.036, 0.009, 32);
            b.material(materials::enamel(0xE4B021));
            let disc = Shape::new(Curve::circle(0.062, 28)).holes((0..5).map(|i| {
                let (s, c) = (TAU * i as f32 / 5.0).sin_cos();
                Curve::circle(0.0125, 10).moved(c * 0.038, s * 0.038)
            }));
            b.extrude(&disc, Extrude::new(0.026, 0.003).steps(1));
            b.material(materials::chrome());
            b.place(
                rot_y(if z > 0.0 { 0.0 } else { PI }) * at(0.0, 0.0, 0.013),
                |b| b.dome(0.018, 0.010, 3, 16),
            );
        });
    }
    b.material(materials::steel());
    b.cylinder(0.010, 0.33, 0.002, 10);
}

/// Winding key along `y`, standing on the back.
fn key(b: &mut MeshBuilder) {
    b.material(materials::brass());
    b.place(along_y(), |b| {
        b.place(at(0.0, 0.0, 0.012), |b| b.cylinder(0.030, 0.016, 0.004, 20));
        b.place(at(0.0, 0.0, 0.035), |b| b.cylinder(0.0125, 0.07, 0.002, 12));
    });
    // Butterfly grip.
    let mut wings = Shape::new(Curve::smooth(
        &[
            (0.0, -0.024),
            (0.045, -0.040),
            (0.088, -0.022),
            (0.088, 0.022),
            (0.045, 0.040),
            (0.0, 0.020),
            (-0.045, 0.040),
            (-0.088, 0.022),
            (-0.088, -0.022),
            (-0.045, -0.040),
        ],
        true,
        4,
    ));
    for side in [-1.0f32, 1.0] {
        wings = wings.hole(Curve::circle(0.0185, 14).moved(side * 0.054, 0.0));
    }
    b.place(at(0.0, 0.086, 0.0), |b| {
        b.extrude(&wings, Extrude::new(0.018, 0.005))
    });
}

/// Springy tail, hinged at the origin.
fn tail(b: &mut MeshBuilder) {
    b.material(materials::rubber(0xE58D92));
    let line = Path::smooth(
        &[
            Vec3::new(0.02, 0.0, 0.0),
            Vec3::new(-0.045, 0.012, 0.02),
            Vec3::new(-0.095, 0.060, 0.05),
            Vec3::new(-0.092, 0.125, 0.07),
            Vec3::new(-0.050, 0.150, 0.08),
            Vec3::new(-0.030, 0.120, 0.085),
        ],
        false,
        5,
    );
    b.tube(&line, 0.0125, 8);
    b.place(
        Mat4::from_translation(*line.points.last().expect("not empty")),
        |b| b.sphere(0.0125, 3),
    );
}
