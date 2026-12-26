//! Glass pipes with brass flanges.

use super::{ByLength, Rigid};
use crate::kit::{Curve, MeshBuilder, Path, SweepOptions, along_x, at, rot_x, rot_z};
use crate::materials;
use crate::model::Library;
use glam::{Mat4, Vec3};
use pf_core::PartKind;
use std::f32::consts::{FRAC_PI_2, TAU};

const GLASS_OUT: f32 = 0.565;
const GLASS_IN: f32 = 0.515;
const FLANGE: f32 = 0.11;

fn glass() -> pf_scene::Material {
    materials::glass(0xCFEDEA, 0.08)
}

/// End flange with its outer face at `z = 0`, extending towards `-z`.
fn flange(b: &mut MeshBuilder) {
    b.material(materials::brass());
    let ring = Curve::with_quality(
        &[
            (0.505, -FLANGE, 0.01),
            (0.578, -FLANGE, 0.012),
            (0.578, -FLANGE * 0.62, 0.008),
            (0.598, -FLANGE * 0.5, 0.01),
            (0.598, 0.0, 0.014),
            (0.505, 0.0, 0.01),
        ],
        true,
        2,
    );
    b.lathe(&ring, 48);
    // Hex bolts pull the flange against its neighbour.
    b.material(materials::steel());
    b.around(12, |b, i| {
        b.place(
            at(0.572, 0.0, -FLANGE * 0.78) * rot_z(i as f32) * rot_x(std::f32::consts::PI),
            |b| {
                b.cylinder(0.016, 0.05, 0.004, 8);
            },
        );
    });
    // Rubber gasket between metal and glass.
    b.material(materials::matte(0x2A2A2C));
    b.place(at(0.0, 0.0, -FLANGE - 0.008), |b| {
        b.ring(0.576, 0.51, 0.026, 0.008, 40)
    });
}

/// Narrow brass clamp around the glass, centred on `z = 0`.
fn clamp(b: &mut MeshBuilder) {
    b.material(materials::brass());
    b.ring(0.582, GLASS_OUT - 0.004, 0.05, 0.008, 48);
    b.material(materials::steel());
    b.place(at(0.0, 0.0, 0.0) * rot_z(0.9) * at(0.585, 0.0, 0.0), |b| {
        b.rounded_box(Vec3::new(0.03, 0.09, 0.06), 0.008, 1);
    });
}

pub fn pipe(library: &mut Library) -> ByLength {
    ByLength::build(PartKind::Pipe, library, |library, length| {
        library.mesh(|b| {
            let z = length * 0.5;
            b.place(along_x(), |b| {
                // Far inner surface first, so that blending order is right.
                b.material(glass());
                let end = z - FLANGE * 0.5;
                b.lathe(
                    &Curve::open(&[(GLASS_IN, end, 0.0), (GLASS_IN, -end, 0.0)]),
                    40,
                );
                b.lathe(
                    &Curve::open(&[(GLASS_OUT, -end, 0.0), (GLASS_OUT, end, 0.0)]),
                    40,
                );
                b.place(at(0.0, 0.0, z), flange);
                b.place(at(0.0, 0.0, -z) * rot_x(std::f32::consts::PI), flange);
                let bays = (length / 1.4).round().max(1.0) as usize;
                for i in 1..bays {
                    let t = length * (i as f32 / bays as f32 - 0.5);
                    b.place(at(0.0, 0.0, t), clamp);
                }
            });
        })
    })
}

pub fn pipe_elbow(library: &mut Library) -> Rigid {
    // Bend around the bottom left corner of the bounding box.
    let corner = Mat4::from_translation(Vec3::new(-0.8, -0.8, 0.0));
    let trim = FLANGE * 0.5;
    let path = Path::open((0..=20).map(|i| {
        let a = trim + (FRAC_PI_2 - 2.0 * trim) * i as f32 / 20.0;
        corner.transform_point3(Vec3::new(a.cos(), a.sin(), 0.0))
    }));
    Rigid(library.mesh(|b| {
        b.material(glass());
        b.sweep(
            &Curve::circle(GLASS_IN, 40).reversed(),
            &path,
            SweepOptions::default(),
        );
        b.sweep(
            &Curve::circle(GLASS_OUT, 40),
            &path,
            SweepOptions::default(),
        );
        // Left opening faces -x, bottom opening faces -y.
        b.place(at(-0.8, 0.2, 0.0) * crate::kit::rot_y(-FRAC_PI_2), flange);
        b.place(at(0.2, -0.8, 0.0) * rot_x(FRAC_PI_2), flange);
        // Clamp halfway round the bend.
        let middle =
            Vec3::new((TAU / 8.0).cos(), (TAU / 8.0).sin(), 0.0) + Vec3::new(-0.8, -0.8, 0.0);
        b.place(
            Mat4::from_translation(middle) * rot_z(TAU / 8.0) * rot_x(-FRAC_PI_2),
            clamp,
        );
    }))
}
