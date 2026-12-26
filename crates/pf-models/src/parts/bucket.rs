//! Galvanised bucket with a scoop-shaped rim.

use super::Rigid;
use crate::kit::{Curve, MeshBuilder, Path, along_x, along_y, at, smoothstep};
use crate::materials;
use crate::model::Library;
use glam::{Mat4, Vec2, Vec3};
use pf_scene::Material;
use std::f32::consts::{PI, TAU};

const FLOOR: f32 = -0.49;
const RIM: f32 = 0.2;
/// The bucket is a little less deep than wide.
const DEPTH: f32 = 0.86;
/// Height of the lip in front: like on a coal scuttle it dips, so that what
/// is inside can be seen.
const LIP: f32 = -0.115;
const COLUMNS: usize = 72;

pub fn bucket(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        shell(b);
        handle(b);
    }))
}

/// Outer radius at a height, with the taper of the collision shape.
fn radius(y: f32) -> f32 {
    0.458 + 0.036 * (y + 0.55) / 0.75
}

/// Height of the rim at an angle, `PI / 2` being the front.
fn rim(angle: f32) -> f32 {
    let front = angle.sin().max(0.0);
    RIM + (LIP - RIM) * smoothstep(0.28, 0.93, front)
}

fn on(angle: f32, r: f32, y: f32) -> Vec3 {
    Vec3::new(angle.cos() * r, y, angle.sin() * r * DEPTH)
}

fn zinc() -> Material {
    Material {
        texture: pf_scene::TextureId::MetalBrushed,
        tint: materials::srgb(0xC9D6DF),
        metallic: 0.8,
        roughness: 0.95,
        uv_scale: 1.2,
        ..Material::default()
    }
}

fn shell(b: &mut MeshBuilder) {
    b.material(zinc());
    let angle = |c: usize| TAU * c as f32 / COLUMNS as f32;
    // Pressed ribs run around the outside.
    let rib = |y: f32| {
        [-0.40f32, -0.36, 0.115]
            .iter()
            .map(|center| 0.011 * (1.0 - smoothstep(0.006, 0.020, (y - center).abs())))
            .sum::<f32>()
    };
    let heights: Vec<f32> = [-0.55, -0.545, -0.44]
        .into_iter()
        .chain((0..=8).map(|i| -0.425 + 0.0115 * i as f32))
        .chain([-0.26, -0.16, -0.06, 0.04, 0.09])
        .chain((0..=4).map(|i| 0.098 + 0.0085 * i as f32))
        .chain([0.165, RIM])
        .collect();
    let mark = b.mark();
    b.surface(heights.len(), COLUMNS, true, |row, column| {
        let a = -angle(column);
        let y = heights[row].min(rim(a));
        on(a, radius(y) + rib(y), y)
    });
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.7 + 0.3 * smoothstep(-0.55, -0.35, p.y);
    });
    // Inside: walls and floor in the shade.
    let mark = b.mark();
    b.surface(10, COLUMNS, true, |row, column| {
        let a = angle(column);
        let top = rim(a);
        let y = FLOOR + (top - FLOOR) * row as f32 / 9.0;
        on(a, radius(y) - 0.012, y)
    });
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.38 + 0.55 * smoothstep(FLOOR, RIM, p.y);
    });
    b.light(0.45);
    b.place(
        at(0.0, FLOOR, 0.0) * Mat4::from_scale(Vec3::new(1.0, 1.0, DEPTH)) * along_y(),
        |b| b.plate(&Curve::circle(radius(FLOOR), 48).into()),
    );
    b.light(0.4);
    b.place(
        at(0.0, -0.53, 0.0)
            * Mat4::from_scale(Vec3::new(1.0, 1.0, DEPTH))
            * Mat4::from_rotation_x(PI / 2.0),
        |b| b.plate(&Curve::circle(radius(-0.53), 48).into()),
    );
    b.clean();
    // Rolled rim and foot ring.
    b.material(Material {
        roughness: 0.5,
        ..zinc()
    });
    let line = |r: f32, y: &dyn Fn(f32) -> f32| {
        Path::closed((0..COLUMNS).map(|c| {
            let a = angle(c);
            on(a, r + radius(y(a)), y(a))
        }))
    };
    b.sweep(
        &Curve::circle(0.0165, 8),
        &line(-0.004, &rim),
        Default::default(),
    );
    b.sweep(
        &Curve::circle(0.012, 6),
        &line(-0.002, &|_| -0.541),
        Default::default(),
    );
    // Lapped side seam, folded and riveted, towards the front right.
    let seam = 0.93;
    b.material(zinc());
    let top = rim(seam);
    let strip: Vec<Vec3> = (0..=8)
        .map(|i| {
            let y = -0.535 + (top - 0.015 + 0.535) * i as f32 / 8.0;
            on(seam, radius(y) + 0.004, y)
        })
        .collect();
    b.sweep(
        &Curve::rect(0.034, 0.014, 0.005),
        &Path::open(strip),
        Default::default(),
    );
}

fn handle(b: &mut MeshBuilder) {
    // Ears riveted to the sides.
    b.material(materials::steel());
    for side in [-1.0f32, 1.0] {
        let x = side * radius(0.12);
        b.place(at(x, 0.115, 0.0) * along_x(), |b| {
            b.place(Mat4::from_scale(Vec3::new(1.0, 1.4, 1.0)), |b| {
                b.cylinder(0.040, 0.014, 0.004, 20)
            });
            b.place(at(0.0, 0.0, side * 0.006), |b| {
                b.cylinder(0.020, 0.024, 0.005, 14)
            });
        });
    }
    // Wire bail that rises to the rope with a loop in the middle.
    b.material(Material {
        roughness: 0.6,
        ..materials::steel()
    });
    let bail: Vec<Vec3> = [
        Vec2::new(-0.494, 0.105),
        Vec2::new(-0.470, 0.205),
        Vec2::new(-0.34, 0.345),
        Vec2::new(-0.16, 0.445),
        Vec2::new(-0.055, 0.470),
        Vec2::new(-0.030, 0.505),
        Vec2::new(0.0, 0.520),
        Vec2::new(0.030, 0.505),
        Vec2::new(0.055, 0.470),
        Vec2::new(0.16, 0.445),
        Vec2::new(0.34, 0.345),
        Vec2::new(0.470, 0.205),
        Vec2::new(0.494, 0.105),
    ]
    .iter()
    .map(|p| p.extend(0.0))
    .collect();
    b.tube(&Path::smooth(&bail, false, 4), 0.0155, 8);
}
