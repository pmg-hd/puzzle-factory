//! Dripping candle in a brass chamberstick.

use super::fire::{flame, flicker};
use super::{PartModel, Stage};
use crate::kit::{Curve, MeshBuilder, Path, Rng, along_y, at, rot_y, smoothstep};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Vec3, Vec4};
use pf_core::shape::{CANDLE_WICK, FLAME_HEIGHT};
use pf_scene::{Material, Particle, ParticleKind};
use std::f32::consts::TAU;

const WAX: f32 = 0.112;
/// Rim of the wax around the pool.
const TOP: f32 = 0.118;

pub struct Candle {
    body: Mesh,
    ember: Mesh,
}

impl Candle {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(|b| {
                stick(b);
                wax(b);
            }),
            ember: library.mesh(|b| {
                b.material(materials::lamp(0xFF7A26, 5.0));
                b.sphere(0.012, 3);
            }),
        }
    }
}

impl PartModel for Candle {
    fn emit(&self, stage: &mut Stage) {
        stage.fixed(self.body);
        let wick = CANDLE_WICK.extend(0.0);
        stage.mesh(self.ember, at(wick.x, wick.y - 0.006, 0.0)).glow = 1.0;
        let seed = (stage.view.id.0 as f32 * 0.37).fract();
        let bright = flicker(stage.time(), seed * 40.0);
        // Flames rise whichever way the candle leans.
        let height = FLAME_HEIGHT * (0.97 + 0.06 * bright);
        let foot = wick - Vec3::Y * 0.035;
        flame(
            stage,
            foot,
            Vec3::Y,
            height,
            Vec4::new(1.5, 1.5, 1.5, 1.0),
            seed,
        );
        let position = stage.point(wick + Vec3::new(0.0, 0.10, 0.02));
        stage.particle(Particle {
            kind: ParticleKind::Glow,
            position,
            velocity: Vec3::ZERO,
            size: 0.85 * bright,
            rotation: 0.0,
            color: Vec4::new(0.55, 0.25, 0.07, 0.55),
            seed,
        });
        stage.light(
            wick + Vec3::new(0.0, 0.13, 0.12),
            Vec3::new(1.9, 1.0, 0.36) * bright,
            2.4,
        );
    }
}

fn stick(b: &mut MeshBuilder) {
    b.material(materials::brass());
    // Saucer with a rolled rim, a foot ring and the socket of the candle.
    b.place(along_y(), |b| {
        let mark = b.mark();
        b.lathe(
            &Curve::with_quality(
                &[
                    (0.0, -0.443, 0.0),
                    (0.115, -0.443, 0.004),
                    (0.125, -0.432, 0.01),
                    (0.185, -0.375, 0.05),
                    (0.196, -0.352, 0.006),
                    (0.184, -0.350, 0.006),
                    (0.150, -0.402, 0.05),
                    (0.127, -0.408, 0.01),
                    (0.124, -0.33, 0.012),
                    (0.132, -0.319, 0.008),
                    (0.126, -0.308, 0.006),
                    (0.09, -0.312, 0.0),
                ],
                false,
                3,
            ),
            40,
        );
        b.repaint(mark, |p, n, paint| {
            let r = Vec3::new(p.x, 0.0, p.z).length();
            if n.y > 0.2 && p.y < -0.38 {
                paint.light = 0.55 + 0.45 * smoothstep(0.13, 0.17, r);
            }
        });
        b.place(at(0.0, 0.0, -0.443), |b| b.torus(0.12, 0.007, 36, 8));
    });
    // Finger loop towards the viewer, with a thumb rest.
    let ring = Path::closed((0..20).map(|i| {
        let (s, c) = (TAU * i as f32 / 20.0).sin_cos();
        Vec3::new(0.0, -0.375 + 0.040 * s, 0.232 + 0.040 * c)
    }));
    b.place(rot_y(0.55), |b| {
        b.sweep(&Curve::ellipse(0.013, 0.007, 10), &ring, Default::default());
    });
}

fn wax(b: &mut MeshBuilder) {
    let wax = Material {
        tint: materials::srgb(0xF6EAD0),
        roughness: 0.75,
        clearcoat: 0.55,
        // Some of the light of the flame comes out again.
        ..Material::default()
    };
    b.material(wax);
    let mark = b.mark();
    b.place(along_y(), |b| {
        b.lathe(
            &Curve::with_quality(
                &[
                    (WAX, -0.33, 0.0),
                    (WAX, -0.10, 0.4),
                    (WAX * 0.985, TOP, 0.014),
                    (0.085, TOP - 0.004, 0.012),
                    (0.055, TOP - 0.028, 0.03),
                    (0.0, TOP - 0.030, 0.0),
                ],
                false,
                4,
            ),
            36,
        );
    });
    // Runs of molten wax that froze on their way down.
    let mut rng = Rng::new(11);
    for i in 0..9 {
        let angle = TAU * i as f32 / 9.0 + rng.jitter(0.2);
        let length = [0.24, 0.10, 0.17, 0.30, 0.08, 0.20, 0.13, 0.27, 0.11][i];
        let width = rng.range(0.014, 0.020);
        b.place(rot_y(angle), |b| {
            let r = WAX - 0.004;
            let points = [
                Vec3::new(0.0, TOP - 0.008, r - 0.02),
                Vec3::new(0.0, TOP - 0.006, r - 0.002),
                Vec3::new(0.0, TOP - 0.03, r),
                Vec3::new(0.0, TOP - length, r + 0.002),
            ];
            b.tube(&Path::smooth(&points, false, 4), width * 0.78, 8);
            b.place(at(0.0, TOP - length, r + 0.003), |b| {
                b.sphere(width * 0.92, 4)
            });
        });
    }
    // A blob that reached the saucer.
    b.place(
        at(0.06, -0.395, 0.135) * glam::Mat4::from_scale(Vec3::new(1.5, 0.5, 1.0)),
        |b| b.sphere(0.026, 4),
    );
    b.repaint(mark, |p, n, paint| {
        // Warm and translucent towards the flame, cooler below.
        let heat = smoothstep(-0.15, TOP, p.y);
        paint.tint = Vec3::new(1.0, 0.93, 0.82).lerp(Vec3::new(1.0, 0.97, 0.90), heat);
        paint.light = 0.75 + 0.25 * heat;
        if n.y > 0.5 && p.y > 0.05 {
            paint.tint = Vec3::new(1.0, 0.90, 0.70);
        }
    });
    b.material(materials::matte(0x1D1814));
    let wick = [
        Vec3::new(0.0, TOP - 0.035, 0.0),
        Vec3::new(0.002, TOP + 0.03, 0.0),
        Vec3::new(CANDLE_WICK.x, CANDLE_WICK.y, 0.0),
    ];
    b.tube(&Path::smooth(&wick, false, 4), 0.0085, 8);
}
