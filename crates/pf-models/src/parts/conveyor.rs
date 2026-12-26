//! Belt conveyor. The belt itself is a static loop; its ribs do the moving:
//! those on the rollers turn with them and those on the straight runs slide
//! by up to one pitch.

use super::common::belt_pulley;
use super::{ByLength, PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Shape, along_x, at, rot_z};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::Vec3;
use pf_core::PartKind;
use pf_core::shape::CONVEYOR_RADIUS;
use std::f32::consts::{PI, TAU};

/// Ribs around a roller. Even, so that a rib arrives at the top and at the
/// bottom at the same time.
const ROLLER_RIBS: usize = 16;
const BELT: f32 = CONVEYOR_RADIUS - 0.006;
const WIDTH: f32 = 0.62;
const RIB_HEIGHT: f32 = 0.014;

pub struct Conveyor {
    body: ByLength,
    ribs: ByLength,
    roller: Mesh,
    cap: Mesh,
    pulley: Mesh,
}

fn straight(length: f32) -> f32 {
    length - 2.0 * CONVEYOR_RADIUS
}

/// Ribs on one straight run. Their pitch differs a little from that on the
/// rollers so that a whole number fits.
fn rib_count(length: f32) -> usize {
    (straight(length) / (TAU * CONVEYOR_RADIUS / ROLLER_RIBS as f32)).round() as usize
}

impl Conveyor {
    pub fn build(library: &mut Library) -> Self {
        let kind = PartKind::Conveyor;
        Self {
            body: ByLength::build(kind, library, |l, length| l.mesh(|b| body(b, length))),
            ribs: ByLength::build(kind, library, |l, length| l.mesh(|b| ribs(b, length))),
            roller: library.mesh(roller),
            cap: library.mesh(cap),
            pulley: belt_pulley(library, 0.30),
        }
    }
}

impl PartModel for Conveyor {
    fn emit(&self, stage: &mut Stage) {
        let length = stage.view.length;
        let run = straight(length);
        let spin = stage.spin();
        stage.fixed(self.body.get(length));
        // Turning counter-clockwise moves the top to the left.
        let turns = spin * ROLLER_RIBS as f32 / TAU;
        let pitch = run / rib_count(length) as f32;
        let ribs = self.ribs.get(length);
        let shift = (-turns).rem_euclid(1.0) * pitch;
        // Seen in its own upside-down frame the bottom run moves alike.
        for angle in [0.0, PI] {
            stage.mesh(ribs, rot_z(angle) * at(shift, 0.0, 0.0));
        }
        for side in [-1.0f32, 1.0] {
            let center = at(side * run * 0.5, 0.0, 0.0);
            stage.mesh(self.roller, center * rot_z(spin));
            stage.mesh(self.cap, center * rot_z(spin));
        }
        stage.mesh(self.pulley, rot_z(spin));
    }
}

fn rubber() -> pf_scene::Material {
    materials::matte(0x2D2E31)
}

/// Cross-section of one rib standing on `y = 0`.
fn rib(b: &mut MeshBuilder) {
    let profile = Curve::polygon(&[
        (-0.024, -0.004, 0.0),
        (0.024, -0.004, 0.0),
        (0.015, RIB_HEIGHT, 0.005),
        (-0.015, RIB_HEIGHT, 0.005),
    ]);
    b.extrude(
        &profile.into(),
        Extrude::new(WIDTH - 0.02, 0.004).steps(1).front_only(),
    );
}

fn ribs(b: &mut MeshBuilder, length: f32) {
    b.material(rubber());
    let count = rib_count(length);
    let pitch = straight(length) / count as f32;
    for i in 0..count {
        b.place(
            at(i as f32 * pitch - straight(length) * 0.5, BELT, 0.0),
            rib,
        );
    }
}

fn roller(b: &mut MeshBuilder) {
    b.material(rubber());
    // The first one sits at the top, where the straight run takes over.
    b.around(ROLLER_RIBS, |b, _| {
        b.place(at(0.0, BELT, 0.0), rib);
    });
}

