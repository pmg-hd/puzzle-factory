//! Running wheel with a clockwork-and-chrome robot hamster in it.

use super::common::{belt_pulley, voltage_sign};
use super::{PartModel, Stage};
use crate::file;
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, Shape, SweepOptions, along_x, along_y, at, rot_x, rot_y,
    rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Quat, Vec2, Vec3};
use pf_scene::AssetSource;
use std::f32::consts::{FRAC_PI_2, PI};

/// Wheel axis in the local frame.
const HUB: Vec3 = Vec3::new(0.0, 0.1, 0.0);
const RADIUS: f32 = 0.8;
const TRACK: f32 = 0.755;
const HALF: f32 = 0.27;
/// Resting height of the hamster's body.
const BODY: Vec3 = Vec3::new(0.02, -0.415, 0.0);

pub struct HamsterWheel {
    stand: Mesh,
    wheel: Mesh,
    pulley: Mesh,
    hamster: Hamster,
}

enum Hamster {
    /// From the file: the body, the glass of the eyes and the legs.
    Copper {
        body: Mesh,
        eyes: Mesh,
        legs: [Mesh; 4],
    },
    Lacquer {
        body: Mesh,
        eyes: Mesh,
        leg: Mesh,
    },
}

/// A leg of the copper hamster, relative to [`BODY`] in the side view.
struct Limb {
    /// The joint that it turns around, a point in the middle, and the paw.
    line: [Vec2; 3],
    /// Side of the body it is on.
    side: f32,
    phase: f32,
}

const LIMBS: [Limb; 4] = [
    Limb {
        line: [
            Vec2::new(0.135, -0.076),
            Vec2::new(0.200, -0.115),
            Vec2::new(0.250, -0.170),
        ],
        side: 1.0,
        phase: 0.0,
    },
    Limb {
        line: [
            Vec2::new(0.104, -0.076),
            Vec2::new(0.090, -0.125),
            Vec2::new(0.205, -0.165),
        ],
        side: -1.0,
        phase: PI,
    },
    Limb {
        line: [
            Vec2::new(-0.198, -0.066),
            Vec2::new(-0.290, -0.096),
            Vec2::new(-0.313, -0.165),
        ],
        side: 1.0,
        phase: PI + 0.35,
    },
    Limb {
        line: [
            Vec2::new(-0.196, -0.067),
            Vec2::new(-0.243, -0.143),
            Vec2::new(-0.170, -0.205),
        ],
        side: -1.0,
        phase: 0.35,
    },
];

impl Limb {
    /// Whether this place on the surface of the hamster belongs to the leg:
    /// near its line, but not on the round body that it is attached to.
    fn has(&self, p: Vec3) -> bool {
        let near = |a: Vec2, b: Vec2| {
            let t = (p.truncate() - a).dot(b - a) / (b - a).length_squared();
            p.truncate().distance(a.lerp(b, t.clamp(0.0, 1.0))) < 0.048
        };
        let trunk = Vec2::new((p.y - 0.03) / 0.155, p.z / 0.145).length();
        let [joint, middle, paw] = self.line;
        p.z * self.side > 0.05 && trunk > 1.03 && (near(joint, middle) || near(middle, paw))
    }
}

/// The copper is as dark as the wall otherwise.
const SHEEN: Vec3 = Vec3::new(2.6, 2.1, 1.7);

impl HamsterWheel {
    pub fn build(library: &mut Library, assets: Option<&dyn AssetSource>) -> Self {
        Self {
            stand: library.mesh(stand),
            wheel: library.mesh(wheel),
            pulley: belt_pulley(library, -0.3),
            hamster: copper(library, assets).unwrap_or_else(|| Hamster::Lacquer {
                body: library.mesh(body),
                eyes: library.mesh(eyes),
                leg: library.mesh(leg),
            }),
        }
    }
}

impl PartModel for HamsterWheel {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power.clamp(0.0, 1.0);
        let turn = Mat4::from_translation(HUB) * rot_z(stage.spin());
        stage.fixed(self.stand);
        stage.mesh(self.wheel, turn);
        stage.mesh(self.pulley, turn);

