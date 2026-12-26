//! Brass magnifying glass on a wooden stand.

use super::{PartModel, Stage};
use crate::kit::{Curve, MeshBuilder, Path, along_y, at, rot_x, rot_y, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3, Vec3Swizzles};
use pf_core::shape::{MAGNIFIER_LENS, MAGNIFIER_RADIUS};
use std::f32::consts::{FRAC_PI_2, PI};

/// Light passes along `x`. The lens is turned towards the viewer as far as
/// that stays believable; edge-on nobody would recognise it.
const TURN: f32 = 0.98;
const GLASS: f32 = 0.288;

pub struct Magnifier {
    stand: Mesh,
    lens: Mesh,
}

impl Magnifier {
    pub fn build(library: &mut Library) -> Self {
        Self {
            stand: library.mesh(stand),
            lens: library.mesh(|b| {
                b.material(materials::glass(0x9AD8F2, 0.40));
                b.place(lens_frame(), |b| {
                    b.dome(GLASS, 0.042, 6, 40);
                    b.place(rot_x(PI), |b| b.dome(GLASS, 0.042, 6, 40));
                });
            }),
        }
    }
}

impl PartModel for Magnifier {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.stand);
        stage.fixed(self.lens);
    }
}

fn lens_frame() -> Mat4 {
    Mat4::from_translation(MAGNIFIER_LENS.extend(0.0)) * rot_y(TURN)
}

fn stand(b: &mut MeshBuilder) {
    // Turned foot of dark walnut on a felt pad.
    b.material(materials::dark_wood());
    let mark = b.mark();
    b.place(along_y(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, -0.690, 0.0),
                    (0.302, -0.690, 0.006),
                    (0.312, -0.655, 0.022),
                    (0.285, -0.630, 0.008),
                    (0.265, -0.625, 0.006),
                    (0.235, -0.600, 0.04),
                    (0.10, -0.582, 0.06),
                    (0.062, -0.545, 0.03),
                    (0.05, -0.525, 0.006),
                    (0.0, -0.525, 0.0),
                ],
                false,
                4,
            ),
            44,
        );
    });
    b.repaint(mark, |p, n, paint| {
        paint.tint = Vec3::new(1.0, 0.86, 0.80);
        let r = p.xz().length();
        paint.light = if n.y > 0.5 {
            0.65 + 0.35 * smoothstep(0.06, 0.16, r)
        } else {
            0.9
        };
    });
    b.material(materials::felt(0x1D5C3A));
    b.place(at(0.0, -0.692, 0.0) * along_y(), |b| {
        b.cylinder(0.29, 0.014, 0.003, 36)
    });
    b.material(materials::brass());
    // Stem with turned rings.
    b.place(along_y(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, -0.532, 0.0),
                    (0.058, -0.532, 0.006),
                    (0.058, -0.508, 0.008),
                    (0.032, -0.490, 0.01),
                    (0.024, -0.40, 0.1),
                    (0.024, -0.335, 0.03),
                    (0.043, -0.315, 0.012),
                    (0.043, -0.290, 0.012),
                    (0.024, -0.270, 0.03),
                    (0.022, -0.13, 0.05),
                    (0.034, -0.105, 0.012),
                    (0.034, -0.075, 0.01),
                    (0.0, -0.070, 0.0),
                ],
                false,
                4,
            ),
            26,
        );
    });
    // Fork that holds the lens at its sides.
    let r = MAGNIFIER_RADIUS;
    b.place(lens_frame(), |b| {
        let fork = Path::open((0..=28).map(|i| {
            let a = -FRAC_PI_2 + (i as f32 / 28.0 - 0.5) * PI;
            let bulge = 0.052 * (a + FRAC_PI_2).cos();
            Vec3::new(a.cos() * (r + 0.012), a.sin() * (r + 0.012 + bulge), 0.0)
        }));
        b.tube(&fork, 0.0175, 10);
        // Lens ring with a retaining lip.
        b.lathe(
            &Curve::with_quality(
                &[
                    (GLASS - 0.012, -0.030, 0.004),
                    (r - 0.030, -0.036, 0.010),
                    (r - 0.018, 0.0, 0.03),
                    (r - 0.030, 0.036, 0.010),
                    (GLASS - 0.012, 0.030, 0.004),
                    (GLASS - 0.006, 0.0, 0.0),
                ],
                true,
                3,
            ),
            56,
        );
        // Pivot screws with knurled knobs.
        for side in [-1.0f32, 1.0] {
            b.place(
                at(side * (r + 0.012), 0.0, 0.0) * rot_y(side * FRAC_PI_2),
                |b| {
                    b.cylinder(0.034, 0.05, 0.008, 18);
                    b.place(at(0.0, 0.0, -0.03), |b| b.cylinder(0.014, 0.05, 0.002, 10));
                },
            );
        }
        // Finial on top.
        b.place(at(0.0, r - 0.026, 0.0) * along_y(), |b| {
            b.cylinder(0.018, 0.022, 0.004, 14);
            b.place(at(0.0, 0.0, 0.016), |b| b.sphere(0.0165, 4));
        });
    });
}
