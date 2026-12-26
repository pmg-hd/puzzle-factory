//! Boxing glove that springs out of a box.

use super::{PartModel, Stage};
use crate::file;
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, along_x, along_y, at, rot_x, rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3};
use pf_core::shape::{GLOVE_CENTER, GLOVE_RADIUS, GLOVE_REACH};
use pf_scene::{AssetSource, Material, MeshData, TextureId};
use std::f32::consts::{FRAC_PI_2, TAU};

const BLUE: u32 = 0x235C9E;
/// Crossed pairs of bars between the box and the glove, and their length
/// from hinge to hinge.
const PAIRS: usize = 5;
const BAR: f32 = 0.252;
/// The lattice starts on the back wall of the box.
const ANCHOR: f32 = -0.09;
/// Where it holds the glove, relative to its centre: the one made here and
/// the one from the file.
const CUFF: f32 = -0.29;
const LONG_CUFF: f32 = -0.37;

pub struct BoxingGlove {
    housing: Mesh,
    plate: Mesh,
    glove: Mesh,
    cuff: f32,
    bar: Mesh,
    pin: Mesh,
}

impl BoxingGlove {
    pub fn build(library: &mut Library, assets: Option<&dyn AssetSource>) -> Self {
        let (glove, cuff) = match file::load(assets, "glove", [0.0; 3]) {
            Some(levels) => (library.levels(levels.into_iter().map(sewn)), LONG_CUFF),
            None => (library.mesh(glove), CUFF),
        };
        Self {
            housing: library.mesh(housing),
            plate: library.mesh(plate),
            glove,
            cuff,
            bar: library.mesh(|b| {
                b.material(Material {
                    roughness: 0.7,
                    ..materials::steel()
                });
                let edge = Curve::rect(BAR + 0.036, 0.036, 0.0175);
                b.extrude(&edge.into(), Extrude::new(0.014, 0.004).steps(1));
            }),
            pin: library.mesh(|b| {
                b.material(materials::brass());
                b.cylinder(0.0145, 0.060, 0.004, 12);
            }),
        }
    }
}

impl PartModel for BoxingGlove {
    fn emit(&self, stage: &mut Stage) {
        let out = stage.view.pose.clamp(0.0, 1.0);
        let center = GLOVE_CENTER.extend(0.0) + Vec3::X * (GLOVE_REACH * out);
        stage.fixed(self.housing);
        // The plate stays down once it has set off the glove.
        let pressed = 0.045 * smoothstep(0.0, 0.12, out);
        stage.mesh(self.plate, at(0.0, -pressed, 0.0));
        stage.mesh(self.glove, Mat4::from_translation(center));
        // Lazy tongs: the bars lie flatter the farther the glove is out.
        let span = (center.x + self.cuff - ANCHOR) / PAIRS as f32;
        let angle = (span / BAR).clamp(0.0, 1.0).acos();
        let half = BAR * 0.5 * angle.sin();
        for i in 0..PAIRS {
            let x = ANCHOR + span * (i as f32 + 0.5);
            for (z, tilt) in [(-0.008f32, angle), (0.008, -angle)] {
                stage.mesh(self.bar, at(x, center.y, z) * rot_z(tilt));
            }
            stage.mesh(self.pin, at(x, center.y, 0.0));
            for y in [-half, half] {
                stage.mesh(self.pin, at(x + span * 0.5, center.y + y, 0.0));
            }
        }
    }
}

