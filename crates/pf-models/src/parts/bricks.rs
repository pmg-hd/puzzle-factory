//! Brick wall built from individual bricks.

use super::ByLength;
use crate::kit::{Curve, Extrude, Rng, at, rot_x, rot_z};
use crate::materials;
use crate::model::Library;
use glam::Vec3;
use pf_core::PartKind;
use pf_scene::{Material, TextureId};

const COURSE: f32 = 0.125;
const COURSES: usize = 4;
const BRICK: f32 = 0.25;
const JOINT: f32 = 0.014;
const DEPTH: f32 = 0.7;

pub fn brick_wall(library: &mut Library) -> ByLength {
    let clay = Material {
        texture: TextureId::Plaster,
        tint: [1.0; 3],
        uv_scale: 2.5,
        normal_strength: 1.6,
        ..Material::default()
    };
    let mortar = Material {
        texture: TextureId::Concrete,
        tint: materials::srgb(0xE4DDD0),
        uv_scale: 2.0,
        ..Material::default()
    };
    ByLength::build(PartKind::BrickWall, library, |library, length| {
        library.mesh(|b| {
            let mut rng = Rng::new((length * 10.0) as u32);
            b.material(mortar);
            b.light(0.7);
            let core = Vec3::new(length - 0.024, 0.5 - 0.024, DEPTH - 0.024);
            b.rounded_box(core, 0.004, 1);
            b.light(1.0);
            b.material(clay);
            // Clay differs from brick to brick: mostly red, some burnt.
            let paint = |rng: &mut Rng| {
                let base = Vec3::from(materials::srgb(0xA9482F));
                let burnt = Vec3::from(materials::srgb(0x6E3028));
                let pale = Vec3::from(materials::srgb(0xC0694A));
                let t = rng.unit();
                let mixed = if t < 0.6 {
                    base.lerp(burnt, t * t * 2.0)
                } else {
                    base.lerp(pale, t - 0.6)
                };
                mixed * rng.range(0.85, 1.1)
            };
            // Face `w` x `h` of a brick standing proud of the mortar.
            let face = |b: &mut crate::kit::MeshBuilder, rng: &mut Rng, w: f32, h: f32| {
                b.uv_offset(rng.range(0.0, 4.0), rng.range(0.0, 4.0));
                let color = paint(rng);
                b.tint(color);
                let mut r = || rng.range(0.0095, 0.016);
                let (x, y) = ((w - JOINT) * 0.5, (h - JOINT) * 0.5);
                let outline = Curve::with_quality(
                    &[(-x, -y, r()), (x, -y, r()), (x, y, r()), (-x, y, r())],
                    true,
                    1,
                );
                b.extrude(
                    &outline.into(),
                    Extrude::new(0.03, 0.009).steps(2).front_only(),
                );
            };
            // Spans of one course as (centre, width), alternately shifted.
            let spans = |course: usize| {
                let mut list = Vec::new();
                let mut x = -length * 0.5;
                if course % 2 == 1 {
                    list.push((x + BRICK * 0.25, BRICK * 0.5));
                    x += BRICK * 0.5;
                }
                while x < length * 0.5 - 0.01 {
                    let w = BRICK.min(length * 0.5 - x);
                    list.push((x + w * 0.5, w));
                    x += w;
                }
                list
            };
            for course in 0..COURSES {
                let y = (course as f32 + 0.5) * COURSE - 0.25;
                for (x, w) in spans(course) {
                    let z = DEPTH * 0.5 - 0.015 - rng.range(0.0, 0.004);
                    b.place(at(x, y, z) * rot_z(rng.jitter(0.006)), |b| {
                        face(b, &mut rng, w, COURSE)
                    });
                }
                // Ends: headers across the depth.
                for side in [-1.0f32, 1.0] {
                    let widths = if (course % 2 == 0) == (side > 0.0) {
                        [0.2, 0.3, 0.2]
                    } else {
                        [0.25, 0.2, 0.25]
                    };
                    let mut z = -DEPTH * 0.5;
                    for w in widths {
                        let turn = crate::kit::rot_y(side * std::f32::consts::FRAC_PI_2);
                        let place = at(side * (length * 0.5 - 0.015), y, z + w * 0.5) * turn;
                        b.place(place, |b| face(b, &mut rng, w, COURSE));
                        z += w;
                    }
                }
            }
            // Top and bottom: three rows of stretchers.
            for side in [-1.0f32, 1.0] {
                for row in 0..3 {
                    let h = DEPTH / 3.0;
                    for (x, w) in spans(row + usize::from(side > 0.0)) {
                        let place = at(x, side * (0.25 - 0.015), (row as f32 - 1.0) * h)
                            * rot_x(-side * std::f32::consts::FRAC_PI_2);
                        b.place(place, |b| face(b, &mut rng, w, h));
                    }
                }
            }
            b.clean();
            b.uv_offset(0.0, 0.0);
        })
    })
}