        // The gait follows the wheel, so paws never skate on the rungs. It
        // runs to the right while the wheel turns clockwise under it.
        let gait = -stage.spin() * 9.0;
        let bob = 0.014 * power * (gait * 2.0).sin();
        let pitch = 0.05 * power * (gait * 2.0 + 0.8).cos();
        // At rest it sits back and breathes.
        let breath = 0.003 * (1.0 - power) * (stage.time() * 2.2).sin();
        let body = Mat4::from_translation(BODY + Vec3::Y * (bob + breath)) * rot_z(pitch);
        let shine = 0.25 + 0.75 * power;
        match &self.hamster {
            Hamster::Copper {
                body: hull,
                eyes,
                legs,
            } => {
                stage.mesh(*hull, body).tint = SHEEN;
                stage.mesh(*eyes, body).glow = shine;
                for (leg, limb) in legs.iter().zip(&LIMBS) {
                    let step = gait + limb.phase;
                    let swing = 0.42 * power * step.sin();
                    let lift = 0.02 * power * step.cos().max(0.0);
                    let joint = limb.line[0].extend(0.0);
                    let turn = Mat4::from_translation(joint + Vec3::Y * lift)
                        * rot_z(swing)
                        * Mat4::from_translation(-joint);
                    stage.mesh(*leg, body * turn).tint = SHEEN;
                }
            }
            Hamster::Lacquer {
                body: shell,
                eyes,
                leg,
            } => {
                stage.mesh(*shell, body);
                stage.mesh(*eyes, body).glow = shine;
                for (x, z, phase) in [
                    (0.135f32, 0.095f32, 0.0f32),
                    (-0.14, -0.095, 0.35),
                    (0.135, -0.095, PI),
                    (-0.14, 0.095, PI + 0.35),
                ] {
                    let swing = 0.75 * power * (gait + phase).sin();
                    let lift = 0.03 * power * (gait + phase).cos().max(0.0);
                    stage.mesh(*leg, body * at(x, -0.085 + lift, z) * rot_z(swing));
                }
            }
        }
        stage.light(
            BODY + Vec3::new(0.33, 0.1, 0.25),
            Vec3::new(0.02, 0.12, 0.16) * power,
            0.6,
        );
    }
}

/// The hamster from the file, relative to [`BODY`].
fn copper(library: &mut Library, assets: Option<&dyn AssetSource>) -> Option<Hamster> {
    let mut hulls = file::load(assets, "hamster", [0.0; 3])?;
    for hull in &mut hulls {
        file::transform(hull, rot_y(FRAC_PI_2));
        file::fit(
            hull,
            Vec3::new(-0.36, -0.22, -0.20),
            Vec3::new(0.36, 0.23, 0.20),
        );
        file::merge_small_sections(hull);
        // Lacquered copper: the dark room would leave a mirror black.
        for section in &mut hull.sections {
            section.material.metallic *= 0.45;
            section.material.clearcoat = 0.4;
        }
    }
    let legs = LIMBS.map(|limb| {
        library.levels(
            hulls
                .iter_mut()
                .map(|hull| file::cut_out(hull, |p| limb.has(p))),
        )
    });
    Some(Hamster::Copper {
        body: library.levels(hulls),
        eyes: library.mesh(|b| {
            b.material(materials::lamp(0x43D8F5, 5.0));
            for z in [-1.0f32, 1.0] {
                let out = Vec3::new(0.79, 0.09, z * 0.475).normalize();
                let turn = Mat4::from_quat(Quat::from_rotation_arc(Vec3::Z, out));
                let place = Mat4::from_translation(Vec3::new(0.303, 0.058, z * 0.092));
                b.place(place * turn, |b| b.dome(0.024, 0.009, 3, 18));
            }
        }),
        legs,
    })
}

