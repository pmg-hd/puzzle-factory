//! Wall outlet, paddle switch and push button.

use super::common::{indicator, jack, voltage_sign};
use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Shape, along_y, at, rot_z, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3};
use pf_core::PartKind;
use pf_scene::Material;

// --- Outlet ----------------------------------------------------------------

pub struct Outlet {
    body: Mesh,
    lamp: Mesh,
}

impl Outlet {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(outlet),
            lamp: library.mesh(|b| {
                b.place(at(0.17, -0.265, 0.292), |b| indicator(b, 0x35E06A, 0.022));
            }),
        }
    }
}

impl PartModel for Outlet {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.body);
        // An outlet is always live.
        stage.fixed(self.lamp).glow = 1.0;
        stage.light(
            Vec3::new(0.17, -0.265, 0.42),
            Vec3::new(0.012, 0.10, 0.03),
            0.45,
        );
    }
}

fn outlet(b: &mut MeshBuilder) {
    // Cast junction box.
    b.material(materials::enamel(0x8C949B));
    b.place(at(0.0, 0.0, -0.03), |b| {
        let shape = Curve::rect(0.6, 0.8, 0.07);
        b.extrude(&shape.into(), Extrude::new(0.50, 0.03).steps(3));
    });
    // Conduit entries above and below, shortened to the bounding box.
    b.place(at(0.0, 0.0, -0.05) * along_y(), |b| {
        b.cylinder(0.10, 0.80, 0.012, 24)
    });
    // Moulded cover plate.
    b.material(materials::lacquer(0xF2EDE0));
    let plate = Shape::new(Curve::rect(0.52, 0.72, 0.06)).hole(Curve::circle(0.170, 40));
    b.place(at(0.0, 0.0, 0.262), |b| {
        b.extrude(&plate, Extrude::new(0.06, 0.022).steps(3).front_only())
    });
    // Receptacle: a dished insert with slots and an earth pin hole.
    let mark = b.mark();
    b.lathe(
        &Curve::with_quality(
            &[
                (0.176, 0.24, 0.0),
                (0.176, 0.286, 0.0),
                (0.158, 0.286, 0.006),
                (0.146, 0.236, 0.012),
                (0.0, 0.236, 0.0),
            ],
            false,
            3,
        ),
        40,
    );
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.72 + 0.28 * smoothstep(0.236, 0.286, p.z);
    });
    b.material(materials::matte(0x101012));
    b.light(0.15);
    for x in [-0.055f32, 0.055] {
        b.place(at(x, 0.022, 0.2375), |b| {
            b.plate(&Curve::rect(0.022, 0.075, 0.004).into())
        });
    }
    b.place(at(0.0, -0.068, 0.2375), |b| {
        b.plate(&Curve::circle(0.02, 14).into())
    });
    b.light(1.0);
    // Brass contacts deep in the slots.
    b.material(materials::brass());
    for x in [-0.055f32, 0.055] {
        b.place(at(x + 0.006, 0.022, 0.2382), |b| {
            b.plate(&Curve::rect(0.005, 0.06, 0.0).into())
        });
    }
    b.material(materials::steel());
    for y in [-0.30f32, 0.30] {
        b.place(at(0.0, y, 0.290), |b| b.screw(0.026));
    }
    b.place(at(-0.17, -0.27, 0.291), |b| voltage_sign(b, 0.058));
}

// --- Switch ----------------------------------------------------------------

pub struct Switch {
    body: Mesh,
    lamp: Mesh,
    lever: Mesh,
}

/// Lever axle in the local frame and the angle it leans to either side.
const LEVER: Vec3 = Vec3::new(0.0, 0.10, 0.0);
const THROW: f32 = 0.42;

impl Switch {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(switch),
            lamp: library.mesh(|b| {
                b.place(at(0.27, -0.07, 0.262), |b| indicator(b, 0x35E06A, 0.036));
            }),
            lever: library.mesh(lever),
        }
    }
}

impl PartModel for Switch {
    fn emit(&self, stage: &mut Stage) {
        let on = stage.view.pose.clamp(0.0, 1.0);
        stage.fixed(self.body);
        stage.fixed(self.lamp).glow = on;
        // Off leans back to the left, on leans forward to the right.
        let lean = THROW * (1.0 - 2.0 * on);
        stage.mesh(self.lever, Mat4::from_translation(LEVER) * rot_z(lean));
        stage.light(
            Vec3::new(0.27, -0.07, 0.4),
            Vec3::new(0.06, 0.55, 0.16) * on,
            0.8,
        );
    }
}

