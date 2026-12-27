//! Electromagnet: a copper coil between a yoke and two pole shoes that look down.

use super::common::{indicator, jack, voltage_sign};
use super::fire::flicker;
use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Path, Rng, along_y, at, rot_y, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec2, Vec3, Vec4};
use pf_core::shape::{MAGNET_HALF_WIDTH, MAGNET_POLE};
use pf_scene::{Material, Particle, ParticleKind, Shading, TextureId};
use std::f32::consts::PI;

const RED: u32 = 0xD0392B;
/// The coil: its middle, half height and radius.
const COIL: f32 = -0.055;
const COIL_HALF: f32 = 0.135;
const COIL_RADIUS: f32 = 0.335;
/// Half the gap between the pole shoes.
const GAP: f32 = 0.05;

pub struct Electromagnet {
    // What a finer model may replace.
    yoke: Mesh,
    coil: Mesh,
    shoes: Mesh,
    // What shows the state.
    glow: Mesh,
    field: Mesh,
    lamp: Mesh,
}

impl Electromagnet {
    pub fn build(library: &mut Library) -> Self {
        Self {
            yoke: library.mesh(yoke),
            coil: library.mesh(coil),
            shoes: library.mesh(shoes),
            glow: library.mesh(glow),
            field: library.mesh(field),
            lamp: library.mesh(|b| {
                b.place(at(0.3, 0.165, 0.285), |b| indicator(b, 0x5FC8FF, 0.03));
            }),
        }
    }
}

impl PartModel for Electromagnet {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power.clamp(0.0, 1.0);
        let time = stage.time();
        // It hums on its bracket: the coil more than the rest.
        let hum = 0.0016 * power * (time * 91.0).sin();
        stage.fixed(self.yoke);
        stage.mesh(self.coil, at(0.0, hum, 0.0));
        stage.mesh(self.shoes, at(0.0, -0.5 * hum, 0.0));
        stage.fixed(self.lamp).glow = power;
        if power < 0.01 {
            return;
        }
        let bright = power * flicker(time * 1.4, 7.0);
        stage.fixed(self.glow).glow = bright;
        // The lines of force breathe out from the gap.
        let swell = 0.92 + 0.08 * power + 0.025 * (time * 5.0).sin();
        let face = Mat4::from_translation(MAGNET_POLE.extend(0.0));
        let size = Mat4::from_scale(Vec3::new(1.0, swell, 1.0));
        stage.mesh(self.field, face * size).glow = 0.55 * bright;
        stage.light(
            MAGNET_POLE.extend(0.2) - Vec3::Y * 0.12,
            Vec3::new(0.12, 0.42, 0.9) * bright,
            1.1,
        );
        sparks(stage, power);
    }
}

/// Now and then something crackles in the gap between the shoes.
fn sparks(stage: &mut Stage, power: f32) {
    const LIFE: f32 = 0.22;
    let time = stage.time();
    for slot in 0..3 {
        let clock = time / LIFE + slot as f32 / 3.0;
        let (round, age) = (clock.floor(), clock.fract());
        let mut rng = Rng::new((round as i64 as u32).wrapping_mul(53) ^ slot);
        if rng.unit() > 0.4 * power {
            continue;
        }
        let from = Vec3::new(rng.jitter(GAP), MAGNET_POLE.y + 0.01, 0.31);
        let way = Vec3::new(rng.jitter(0.9), -rng.range(0.3, 0.9), rng.range(0.1, 0.5));
        let velocity = stage.direction(way);
        stage.particle(Particle {
            kind: ParticleKind::Spark,
            position: stage.point(from) + velocity * (age * LIFE),
            velocity,
            size: 0.014,
            rotation: 0.0,
            color: Vec4::new(1.4, 3.2, 5.0, 1.0 - age),
            seed: rng.unit(),
        });
    }
}

/// Mounting block, painted yoke and the core down to the shoes.
fn yoke(b: &mut MeshBuilder) {
    b.material(materials::cast_iron());
    b.place(at(0.0, 0.315, 0.0), |b| {
        b.rounded_box(Vec3::new(0.4, 0.12, 0.46), 0.016, 2)
    });
    b.material(materials::steel());
    for x in [-0.13f32, 0.13] {
        b.place(at(x, 0.32, 0.23), |b| b.hex_bolt(0.026));
    }
    // Arched housing over the coil, with a skirt at each side.
    b.material(materials::enamel(RED));
    let outline = Curve::polygon(&[
        (-0.4, 0.05, 0.024),
        (0.4, 0.05, 0.024),
        (0.4, 0.20, 0.07),
        (0.3, 0.26, 0.05),
        (-0.3, 0.26, 0.05),
        (-0.4, 0.20, 0.07),
    ]);
    b.extrude(&outline.into(), Extrude::new(0.57, 0.022).steps(3));
    for x in [-0.375f32, 0.375] {
        b.place(at(x, -0.07, 0.0), |b| {
            b.rounded_box(Vec3::new(0.05, 0.26, 0.4), 0.014, 2)
        });
    }
    b.material(materials::dark_steel());
    b.place(at(0.0, COIL, 0.0) * along_y(), |b| {
        b.cylinder(COIL_RADIUS - 0.05, 2.0 * COIL_HALF + 0.06, 0.0, 24)
    });
    // Terminal box in front of the coil.
    b.material(materials::enamel(0x2B2E34));
    b.place(at(0.0, 0.065, 0.32), |b| {
        b.rounded_box(Vec3::new(0.25, 0.21, 0.09), 0.018, 2)
    });
    b.place(at(0.0, 0.05, 0.365), |b| jack(b, false));
    b.place(at(-0.3, 0.145, 0.286), |b| voltage_sign(b, 0.055));
}