fn stand(b: &mut MeshBuilder) {
    // Wooden base with the trapezoid sides the simulation collides with.
    b.material(materials::dark_wood());
    b.place(at(0.0, -0.865, 0.0), |b| {
        b.rounded_box(Vec3::new(1.12, 0.07, 0.84), 0.02, 2)
    });
    let cheek = Curve::polygon(&[
        (-0.50, -0.84, 0.02),
        (0.50, -0.84, 0.02),
        (0.40, -0.70, 0.05),
        (0.12, -0.735, 0.2),
        (-0.12, -0.735, 0.2),
        (-0.40, -0.70, 0.05),
    ]);
    for z in [-1.0f32, 1.0] {
        b.place(at(0.0, 0.0, z * 0.36), |b| {
            b.extrude(
                &cheek.clone().into(),
                Extrude::new(0.06, 0.012).front_only(),
            );
        });
    }
    b.repaint(0, |_, n, paint| paint.light = 0.9 + 0.1 * n.y);
    // Steel A-frame behind the wheel carrying the axle.
    b.material(materials::enamel(0x7A8C94));
    let z = -0.37;
    let leg = Path::bent(
        &[
            (Vec3::new(-0.44, -0.84, z), 0.0),
            (Vec3::new(-0.045, HUB.y + 0.02, z), 0.06),
            (Vec3::new(0.045, HUB.y + 0.02, z), 0.06),
            (Vec3::new(0.44, -0.84, z), 0.0),
        ],
        false,
        6,
    );
    b.tube(&leg, 0.03, 9);
    b.place(at(0.0, HUB.y, z), |b| b.cylinder(0.085, 0.10, 0.015, 20));
    // Guide rollers in the cheeks and their bolts.
    b.material(materials::steel());
    for x in [-0.33f32, 0.33] {
        b.place(at(x, -0.765, 0.39), |b| b.hex_bolt(0.026));
    }
    b.place(at(0.0, -0.787, 0.391), |b| voltage_sign(b, 0.042));
}

fn wheel(b: &mut MeshBuilder) {
    b.material(materials::chrome());
    // Rims: flat hoops with a rolled edge.
    for z in [-1.0f32, 1.0] {
        b.place(at(0.0, 0.0, z * HALF), |b| {
            b.torus(RADIUS - 0.02, 0.02, 52, 6);
            b.torus(TRACK - 0.012, 0.010, 44, 4);
        });
    }
    b.material(materials::enamel(0xE8E1CF));
    for z in [-1.0f32, 1.0] {
        let band = Curve::circle(RADIUS - 0.025, 52);
        let hole = Curve::circle(TRACK - 0.01, 44);
        b.place(at(0.0, 0.0, z * HALF), |b| {
            b.extrude(
                &Shape::new(band).hole(hole),
                Extrude::new(0.014, 0.004).steps(1).front_only(),
            );
        });
    }
    // Rungs to run on.
    b.material(materials::steel());
    b.around(36, |b, _| {
        let (from, to) = (Vec3::new(TRACK, 0.0, -HALF), Vec3::new(TRACK, 0.0, HALF));
        b.tube(&Path::open([from, to]), 0.0115, 5);
    });
    // Rear spokes, bent outwards from the hub like on a real pet wheel.
    b.material(materials::chrome());
    b.around(8, |b, _| {
        let spoke = Path::bent(
            &[
                (Vec3::new(0.05, 0.0, -0.30), 0.0),
                (Vec3::new(0.30, 0.0, -0.285), 0.1),
                (Vec3::new(TRACK, 0.0, -HALF), 0.0),
            ],
            false,
            2,
        );
        b.tube(&spoke, 0.013, 5);
    });
    b.material(materials::enamel(0xE0601F));
    b.place(at(0.0, 0.0, -0.285), |b| b.cylinder(0.085, 0.05, 0.012, 28));
    // Coloured reflectors on two spokes make the speed visible.
    for i in 0..2 {
        b.place(rot_z(PI * i as f32) * at(0.5, 0.0, -0.268), |b| {
            b.rounded_box(Vec3::new(0.12, 0.05, 0.016), 0.006, 1);
        });
    }
}

/// Ellipsoid along `x` as a lathe, optionally only part of it.
fn egg(b: &mut MeshBuilder, points: &[(f32, f32)], steps: usize, segments: usize) {
    b.place(along_x(), |b| {
        b.lathe(&Curve::smooth(points, false, steps), segments)
    });
}

