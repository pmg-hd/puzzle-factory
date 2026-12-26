//! Brass bell on a wrought bracket.

use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Path, along_y, at, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3};
use pf_scene::Material;

/// Axis the bell swings around.
const PIVOT: Vec3 = Vec3::new(0.0, 0.425, 0.0);

pub struct Bell {
    bracket: Mesh,
    bell: Mesh,
    clapper: Mesh,
}

impl Bell {
    pub fn build(library: &mut Library) -> Self {
        Self {
            bracket: library.mesh(bracket),
            bell: library.mesh(|b| {
                b.place(Mat4::from_translation(-PIVOT), bell);
            }),
            clapper: library.mesh(|b| {
                b.material(materials::dark_steel());
                b.place(along_y(), |b| {
                    b.place(at(0.0, 0.0, -0.20), |b| b.cylinder(0.014, 0.40, 0.003, 10));
                    b.lathe(
                        &Curve::with_quality(
                            &[
                                (0.0, -0.515, 0.0),
                                (0.030, -0.512, 0.012),
                                (0.034, -0.480, 0.012),
                                (0.066, -0.450, 0.03),
                                (0.066, -0.415, 0.03),
                                (0.014, -0.375, 0.02),
                            ],
                            false,
                            4,
                        ),
                        22,
                    );
                });
            }),
        }
    }
}

impl PartModel for Bell {
    fn emit(&self, stage: &mut Stage) {
        let swing = stage.local_angle(stage.view.pose);
        let hinge = Mat4::from_translation(PIVOT);
        stage.fixed(self.bracket);
        stage.mesh(self.bell, hinge * rot_z(swing));
        // The clapper hangs from the crown and lags behind.
        let crown = hinge * rot_z(swing) * at(0.0, 0.29 - PIVOT.y, 0.0);
        stage.mesh(self.clapper, crown * rot_z((-0.8 * swing).clamp(-0.3, 0.3)));
    }
}

fn bell(b: &mut MeshBuilder) {
    let gold = Material {
        texture: pf_scene::TextureId::Smooth,
        roughness: 0.42,
        ..materials::brass()
    };
    b.material(gold);
    let mark = b.mark();
    b.place(along_y(), |b| {
        // Outside, over the lip and up the inside.
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, 0.225, 0.0),
                    (0.085, 0.225, 0.04),
                    (0.205, 0.02, 0.20),
                    (0.265, -0.22, 0.25),
                    (0.335, -0.375, 0.02),
                    (0.385, -0.398, 0.010),
                    (0.398, -0.380, 0.010),
                    (0.372, -0.330, 0.03),
                    (0.292, -0.200, 0.20),
                    (0.248, 0.02, 0.20),
                    (0.222, 0.190, 0.10),
                    (0.120, 0.290, 0.06),
                    (0.055, 0.302, 0.01),
                    (0.0, 0.302, 0.0),
                ],
                false,
                4,
            ),
            56,
        );
    });
    b.repaint(mark, |p, n, paint| {
        let r = glam::Vec2::new(p.x, p.z);
        if r.dot(glam::Vec2::new(n.x, n.z)) < -0.01 || n.y < -0.6 {
            paint.light = 0.25 + 0.5 * smoothstep(-0.2, -0.39, p.y);
        }
    });
    // Turned beads and a ribbon band.
    b.place(along_y(), |b| {
        for (r, z, w) in [
            (0.352f32, -0.300f32, 0.010f32),
            (0.300, -0.215, 0.008),
            (0.286, -0.190, 0.006),
            (0.2475, 0.030, 0.008),
            (0.2405, 0.060, 0.006),
        ] {
            b.place(at(0.0, 0.0, z), |b| b.torus(r, w, 52, 8));
        }
    });
    // Headstock: the bell hangs on a wooden yoke.
    b.material(materials::brass());
    b.place(at(0.0, 0.335, 0.0) * along_y(), |b| {
        b.cylinder(0.036, 0.09, 0.008, 20)
    });
    b.material(materials::enamel(0xB02A20));
    b.place(at(0.0, 0.405, 0.0), |b| {
        b.rounded_box(Vec3::new(0.115, 0.105, 0.20), 0.022, 2)
    });
    b.material(materials::steel());
    b.place(at(0.0, PIVOT.y, 0.0), |b| {
        b.cylinder(0.022, 0.36, 0.004, 16)
    });
}

fn bracket(b: &mut MeshBuilder) {
    let iron = materials::enamel(0x2F7A66);
    b.material(iron);
    // Bridge from the wall over the bell to a front bearing.
    let bar = Curve::rect(0.060, 0.026, 0.008);
    for x in [-1.0f32, 1.0] {
        let arm = Path::smooth(
            &[
                Vec3::new(x * 0.24, 0.24, -0.50),
                Vec3::new(x * 0.22, 0.38, -0.44),
                Vec3::new(x * 0.13, 0.458, -0.30),
                Vec3::new(x * 0.02, 0.47, -0.165),
            ],
            false,
            6,
        );
        b.sweep(
            &bar,
            &arm,
            crate::kit::SweepOptions {
                twist: 0.0,
                caps: true,
            },
        );
    }
    b.place(at(0.0, 0.482, -0.01), |b| {
        b.rounded_box(Vec3::new(0.085, 0.030, 0.38), 0.010, 2)
    });
    for z in [-0.155f32, 0.145] {
        let cheek = Curve::polygon(&[
            (-0.040, PIVOT.y - 0.040, 0.038),
            (0.040, PIVOT.y - 0.040, 0.038),
            (0.045, 0.49, 0.012),
            (-0.045, 0.49, 0.012),
        ]);
        b.place(at(0.0, 0.0, z), |b| {
            b.extrude(&cheek.into(), Extrude::new(0.026, 0.007))
        });
    }
    b.material(materials::brass());
    b.place(at(0.0, PIVOT.y, 0.158), |b| b.dome(0.027, 0.018, 4, 20));
    // Wall plate.
    b.material(iron);
    b.place(at(0.0, 0.25, -0.53), |b| {
        b.rounded_box(Vec3::new(0.62, 0.16, 0.05), 0.014, 2)
    });
    b.material(materials::steel());
    for x in [-0.26f32, 0.26] {
        b.place(at(x, 0.25, -0.505), |b| b.hex_bolt(0.026));
    }
}
