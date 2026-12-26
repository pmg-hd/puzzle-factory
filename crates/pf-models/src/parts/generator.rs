//! Generator: open copper windings between two end shields, a flywheel behind
//! the belt pulley and a voltmeter.

use super::common::{belt_pulley, indicator, jack, voltage_sign};
use super::motor::{base_plate, gearbox};
use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Shape, along_x, at, rot_x, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Vec2, Vec3};
use pf_core::PartKind;
use pf_scene::Material;
use std::f32::consts::{PI, TAU};

const GREEN: u32 = 0x3E7F4F;
/// Voltmeter centre on the front face.
const DIAL: Vec3 = Vec3::new(-0.205, 0.315, 0.335);

pub struct Generator {
    body: Mesh,
    lamp: Mesh,
    needle: Mesh,
    rotor: Mesh,
    pulley: Mesh,
}

impl Generator {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(body),
            lamp: library.mesh(|b| {
                b.place(at(0.51, 0.345, 0.238), |b| indicator(b, 0xFFB52E, 0.026));
            }),
            needle: library.mesh(|b| {
                b.material(materials::enamel(0xC21F1F));
                b.place(at(0.0, 0.0, 0.0), |b| {
                    let blade = Curve::polygon(&[
                        (-0.007, -0.022, 0.0),
                        (0.007, -0.022, 0.0),
                        (0.0025, 0.088, 0.0),
                        (-0.0025, 0.088, 0.0),
                    ]);
                    b.extrude(&blade.into(), Extrude::new(0.005, 0.0).front_only());
                });
                b.material(materials::brass());
                b.dome(0.014, 0.008, 3, 12);
            }),
            rotor: library.mesh(rotor),
            pulley: belt_pulley(library, 0.28),
        }
    }
}

impl PartModel for Generator {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power;
        stage.fixed(self.body);
        stage.mesh(self.lamp, glam::Mat4::IDENTITY).glow = power;
        // The internal gears turn the rotor about its own axis.
        stage.mesh(self.rotor, along_x() * rot_z(stage.spin() * 1.5));
        let flicker = 0.02 * power * (stage.time() * 23.0).sin();
        let needle = rot_z(0.85 - 1.7 * (power * 0.86 + flicker).clamp(0.0, 1.0));
        stage.mesh(
            self.needle,
            glam::Mat4::from_translation(DIAL + Vec3::Z * 0.012) * needle,
        );
        let shaft = PartKind::Generator.def().sockets[0].pos;
        stage.mesh(self.pulley, at(shaft.x, shaft.y, 0.0) * rot_z(stage.spin()));
        stage.light(
            Vec3::new(0.51, 0.345, 0.34),
            Vec3::new(0.6, 0.32, 0.06) * power,
            0.7,
        );
    }
}

/// Iron rotor visible between the coils, along `z`.
fn rotor(b: &mut MeshBuilder) {
    b.material(materials::dark_steel());
    b.place(at(0.0, 0.0, -0.21), |b| {
        let core = Curve::polygon(&std::array::from_fn::<_, 32, _>(|i| {
            let r = if i % 4 < 2 { 0.215 } else { 0.18 };
            let (s, c) = (TAU * i as f32 / 32.0).sin_cos();
            (r * c, r * s, 0.004)
        }));
        b.extrude(&core.into(), Extrude::new(0.42, 0.006).steps(1));
    });
}

