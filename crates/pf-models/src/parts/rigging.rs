//! Hardware that ropes are tied to: eye bolt, pulley and counterweight.

use super::{PartModel, Rigid, Stage};
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, Shape, along_x, along_y, at, rot_z, smoothstep, spoke_holes,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3};
use pf_core::shape::PULLEY_RADIUS;
use pf_scene::Material;
use std::f32::consts::{PI, TAU};

/// Eye bolt screwed to a wall plate; ropes hang from the inside of the eye.
pub fn hook(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        // Wall plate on a wooden pad that brings it closer to the machine.
        b.material(materials::enamel(0xE0A51E));
        b.place(at(0.0, 0.05, -0.17), |b| {
            b.extrude(
                &Curve::rect(0.275, 0.275, 0.045).into(),
                Extrude::new(0.034, 0.009),
            );
        });
        b.material(materials::steel());
        for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            b.place(at(sx * 0.096, 0.05 + sy * 0.096, -0.154), |b| {
                b.hex_bolt(0.020)
            });
        }
        b.material(materials::dark_steel());
        b.place(at(0.0, 0.05, -0.42), |b| b.cylinder(0.10, 0.48, 0.01, 24));
        // Forged shank with a collar, ending in the eye.
        let forged = Material {
            roughness: 0.7,
            ..materials::steel()
        };
        b.material(forged);
        b.place(at(0.0, 0.05, -0.135), |b| {
            b.lathe(
                &Curve::with_quality(
                    &[
                        (0.066, -0.02, 0.0),
                        (0.066, 0.004, 0.008),
                        (0.040, 0.020, 0.02),
                        (0.034, 0.12, 0.0),
                        (0.0, 0.12, 0.0),
                    ],
                    false,
                    3,
                ),
                24,
            );
        });
        let eye = Path::closed((0..32).map(|i| {
            let (s, c) = (TAU * i as f32 / 32.0).sin_cos();
            Vec3::new(c * 0.098, s * 0.098 - 0.040, 0.0)
        }));
        b.sweep(&Curve::circle(0.028, 12), &eye, Default::default());
    }))
}

/// Rope pulley in a forked bracket.
pub struct Pulley {
    bracket: Mesh,
    wheel: Mesh,
}

const AXLE: Vec3 = Vec3::new(0.0, -0.1, 0.0);

impl Pulley {
    pub fn build(library: &mut Library) -> Self {
        Self {
            bracket: library.mesh(bracket),
            wheel: library.mesh(sheave),
        }
    }
}

impl PartModel for Pulley {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.bracket);
        let turn = Mat4::from_translation(AXLE) * rot_z(stage.spin());
        stage.mesh(self.wheel, turn);
    }
}

fn sheave(b: &mut MeshBuilder) {
    // The rope lies in the groove with its centre on the pulley radius.
    let (floor, flange) = (PULLEY_RADIUS - 0.032, PULLEY_RADIUS + 0.004);
    b.material(materials::enamel(0xD8432A));
    let groove = [
        (0.250f32, -0.062f32, 0.012f32),
        (flange, -0.062, 0.008),
        (flange, -0.050, 0.005),
        (floor, -0.022, 0.012),
        (floor, 0.022, 0.012),
        (flange, 0.050, 0.005),
        (flange, 0.062, 0.008),
        (0.250, 0.062, 0.012),
    ];
    let mark = b.mark();
    b.lathe(&Curve::with_quality(&groove, true, 2), 56);
    b.repaint(mark, |p, n, paint| {
        let r = p.truncate().length();
        if p.z.abs() < 0.05 && n.truncate().dot(p.truncate()) > 0.0 {
            // Rope polishes the groove down to the metal.
            paint.light = 0.6 + 0.4 * smoothstep(floor, flange, r);
            paint.tint = Vec3::new(0.62, 0.55, 0.50);
        }
    });
    let web =
        Shape::new(Curve::circle(0.262, 48)).holes(spoke_holes(0.092, 0.236, 5, 0.052, 0.024));
    b.light(0.85);
    b.extrude(&web, Extrude::new(0.050, 0.009));
    b.clean();
    b.material(materials::brass());
    b.ring(0.076, 0.03, 0.135, 0.008, 28);
    // One painted mark shows the rotation.
    b.material(materials::enamel(0xF6F0E0));
    b.place(at(0.292, 0.0, 0.0615), |b| b.dome(0.018, 0.005, 2, 16));
}