/// End of a roller's axle outside the frame, with holes that show it turning.
fn cap(b: &mut MeshBuilder) {
    b.material(materials::steel());
    let disc = Shape::new(Curve::circle(0.115, 32)).holes((0..5).map(|i| {
        Curve::circle(0.022, 12)
            .moved(0.072, 0.0)
            .rotated(TAU * i as f32 / 5.0)
    }));
    b.place(at(0.0, 0.0, 0.395), |b| {
        b.extrude(&disc, Extrude::new(0.03, 0.007).front_only())
    });
    b.material(materials::matte(0x111214));
    b.place(at(0.0, 0.0, 0.386), |b| {
        b.plate(&Curve::circle(0.10, 20).into())
    });
    b.material(materials::dark_steel());
    b.place(at(0.0, 0.0, 0.41), |b| b.hex_bolt(0.032));
}

fn body(b: &mut MeshBuilder, length: f32) {
    let run = straight(length);
    let half = run * 0.5;
    // Belt loop: a stadium with a hollow middle.
    let stadium = |r: f32| {
        let mut points = Vec::new();
        for (center, from) in [(half, -PI * 0.5), (-half, PI * 0.5)] {
            for i in 0..=14 {
                let a = from + PI * i as f32 / 14.0;
                points.push(glam::Vec2::new(center + r * a.cos(), r * a.sin()));
            }
        }
        Curve::through(&points, true)
    };
    let belt = Shape::new(stadium(BELT)).hole(stadium(BELT - 0.026));
    b.material(rubber());
    b.extrude(&belt, Extrude::new(WIDTH, 0.006).steps(1));
    // Rollers and the darkness between them.
    b.material(materials::steel());
    for side in [-1.0f32, 1.0] {
        b.place(at(side * half, 0.0, 0.0), |b| {
            b.cylinder(BELT - 0.027, WIDTH + 0.02, 0.012, 32)
        });
    }
    // Side frames.
    let height = 0.31;
    for front in [-1.0f32, 1.0] {
        let z = front * (WIDTH * 0.5 + 0.045);
        b.material(materials::enamel(0xE0A11C));
        let mut frame = Shape::new(Curve::rect(length - 0.24, height, 0.12));
        let bays = (run / 0.5).floor() as i32;
        if front > 0.0 {
            // Slots through which the belt drive can be seen.
            for i in 0..bays {
                let x = (i as f32 - (bays - 1) as f32 * 0.5) * run / bays as f32;
                if x.abs() > 0.24 {
                    frame = frame
                        .hole(Curve::rect(run / bays as f32 - 0.16, 0.12, 0.055).moved(x, 0.0));
                }
            }
        }
        b.place(at(0.0, 0.0, z), |b| {
            b.extrude(&frame, Extrude::new(0.05, 0.012))
        });
    }
    b.material(materials::dark_steel());
    b.light(0.35);
    b.rounded_box(Vec3::new(run, 0.42, WIDTH - 0.05), 0.01, 1);
    b.light(1.0);
    // Stiffening lips, bearing housings and bolts on the front.
    let front = WIDTH * 0.5 + 0.07;
    b.material(materials::enamel(0xE0A11C));
    for side in [-1.0f32, 1.0] {
        b.place(
            at(0.0, side * (height * 0.5 - 0.012), front) * along_x(),
            |b| {
                b.cylinder(0.014, run - 0.02, 0.01, 8);
            },
        );
    }
    b.material(materials::dark_steel());
    b.place(at(0.0, 0.0, front - 0.01), |b| {
        b.cylinder(0.12, 0.05, 0.01, 28)
    });
    for side in [-1.0f32, 1.0] {
        b.place(at(side * half, 0.0, front - 0.008), |b| {
            b.ring(0.135, 0.11, 0.03, 0.008, 28)
        });
    }
    b.material(materials::steel());
    b.place(at(0.0, 0.0, front + 0.012), |b| {
        b.around(4, |b, _| {
            b.place(rot_z(PI / 4.0) * at(0.095, 0.0, 0.0), |b| b.hex_bolt(0.013));
        });
    });
}