fn body(b: &mut MeshBuilder) {
    base_plate(b, 1.16);
    let paint = materials::enamel(GREEN);
    // End shields: thick rings with a bearing spider behind them.
    for x in [-0.515f32, 0.065] {
        b.material(paint);
        b.place(at(x, 0.0, 0.0) * along_x(), |b| {
            b.cylinder(0.385, 0.085, 0.022, 44);
        });
        let foot = Curve::polygon(&[
            (-0.32, -0.45, 0.02),
            (0.32, -0.45, 0.02),
            (0.25, -0.2, 0.04),
            (-0.25, -0.2, 0.04),
        ]);
        b.place(at(x, 0.0, 0.0) * along_x(), |b| {
            b.extrude(&Shape::new(foot), Extrude::new(0.084, 0.014));
        });
    }
    // Bearing cap on the outside of the left shield.
    b.place(at(-0.56, 0.0, 0.0) * along_x() * rot_x(PI), |b| {
        b.lathe(
            &Curve::with_quality(
                &[(0.17, 0.0, 0.0), (0.15, 0.038, 0.02), (0.0, 0.038, 0.0)],
                false,
                3,
            ),
            26,
        );
    });
    // Tie rods.
    b.material(materials::steel());
    for i in 0..6 {
        let (s, c) = (TAU * (i as f32 + 0.5) / 6.0).sin_cos();
        b.place(at(-0.225, 0.352 * s, 0.352 * c) * along_x(), |b| {
            b.cylinder(0.016, 0.56, 0.003, 10)
        });
    }
    // Copper coils: wound bundles around the bore.
    let copper = Material {
        tint: materials::srgb(0xD9793F),
        ..materials::copper()
    };
    let mark = b.mark();
    b.material(copper);
    let coils = 12;
    for i in 0..coils {
        let angle = TAU * (i as f32 + 0.5) / coils as f32;
        if angle.cos() < -0.3 {
            // Nobody sees the back.
            continue;
        }
        let turn = rot_x(angle);
        b.place(at(-0.225, 0.0, 0.0) * turn * at(0.0, 0.0, 0.27), |b| {
            winding(b, 0.38, 0.115);
        });
    }
    b.repaint(mark, |p, _, paint| {
        let r = Vec2::new(p.y, p.z).length();
        paint.light = 0.25 + 0.75 * smoothstep(0.24, 0.315, r);
    });
    // Fibre bands holding the windings.
    b.material(materials::matte(0xC9B88F));
    for x in [-0.36f32, -0.09] {
        b.place(at(x, 0.0, 0.0) * along_x(), |b| {
            b.band(0.327, 0.29, 0.03, 0.008, 40)
        });
    }
    gearbox(b, GREEN, 0.43);
    // Voltmeter on a bracket above the coils.
    b.material(materials::enamel(0x33383D));
    b.place(at(DIAL.x, DIAL.y, DIAL.z - 0.05), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, -0.05, 0.0),
                    (0.15, -0.05, 0.01),
                    (0.15, 0.06, 0.014),
                    (0.124, 0.06, 0.006),
                    (0.120, 0.05, 0.0),
                ],
                false,
                2,
            ),
            40,
        );
    });
    b.place(at(DIAL.x, DIAL.y - 0.02, DIAL.z - 0.14), |b| {
        b.rounded_box(Vec3::new(0.12, 0.10, 0.12), 0.01, 1);
    });
    b.place(at(DIAL.x, DIAL.y, DIAL.z), |b| {
        b.material(materials::matte(0xF4EEDC));
        let mark = b.mark();
        b.plate(&Curve::circle(0.123, 36).into());
        b.repaint(mark, |_, _, paint| paint.light = 0.9);
        for i in 0..9 {
            let t = i as f32 / 8.0;
            let color = if i >= 6 { 0xC23A1F } else { 0x26262A };
            b.material(materials::matte(color));
            let long = if i % 2 == 0 { 0.026 } else { 0.015 };
            b.place(
                rot_z(0.85 - 1.7 * t) * at(0.0, 0.106 - long * 0.5, 0.002),
                |b| {
                    b.plate(&Curve::rect(0.007, long, 0.0).into());
                },
            );
        }
    });
    // Output socket.
    b.material(materials::enamel(0x33383D));
    b.place(at(-0.475, -0.315, 0.26), |b| {
        b.rounded_box(Vec3::new(0.22, 0.24, 0.24), 0.025, 2)
    });
    let socket = PartKind::Generator.def().sockets[1].pos;
    b.place(at(socket.x + 0.01, socket.y, 0.38), |b| jack(b, true));
    b.place(at(0.35, -0.335, 0.24), |b| voltage_sign(b, 0.075));
}

/// One coil bundle along `x`: individual turns show as ridges.
fn winding(b: &mut MeshBuilder, length: f32, width: f32) {
    let turns = 7;
    for i in 0..turns {
        let t = (i as f32 + 0.5) / turns as f32 * 2.0 - 1.0;
        let y = t * width * 0.5;
        let z = 0.035 * (1.0 - t * t);
        let trim = length - 0.05 * t.abs();
        b.place(at(0.0, y, z) * along_x(), |b| {
            b.capsule(width * 0.56 / turns as f32, trim, 2, 6)
        });
    }
}
