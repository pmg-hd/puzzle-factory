//! Mirror: an oval glass in a brass frame that swivels in a fork on the wall.

use super::{PartModel, Stage};
use crate::kit::{
    Curve, MeshBuilder, Path, SweepOptions, along_x, along_y, at, rot_x, rot_y, rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec2, Vec3, Vec4};
use pf_core::shape::MIRROR_ANGLE;
use pf_scene::{Material, Particle, ParticleKind, Shading, TextureId};
use std::f32::consts::{PI, TAU};

/// Light arrives in the machine plane, so the glass is seen edge-on. It is turned
/// around its long axis towards the viewer as far as that stays believable;
/// otherwise nobody would recognise it.
const TILT: f32 = 0.62;
/// Half axes of the glass, and of the middle line of its frame.
const GLASS: Vec2 = Vec2::new(0.443, 0.205);
const FRAME: Vec2 = Vec2::new(0.452, 0.214);
/// Distance of the fork's tips from the middle.
const TIP: f32 = 0.492;

pub struct Mirror {
    stand: Mesh,
    /// The glass in its frame, lying in the plane of `x` and `z` around its joint.
    plate: Mesh,
    glint: Mesh,
}

impl Mirror {
    pub fn build(library: &mut Library) -> Self {
        Self {
            stand: library.mesh(stand),
            plate: library.mesh(|b| {
                frame(b);
                b.material(silver());
                b.place(disc(), |b| {
                    both_sides(b, |b| {
                        // Slightly domed, so that it shows more than one spot of the
                        // room, with a bevelled edge.
                        b.place(at(0.0, 0.0, 0.013), |b| b.dome(0.88, 0.022, 5, 48));
                        b.lathe(&Curve::open(&[(1.0, 0.004, 0.0), (0.88, 0.013, 0.0)]), 48);
                    });
                });
            }),
            glint: library.mesh(|b| {
                b.material(Material {
                    shading: Shading::Glass,
                    alpha: 0.0,
                    emissive: [1.0, 0.86, 0.6],
                    ..Material::default()
                });
                b.place(disc(), |b| {
                    both_sides(b, |b| {
                        b.place(at(0.0, 0.0, 0.0155), |b| b.dome(0.88, 0.022, 5, 28));
                    });
                });
                b.repaint(0, |p, _, paint| {
                    let r = Vec2::new(p.x, p.z) / GLASS;
                    paint.tint = Vec3::splat(smoothstep(0.62, 0.0, r.length()));
                });
            }),
        }
    }
}

/// How far the glass is turned in the fork when the part is turned by `angle`: the
/// side that looks up is the one to see, because it shows the windows and not the
/// dark floor.
fn tilt(angle: f32) -> f32 {
    let up = (angle + MIRROR_ANGLE.to_radians()).cos();
    if up > -1e-3 { TILT } else { -TILT }
}

impl PartModel for Mirror {
    fn emit(&self, stage: &mut Stage) {
        let along = rot_z(MIRROR_ANGLE.to_radians());
        let plate = along * rot_x(tilt(stage.view.angle));
        stage.mesh(self.stand, along);
        stage.mesh(self.plate, plate);
        let light = stage.view.power.clamp(0.0, 1.0);
        if light < 0.01 {
            return;
        }
        // A soft glint where the beam turns.
        let shimmer = 1.0 + 0.05 * (stage.time() * 2.3).sin();
        stage.mesh(self.glint, plate).glow = 0.9 * light * shimmer;
        for (size, color) in [
            (0.42, Vec4::new(1.0, 0.82, 0.5, 0.30)),
            (0.15, Vec4::new(2.6, 2.3, 1.7, 0.75)),
        ] {
            stage.particle(Particle {
                kind: ParticleKind::Glow,
                position: stage.point(Vec3::Z * 0.17),
                velocity: Vec3::ZERO,
                size: size * shimmer,
                rotation: 0.0,
                color: color * Vec4::new(1.0, 1.0, 1.0, light),
                seed: 0.5,
            });
        }
    }
}

/// Unlike chrome it is perfectly even. A trace of white keeps it from looking like
/// slate in a dark room.
fn silver() -> Material {
    Material {
        texture: TextureId::Smooth,
        tint: materials::srgb(0xF4F8FB),
        metallic: 0.8,
        roughness: 0.1,
        normal_strength: 0.0,
        ..Material::default()
    }
}