fn body(b: &mut MeshBuilder) {
    let shell = materials::lacquer(0xE67A22);
    let cream = materials::lacquer(0xF1E8D6);
    // Plump shell: radius over x, from rump to chest.
    b.material(shell);
    let mark = b.mark();
    b.place(Mat4::from_scale(Vec3::new(1.0, 1.0, 0.92)), |b| {
        egg(
            b,
            &[
                (0.0, -0.235),
                (0.075, -0.222),
                (0.128, -0.175),
                (0.155, -0.095),
                (0.158, 0.0),
                (0.142, 0.09),
                (0.112, 0.155),
                (0.0, 0.20),
            ],
            2,
            20,
        );
    });
    b.repaint(mark, |p, n, paint| {
        // Belly in the shade, soft gap where the head joins.
        paint.light = 0.6 + 0.4 * smoothstep(-0.9, 0.1, n.y);
        paint.light *= 0.7 + 0.3 * smoothstep(0.19, 0.12, p.x);
    });
    // Cream belly pan peeking out below the shell.
    b.material(cream);
    b.place(
        at(0.0, -0.022, 0.0) * Mat4::from_scale(Vec3::new(1.0, 0.94, 0.86)),
        |b| {
            egg(
                b,
                &[
                    (0.0, -0.215),
                    (0.085, -0.19),
                    (0.150, -0.08),
                    (0.152, 0.04),
                    (0.10, 0.16),
                    (0.0, 0.195),
                ],
                2,
                18,
            );
        },
    );
    // Panel seam and rivets.
    b.material(materials::dark_steel());
    b.place(
        at(-0.045, 0.0, 0.0) * along_x() * Mat4::from_scale(Vec3::new(0.92, 1.0, 1.0)),
        |b| {
            b.torus(0.1575, 0.0045, 28, 4);
        },
    );
    b.material(materials::steel());
    for i in 0..5 {
        let a = 0.5 + 0.42 * i as f32;
        let n = Vec3::new(0.0, a.cos(), a.sin() * 0.92);
        for x in [-0.085f32, -0.005] {
            let turn = Mat4::from_quat(Quat::from_rotation_arc(Vec3::Z, n.normalize()));
            b.place(
                Mat4::from_translation(Vec3::X * x + n * 0.155) * turn,
                |b| b.rivet(0.0085),
            );
        }
    }
    // Head.
    let head = at(0.215, 0.062, 0.0);
    b.place(head, |b| {
        b.material(shell);
        b.place(Mat4::from_scale(Vec3::new(1.0, 1.0, 0.95)), |b| {
            egg(
                b,
                &[
                    (0.0, -0.10),
                    (0.07, -0.085),
                    (0.108, -0.02),
                    (0.098, 0.04),
                    (0.062, 0.095),
                    (0.0, 0.128),
                ],
                2,
                20,
            );
        });
        // Cream muzzle and cheeks.
        b.material(cream);
        b.place(
            at(0.055, -0.036, 0.0) * Mat4::from_scale(Vec3::new(1.05, 0.78, 1.0)),
            |b| b.sphere(0.071, 3),
        );
        for z in [-1.0f32, 1.0] {
            b.place(at(0.022, -0.040, z * 0.055), |b| b.sphere(0.052, 3));
        }
        // Nose, whisker wires and front teeth.
        b.material(materials::lacquer(0x2B2326));
        b.place(at(0.130, -0.016, 0.0), |b| b.sphere(0.0165, 3));
        b.material(materials::chrome());
        b.place(at(0.108, -0.083, 0.0), |b| {
            b.rounded_box(Vec3::new(0.012, 0.03, 0.03), 0.004, 1)
        });
        for z in [-1.0f32, 1.0] {
            for k in 0..3 {
                let from = Vec3::new(0.092, -0.028 - 0.012 * k as f32, z * 0.055);
                let to = from + Vec3::new(0.012, 0.022 - 0.024 * k as f32, z * 0.105);
                b.tube(&Path::open([from, to]), 0.0022, 4);
            }
        }
        // Ears: thick discs with copper dishes.
        for z in [-1.0f32, 1.0] {
            let ear =
                at(-0.028, 0.098, z * 0.066) * rot_y(z * 0.35) * rot_x(-z * 0.25) * rot_z(0.25);
            b.material(shell);
            b.place(ear, |b| b.cylinder(0.047, 0.018, 0.008, 18));
            b.material(materials::copper());
            for face in [0.0, PI] {
                b.place(ear * rot_y(face) * at(0.0, 0.0, 0.0088), |b| {
                    b.dome(0.034, 0.004, 2, 14)
                });
            }
        }
        // Eye sockets.
        b.material(materials::dark_steel());
        for z in [-1.0f32, 1.0] {
            b.place(eye(z), |b| b.torus(0.0235, 0.006, 16, 5));
        }
    });
    // Wind-up key in the back, for charm.
    b.material(materials::brass());
    let key = at(-0.115, 0.135, 0.0) * rot_z(0.45);
    b.place(key * along_y(), |b| b.cylinder(0.010, 0.07, 0.002, 10));
    b.place(key * at(0.0, 0.066, 0.0), |b| {
        for x in [-1.0f32, 1.0] {
            b.place(at(x * 0.024, 0.0, 0.0), |b| b.torus(0.0198, 0.0068, 16, 6));
        }
    });
    // Stub tail: a small spring with a ball.
    b.material(materials::chrome());
    b.place(at(-0.255, 0.0, 0.0) * rot_z(-0.5) * along_x(), |b| {
        b.spring(0.014, 0.0035, 0.06, 3.0, 4)
    });
    b.material(cream);
    b.place(at(-0.285, 0.018, 0.0), |b| b.sphere(0.019, 3));
    // Hip and shoulder joints.
    b.material(materials::dark_steel());
    for x in [0.135f32, -0.14] {
        b.place(at(x, -0.085, 0.0), |b| b.cylinder(0.024, 0.25, 0.006, 10));
    }
}

