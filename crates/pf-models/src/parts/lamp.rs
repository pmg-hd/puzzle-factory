//! Articulated desk lamp.

use super::common::jack;
use super::{PartModel, Stage};
use crate::kit::{Curve, MeshBuilder, Path, aim, along_y, at, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3, Vec4};
use pf_core::PartKind;
use pf_core::shape::LAMP_BULB;
use pf_scene::{Material, Particle, ParticleKind};

const RED: u32 = 0xC93A25;
/// Depth of the arm, behind the shade.
const ARM: f32 = -0.12;
const ELBOW: Vec3 = Vec3::new(-0.275, 0.02, ARM);
const SHOULDER: Vec3 = Vec3::new(-0.15, -0.47, ARM);
const WRIST: Vec3 = Vec3::new(-0.035, 0.395, ARM);

pub struct Lamp {
    stand: Mesh,
    shade: Mesh,
    /// Inside of the shade, which lights up with the bulb.
    lining: Mesh,
    bulb: Mesh,
}

impl Lamp {
    pub fn build(library: &mut Library) -> Self {
        Self {
            stand: library.mesh(stand),
            shade: library.mesh(|b| {
                b.place(shade_frame(), shade);
            }),
            lining: library.mesh(|b| {
                b.material(Material {
                    emissive: materials::srgb(0xFFC46A).map(|c| c * 1.5),
                    ..materials::enamel(0xF6F1E4)
                });
                b.place(shade_frame(), |b| {
                    let mark = b.mark();
                    b.lathe(&shade_line(-0.007).reversed(), 40);
                    // Brightest around the bulb.
                    let into = shade_frame().inverse();
                    b.repaint(mark, |p, _, paint| {
                        let z = into.transform_point3(p).z;
                        paint.light = 0.45 + 0.55 * smoothstep(-0.34, -0.02, z);
                    });
                });
            }),
            bulb: library.mesh(|b| {
                b.place(shade_frame(), bulb);
            }),
        }
    }
}

impl PartModel for Lamp {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power.clamp(0.0, 1.0);
        stage.fixed(self.stand);
        stage.fixed(self.shade);
        stage.fixed(self.lining).glow = power;
        stage.fixed(self.bulb).glow = power;
        if power <= 0.0 {
            return;
        }
        let bulb = LAMP_BULB.extend(0.0);
        let down = shade_frame().transform_vector3(Vec3::Z).normalize();
        let warm = Vec3::new(3.4, 2.3, 1.15) * power;
        stage.light(bulb + down * 0.20, warm, 3.6);
        let position = stage.point(bulb + down * 0.02 + Vec3::Z * 0.1);
        stage.particle(Particle {
            kind: ParticleKind::Glow,
            position,
            velocity: Vec3::ZERO,
            size: 1.0,
            rotation: 0.0,
            color: Vec4::new(1.0, 0.66, 0.30, 0.55 * power),
            seed: 0.0,
        });
    }
}

/// Neck of the shade with `+z` out of its opening, which is turned to the
/// viewer a little.
fn shade_frame() -> Mat4 {
    let neck = Vec3::new(0.121, 0.502, -0.09);
    let mouth = Vec3::new(0.262, 0.150, 0.075);
    aim(neck, mouth) * Mat4::from_scale(Vec3::splat(0.92))
}

/// Outline of the shade from neck to rim.
fn shade_line(offset: f32) -> Curve {
    Curve::with_quality(
        &[
            (0.060 + offset, -0.035, 0.0),
            (0.075 + offset, 0.04, 0.06),
            (0.150 + offset, 0.15, 0.10),
            (0.205 + offset, 0.29, 0.12),
            (0.212 + offset, 0.405, 0.0),
        ],
        false,
        5,
    )
}

fn shade(b: &mut MeshBuilder) {
    b.material(materials::enamel(RED));
    b.lathe(&shade_line(0.0), 40);
    // Cap with cooling slots and a switch knob.
    b.lathe(
        &Curve::with_quality(
            &[
                (0.0, -0.105, 0.0),
                (0.036, -0.105, 0.012),
                (0.058, -0.085, 0.02),
                (0.062, -0.030, 0.006),
                (0.05, -0.028, 0.0),
            ],
            false,
            4,
        ),
        28,
    );
    b.material(materials::chrome());
    b.place(at(0.0, 0.0, -0.030), |b| b.torus(0.063, 0.007, 32, 8));
    b.place(at(0.0, 0.0, 0.405), |b| b.torus(0.2085, 0.0085, 44, 8));
    b.place(at(0.0, 0.0, -0.112), |b| b.cylinder(0.016, 0.03, 0.004, 14));
    // Swivel towards the arm.
    let into = shade_frame().inverse();
    let wrist = into.transform_point3(WRIST);
    b.material(materials::dark_steel());
    b.tube(&Path::open([wrist, Vec3::new(0.0, 0.0, 0.02)]), 0.016, 10);
}