/// Frame in which the glass is a disc of radius 1 around `z`, on which heights stay
/// in metres.
fn disc() -> Mat4 {
    along_y() * Mat4::from_scale(Vec3::new(GLASS.x, GLASS.y, 1.0))
}

fn both_sides(b: &mut MeshBuilder, side: impl Fn(&mut MeshBuilder)) {
    side(b);
    b.place(rot_x(PI), side);
}

fn gold() -> Material {
    Material {
        texture: TextureId::Smooth,
        roughness: 0.5,
        ..materials::brass()
    }
}

/// Oval frame around the glass, whose long axis is `x` and which faces `y`.
fn frame(b: &mut MeshBuilder) {
    b.material(gold());
    let oval = |scale: Vec2| {
        Path::closed((0..52).map(|i| {
            let p = Vec2::from_angle(TAU * i as f32 / 52.0) * scale;
            Vec3::new(p.x, 0.0, p.y)
        }))
    };
    // A bead on each side of a flat band.
    let profile = Curve::with_quality(
        &[
            (-0.017, -0.022, 0.008),
            (0.017, -0.022, 0.008),
            (0.012, 0.0, 0.01),
            (0.017, 0.022, 0.008),
            (-0.017, 0.022, 0.008),
            (-0.012, 0.0, 0.01),
        ],
        true,
        2,
    );
    b.sweep(&profile, &oval(FRAME), SweepOptions::default());
    // Clamping screws of the joint.
    for side in [-1.0f32, 1.0] {
        b.place(
            at(side * (FRAME.x + 0.02), 0.0, 0.0) * rot_y(side * PI * 0.5),
            |b| b.cylinder(0.024, 0.03, 0.005, 14),
        );
    }
}

/// Fork on a flange at the wall, with the joint of the glass along `x`.
fn stand(b: &mut MeshBuilder) {
    b.material(gold());
    // Turned column between the flange and the fork.
    b.lathe(
        &Curve::with_quality(
            &[
                (0.15, -0.73, 0.0),
                (0.15, -0.708, 0.008),
                (0.125, -0.700, 0.008),
                (0.062, -0.684, 0.03),
                (0.036, -0.64, 0.03),
                (0.036, -0.535, 0.01),
                (0.056, -0.525, 0.008),
                (0.056, -0.495, 0.008),
                (0.0, -0.49, 0.0),
            ],
            false,
            3,
        ),
        32,
    );
    let steel = Material {
        roughness: 0.6,
        ..materials::steel()
    };
    b.material(steel);
    b.around(4, |b, _| {
        b.place(rot_z(PI / 4.0) * at(0.105, 0.0, -0.701), |b| b.screw(0.016));
    });
    let fork = Path::bent(
        &[
            (Vec3::new(-TIP, 0.0, 0.02), 0.0),
            (Vec3::new(-TIP, 0.0, -0.30), 0.10),
            (Vec3::new(-0.22, 0.0, -0.45), 0.10),
            (Vec3::new(0.22, 0.0, -0.45), 0.10),
            (Vec3::new(TIP, 0.0, -0.30), 0.10),
            (Vec3::new(TIP, 0.0, 0.02), 0.0),
        ],
        false,
        5,
    );
    b.tube(&fork, 0.017, 9);
    // The knuckle that holds the fork.
    b.place(at(0.0, 0.0, -0.455), |b| b.sphere(0.05, 5));
    // Knurled knobs to set the angle with.
    b.material(gold());
    for side in [-1.0f32, 1.0] {
        b.place(at(side * (TIP + 0.022), 0.0, 0.0) * along_x(), |b| {
            b.cylinder(0.031, 0.034, 0.008, 16)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_that_looks_up_is_seen() {
        for step in 0..48 {
            let angle = (step as f32 * 15.0).to_radians();
            let plate = rot_z(angle + MIRROR_ANGLE.to_radians()) * rot_x(tilt(angle));
            let normal = plate.transform_vector3(Vec3::Y);
            let seen = normal * normal.z.signum();
            assert!(seen.z > 0.5 && seen.y > -0.01, "{step}: {seen}");
        }
    }
}