fn housing(b: &mut MeshBuilder) {
    let paint = materials::enamel(BLUE);
    let (left, right, low, high) = (-0.695f32, 0.18f32, -0.395f32, 0.28f32);
    let (w, h) = (right - left, high - low);
    let middle = at((left + right) * 0.5, (low + high) * 0.5, 0.0);
    // A tube of sheet metal, open in front where the glove comes out.
    b.material(paint);
    b.place(middle, |b| {
        let wall = 0.028;
        for (y, light) in [(1.0f32, 1.0f32), (-1.0, 0.85)] {
            b.light(light);
            b.place(at(0.0, y * (h - wall) * 0.5, 0.0), |b| {
                b.rounded_box(Vec3::new(w, wall, 0.62), 0.010, 2)
            });
        }
        b.clean();
        for z in [-1.0f32, 1.0] {
            b.place(at(0.0, 0.0, z * 0.297), |b| {
                b.rounded_box(Vec3::new(w, h - 0.01, 0.026), 0.010, 2)
            });
        }
        b.place(at(-(w - wall) * 0.5, 0.0, 0.0), |b| {
            b.rounded_box(Vec3::new(wall, h - 0.01, 0.60), 0.010, 1)
        });
        // Dark inside.
        b.material(materials::matte(0x14181E));
        b.light(0.25);
        b.place(at(w * 0.5 - 0.10, 0.0, 0.0) * along_x(), |b| {
            b.plate(&Curve::rect(0.58, h - 0.05, 0.0).into())
        });
        b.clean();
        // Steel corner bands.
        b.material(materials::steel());
        for x in [-w * 0.5 + 0.030, w * 0.5 - 0.030] {
            b.place(at(x, 0.0, 0.3125), |b| {
                b.rounded_box(Vec3::new(0.058, h, 0.010), 0.004, 1)
            });
        }
        for x in [-w * 0.5 + 0.030, w * 0.5 - 0.030] {
            for y in [-0.27f32, 0.0, 0.27] {
                b.place(at(x, y, 0.317), |b| b.rivet(0.0135));
            }
        }
        // Cream roundel with a red star, like on a fairground.
        b.place(at(0.0, 0.0, 0.310), |b| {
            b.material(materials::enamel(0xF4ECD8));
            b.place(at(0.0, 0.0, 0.004), |b| b.cylinder(0.225, 0.012, 0.004, 44));
            b.material(materials::brass());
            b.place(at(0.0, 0.0, 0.006), |b| b.torus(0.225, 0.011, 44, 8));
            b.material(materials::lacquer(0xD3301F));
            let star: [(f32, f32, f32); 10] = std::array::from_fn(|i| {
                let a = FRAC_PI_2 + TAU * i as f32 / 10.0;
                let r = if i % 2 == 0 { 0.175 } else { 0.075 };
                (a.cos() * r, a.sin() * r, 0.008)
            });
            b.place(at(0.0, -0.008, 0.013), |b| {
                b.extrude(
                    &Curve::polygon(&star).into(),
                    Extrude::new(0.016, 0.006).front_only(),
                )
            });
        });
    });
    // Rubber feet that also end the box where the simulation has it.
    b.material(materials::matte(0x1E2023));
    for x in [-0.58f32, 0.06] {
        b.place(at(x, low - 0.002, 0.2) * along_y(), |b| {
            b.cylinder(0.045, 0.016, 0.004, 16)
        });
    }
}

/// Trigger plate with warning stripes on two springs.
fn plate(b: &mut MeshBuilder) {
    let (left, right) = (-0.58f32, 0.08f32);
    let middle = (left + right) * 0.5;
    b.material(materials::enamel(0xF2B711));
    b.place(at(middle, 0.379, 0.0), |b| {
        b.rounded_box(Vec3::new(right - left, 0.042, 0.42), 0.012, 2)
    });
    b.material(materials::matte(0x1D1D1F));
    for i in 0..6 {
        let x = -0.27 + 0.108 * i as f32;
        let stripe = Curve::polygon(&[
            (x - 0.030, -0.0145, 0.0),
            (x + 0.012, -0.0145, 0.0),
            (x + 0.030, 0.0145, 0.0),
            (x - 0.012, 0.0145, 0.0),
        ]);
        b.place(at(middle, 0.379, 0.2115), |b| b.plate(&stripe.into()));
    }
    b.material(materials::chrome());
    for x in [left + 0.13, right - 0.13] {
        for z in [-0.12f32, 0.12] {
            b.place(at(x, 0.315, z) * along_y(), |b| {
                b.spring(0.040, 0.0085, 0.11, 3.0, 6);
                b.cylinder(0.016, 0.12, 0.002, 10);
            });
        }
    }
}

/// The glove from the file, brought to the size that the simulation has. It
/// has less room for the cuff than a real one.
fn sewn(mut mesh: MeshData) -> MeshData {
    let r = GLOVE_RADIUS;
    file::fit(
        &mut mesh,
        Vec3::new(-1.89 * r, -r, -0.80 * r),
        Vec3::new(r, r, 0.80 * r),
    );
    let wrist = -0.93 * r;
    for v in &mut mesh.vertices {
        let x = &mut v.position[0];
        *x = wrist + (*x - wrist) * if *x < wrist { 0.55 } else { 1.0 };
    }
    for section in &mut mesh.sections {
        section.material.clearcoat = 0.3;
    }
    mesh
}