/// Placement of an eye on the head, looking forward and outward.
fn eye(z: f32) -> Mat4 {
    let out = Vec3::new(0.62, 0.32, z * 0.80).normalize();
    Mat4::from_translation(Vec3::new(0.055, 0.032, z * 0.070))
        * Mat4::from_quat(Quat::from_rotation_arc(Vec3::Z, out))
}

fn eyes(b: &mut MeshBuilder) {
    b.material(materials::lamp(0x43D8F5, 5.0));
    b.place(at(0.215, 0.062, 0.0), |b| {
        for z in [-1.0f32, 1.0] {
            b.place(eye(z), |b| b.dome(0.0215, 0.015, 3, 14));
        }
    });
}

/// One leg hanging from its joint at the origin.
fn leg(b: &mut MeshBuilder) {
    b.material(materials::steel());
    let knee = Vec3::new(-0.022, -0.075, 0.0);
    let ankle = Vec3::new(0.012, -0.142, 0.0);
    b.sweep(
        &Curve::circle(0.0145, 8),
        &Path::open([Vec3::ZERO, knee, ankle]),
        SweepOptions {
            caps: true,
            ..Default::default()
        },
    );
    b.material(materials::dark_steel());
    b.place(Mat4::from_translation(knee), |b| {
        b.cylinder(0.019, 0.038, 0.004, 10)
    });
    b.cylinder(0.030, 0.034, 0.007, 12);
    // Rubber paw with three toes.
    b.material(materials::lacquer(0xE58C8C));
    b.place(
        Mat4::from_translation(ankle) * at(0.014, -0.012, 0.0),
        |b| {
            b.place(Mat4::from_scale(Vec3::new(1.4, 0.62, 1.05)), |b| {
                b.sphere(0.024, 2)
            });
            for z in [-1.0f32, 0.0, 1.0] {
                b.place(at(0.030, -0.004, z * 0.016), |b| {
                    b.dome(0.0105, 0.0095, 2, 6)
                });
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::validate;
    use pf_scene::assets::DirAssets;

    #[test]
    fn copper_hamster_has_four_legs_that_reach_the_track() {
        let assets = DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"));
        let mut library = Library::default();
        let Some(Hamster::Copper { body, legs, .. }) = copper(&mut library, Some(&assets)) else {
            panic!("no model");
        };
        let mesh = |mesh: Mesh| &library.meshes()[mesh.id.0 as usize];
        let total = validate(mesh(body)).unwrap().triangles;
        for (leg, limb) in legs.into_iter().zip(&LIMBS) {
            let mut lowest = Vec3::INFINITY;
            for levels in [Some(leg.id), mesh(leg).coarse].into_iter().flatten() {
                let report = validate(&library.meshes()[levels.0 as usize]).unwrap();
                lowest = lowest.min(report.min);
                assert!(report.max.y < 0.0 && report.max.x - report.min.x < 0.25);
                assert!(report.min.z * limb.side > -0.21);
            }
            let share = validate(mesh(leg)).unwrap().triangles as f32 / total as f32;
            assert!((0.03..0.3).contains(&share), "{share}");
            assert!(lowest.y < -0.17, "{lowest}");
        }
        // Without the file there is another hamster.
        assert!(copper(&mut library, None).is_none());
    }

    #[test]
    fn paws_reach_the_track() {
        // Sole height below the hub, compared to the radius of the rungs.
        let sole = HUB.y - (BODY.y - 0.085 - 0.142 - 0.012 - 0.015);
        assert!((sole - TRACK).abs() < 0.03, "{sole}");
    }
}
