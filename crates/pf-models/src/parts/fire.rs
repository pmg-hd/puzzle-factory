//! Fuses, flames and sparks shared by everything that burns.

use super::Stage;
use crate::kit::{Curve, Path, Rng, SweepOptions, noise};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec3, Vec4};
use pf_scene::{Particle, ParticleKind};
use std::f32::consts::TAU;

/// Lengths a fuse is cut to while it burns down.
const CUTS: usize = 14;
const CORD: f32 = 0.0165;

/// Cord that gets shorter as it burns.
pub struct Fuse {
    line: Vec<Vec3>,
    /// From whole to nearly gone.
    cords: Vec<Mesh>,
    ember: Mesh,
}

impl Fuse {
    /// Runs through the given points from the charge to the free tip.
    pub fn build(library: &mut Library, through: &[Vec3]) -> Self {
        let steps = 36usize.div_ceil(through.len() - 1);
        let line = Path::smooth(through, false, steps).points;
        let cords = (0..CUTS)
            .map(|cut| {
                let left = 1.0 - cut as f32 / CUTS as f32;
                let count = ((line.len() - 1) as f32 * left).ceil() as usize + 1;
                let mut points = line[..count].to_vec();
                *points.last_mut().expect("there are two points at least") = along(&line, left);
                library.mesh(|b| {
                    // Three twisted strands that show as lobes.
                    let lobes = Curve::through(
                        &std::array::from_fn::<_, 12, _>(|i| {
                            let a = TAU * i as f32 / 12.0;
                            glam::Vec2::from_angle(a) * CORD * (0.88 + 0.16 * (3.0 * a).cos())
                        }),
                        true,
                    );
                    b.material(materials::rope(0xD9CDA6));
                    b.sweep(
                        &lobes,
                        &Path::open(points.iter().copied()),
                        SweepOptions {
                            twist: 26.0 * left,
                            caps: true,
                        },
                    );
                })
            })
            .collect();
        let ember = library.mesh(|b| {
            b.material(pf_scene::Material {
                tint: materials::srgb(0x1C1714),
                ..materials::lamp(0xFF6A1C, 7.0)
            });
            b.sphere(CORD * 1.15, 4);
        });
        Self { line, cords, ember }
    }

    /// Draws what is left of the fuse and its sparks. Follows `view.pose`.
    pub fn emit(&self, stage: &mut Stage) {
        let burnt = stage.view.pose.clamp(0.0, 1.0);
        if burnt >= 1.0 {
            return;
        }
        let cut = (burnt * CUTS as f32) as usize;
        stage.fixed(self.cords[cut.min(CUTS - 1)]);
        let tip = along(&self.line, 1.0 - burnt);
        let burning = stage.view.burning;
        if burning || burnt > 0.0 {
            stage.mesh(self.ember, Mat4::from_translation(tip)).glow = f32::from(burning);
        }
        if burning {
            sparkle(stage, tip);
        }
    }
}

/// Point at a share of the length of a line, assuming even spacing.
fn along(line: &[Vec3], share: f32) -> Vec3 {
    let t = share.clamp(0.0, 1.0) * (line.len() - 1) as f32;
    let i = (t as usize).min(line.len() - 2);
    line[i].lerp(line[i + 1], t - i as f32)
}

/// Unsteady brightness around 1, different for every `seed`.
pub fn flicker(time: f32, seed: f32) -> f32 {
    1.0 + 0.16 * noise(Vec3::new(time * 9.0, seed, 0.5)) + 0.07 * (time * 31.0 + seed).sin()
}

/// Spitting fuse tip.
fn sparkle(stage: &mut Stage, tip: Vec3) {
    const SPARKS: usize = 12;
    const LIFE: f32 = 0.32;
    let time = stage.time();
    let origin = stage.point(tip);
    for i in 0..SPARKS {
        // Every slot restarts with a new direction once its spark has died.
        let clock = time / LIFE + i as f32 / SPARKS as f32;
        let (round, age) = (clock.floor(), clock.fract() * LIFE);
        let mut rng = Rng::new((round as i64 as u32).wrapping_mul(31) ^ i as u32);
        let a = rng.range(0.0, TAU);
        let speed = rng.range(0.5, 1.5);
        let start = Vec3::new(a.cos() * speed, a.sin() * speed + 0.5, rng.jitter(0.6));
        let fall = Vec3::NEG_Y * 5.0;
        let fade = 1.0 - age / LIFE;
        stage.particle(Particle {
            kind: ParticleKind::Spark,
            position: origin + start * age + fall * (0.5 * age * age),
            velocity: start + fall * age,
            size: 0.018,
            rotation: 0.0,
            color: Vec4::new(5.0, 2.6, 0.9, fade),
            seed: rng.unit(),
        });
    }
    let bright = flicker(time * 2.0, 3.0);
    stage.particle(Particle {
        kind: ParticleKind::Glow,
        position: origin + Vec3::Z * 0.03,
        velocity: Vec3::ZERO,
        size: 0.26 * bright,
        rotation: 0.0,
        color: Vec4::new(2.6, 1.3, 0.4, 0.8),
        seed: 0.5,
    });
    stage.light(
        tip + Vec3::new(0.0, 0.05, 0.15),
        Vec3::new(1.5, 0.75, 0.22) * bright,
        1.3,
    );
}

/// A flame tongue of a given height that starts at a local point and burns
/// along a world direction.
pub fn flame(stage: &mut Stage, foot: Vec3, direction: Vec3, height: f32, color: Vec4, seed: f32) {
    // The renderer draws flames 1.8 times as tall as wide.
    let size = height / 1.8;
    let position = stage.point(foot) + direction * (height * 0.47);
    stage.particle(Particle {
        kind: ParticleKind::Fire,
        position,
        velocity: Vec3::ZERO,
        size,
        rotation: (-direction.x).atan2(direction.y),
        color,
        seed,
    });
}