/// Glove around its centre, punching along `+x`.
fn glove(b: &mut MeshBuilder) {
    let leather = Material {
        texture: TextureId::Leather,
        tint: materials::srgb(0xC9241C),
        roughness: 0.8,
        clearcoat: 0.45,
        uv_scale: 2.5,
        ..Material::default()
    };
    b.material(leather);
    let r = GLOVE_RADIUS;
    // Mitt: a fat bean, flatter on the palm and rolled over at the fingers.
    let (rings, sides) = (18, 28);
    let mark = b.mark();
    b.surface(rings + 1, sides, true, |row, column| {
        let t = row as f32 / rings as f32;
        let (s, c) = (t * std::f32::consts::PI).sin_cos();
        let a = -TAU * column as f32 / sides as f32;
        // Fuller in front than at the wrist.
        let fat = 0.86 + 0.16 * smoothstep(0.7, -0.5, c);
        let x = -c * r * 0.985;
        let (up, side) = (a.sin(), a.cos());
        let y = up * s * r * fat * if up > 0.0 { 1.0 } else { 0.94 };
        let z = side * s * r * fat * 0.90;
        Vec3::new(x, y + 0.012 * s, z)
    });
    b.repaint(mark, |p, n, paint| {
        // Crease where the fingers fold back into the palm.
        let crease = (-((p.y + 0.085 + 0.25 * (p.x - 0.12).powi(2)) / 0.020).powi(2)).exp();
        let front = smoothstep(-0.02, 0.10, p.x);
        paint.light = 0.72 + 0.28 * smoothstep(-0.8, 0.2, n.y);
        paint.light *= 1.0 - 0.45 * crease * front;
    });
    // Thumb, folded along the near side.
    b.place(
        at(0.0, 0.0, 0.0)
            * Mat4::from_translation(Vec3::new(0.035, 0.030, 0.205))
            * rot_z(0.20)
            * Mat4::from_rotation_y(0.16),
        |b| {
            b.place(
                along_x() * Mat4::from_scale(Vec3::new(0.86, 1.0, 1.0)),
                |b| b.capsule(0.080, 0.33, 6, 20),
            );
        },
    );
    // Piping along the seam between thumb and mitt.
    b.material(materials::lacquer(0xF3E9D2));
    let seam = Path::smooth(
        &[
            Vec3::new(-0.150, 0.075, 0.190),
            Vec3::new(-0.05, 0.118, 0.217),
            Vec3::new(0.06, 0.140, 0.212),
            Vec3::new(0.155, 0.128, 0.180),
        ],
        false,
        5,
    );
    b.tube(&seam, 0.008, 7);
    // White cuff with laces.
    b.material(Material {
        tint: materials::srgb(0xF2EADA),
        ..leather
    });
    b.place(at(-0.245, 0.0, 0.0) * along_x(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.10, -0.05, 0.01),
                    (0.180, -0.055, 0.020),
                    (0.188, 0.0, 0.05),
                    (0.180, 0.075, 0.025),
                    (0.12, 0.080, 0.0),
                ],
                false,
                4,
            ),
            32,
        );
    });
    b.material(materials::dark_steel());
    b.place(at(-0.302, 0.0, 0.0) * along_x(), |b| {
        b.cylinder(0.11, 0.02, 0.005, 24)
    });
    b.material(materials::rope(0x3A3230));
    for i in 0..3 {
        let x = -0.280 + 0.032 * i as f32;
        for side in [-1.0f32, 1.0] {
            let p = |t: f32| {
                let a = 0.30 * t * side;
                Vec3::new(
                    x + 0.032 * (t * 0.5 + 0.5),
                    0.191 * a.sin(),
                    0.191 * a.cos(),
                )
            };
            b.place(rot_x(-0.25), |b| {
                b.tube(&Path::open([-1.0, -0.33, 0.33, 1.0].map(p)), 0.0058, 6)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::validate;
    use pf_scene::assets::DirAssets;

    #[test]
    fn glove_from_the_file_fits_the_simulation() {
        let assets = DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"));
        for mesh in file::load(Some(&assets), "glove", [0.0; 3]).unwrap() {
            let report = validate(&sewn(mesh)).unwrap();
            assert!((report.max.x - GLOVE_RADIUS).abs() < 1e-3);
            assert!((report.max.y - GLOVE_RADIUS).abs() < 1e-3);
            assert!((report.min.y + GLOVE_RADIUS).abs() < 1e-3);
            // The bars are fixed inside the cuff.
            assert!((LONG_CUFF - 0.06..LONG_CUFF).contains(&report.min.x));
        }
    }

    #[test]
    fn lattice_reaches_the_glove() {
        let far = GLOVE_CENTER.x + GLOVE_REACH + CUFF - ANCHOR;
        assert!(far < BAR * PAIRS as f32 * 0.98, "{far}");
        const { assert!(GLOVE_CENTER.x + LONG_CUFF > ANCHOR) };
    }
}
