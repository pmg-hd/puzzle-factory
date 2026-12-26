//! Running wheel with a clockwork-and-chrome robot hamster in it.

use super::common::{belt_pulley, voltage_sign};
use super::{PartModel, Stage};
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, Shape, SweepOptions, along_x, along_y, at, rot_x, rot_y,
    rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Quat, Vec3};
use std::f32::consts::PI;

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
    body: Mesh,
    eyes: Mesh,
    leg: Mesh,
}

impl HamsterWheel {
    pub fn build(library: &mut Library) -> Self {
        Self {
            stand: library.mesh(stand),
            wheel: library.mesh(wheel),
            pulley: belt_pulley(library, -0.3),
            body: library.mesh(body),
            eyes: library.mesh(eyes),
            leg: library.mesh(leg),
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
        stage.mesh(self.body, body);
        stage.mesh(self.eyes, body).glow = 0.25 + 0.75 * power;
        for (x, z, phase) in [
            (0.135f32, 0.095f32, 0.0f32),
            (-0.14, -0.095, 0.35),
            (0.135, -0.095, PI),
            (-0.14, 0.095, PI + 0.35),
        ] {
            let swing = 0.75 * power * (gait + phase).sin();
            let lift = 0.03 * power * (gait + phase).cos().max(0.0);
            stage.mesh(self.leg, body * at(x, -0.085 + lift, z) * rot_z(swing));
        }
        stage.light(
            BODY + Vec3::new(0.33, 0.1, 0.25),
            Vec3::new(0.02, 0.12, 0.16) * power,
            0.6,
        );
    }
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

    #[test]
    fn paws_reach_the_track() {
        // Sole height below the hub, compared to the radius of the rungs.
        let sole = HUB.y - (BODY.y - 0.085 - 0.142 - 0.012 - 0.015);
        assert!((sole - TRACK).abs() < 0.03, "{sole}");
    }
}
