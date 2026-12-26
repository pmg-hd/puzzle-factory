//! Heavy metal flashlight.

use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, along_x, along_y, at, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Vec2, Vec3, Vec4};
use pf_core::shape::FLASHLIGHT_LENS;
use pf_scene::{Material, Particle, ParticleKind};
use std::f32::consts::TAU;

const GRIP: f32 = 0.158;

pub struct Flashlight {
    body: Mesh,
    /// Reflector and bulb behind the lens.
    source: Mesh,
    glass: Mesh,
}

impl Flashlight {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(|b| {
                b.place(along_x(), body);
                switch(b);
            }),
            source: library.mesh(|b| {
                b.place(along_x(), source);
            }),
            glass: library.mesh(|b| {
                b.material(materials::glass(0xDDEEFF, 0.22));
                b.place(along_x() * at(0.0, 0.0, 0.585), |b| {
                    b.dome(0.205, 0.022, 4, 36)
                });
            }),
        }
    }
}

impl PartModel for Flashlight {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power.clamp(0.0, 1.0);
        stage.fixed(self.body);
        stage.fixed(self.source).glow = power;
        stage.fixed(self.glass);
        if power <= 0.0 {
            return;
        }
        let lens = FLASHLIGHT_LENS.extend(0.0);
        stage.light(
            lens + Vec3::new(0.22, 0.0, 0.1),
            Vec3::new(2.4, 2.2, 1.8) * power,
            2.0,
        );
        let position = stage.point(lens + Vec3::X * 0.04);
        stage.particle(Particle {
            kind: ParticleKind::Glow,
            position,
            velocity: Vec3::ZERO,
            size: 0.95,
            rotation: 0.0,
            color: Vec4::new(1.3, 1.15, 0.9, 0.7 * power),
            seed: 0.0,
        });
    }
}

/// The aluminium body along `z`.
fn body(b: &mut MeshBuilder) {
    let shell = Material {
        roughness: 0.75,
        ..materials::enamel(0x1E5FA8)
    };
    let bright = Material {
        roughness: 0.55,
        ..materials::steel()
    };
    // Tail cap with a lanyard groove.
    b.material(bright);
    b.lathe(
        &Curve::with_quality(
            &[
                (0.0, -0.598, 0.0),
                (0.115, -0.598, 0.02),
                (0.150, -0.575, 0.02),
                (0.150, -0.535, 0.006),
                (0.132, -0.530, 0.004),
                (0.132, -0.512, 0.004),
                (0.164, -0.506, 0.006),
                (0.164, -0.462, 0.006),
                (0.14, -0.458, 0.0),
            ],
            false,
            3,
        ),
        36,
    );
    // Tube, collar and flared head.
    b.material(shell);
    b.lathe(
        &Curve::with_quality(
            &[
                (GRIP, -0.460, 0.0),
                (GRIP, 0.215, 0.0),
                (0.170, 0.225, 0.004),
                (0.170, 0.300, 0.03),
                (0.238, 0.420, 0.04),
                (0.238, 0.500, 0.004),
                (0.20, 0.502, 0.0),
            ],
            false,
            4,
        ),
        44,
    );
    knurling(b);
    // Cooling fins on the head.
    b.material(bright);
    for z in [0.238f32, 0.262, 0.286] {
        b.place(at(0.0, 0.0, z), |b| b.torus(0.170, 0.0075, 40, 6));
    }
    // Bezel with crenellations that let light out sideways.
    b.place(at(0.0, 0.0, 0.525), |b| {
        b.ring(0.248, 0.200, 0.05, 0.008, 44)
    });
    b.around(10, |b, _| {
        let tooth = Curve::polygon(&[
            (0.2055, -0.034, 0.005),
            (0.2465, -0.037, 0.005),
            (0.2475, 0.0, 0.10),
            (0.2465, 0.037, 0.005),
            (0.2055, 0.034, 0.005),
        ]);
        b.place(at(0.0, 0.0, 0.572), |b| {
            b.extrude(&tooth.into(), Extrude::new(0.054, 0.005).steps(1));
        });
    });
}

/// Diamond pattern cut into the grip: raised pyramids in staggered rows.
fn knurling(b: &mut MeshBuilder) {
    b.material(materials::dark_steel());
    let (from, to) = (-0.425f32, 0.045f32);
    for z in [from - 0.012, to + 0.012] {
        b.place(at(0.0, 0.0, z), |b| b.torus(GRIP + 0.001, 0.0095, 40, 6));
    }
    let (rows, around) = (18, 30);
    let step = (to - from) / rows as f32;
    b.lathe(
        &Curve::open(&[(GRIP + 0.002, from, 0.0), (GRIP + 0.002, to, 0.0)]),
        40,
    );
    for row in 0..rows {
        let z = from + step * (row as f32 + 0.5);
        for column in 0..around {
            let a = TAU * (column as f32 + 0.5 * (row % 2) as f32) / around as f32;
            let half = TAU / around as f32 * 0.46;
            let on = |a: f32, z: f32, r: f32| {
                let p = Vec2::from_angle(a) * r;
                Vec3::new(p.x, p.y, z)
            };
            let peak = on(a, z, GRIP + 0.0115);
            let corners = [
                on(a - half, z, GRIP + 0.001),
                on(a, z - step * 0.92, GRIP + 0.001),
                on(a + half, z, GRIP + 0.001),
                on(a, z + step * 0.92, GRIP + 0.001),
            ];
            for k in 0..4 {
                let (c, d) = (corners[k], corners[(k + 1) % 4]);
                let outward = on(a, 0.0, 1.0);
                let mut normal = (c - peak).cross(d - peak).normalize();
                if normal.dot(outward) < 0.0 {
                    normal = -normal;
                }
                let uv = Vec2::new(a * GRIP, z);
                let i = b.vertex(peak, normal, uv);
                let j = b.vertex(c, normal, uv + Vec2::new(0.01, 0.0));
                let l = b.vertex(d, normal, uv + Vec2::new(0.0, 0.01));
                b.triangle(i, j, l);
            }
        }
    }
}

/// Slide switch on top, turned to the viewer.
fn switch(b: &mut MeshBuilder) {
    let tilt = crate::kit::rot_x(0.85);
    b.place(tilt * at(0.135, GRIP - 0.004, 0.0) * along_y(), |b| {
        b.material(materials::steel());
        b.extrude(
            &Curve::rect(0.15, 0.062, 0.03).into(),
            Extrude::new(0.022, 0.006).front_only(),
        );
        b.material(materials::lacquer(0xE4401F));
        b.place(at(0.018, 0.0, 0.018), |b| {
            b.rounded_box(Vec3::new(0.07, 0.040, 0.03), 0.010, 2)
        });
    });
}

fn source(b: &mut MeshBuilder) {
    b.material(Material {
        emissive: materials::srgb(0xFFE9C0).map(|c| c * 3.5),
        ..materials::chrome()
    });
    let mark = b.mark();
    b.lathe(
        &Curve::with_quality(
            &[(0.045, 0.44, 0.0), (0.13, 0.475, 0.08), (0.198, 0.572, 0.0)],
            false,
            6,
        )
        .reversed(),
        36,
    );
    b.repaint(mark, |p, _, paint| {
        paint.light = 0.5 + 0.5 * smoothstep(0.44, 0.56, p.x.max(p.z));
    });
    b.material(materials::lamp(0xFFF1D2, 12.0));
    b.place(at(0.0, 0.0, 0.47), |b| b.capsule(0.045, 0.13, 4, 18));
}
