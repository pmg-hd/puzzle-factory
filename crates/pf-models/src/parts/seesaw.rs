//! Seesaw: cast fulcrum and tilting plank.

use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Rng, Shape, at, rot_x, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::Vec3;
use pf_core::shape::{SEESAW_LIP, SEESAW_PIVOT, SEESAW_PLANK};

const PLANK_DEPTH: f32 = 0.5;

pub struct Seesaw {
    base: Mesh,
    plank: Mesh,
}

impl Seesaw {
    pub fn build(library: &mut Library) -> Self {
        Self {
            base: library.mesh(base),
            plank: library.mesh(plank),
        }
    }
}

impl PartModel for Seesaw {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.base);
        let angle = stage.local_angle(stage.view.pose);
        stage.mesh(
            self.plank,
            at(SEESAW_PIVOT.x, SEESAW_PIVOT.y, 0.0) * rot_z(angle),
        );
    }
}

fn base(b: &mut MeshBuilder) {
    let red = materials::enamel(0xB3261E);
    let pivot = SEESAW_PIVOT;
    // Side frames: a triangle merging into the bearing boss at the top.
    let outline = Curve::polygon(&[
        (-0.45, -0.46, 0.03),
        (0.45, -0.46, 0.03),
        (0.078, 0.36, 0.0),
        (0.055, 0.405, 0.05),
        (0.0, 0.43, 0.08),
        (-0.055, 0.405, 0.05),
        (-0.078, 0.36, 0.0),
    ]);
    let window = Curve::polygon(&[(-0.29, -0.36, 0.04), (0.29, -0.36, 0.04), (0.0, 0.17, 0.05)]);
    let side = Shape::new(outline).hole(window.clone());
    for z in [-1.0f32, 1.0] {
        b.material(red);
        b.place(at(0.0, 0.0, z * 0.32), |b| {
            b.extrude(&side, Extrude::new(0.07, 0.014));
            // Raised bead around the window, as on a sand casting.
            let bead: Vec<Vec3> = window
                .points
                .iter()
                .map(|p| (p.pos * 1.03).extend(0.034 * z))
                .collect();
            b.sweep(
                &Curve::circle(0.012, 6),
                &crate::kit::Path::closed(bead),
                Default::default(),
            );
        });
        // Bearing cap and axle nut.
        b.material(materials::steel());
        let out = if z > 0.0 {
            glam::Mat4::IDENTITY
        } else {
            rot_x(std::f32::consts::PI)
        };
        b.place(at(pivot.x, pivot.y, z * 0.355) * out, |b| {
            b.place(at(0.0, 0.0, 0.006), |b| b.cylinder(0.062, 0.022, 0.006, 24));
            b.place(at(0.0, 0.0, 0.016), |b| b.hex_bolt(0.034));
        });
    }
    b.material(materials::steel());
    b.place(at(pivot.x, pivot.y, 0.0), |b| {
        b.cylinder(0.03, 0.66, 0.004, 14)
    });
    // Floor plate, spacer bars and bolts.
    b.material(red);
    b.place(at(0.0, -0.478, 0.0), |b| {
        b.rounded_box(Vec3::new(0.96, 0.044, 0.80), 0.014, 2)
    });
    b.material(materials::dark_steel());
    for x in [-0.33f32, 0.33] {
        b.place(at(x, -0.41, 0.0), |b| b.cylinder(0.022, 0.6, 0.003, 12));
        b.place(at(x, -0.41, 0.353), |b| b.hex_bolt(0.024));
    }
}

fn plank(b: &mut MeshBuilder) {
    let half = SEESAW_PLANK;
    let mut rng = Rng::new(3);
    b.material(materials::wood());
    for k in 0..2 {
        let z = (k as f32 - 0.5) * PLANK_DEPTH * 0.5;
        b.uv_offset(rng.range(0.0, 5.0), 0.6 + 0.4 * k as f32);
        b.place(at(0.0, 0.0, z), |b| {
            b.rounded_box(
                Vec3::new(2.0 * half.x, 2.0 * half.y, PLANK_DEPTH * 0.5 - 0.005),
                0.018,
                2,
            );
        });
    }
    // End stops of painted wood.
    b.uv_offset(0.0, 0.0);
    b.material(materials::enamel(0xE2A21B));
    for side in [-1.0f32, 1.0] {
        let place = at(
            side * (half.x - 0.04),
            half.y + SEESAW_LIP * 0.5 - 0.01,
            0.0,
        );
        b.place(place, |b| {
            b.rounded_box(
                Vec3::new(0.08, SEESAW_LIP + 0.02, PLANK_DEPTH - 0.02),
                0.02,
                2,
            );
        });
    }
    // Steel straps: at the pivot and where ropes are tied.
    b.material(materials::steel());
    let strap = |b: &mut MeshBuilder, x: f32, width: f32| {
        b.place(at(x, 0.0, 0.0), |b| {
            b.rounded_box(
                Vec3::new(width, 2.0 * half.y + 0.014, PLANK_DEPTH + 0.014),
                0.012,
                1,
            );
        });
        for dx in [-1.0f32, 1.0] {
            let z = PLANK_DEPTH * 0.5 + 0.006;
            b.place(at(x + dx * width * 0.3, 0.0, z), |b| {
                b.rivet(width.min(0.12) * 0.1)
            });
        }
    };
    strap(b, 0.0, 0.20);
    for side in [-1.0f32, 1.0] {
        strap(b, side * 1.85, 0.075);
        // Rope eye straddling the strap below and above the plank.
        for up in [-1.0f32, 1.0] {
            b.place(at(side * 1.85, up * (half.y + 0.012), 0.0), |b| {
                b.torus(0.032, 0.009, 16, 8)
            });
        }
    }
    b.repaint(0, |p, _, paint| {
        // Shade from the straps and from years of hands and dust.
        let near = smoothstep(0.10, 0.17, p.x.abs());
        paint.light *= 0.8 + 0.2 * near;
    });
}