fn switch(b: &mut MeshBuilder) {
    let top = 0.12;
    let height = top + 0.5;
    b.material(materials::enamel(0x3E6B8C));
    b.place(at(0.0, top - height * 0.5, 0.0), |b| {
        b.extrude(
            &Curve::rect(0.8, height, 0.06).into(),
            Extrude::new(0.44, 0.028).steps(3),
        );
    });
    // Brushed fascia.
    b.material(materials::steel());
    b.place(at(0.0, top - height * 0.5, 0.228), |b| {
        let plate = Curve::rect(0.70, height - 0.10, 0.04);
        b.extrude(
            &plate.into(),
            Extrude::new(0.022, 0.006).steps(2).front_only(),
        );
    });
    let face = 0.238;
    for (x, y) in [
        (-0.315f32, -0.415f32),
        (0.315, -0.415),
        (0.315, 0.035),
        (-0.315, 0.035),
    ] {
        b.place(at(x, y, face) * rot_z(x * 7.0 + y), |b| b.screw(0.020));
    }
    // Slotted hood the lever moves in.
    b.material(materials::matte(0x1C1D20));
    b.place(at(0.0, top + 0.002, 0.0), |b| {
        b.rounded_box(Vec3::new(0.40, 0.03, 0.26), 0.012, 2)
    });
    // Engraved position marks: a ring for off, a bar for on.
    b.material(materials::matte(0x202124));
    b.place(at(-0.14, -0.07, face + 0.0005), |b| {
        b.plate(&Shape::new(Curve::circle(0.045, 24)).hole(Curve::circle(0.031, 20)));
    });
    b.place(at(0.12, -0.07, face + 0.0005), |b| {
        b.plate(&Curve::rect(0.016, 0.09, 0.006).into())
    });
    for (index, live) in [(0, false), (1, true)] {
        let socket = PartKind::Switch.def().sockets[index].pos;
        b.place(at(socket.x, socket.y, face), |b| jack(b, live));
    }
    b.place(at(-0.2, -0.335, face), |b| voltage_sign(b, 0.075));
}

fn lever(b: &mut MeshBuilder) {
    // Steel arm from a round axle to a rounded, dipped paddle.
    b.material(materials::steel());
    b.cylinder(0.05, 0.22, 0.01, 24);
    b.place(at(0.0, 0.10, 0.0), |b| {
        b.rounded_box(Vec3::new(0.05, 0.20, 0.09), 0.012, 2)
    });
    b.material(materials::lacquer(0xC8231C));
    let paddle = Curve::polygon(&[
        (-0.042, 0.10, 0.03),
        (0.042, 0.10, 0.03),
        (0.062, 0.33, 0.05),
        (0.0, 0.405, 0.06),
        (-0.062, 0.33, 0.05),
    ]);
    let mark = b.mark();
    b.extrude(&paddle.into(), Extrude::new(0.24, 0.028).steps(4));
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.6 + 0.4 * smoothstep(0.10, 0.17, p.y)
    });
}

// --- Button ----------------------------------------------------------------

pub struct Button {
    body: Mesh,
    cap: Mesh,
}

const TRAVEL: f32 = 0.085;

impl Button {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(button),
            cap: library.mesh(button_cap),
        }
    }
}

impl PartModel for Button {
    fn emit(&self, stage: &mut Stage) {
        let pressed = stage.view.pose.clamp(0.0, 1.0);
        stage.fixed(self.body);
        stage.mesh(self.cap, at(0.0, -TRAVEL * pressed, 0.0)).glow = pressed;
        stage.light(
            Vec3::new(0.0, 0.2, 0.35),
            Vec3::new(1.3, 0.12, 0.08) * pressed,
            1.0,
        );
    }
}

fn button(b: &mut MeshBuilder) {
    b.material(materials::enamel(0xE9B21A));
    b.place(at(0.0, -0.085, 0.0), |b| {
        b.rounded_box(Vec3::new(0.9, 0.23, 0.78), 0.035, 3)
    });
    // Hazard stripes around the upper edge of the front.
    b.material(materials::matte(0x1B1B1D));
    let front = 0.3905;
    for i in 0..5 {
        let x = (i as f32 - 2.0) * 0.085;
        b.place(at(x, -0.12, front), |b| {
            let stripe = Curve::polygon(&[
                (-0.035, -0.045, 0.0),
                (0.005, -0.045, 0.0),
                (0.045, 0.045, 0.0),
                (0.005, 0.045, 0.0),
            ]);
            b.plate(&stripe.into());
        });
    }
    // Steel collar guiding the cap.
    b.material(materials::steel());
    b.place(at(0.0, 0.03, 0.0) * along_y(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.385, -0.02, 0.0),
                    (0.385, 0.018, 0.012),
                    (0.348, 0.018, 0.008),
                    (0.348, -0.05, 0.0),
                ],
                false,
                3,
            ),
            48,
        );
    });
    b.material(materials::matte(0x111112));
    b.light(0.3);
    b.place(at(0.0, 0.032, 0.0) * along_y(), |b| {
        b.plate(&Curve::circle(0.35, 32).into())
    });
    b.light(1.0);
    b.material(materials::steel());
    for x in [-0.39f32, 0.39] {
        for z in [-0.33f32, 0.33] {
            b.place(at(x, 0.028, z) * along_y(), |b| b.screw(0.02));
        }
    }
    for (index, live) in [(0, false), (1, true)] {
        let socket = PartKind::Button.def().sockets[index].pos;
        b.place(at(socket.x, socket.y + 0.028, front - 0.002), |b| {
            jack(b, live)
        });
    }
}

fn button_cap(b: &mut MeshBuilder) {
    // Mushroom cap, lit from inside while pressed.
    b.material(Material {
        emissive: materials::srgb(0xFF2A1A).map(|c| c * 1.6),
        ..materials::lacquer(0xD01712)
    });
    let profile = Curve::with_quality(
        &[
            (0.338, -0.09, 0.0),
            (0.338, 0.085, 0.03),
            (0.288, 0.178, 0.06),
            (0.15, 0.198, 0.6),
            (0.0, 0.2, 0.0),
        ],
        false,
        5,
    );
    let mark = b.mark();
    b.place(along_y(), |b| b.lathe(&profile, 48));
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.55 + 0.45 * smoothstep(0.03, 0.08, p.y)
    });
}
