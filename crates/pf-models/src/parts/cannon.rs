//! Old field gun on a wooden carriage.

use super::fire::Fuse;
use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Path, along_x, along_y, at, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3, Vec3Swizzles};
use pf_core::PartKind;
use pf_core::shape::{
    self, CANNON_BARREL_BACK, CANNON_BARREL_FRONT, CANNON_BARREL_RADIUS, CANNON_ELEVATION,
    CANNON_PIVOT,
};
use pf_scene::Material;
use std::f32::consts::{PI, TAU};

const WHEEL: Vec3 = Vec3::new(-0.2, -0.3, 0.335);
const WHEEL_RADIUS: f32 = 0.3;

pub struct Cannon {
    carriage: Mesh,
    barrel: Mesh,
    fuse: Fuse,
}

impl Cannon {
    pub fn build(library: &mut Library) -> Self {
        let (tip, _) = shape::fuse(PartKind::Cannon).expect("cannons have a fuse");
        let hole = barrel_frame().transform_point3(Vec3::new(-0.27, CANNON_BARREL_RADIUS, 0.0));
        Self {
            carriage: library.mesh(carriage),
            barrel: library.mesh(|b| {
                b.place(barrel_frame() * along_x(), barrel);
            }),
            fuse: Fuse::build(
                library,
                &[
                    hole - Vec3::new(-0.01, 0.02, 0.0),
                    hole + Vec3::new(-0.035, 0.055, 0.01),
                    hole + Vec3::new(-0.13, 0.115, 0.04),
                    hole + Vec3::new(-0.23, 0.07, 0.05),
                    hole + Vec3::new(-0.29, 0.07, 0.03),
                    tip.extend(0.0),
                ],
            ),
        }
    }
}

impl PartModel for Cannon {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.carriage);
        stage.fixed(self.barrel);
        self.fuse.emit(stage);
    }
}

/// Places a barrel that lies along `x` with the trunnions at the origin.
fn barrel_frame() -> Mat4 {
    Mat4::from_translation(CANNON_PIVOT.extend(0.0)) * rot_z(CANNON_ELEVATION.to_radians())
}

/// The barrel along `z`.
fn barrel(b: &mut MeshBuilder) {
    let (back, front, r) = (
        -CANNON_BARREL_BACK,
        CANNON_BARREL_FRONT,
        CANNON_BARREL_RADIUS,
    );
    b.material(Material {
        tint: materials::srgb(0x4C545C),
        clearcoat: 0.35,
        ..materials::cast_iron()
    });
    let mark = b.mark();
    b.lathe(
        &Curve::with_quality(
            &[
                (0.0, back, 0.0),
                (0.052, back, 0.045),
                (0.052, back + 0.085, 0.03),
                (0.030, back + 0.100, 0.012),
                (0.085, back + 0.125, 0.03),
                (r * 0.93, back + 0.165, 0.04),
                (r * 0.95, back + 0.30, 0.03),
                (r * 0.90, 0.10, 0.2),
                (r * 0.72, 0.72, 0.1),
                (r * 0.72, 0.77, 0.03),
                (r * 0.95, front - 0.06, 0.06),
                (r * 0.95, front, 0.02),
                (0.145, front, 0.012),
                (0.135, front - 0.03, 0.0),
                (0.135, front - 0.30, 0.0),
                (0.0, front - 0.30, 0.0),
            ],
            false,
            2,
        ),
        40,
    );
    let into = barrel_frame().inverse();
    b.repaint(mark, |p, n, paint| {
        // The bore is dark, whichever way the barrel points.
        let q = into.transform_point3(p);
        let r = q.yz().length();
        let inward = into.transform_vector3(n).yz().dot(q.yz()) < 0.0;
        if q.x > 0.4 && (inward || r < 0.05) {
            paint.light = 0.15 + 0.4 * smoothstep(front - 0.12, front, q.x);
        }
    });
    // Turned brass bands.
    b.material(materials::brass());
    for (z, radius, width) in [
        (back + 0.215, r * 0.965, 0.075),
        (0.08, r * 0.925, 0.05),
        (0.40, r * 0.835, 0.045),
        (0.715, r * 0.755, 0.04),
    ] {
        b.place(at(0.0, 0.0, z), |b| {
            b.band(radius + 0.012, radius - 0.03, width, 0.009, 40)
        });
    }
    // Touch hole.
    b.place(at(0.0, r - 0.012, -0.27) * along_y(), |b| {
        b.cylinder(0.032, 0.03, 0.006, 16)
    });
    // Trunnions.
    b.material(materials::dark_steel());
    b.place(along_x(), |b| b.cylinder(0.052, 0.56, 0.01, 20));
}

