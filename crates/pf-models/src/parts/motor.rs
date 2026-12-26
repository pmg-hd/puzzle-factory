//! Electric gear motor: a finned body with a right-angle gearbox whose output
//! shaft faces the player.

use super::common::{belt_pulley, indicator, jack, name_plate};
use super::{PartModel, Stage};
use crate::kit::{
    Curve, Extrude, MeshBuilder, Shape, along_x, along_y, at, rot_x, rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Vec2, Vec3};
use pf_core::PartKind;
use std::f32::consts::{PI, TAU};

const BLUE: u32 = 0x2A62A6;
const GREY: u32 = 0x3C4148;
/// Centre line of the motor body.
const AXIS: f32 = 0.0;

pub struct Motor {
    body: Mesh,
    lamp: Mesh,
    pulley: Mesh,
}

impl Motor {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(body),
            lamp: library.mesh(|b| {
                b.place(at(-0.29, 0.405, 0.183), |b| indicator(b, 0x35E06A, 0.022));
            }),
            pulley: belt_pulley(library, 0.24),
        }
    }
}

impl PartModel for Motor {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power;
        // The mains hum shakes the housing by a fraction of a millimetre.
        let hum = 0.0012 * power * (stage.time() * 97.0).sin();
        stage.mesh(self.body, at(0.0, hum, 0.0));
        stage.mesh(self.lamp, at(0.0, hum, 0.0)).glow = power;
        let shaft = PartKind::Motor.def().sockets[0].pos;
        let spin = rot_z(stage.spin());
        stage.mesh(self.pulley, at(shaft.x, shaft.y, 0.0) * spin);
        stage.light(
            Vec3::new(-0.29, 0.405, 0.3),
            Vec3::new(0.05, 0.4, 0.12) * power,
            0.6,
        );
    }
}

/// Outline of a finned casing: `count` fins between two radii.
fn fins(inner: f32, outer: f32, count: usize) -> Curve {
    let step = TAU / count as f32;
    let mut corners = Vec::with_capacity(count * 4);
    for i in 0..count {
        for (r, offset, round) in [
            (inner, -0.24, 0.008),
            (outer, -0.13, 0.006),
            (outer, 0.13, 0.006),
            (inner, 0.24, 0.008),
        ] {
            let p = Vec2::from_angle((i as f32 + offset) * step) * r;
            corners.push((p.x, p.y, round));
        }
    }
    Curve::with_quality(&corners, true, 1)
}

/// Foot-mounted base plate with four floor bolts, shared with the generator.
pub fn base_plate(b: &mut MeshBuilder, width: f32) {
    b.material(materials::cast_iron());
    b.place(at(0.0, -0.472, 0.0), |b| {
        b.rounded_box(Vec3::new(width, 0.056, 0.72), 0.014, 2)
    });
    b.material(materials::steel());
    for x in [-1.0f32, 1.0] {
        for z in [-0.29f32, 0.29] {
            b.place(at(x * (width * 0.5 - 0.06), -0.446, z) * along_y(), |b| {
                b.hex_bolt(0.024)
            });
        }
    }
}

/// Gearbox block around the output shaft at (0.35, 0), shared with the
/// generator.
pub fn gearbox(b: &mut MeshBuilder, color: u32, top: f32) {
    let height = top + 0.445;
    b.material(materials::enamel(color));
    b.place(at(0.345, top - height * 0.5, 0.0), |b| {
        let shape = Curve::rect(0.50, height, 0.07);
        b.extrude(&shape.into(), Extrude::new(0.48, 0.03).steps(3));
    });
    // Machined cover with its bolts and the bearing nose.
    let shaft = PartKind::Motor.def().sockets[0].pos;
    b.place(at(shaft.x, shaft.y, 0.0), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.232, 0.235, 0.0),
                    (0.232, 0.268, 0.01),
                    (0.115, 0.268, 0.025),
                    (0.085, 0.30, 0.01),
                    (0.0, 0.30, 0.0),
                ],
                false,
                3,
            ),
            44,
        );
        b.material(materials::steel());
        b.around(6, |b, i| {
            b.place(
                rot_z(TAU / 12.0) * at(0.198, 0.0, 0.266) * rot_z(i as f32),
                |b| b.hex_bolt(0.019),
            );
        });
    });
}