fn bracket(b: &mut MeshBuilder) {
    let steel = Material {
        roughness: 0.75,
        ..materials::steel()
    };
    // Cheeks: a wide one behind the wheel, a slim strap in front.
    b.material(materials::enamel(0xE0A51E));
    let strap = |top: f32, hub: f32| {
        Curve::polygon(&[
            (-hub, AXLE.y - hub, hub),
            (hub, AXLE.y - hub, hub),
            (top, 0.40, 0.02),
            (-top, 0.40, 0.02),
        ])
    };
    b.place(at(0.0, 0.0, -0.105), |b| {
        b.extrude(&strap(0.16, 0.085).into(), Extrude::new(0.026, 0.006))
    });
    b.place(at(0.0, 0.0, 0.105), |b| {
        b.extrude(&strap(0.064, 0.060).into(), Extrude::new(0.024, 0.006))
    });
    // Head block with the mounting bolts.
    b.place(at(0.0, 0.415, -0.03), |b| {
        b.rounded_box(Vec3::new(0.46, 0.066, 0.36), 0.014, 2)
    });
    b.place(at(0.0, 0.0, -0.40), |b| b.cylinder(0.12, 0.60, 0.01, 24));
    b.material(steel);
    b.place(Mat4::from_translation(AXLE), |b| {
        b.cylinder(0.028, 0.29, 0.004, 16)
    });
    b.place(at(AXLE.x, AXLE.y, 0.117), |b| b.hex_bolt(0.040));
    for x in [-0.17f32, 0.17] {
        b.place(at(x, 0.415, 0.150), |b| b.hex_bolt(0.020));
    }
}

/// Cast-iron counterweight with a ring to tie it to.
pub fn weight(library: &mut Library) -> Rigid {
    Rigid(library.mesh(|b| {
        let iron = Material {
            tint: materials::srgb(0x98A2AC),
            clearcoat: 0.25,
            ..materials::cast_iron()
        };
        b.material(iron);
        let outline = |inset: f32, radius: f32| {
            Curve::polygon(&[
                (-0.338 + inset, -0.398 + inset, radius),
                (0.338 - inset, -0.398 + inset, radius),
                (0.302 - inset, 0.19 - inset * 0.7, radius * 1.6),
                (0.10 - inset * 0.4, 0.298 - inset, radius),
                (-0.10 + inset * 0.4, 0.298 - inset, radius),
                (-0.302 + inset, 0.19 - inset * 0.7, radius * 1.6),
            ])
        };
        let mark = b.mark();
        b.extrude(
            &outline(0.0, 0.05).into(),
            Extrude::new(0.52, 0.045).steps(3),
        );
        // Raised border around a sunken field.
        let field = Shape::new(outline(0.045, 0.04)).hole(outline(0.075, 0.03));
        b.place(at(0.0, 0.0, 0.262), |b| {
            b.extrude(&field, Extrude::new(0.022, 0.008).front_only())
        });
        b.repaint(mark, |p, _, paint| {
            paint.light = 0.72 + 0.28 * smoothstep(-0.40, -0.25, p.y);
        });
        // Embossed ring with the mass in it.
        b.material(materials::enamel(0xE9B52A));
        b.place(at(0.0, -0.075, 0.262), |b| {
            b.ring(0.182, 0.158, 0.030, 0.008, 44);
            let one = Curve::polygon(&[
                (-0.022, -0.085, 0.006),
                (0.022, -0.085, 0.006),
                (0.022, 0.085, 0.006),
                (-0.008, 0.085, 0.006),
                (-0.052, 0.052, 0.006),
                (-0.040, 0.026, 0.006),
                (-0.022, 0.036, 0.006),
            ]);
            b.place(at(-0.066, 0.0, 0.006), |b| {
                b.extrude(&one.into(), Extrude::new(0.018, 0.005).front_only())
            });
            let zero =
                Shape::new(Curve::ellipse(0.062, 0.088, 30)).hole(Curve::ellipse(0.022, 0.046, 20));
            b.place(at(0.058, 0.0, 0.006), |b| {
                b.extrude(&zero, Extrude::new(0.018, 0.005).front_only())
            });
        });
        // Lug and forged ring.
        b.material(iron);
        b.place(at(0.0, 0.285, 0.0) * along_y(), |b| {
            b.cone(0.075, 0.05, 0.06, 0.012, 24)
        });
        b.material(Material {
            roughness: 0.7,
            ..materials::steel()
        });
        let ring = Path::closed((0..28).map(|i| {
            let (s, c) = (TAU * i as f32 / 28.0).sin_cos();
            Vec3::new(c * 0.060, 0.330 + s * 0.052, 0.0)
        }));
        b.sweep(&Curve::circle(0.0175, 10), &ring, Default::default());
        // Bolt through the lug.
        b.place(at(0.0, 0.283, 0.0) * along_x() * rot_z(PI), |b| {
            b.cylinder(0.018, 0.15, 0.005, 14)
        });
    }))
}