fn carriage(b: &mut MeshBuilder) {
    b.material(materials::wood());
    let cheek = Curve::polygon(&[
        (-0.70, -0.595, 0.03),
        (-0.54, -0.595, 0.03),
        (-0.12, -0.42, 0.10),
        (0.10, -0.40, 0.04),
        (0.13, -0.25, 0.05),
        (-0.06, -0.09, 0.03),
        (-0.34, -0.09, 0.03),
        (-0.42, -0.27, 0.10),
        (-0.70, -0.47, 0.05),
    ]);
    let mark = b.mark();
    for (i, z) in [-0.228f32, 0.228].into_iter().enumerate() {
        b.uv_offset(0.31 * i as f32, 0.17 * i as f32);
        b.place(at(0.0, 0.0, z), |b| {
            b.extrude(&cheek.clone().into(), Extrude::new(0.07, 0.012));
        });
    }
    b.uv_offset(0.0, 0.0);
    // Transoms between the cheeks.
    for (x, y) in [(-0.60f32, -0.535f32), (0.04, -0.33)] {
        b.place(at(x, y, 0.0), |b| {
            b.rounded_box(Vec3::new(0.09, 0.09, 0.42), 0.01, 1)
        });
    }
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.7 + 0.3 * smoothstep(-0.6, -0.4, p.y);
        paint.tint = Vec3::new(0.86, 0.70, 0.56);
    });
    // Iron strap over the trunnions, plate on the trail, bolts.
    for side in [0.0, PI] {
        b.place(Mat4::from_rotation_y(side), |b| {
            let x = if side == 0.0 { 1.0 } else { -1.0 };
            b.material(materials::dark_steel());
            let strap = Path::smooth(
                &[
                    Vec3::new((CANNON_PIVOT.x - 0.105) * x, -0.092, 0.228),
                    Vec3::new((CANNON_PIVOT.x - 0.052) * x, -0.068, 0.228),
                    Vec3::new(CANNON_PIVOT.x * x, -0.040, 0.228),
                    Vec3::new((CANNON_PIVOT.x + 0.052) * x, -0.068, 0.228),
                    Vec3::new((CANNON_PIVOT.x + 0.105) * x, -0.092, 0.228),
                ],
                false,
                4,
            );
            b.sweep(
                &Curve::rect(0.066, 0.014, 0.004),
                &strap,
                crate::kit::SweepOptions {
                    twist: 0.0,
                    caps: true,
                },
            );
            b.material(materials::brass());
            for (px, py) in [(-0.62f32, -0.53f32), (-0.50, -0.42), (0.06, -0.32)] {
                b.place(at(px * x, py, 0.263), |b| b.rivet(0.020));
            }
        });
    }
    // Axle and wheels.
    b.material(materials::dark_steel());
    b.place(at(WHEEL.x, WHEEL.y, 0.0), |b| {
        b.cylinder(0.034, 2.0 * WHEEL.z + 0.14, 0.008, 18)
    });
    for z in [-WHEEL.z, WHEEL.z] {
        b.place(at(WHEEL.x, WHEEL.y, z), wheel);
    }
}

fn wheel(b: &mut MeshBuilder) {
    let paint = materials::enamel(0xB23A22);
    let (rim, tyre) = (WHEEL_RADIUS - 0.018, WHEEL_RADIUS);
    b.material(materials::dark_steel());
    b.band(tyre, rim - 0.004, 0.062, 0.006, 44);
    b.material(paint);
    b.lathe(
        &Curve::with_quality(
            &[
                (rim, -0.028, 0.0),
                (rim - 0.048, -0.028, 0.010),
                (rim - 0.048, 0.028, 0.010),
                (rim, 0.028, 0.0),
            ],
            false,
            2,
        )
        .reversed(),
        44,
    );
    b.around(10, |b, _| {
        // Turned spokes, slimmest in the middle.
        let spoke = Curve::smooth(
            &[(0.020, 0.05), (0.019, 0.09), (0.0125, 0.16), (0.017, 0.24)],
            false,
            2,
        );
        b.place(along_x(), |b| b.lathe(&spoke, 9));
    });
    b.lathe(
        &Curve::with_quality(
            &[
                (0.0, -0.055, 0.0),
                (0.058, -0.055, 0.012),
                (0.072, 0.0, 0.05),
                (0.058, 0.055, 0.012),
                (0.0, 0.055, 0.0),
            ],
            false,
            2,
        ),
        24,
    );
    b.material(materials::brass());
    b.place(at(0.0, 0.0, 0.05), |b| b.cylinder(0.040, 0.03, 0.008, 24));
    b.place(at(0.0, 0.0, 0.065), |b| b.dome(0.026, 0.014, 4, 18));
    b.material(materials::steel());
    for i in 0..10 {
        let turn = rot_z(TAU * (i as f32 + 0.5) / 10.0);
        b.place(turn * at(rim - 0.024, 0.0, 0.028), |b| {
            b.dome(0.009, 0.005, 1, 8)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muzzle_is_where_balls_come_out() {
        let muzzle = barrel_frame().transform_point3(Vec3::X * CANNON_BARREL_FRONT);
        assert!(muzzle.truncate().distance(shape::cannon_muzzle()) < 1e-5);
    }
}