fn body(b: &mut MeshBuilder) {
    base_plate(b, 1.16);
    // Finned casing along x.
    b.material(materials::enamel(BLUE));
    let mark = b.mark();
    b.place(at(-0.20, AXIS, 0.0) * along_x(), |b| {
        b.extrude(
            &fins(0.335, 0.385, 26).into(),
            Extrude::new(0.50, 0.006).steps(1),
        );
    });
    b.repaint(mark, |p, _, paint| {
        let r = Vec2::new(p.y - AXIS, p.z).length();
        paint.light = 0.45 + 0.55 * smoothstep(0.335, 0.38, r);
    });
    // Drive end flange.
    b.place(at(0.065, AXIS, 0.0) * along_x(), |b| {
        b.cylinder(0.392, 0.05, 0.014, 48)
    });
    // Fan cowl with an air grille.
    b.material(materials::enamel(GREY));
    b.place(at(-0.50, AXIS, 0.0) * along_x() * rot_x(PI), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.396, -0.055, 0.008),
                    (0.396, 0.04, 0.06),
                    (0.30, 0.098, 0.03),
                    (0.0, 0.098, 0.0),
                ],
                false,
                4,
            ),
            44,
        );
        b.place(at(0.0, 0.0, -0.05), |b| {
            b.ring(0.396, 0.33, 0.012, 0.003, 40)
        });
    });
    // Tie bolts along the casing.
    b.material(materials::steel());
    b.place(at(0.04, AXIS, 0.0) * along_x() * rot_x(PI), |b| {
        b.around(8, |b, _| {
            b.place(rot_z(TAU / 16.0) * at(0.36, 0.0, 0.0), |b| {
                b.cylinder(0.014, 0.03, 0.004, 8)
            });
        });
    });
    // Feet under the casing.
    b.material(materials::enamel(BLUE));
    for x in [-0.36f32, -0.04] {
        let foot = Curve::polygon(&[
            (-0.30, -0.45, 0.02),
            (0.30, -0.45, 0.02),
            (0.24, -0.25, 0.04),
            (-0.24, -0.25, 0.04),
        ]);
        b.place(at(x, 0.0, 0.0) * along_x(), |b| {
            b.extrude(&Shape::new(foot), Extrude::new(0.07, 0.012));
        });
    }
    gearbox(b, BLUE, 0.43);
    // Terminal box on top with its cable gland.
    b.material(materials::enamel(GREY));
    b.place(at(-0.21, 0.42, 0.05), |b| {
        b.rounded_box(Vec3::new(0.30, 0.15, 0.26), 0.02, 2);
        b.place(at(0.0, 0.062, 0.0), |b| {
            b.rounded_box(Vec3::new(0.32, 0.03, 0.28), 0.01, 2)
        });
    });
    b.material(materials::steel());
    b.place(at(-0.13, 0.41, 0.178), |b| b.screw(0.018));
    // Lifting eye.
    b.place(at(0.14, 0.44, 0.0), |b| b.torus(0.034, 0.011, 18, 8));
    // Supply socket on a bracket next to the base plate.
    b.material(materials::enamel(GREY));
    b.place(at(-0.475, -0.315, 0.26), |b| {
        b.rounded_box(Vec3::new(0.22, 0.24, 0.24), 0.025, 2)
    });
    let socket = PartKind::Motor.def().sockets[1].pos;
    b.place(at(socket.x + 0.01, socket.y, 0.38), |b| jack(b, false));
    b.place(at(0.345, -0.335, 0.24), |b| name_plate(b, 0.24, 0.12));
}
