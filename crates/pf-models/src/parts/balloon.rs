//! Party balloon with a tied neck.

use super::{PartModel, Stage};
use crate::kit::{Curve, along_y, at, rot_x, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3};
use pf_scene::Material;

pub struct Balloon {
    body: Mesh,
}

impl Balloon {
    pub fn build(library: &mut Library) -> Self {
        // Stretched latex lets some light through, which a faint glow of the
        // same colour suggests well.
        let latex = Material {
            tint: materials::srgb(0xD8182A),
            emissive: materials::srgb(0xB01020).map(|c| c * 0.10),
            roughness: 0.35,
            clearcoat: 1.0,
            ..Material::default()
        };
        let body = library.mesh(|b| {
            b.material(latex);
            let profile = Curve::smooth(
                &[
                    (0.024, -0.475),
                    (0.034, -0.452),
                    (0.085, -0.41),
                    (0.18, -0.315),
                    (0.29, -0.165),
                    (0.375, 0.0),
                    (0.418, 0.165),
                    (0.385, 0.345),
                    (0.265, 0.485),
                    (0.115, 0.541),
                    (0.0, 0.55),
                ],
                false,
                4,
            );
            b.place(along_y(), |b| b.lathe(&profile, 36));
            b.repaint(0, |p, _, paint| {
                // Latex is thickest, hence darkest, at the neck and the crown.
                let neck = smoothstep(-0.2, -0.46, p.y);
                let crown = smoothstep(0.50, 0.552, p.y);
                let depth = (0.55 * neck).max(0.3 * crown);
                paint.tint = Vec3::ONE.lerp(Vec3::new(0.55, 0.3, 0.3), depth);
            });
            // Knot: a tight roll with the rolled lip of the neck below it.
            b.tint([0.6, 0.42, 0.42]);
            b.place(at(0.0, -0.485, 0.0) * rot_z(0.25) * along_y(), |b| {
                b.torus(0.026, 0.019, 18, 8);
            });
            b.place(
                at(0.004, -0.497, 0.0) * rot_z(-0.35) * rot_x(0.3) * along_y(),
                |b| {
                    b.torus(0.022, 0.014, 18, 8);
                },
            );
            let lip = Curve::open(&[
                (0.016, 0.0, 0.0),
                (0.024, -0.02, 0.012),
                (0.052, -0.036, 0.004),
                (0.047, -0.042, 0.003),
                (0.0, -0.022, 0.0),
            ])
            .reversed();
            b.place(at(0.0, -0.508, 0.0) * along_y(), |b| b.lathe(&lip, 18));
        });
        Self { body }
    }
}

impl PartModel for Balloon {
    fn emit(&self, stage: &mut Stage) {
        stage.mesh(self.body, Mat4::IDENTITY).glow = 1.0;
    }
}