/// Windings between two flanges, around `y`.
fn coil(b: &mut MeshBuilder) {
    b.material(Material {
        roughness: 0.6,
        ..materials::copper()
    });
    const TURNS: usize = 9;
    let step = 2.0 * COIL_HALF / TURNS as f32;
    b.place(at(0.0, COIL, 0.0) * along_y(), |b| {
        let wire: Vec<_> = (0..=2 * TURNS)
            .map(|i| {
                let z = -COIL_HALF + 0.5 * step * i as f32;
                let r = COIL_RADIUS - if i % 2 == 0 { 0.5 * step } else { 0.0 };
                Vec2::new(r, z)
            })
            .collect();
        let mark = b.mark();
        for pair in wire.windows(3).step_by(2) {
            let [a, m, c] = [pair[0], pair[1], pair[2]];
            let bulge = 0.7 * (m.x - a.x);
            let round = [
                (a.x, a.y, 0.0),
                (a.x + bulge, a.y + 0.15 * step, 0.3 * step),
                (m.x + 0.002, m.y, 0.3 * step),
                (c.x + bulge, c.y - 0.15 * step, 0.3 * step),
                (c.x, c.y, 0.0),
            ];
            b.lathe(&Curve::with_quality(&round, false, 1), 40);
        }
        b.repaint(mark, |p, _, paint| {
            let r = Vec2::new(p.x, p.z).length();
            paint.light = 0.35 + 0.65 * smoothstep(COIL_RADIUS - 0.5 * step, COIL_RADIUS, r);
        });
        b.material(materials::matte(0x24262B));
        for z in [-COIL_HALF, COIL_HALF] {
            b.place(at(0.0, 0.0, z), |b| {
                b.cylinder(COIL_RADIUS + 0.016, 0.016, 0.004, 40)
            });
        }
    });
}

/// Two laminated blocks of iron with a gap in between.
fn shoes(b: &mut MeshBuilder) {
    let iron = Material {
        texture: TextureId::MetalBrushed,
        tint: materials::srgb(0xB9C0C9),
        ..materials::steel()
    };
    let half = MAGNET_HALF_WIDTH;
    let shoe = Curve::polygon(&[
        (GAP, MAGNET_POLE.y, 0.012),
        (half, MAGNET_POLE.y, 0.014),
        (half, -0.27, 0.03),
        (half - 0.11, -0.2, 0.03),
        (GAP + 0.03, -0.2, 0.01),
        (GAP, -0.25, 0.01),
    ]);
    for turn in [0.0, PI] {
        // Turned around the vertical axis: the other side.
        b.place(rot_y(turn), |b| {
            b.material(iron);
            for z in [-0.2f32, 0.0, 0.2] {
                b.place(at(0.0, 0.0, z), |b| {
                    b.extrude(&shoe.clone().into(), Extrude::new(0.19, 0.008).steps(1))
                });
            }
        });
    }
    // Bolts that hold the sheets together.
    b.material(materials::dark_steel());
    for x in [-0.39f32, -0.15, 0.15, 0.39] {
        b.place(at(x, -0.3, 0.295), |b| b.hex_bolt(0.02));
    }
    // Bridge that does not lead the field.
    b.material(materials::brass());
    b.place(at(0.0, -0.235, 0.0), |b| {
        b.rounded_box(Vec3::new(2.0 * GAP + 0.03, 0.05, 0.5), 0.01, 1)
    });
}

/// Lights up in the gap and along the edges of the shoes.
fn glow(b: &mut MeshBuilder) {
    b.material(Material {
        tint: materials::srgb(0x101820),
        ..materials::lamp(0x4FB4FF, 3.5)
    });
    b.place(at(0.0, -0.283, 0.0), |b| {
        b.rounded_box(Vec3::new(2.0 * GAP - 0.012, 0.03, 0.56), 0.008, 1)
    });
    for x in [-1.0f32, 1.0] {
        let middle = 0.5 * (GAP + MAGNET_HALF_WIDTH);
        b.place(at(x * middle, MAGNET_POLE.y + 0.014, 0.2965), |b| {
            b.plate(&Curve::rect(MAGNET_HALF_WIDTH - GAP - 0.05, 0.008, 0.0).into())
        });
    }
}

/// Lines of force from shoe to shoe, hanging from `y = 0`.
fn field(b: &mut MeshBuilder) {
    b.material(Material {
        shading: Shading::Glass,
        alpha: 0.0,
        emissive: [0.16, 0.55, 1.2],
        ..Material::default()
    });
    for (reach, depth) in [(0.16f32, 0.13f32), (0.29, 0.27), (0.42, 0.44)] {
        let line = Path::open((0..=16).map(|i| {
            let a = PI * i as f32 / 16.0;
            // Lines leave the iron upright.
            Vec3::new(-reach * a.cos(), -depth * a.sin().max(0.0).powf(0.8), 0.12)
        }));
        let mark = b.mark();
        b.tube(&line, 0.007, 5);
        b.repaint(mark, |p, _, paint| {
            paint.tint = Vec3::splat(smoothstep(-0.5, -0.05, p.y).max(0.12));
        });
    }
}