fn bulb(b: &mut MeshBuilder) {
    // Emissive strength is high enough to bloom.
    b.material(Material {
        tint: materials::srgb(0xF3EBDA),
        ..materials::lamp(0xFFD08A, 9.0)
    });
    let into = shade_frame().inverse();
    let center = into.transform_point3(LAMP_BULB.extend(0.0)).z;
    b.place(at(0.0, 0.0, center), |b| {
        b.lathe(
            &Curve::smooth(
                &[
                    (0.032, -0.135),
                    (0.036, -0.10),
                    (0.062, -0.05),
                    (0.078, 0.0),
                    (0.066, 0.045),
                    (0.036, 0.073),
                    (0.0, 0.082),
                ],
                false,
                4,
            ),
            28,
        );
    });
    b.material(materials::brass());
    b.place(at(0.0, 0.0, center - 0.17), |b| {
        for i in 0..2 {
            b.place(at(0.0, 0.0, 0.03 * i as f32), |b| {
                b.torus(0.033, 0.009, 22, 6)
            });
        }
        b.cylinder(0.032, 0.10, 0.004, 20);
    });
}

fn stand(b: &mut MeshBuilder) {
    // Heavy round foot.
    b.material(materials::enamel(RED));
    b.place(at(-0.15, 0.0, -0.02) * along_y(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, -0.595, 0.0),
                    (0.285, -0.595, 0.008),
                    (0.290, -0.555, 0.02),
                    (0.20, -0.525, 0.10),
                    (0.075, -0.505, 0.05),
                    (0.055, -0.475, 0.008),
                    (0.0, -0.475, 0.0),
                ],
                false,
                4,
            ),
            44,
        );
    });
    b.material(materials::chrome());
    b.place(at(-0.15, -0.572, -0.02) * along_y(), |b| {
        b.torus(0.289, 0.007, 48, 6)
    });
    // Socket housing.
    let socket = PartKind::Lamp.def().sockets[0].pos;
    b.material(materials::enamel(RED));
    b.place(at(socket.x + 0.015, socket.y - 0.005, 0.25), |b| {
        b.rounded_box(Vec3::new(0.19, 0.18, 0.23), 0.035, 3)
    });
    b.place(at(socket.x + 0.015, socket.y, 0.364), |b| jack(b, false));
    // Twin square tubes for both sections of the arm.
    for (from, to) in [(SHOULDER, ELBOW), (ELBOW, WRIST)] {
        let direction = (to - from).normalize();
        let across = Vec3::new(-direction.y, direction.x, 0.0);
        for side in [-1.0f32, 1.0] {
            b.material(materials::chrome());
            let shift = across * 0.024 * side;
            b.tube(&Path::open([from + shift, to + shift]), 0.0115, 10);
        }
        // Balance spring between them.
        b.material(materials::steel());
        let (a, c) = (from.lerp(to, 0.16), from.lerp(to, 0.68));
        let front = Vec3::Z * 0.026;
        let length = a.distance(c);
        b.place(
            aim(a + front, c + front) * at(0.0, 0.0, length * 0.5),
            |b| b.spring(0.0185, 0.0046, length, 11.0, 5),
        );
        b.tube(&Path::open([c + front, to + front]), 0.005, 6);
        b.tube(&Path::open([from + front, a + front]), 0.005, 6);
    }
    // Knuckles.
    for (p, radius) in [(SHOULDER, 0.050f32), (ELBOW, 0.050), (WRIST, 0.046)] {
        b.place(Mat4::from_translation(p), |b| {
            b.material(materials::enamel(RED));
            b.cylinder(radius, 0.075, 0.010, 26);
            b.material(materials::brass());
            b.place(at(0.0, 0.0, 0.0375), |b| b.cylinder(0.026, 0.02, 0.005, 20));
            b.material(materials::dark_steel());
            b.place(at(0.0, 0.0, 0.0485) * rot_z(0.6), |b| {
                b.plate(&Curve::rect(0.034, 0.006, 0.0).into())
            });
        });
    }
}
