//! Robot cat.
//!
//! Its geometry and its behaviour are kept apart: [`Posture`] says how a cat in some
//! mood holds itself, [`Walker`] is the cat from the file, which walks on its legs, and
//! [`Pieces`] a simpler one on wheels made by code, for when the file is missing.

use super::{PartModel, Stage};
use crate::file;
use crate::kit::{
    Curve, Extrude, MeshBuilder, Path, Shape, along_x, along_y, at, rot_x, rot_y, rot_z, smoothstep,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Quat, Vec2, Vec3};
use pf_core::sim::CatMood;
use pf_scene::{AssetSource, Material};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Where the wheels turn, by the simulation's radius.
const WHEEL: f32 = 0.1;
const GROUND: f32 = -0.45;
const AXLES: [f32; 2] = [-0.27, 0.2];
/// Joints in the side view, standing.
const HIPS: Vec2 = Vec2::new(-0.215, 0.075);
const CHEST: Vec2 = Vec2::new(0.085, 0.07);
const NECK: Vec3 = Vec3::new(0.2, 0.075, 0.03);
/// Joint of an ear, relative to the neck.
const EAR: Vec3 = Vec3::new(0.0, 0.225, 0.115);
/// Hoops between the hips and the chest, which give when it arches its back.
const FOLDS: usize = 4;
/// Bristles along the back.
const BRISTLES: usize = 11;
const TAIL: usize = 9;

const CREAM: Vec3 = Vec3::new(0.86, 0.75, 0.58);
const BROWN: Vec3 = Vec3::new(0.115, 0.06, 0.04);
const PINK: Vec3 = Vec3::new(0.80, 0.20, 0.21);

/// What a finer model may replace, all of it relative to its joint.
struct Pieces {
    hips: Mesh,
    chest: Mesh,
    fold: Mesh,
    head: Mesh,
    ear: Mesh,
    /// The pairs of legs, relative to their axle.
    legs: [Mesh; 2],
    wheels: Mesh,
    bristle: Mesh,
    tail: Mesh,
}

/// Joints of the cat from the file, which stands on the ground in the middle of its
/// box and looks along `+x`.
const FILE_NECK: Vec3 = Vec3::new(0.255, 0.035, 0.0);
const FILE_TAIL: Vec3 = Vec3::new(-0.165, -0.065, 0.0);
/// Shoulders and hips, and how far those are above the ground.
const FILE_LEGS: [f32; 2] = [-0.055, 0.275];
const FILE_HIP: f32 = -0.095;
const LEG: f32 = FILE_HIP - GROUND;
/// The way of a step.
const STEP: f32 = 0.26;

/// The cat from the file, all pieces relative to their joints.
struct Walker {
    body: Mesh,
    head: Mesh,
    tail: Mesh,
    /// Hind and front legs, away from the viewer first.
    legs: [[Mesh; 2]; 2],
    filling: Mesh,
    bristle: Mesh,
}

enum Look {
    File(Walker),
    Tin(Pieces),
}

pub struct RobotCat {
    look: Look,
    /// A pair of eyes for each mood, on the head.
    eyes: [Mesh; CatMood::ALL.len()],
}

/// Reads the cat and takes it apart.
fn walker(library: &mut Library, assets: Option<&dyn AssetSource>) -> Option<Walker> {
    let mut hulls = file::load(assets, "cat", [0.0; 3])?;
    for hull in &mut hulls {
        // The file looks along `+z` and stands a little askew.
        let size = Mat4::from_scale(Vec3::splat(0.474));
        file::transform(hull, at(0.06, 0.0, 0.0) * size * rot_y(FRAC_PI_2 + 0.12));
        file::merge_small_sections(hull);
        for section in &mut hull.sections {
            section.material.metallic *= 0.3;
            section.material.clearcoat = 0.6;
        }
    }
    let mut take = |joint: Vec3, wanted: &dyn Fn(Vec3) -> bool| {
        let pieces = hulls.iter_mut().map(|hull| {
            let mut piece = file::cut_out(hull, wanted);
            file::transform(&mut piece, Mat4::from_translation(-joint));
            piece
        });
        library.levels(pieces.collect::<Vec<_>>())
    };
    let head = take(FILE_NECK, &|p| p.x > 0.15 && p.y > 0.012);
    let tail = take(FILE_TAIL, &|p| p.x < -0.165);
    let legs = FILE_LEGS.map(|x| {
        [-1.0f32, 1.0].map(|side| {
            take(Vec3::new(x, FILE_HIP, 0.0), &|p| {
                (p.x > 0.12) == (x > 0.12)
                    && p.z * side > 0.0
                    && (p.y < -0.222
                        || p.z.abs() > 0.105 && p.y < -0.03
                        || p.z.abs() > 0.05 && p.y < -0.155 && (p.x - x).abs() < 0.11)
            })
        })
    });
    // Closes the body where the legs were cut off.
    let filling = library.mesh(|b| {
        b.material(tin()).tint(CREAM);
        b.place(at(0.10, -0.105, 0.0), |b| {
            egg(b, Vec3::new(0.245, 0.105, 0.105), 6)
        });
    });
    Some(Walker {
        body: library.levels(hulls),
        head,
        tail,
        legs,
        filling,
        bristle: library.mesh(bristle),
    })
}

fn bristle(b: &mut MeshBuilder) {
    b.material(tin());
    let blade = Curve::polygon(&[
        (-0.022, -0.025, 0.0),
        (0.022, -0.025, 0.0),
        (0.004, 0.085, 0.003),
        (-0.008, 0.085, 0.003),
    ]);
    b.extrude(&blade.into(), Extrude::new(0.05, 0.004).steps(1));
}

impl RobotCat {
    pub fn build(library: &mut Library, assets: Option<&dyn AssetSource>) -> Self {
        let look = walker(library, assets).map_or_else(|| Look::Tin(pieces(library)), Look::File);
        let sockets = match look {
            Look::File(_) => [-1.0, 1.0].map(file_socket),
            Look::Tin(_) => [-1.0, 1.0].map(|side| socket(side) * at(0.0, 0.0, 0.013)),
        };
        Self {
            look,
            eyes: CatMood::ALL.map(|mood| library.mesh(|b| eyes(b, mood, sockets))),
        }
    }
}

fn pieces(library: &mut Library) -> Pieces {
    Pieces {
        hips: library.mesh(hips),
        chest: library.mesh(chest),
        fold: library.mesh(|b| {
            b.material(tin()).tint(CREAM);
            b.place(
                along_x() * Mat4::from_scale(Vec3::new(0.68, 1.0, 1.0)),
                |b| b.torus(0.265, 0.042, 30, 6),
            );
        }),
        head: library.mesh(head),
        ear: library.mesh(ear),
        legs: [
            library.mesh(|b| legs(b, true)),
            library.mesh(|b| legs(b, false)),
        ],
        wheels: library.mesh(wheels),
        bristle: library.mesh(bristle),
        tail: library.mesh(|b| {
            b.material(tin());
            b.capsule(0.036, 0.098, 3, 12);
        }),
    }
}

/// How the cat holds itself.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Posture {
    /// The whole body in the side view, and its turn with the front going up.
    lift: f32,
    /// Height of a leap, which takes the paws along.
    leap: f32,
    pitch: f32,
    /// How high the back is arched, from 0 to 1.
    arch: f32,
    /// How far the bristles stand up, from 0 to 1.
    bristles: f32,
    breath: f32,
    /// Moves the head, relative to the chest.
    head: Vec2,
    /// Turn of the face from straight ahead towards the viewer, its nod upwards and
    /// its roll.
    yaw: f32,
    nod: f32,
    roll: f32,
    /// Ears laid back, from 0 to 1, and a twitch.
    ears: f32,
    twitch: f32,
    /// 1 are open eyes.
    lids: f32,
    /// Points that the tail runs through, from its root.
    tail: [Vec3; 4],
    fluff: f32,
}

impl Posture {
    /// `power` tells how awake it is, see [`pf_core::PartView::power`].
    fn new(mood: CatMood, power: f32, running: bool, time: f32) -> Self {
        let power = power.clamp(0.0, 1.0);
        let awake = smoothstep(0.0, 0.5, power);
        let run = smoothstep(0.5, 1.0, power);
        // Nothing moves while the machine is being built, so that the picture does
        // not have to be drawn over and over.
        let time = if running || power > 0.0 { time } else { 0.0 };
        let wave = |speed: f32, phase: f32| (time * speed + phase).sin();
        // Relaxes while it slows down after it was scared.
        let arch = match mood {
            CatMood::Scared => awake * (0.8 + 0.2 * run),
            CatMood::Alert => run,
            _ => 0.0,
        };
        let chase = if mood == CatMood::Scared { 0.0 } else { run };
        // It leaps on its catch.
        let leap = match mood {
            CatMood::Pleased if power > 0.5 => ((1.0 - run) * PI).sin() + 0.6 * run,
            _ => 0.0,
        };
        let breath = if running { wave(1.9, 0.0) } else { 0.0 };
        let shiver = 0.004 * arch * wave(77.0, 0.0);
        let purr = if mood == CatMood::Pleased { awake } else { 0.0 };
        // Also while it dozes off again, or its head would snap back.
        let look = if matches!(mood, CatMood::Alert | CatMood::Asleep) {
            awake * (1.0 - run)
        } else {
            0.0
        };
        // Holds its gaze to one side and then to the other.
        let glance = (2.5 * wave(2.1, 0.6)).clamp(-1.0, 1.0);
        let blink = (time * 0.37).fract() * 12.0;
        let asleep = 1.0 - awake;
        let mix = |a: Vec3, b: Vec3, t: f32| a + (b - a) * t;
        // Wrapped around its side, held up, streaming behind and as a bottle brush.
        let around = [
            Vec3::new(-0.42, -0.02, 0.05),
            Vec3::new(-0.45, -0.20, 0.23),
            Vec3::new(-0.24, -0.275, 0.33),
            Vec3::new(0.08, -0.255, 0.30),
        ];
        let sway = 0.05 * wave(2.6, 0.0) + 0.03 * purr * wave(5.0, 0.0);
        let up = [
            Vec3::new(-0.42, 0.04, 0.0),
            Vec3::new(-0.53, 0.14, 0.05),
            Vec3::new(-0.50 + 0.4 * sway, 0.33, 0.05),
            Vec3::new(-0.57 + 1.6 * sway, 0.50, 0.03),
        ];
        let whip = 0.05 * wave(17.0, 0.0);
        let behind = [
            Vec3::new(-0.42, 0.08, 0.0),
            Vec3::new(-0.57, 0.15, 0.02),
            Vec3::new(-0.70, 0.13 + whip, 0.03),
            Vec3::new(-0.84, 0.20 - 1.5 * whip, 0.03),
        ];
        let brush = [
            Vec3::new(-0.42, 0.10, 0.0),
            Vec3::new(-0.49, 0.24, 0.0),
            Vec3::new(-0.51 + shiver, 0.40, 0.0),
            Vec3::new(-0.49 + 2.0 * shiver, 0.57, 0.0),
        ];
        let tail = std::array::from_fn(|i| {
            let held = mix(mix(up[i], behind[i], chase), brush[i], arch);
            mix(around[i], held, awake)
        });
        Self {
            leap: 0.11 * leap,
            lift: -0.045 * asleep + 0.012 * chase * wave(26.0, 0.0),
            pitch: -0.07 * chase - 0.16 * leap + 0.02 * chase * wave(26.0, 1.0),
            arch,
            bristles: arch,
            breath,
            head: Vec2::new(
                0.045 * chase - 0.05 * arch + shiver,
                -0.055 * asleep + 0.006 * asleep * breath - 0.03 * chase + 0.01 * arch,
            ),
            yaw: 0.80 - 0.35 * chase - 0.12 * arch + 0.42 * look * glance,
            nod: -0.20 * asleep - 0.10 * chase + 0.10 * arch + 0.05 * purr * wave(5.0, 1.0),
            roll: 0.13 * asleep + 0.12 * purr * wave(2.5, 0.0) - 0.10 * look * glance,
            ears: (0.12 * asleep + 0.45 * chase + arch).min(1.0),
            twitch: if running || power > 0.0 {
                // Even a sleeping cat hears something from time to time.
                let t = (time * 0.31).fract() * 14.0;
                if t < 1.0 {
                    (t * TAU * 2.0).sin() * 0.22 * (1.0 - arch)
                } else {
                    0.0
                }
            } else {
                0.0
            },
            lids: match mood {
                CatMood::Alert if blink < 1.0 => 1.0 - 0.9 * (blink * PI).sin(),
                _ => 1.0,
            },
            tail,
            fluff: 1.0 + 0.65 * arch,
        }
    }

    /// Point of the back at `s`, which goes from -1 at the hips to 1 at the chest,
    /// and the slope of the body there.
    fn spine(&self, s: f32) -> (Vec2, f32) {
        let hump = self.arch * (1.0 - s * s);
        let mut point = HIPS.lerp(CHEST, 0.5 * (s + 1.0));
        // Arching pulls the legs together.
        point.x += -0.02 * self.arch * s;
        point.y += 0.11 * hump + 0.02 * self.arch;
        (point, -0.42 * self.arch * s)
    }
}

impl PartModel for RobotCat {
    fn emit(&self, stage: &mut Stage) {
        let mood = stage.view.mood().unwrap_or_default();
        let (time, running) = (stage.time(), stage.is_running());
        let power = stage.view.power;
        let posture = Posture::new(mood, power, running, time);
        let (head, tall) = match &self.look {
            Look::File(walker) => (walker.emit(stage, &posture, power), FILE_EYE.y),
            Look::Tin(pieces) => (pieces.emit(stage, &posture), EYE.y),
        };
        let blink = Mat4::from_translation(Vec3::Y * tall)
            * Mat4::from_scale(Vec3::new(1.0, posture.lids, 1.0))
            * Mat4::from_translation(Vec3::NEG_Y * tall);
        let bright = match mood {
            CatMood::Asleep => 0.12,
            _ => 0.4 + 0.6 * smoothstep(0.0, 0.4, power),
        };
        stage.mesh(self.eyes[mood as usize], head * blink).glow = bright;
        let shine = match mood {
            CatMood::Chasing => Vec3::new(0.03, 0.12, 0.015),
            CatMood::Scared => Vec3::new(0.02, 0.09, 0.16),
            _ => Vec3::ZERO,
        };
        stage.light(Vec3::new(0.45, 0.15, 0.35), shine * power, 0.7);
    }
}

impl Walker {
    /// Returns where the head is.
    fn emit(&self, stage: &mut Stage, posture: &Posture, power: f32) -> Mat4 {
        let run = smoothstep(0.5, 1.0, power);
        let asleep = 1.0 - smoothstep(0.0, 0.5, power);
        // It lies down to sleep, with its paws in front.
        let fold = 1.05 * asleep;
        let short = 1.0 - 0.2 * asleep;
        let height = LEG * (short * fold.cos() - 1.0) + 0.5 * posture.lift * (1.0 - asleep);
        let body = at(0.0, height + posture.leap, 0.0)
            * rot_z(posture.pitch)
            * Mat4::from_scale(Vec3::new(1.0 - 0.06 * posture.arch, 1.0, 1.0));
        let breath = Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + 0.03 * posture.breath));
        stage.mesh(self.body, body * breath);
        stage.mesh(self.filling, body * breath);

        // Trots with opposite legs together, as far as it really gets.
        let phase = stage.spin() * WHEEL * PI / STEP;
        for (i, (x, pair)) in FILE_LEGS.into_iter().zip(self.legs).enumerate() {
            for (j, leg) in pair.into_iter().enumerate() {
                let turn = if i == j { 0.0 } else { PI };
                let swing = 0.55 * run * (phase + turn).sin();
                let joint = Vec3::new(x, FILE_HIP, 0.0);
                stage.mesh(
                    leg,
                    body * Mat4::from_translation(joint)
                        * rot_z(swing + fold)
                        * Mat4::from_scale(Vec3::new(1.0, short, 1.0)),
                );
            }
        }

        if posture.bristles > 0.05 {
            for i in 0..BRISTLES {
                let t = i as f32 / (BRISTLES - 1) as f32;
                let x = -0.13 + 0.30 * t;
                let place = body
                    * at(x, 0.0 - 0.03 * (2.0 * t - 1.0).powi(2), 0.0)
                    * rot_z(1.2 * (1.0 - posture.bristles) + 0.2 - 0.4 * t)
                    * Mat4::from_scale(Vec3::splat(1.15 * posture.bristles));
                stage.mesh(self.bristle, place).tint = BROWN;
            }
        }

        // The tail stands up, streams behind or lies on the ground.
        let chase = if posture.arch > 0.0 { 0.0 } else { run };
        let sway = posture.tail[3].x - posture.tail[0].x + 0.15;
        let bend = 0.75 * chase + 1.42 * asleep
            - 0.12 * posture.arch
            - 0.8 * sway * (1.0 - chase) * (1.0 - asleep) * (1.0 - posture.arch);
        let thick = Vec3::new(posture.fluff, 1.0, posture.fluff);
        let tail = body
            * Mat4::from_translation(FILE_TAIL)
            * rot_y(1.15 * asleep)
            * rot_z(bend)
            * Mat4::from_scale(thick);
        stage.mesh(self.tail, tail);

        let head = body
            * Mat4::from_translation(FILE_NECK + posture.head.extend(0.0))
            * rot_y(-posture.yaw)
            * rot_z(posture.nod)
            * rot_x(posture.roll);
        stage.mesh(self.head, head);
        head
    }
}

impl Pieces {
    /// Returns where the head is.
    fn emit(&self, stage: &mut Stage, posture: &Posture) -> Mat4 {
        let pieces = self;

        // Paws and wheels stay on the ground.
        let spin = stage.spin();
        let leap = Vec3::Y * posture.leap;
        for (x, legs) in AXLES.into_iter().zip(pieces.legs) {
            let axle = Mat4::from_translation(Vec3::new(x, GROUND + WHEEL, 0.0) + leap);
            stage.mesh(legs, axle);
            stage.mesh(pieces.wheels, axle * rot_z(spin));
        }

        let body = at(0.0, posture.lift + posture.leap, 0.0) * rot_z(posture.pitch);
        let along = |s: f32| {
            let (point, slope) = posture.spine(s);
            body * Mat4::from_translation(point.extend(0.0)) * rot_z(slope)
        };
        let full = Vec3::new(
            1.0,
            1.0 + 0.012 * posture.breath,
            1.0 + 0.02 * posture.breath,
        );
        stage.mesh(pieces.hips, along(-1.0) * Mat4::from_scale(full));
        stage.mesh(pieces.chest, along(1.0) * Mat4::from_scale(full));
        for i in 0..FOLDS {
            let s = -0.36 + 0.92 * i as f32 / (FOLDS - 1) as f32;
            stage.mesh(pieces.fold, along(s));
        }
        for i in 0..BRISTLES {
            let t = i as f32 / (BRISTLES - 1) as f32;
            let s = -1.55 + 2.75 * t;
            // Follows the round rump and shoulders.
            let edge = (s.abs() - 1.0).max(0.0);
            let height = 0.31 - 0.19 * edge * edge;
            // They lie flat and point backwards at rest.
            let lie = 1.32 * (1.0 - posture.bristles) - 0.25 * s * posture.bristles;
            let size = 0.85 + 0.5 * posture.bristles;
            let place = along(s.clamp(-1.0, 1.0))
                * at((s - s.clamp(-1.0, 1.0)) * 0.15, height, 0.0)
                * rot_z(lie)
                * Mat4::from_scale(Vec3::splat(size));
            stage.mesh(pieces.bristle, place).tint = BROWN;
        }

        let (chest, _) = posture.spine(1.0);
        let shift = chest - CHEST + posture.head;
        let head = body
            * Mat4::from_translation(NECK + shift.extend(0.0))
            * rot_y(-posture.yaw)
            * rot_z(posture.nod)
            * rot_x(posture.roll);
        stage.mesh(pieces.head, head);
        for side in [-1.0f32, 1.0] {
            let joint = Vec3::new(EAR.x, EAR.y, side * EAR.z);
            let back = posture.ears + if side > 0.0 { posture.twitch } else { 0.0 };
            let ear = head
                * Mat4::from_translation(joint)
                * rot_x(side * (0.22 + 0.75 * posture.ears))
                * rot_z(0.75 * back)
                * rot_y(-side * 0.25);
            stage.mesh(pieces.ear, ear);
        }
        let tail = Path::smooth(&posture.tail, false, 6).points;
        for i in 0..TAIL {
            let at = |i: usize| {
                let t = i as f32 / TAIL as f32 * (tail.len() - 1) as f32;
                let k = (t as usize).min(tail.len() - 2);
                tail[k].lerp(tail[k + 1], t - k as f32)
            };
            let (from, to) = (at(i), at(i + 1));
            let turn = Quat::from_rotation_arc(Vec3::Z, (to - from).normalize_or(Vec3::X));
            let share = i as f32 / (TAIL - 1) as f32;
            let thick = (1.0 - 0.3 * share) * posture.fluff;
            let size = Vec3::new(thick, thick, from.distance(to) / 0.064);
            let place = Mat4::from_scale_rotation_translation(size, turn, from.lerp(to, 0.5));
            stage.mesh(pieces.tail, body * place).tint = if i + 4 > TAIL { BROWN } else { CREAM };
        }
        head
    }
}

/// Painted tin, coloured by vertices or by the instance.
fn tin() -> Material {
    Material {
        clearcoat: 0.7,
        roughness: 0.8,
        ..materials::enamel(0xFFFFFF)
    }
}

/// Ellipsoid around the origin.
fn egg(b: &mut MeshBuilder, half: Vec3, steps: usize) {
    b.place(Mat4::from_scale(half), |b| b.sphere(1.0, steps));
}

fn hips(b: &mut MeshBuilder) {
    b.material(tin()).tint(CREAM);
    let mark = b.mark();
    b.place(at(-0.005, -0.005, 0.0), |b| {
        egg(b, Vec3::new(0.245, 0.325, 0.225), 7)
    });
    b.repaint(mark, |p, n, paint| {
        paint.light = 0.62 + 0.38 * smoothstep(-0.8, 0.0, n.y);
        paint.light *= 0.75 + 0.25 * smoothstep(0.21, 0.13, p.x);
    });
    b.clean();
    // Service hatch with screws.
    b.material(materials::brass());
    b.place(at(-0.02, 0.09, 0.206) * rot_x(-0.24), |b| {
        b.extrude(
            &Curve::rect(0.11, 0.075, 0.02).into(),
            Extrude::new(0.024, 0.004).steps(1).front_only(),
        );
        for x in [-0.04f32, 0.04] {
            b.place(at(x, 0.0, 0.012), |b| b.rivet(0.008));
        }
    });
}

fn chest(b: &mut MeshBuilder) {
    b.material(tin()).tint(CREAM);
    let mark = b.mark();
    b.place(at(0.0, -0.015, 0.0), |b| {
        egg(b, Vec3::new(0.215, 0.32, 0.21), 7)
    });
    b.repaint(mark, |p, n, paint| {
        paint.light = 0.62 + 0.38 * smoothstep(-0.8, 0.0, n.y);
        paint.light *= 0.75 + 0.25 * smoothstep(-0.18, -0.10, p.x);
    });
    b.clean();
}

/// Eyes on the unturned head: height, how far apart, and the direction they look.
const EYE: Vec3 = Vec3::new(0.0, 0.09, 0.088);

/// Frame of an eye: `z` looks out of the head, `y` is up.
fn socket(side: f32) -> Mat4 {
    let out = rot_y(FRAC_PI_2 - side * 0.38) * rot_x(-0.10);
    Mat4::from_translation(Vec3::new(0.182, EYE.y, side * EYE.z)) * out
}

/// The same in front of a glass eye of the cat from the file.
fn file_socket(side: f32) -> Mat4 {
    let out = rot_y(FRAC_PI_2 - side * 0.42) * rot_x(-0.05);
    let size = Mat4::from_scale(Vec3::splat(0.80));
    Mat4::from_translation(Vec3::new(FILE_EYE.x, FILE_EYE.y, side * FILE_EYE.z)) * out * size
}

/// An eye of the cat from the file, relative to its neck.
const FILE_EYE: Vec3 = Vec3::new(0.197, 0.153, 0.072);

/// Looks along `+x`, around the neck.
fn head(b: &mut MeshBuilder) {
    b.material(tin()).tint(CREAM);
    let mark = b.mark();
    b.place(at(0.02, 0.085, 0.0), |b| {
        egg(b, Vec3::new(0.195, 0.178, 0.215), 7)
    });
    // Cheeks.
    for z in [-1.0f32, 1.0] {
        b.place(at(0.115, 0.025, z * 0.085), |b| {
            egg(b, Vec3::splat(0.095), 4)
        });
    }
    b.repaint(mark, |p, n, paint| {
        // The dark mask of the face.
        let face = Vec2::new((p.y - 0.06) / 0.135, p.z / 0.165).length();
        let mask = smoothstep(1.05, 0.90, face) * smoothstep(0.04, 0.09, p.x);
        paint.tint = CREAM.lerp(BROWN, mask);
        paint.light = 0.7 + 0.3 * smoothstep(-0.8, 0.1, n.y);
    });
    b.clean();
    // Muzzle, nose and mouth.
    b.material(tin()).tint(CREAM);
    for z in [-1.0f32, 1.0] {
        b.place(at(0.198, 0.008, z * 0.034), |b| {
            egg(b, Vec3::new(0.036, 0.034, 0.042), 3)
        });
    }
    b.clean();
    b.material(materials::lacquer(0xF07F86));
    b.place(at(0.232, 0.036, 0.0), |b| {
        egg(b, Vec3::new(0.016, 0.016, 0.023), 3)
    });
    // Whiskers.
    b.material(materials::steel());
    for z in [-1.0f32, 1.0] {
        for k in [-1.0f32, 0.0, 1.0] {
            let from = Vec3::new(0.205, 0.006 + 0.012 * k, z * 0.06);
            let to = from + Vec3::new(-0.02, 0.03 * k + 0.008, z * 0.15);
            b.tube(&Path::open([from, to]), 0.003, 4);
        }
    }
    // Black screens that the eyes show on.
    b.material(materials::lacquer(0x0B0D10));
    for side in [-1.0f32, 1.0] {
        b.place(socket(side), |b| b.dome(0.064, 0.012, 3, 24));
    }
    b.material(materials::steel());
    for side in [-1.0f32, 1.0] {
        b.place(socket(side), |b| b.torus(0.064, 0.006, 20, 4));
    }
}

/// Stands on its joint, with the open side to the front.
fn ear(b: &mut MeshBuilder) {
    let outline = |s: f32| {
        Curve::polygon(&[
            (-0.075 * s, -0.045, 0.014),
            (0.075 * s, -0.045, 0.014),
            (0.012 * s, 0.125 * s - 0.01, 0.014 * s),
            (-0.012 * s, 0.125 * s - 0.01, 0.014 * s),
        ])
    };
    b.place(rot_y(FRAC_PI_2), |b| {
        b.material(tin()).tint(BROWN);
        b.extrude(&outline(1.0).into(), Extrude::new(0.034, 0.012));
        b.tint(PINK);
        b.place(at(0.0, 0.0, 0.0185), |b| b.plate(&outline(0.62).into()));
    });
}

/// Both legs of a pair, around their axle.
fn legs(b: &mut MeshBuilder, hind: bool) {
    for side in [-1.0f32, 1.0] {
        b.material(tin()).tint(CREAM);
        let mark = b.mark();
        let z = side * 0.165;
        if hind {
            // A round thigh.
            b.place(at(0.035, 0.215, z), |b| {
                egg(b, Vec3::new(0.150, 0.175, 0.075), 5)
            });
        } else {
            b.place(at(0.0, 0.22, z), |b| {
                egg(b, Vec3::new(0.085, 0.165, 0.065), 5)
            });
        }
        b.place(at(0.012, 0.075, side * 0.19) * along_y(), |b| {
            b.cone(0.058, 0.062, 0.18, 0.02, 18)
        });
        // The paw covers the wheel like a mudguard.
        b.place(at(0.028, 0.062, side * 0.215), |b| {
            egg(b, Vec3::new(0.118, 0.068, 0.082), 5)
        });
        b.repaint(mark, |p, n, paint| {
            paint.tint = CREAM.lerp(BROWN, smoothstep(0.135, 0.105, p.y));
            paint.light = 0.6 + 0.4 * smoothstep(-0.7, 0.2, n.y);
        });
        b.clean();
    }
    b.material(materials::steel());
    b.cylinder(0.022, 0.5, 0.004, 12);
}

/// Two wheels with a paw print on each, around their axle.
fn wheels(b: &mut MeshBuilder) {
    for turn in [0.0, PI] {
        b.place(rot_y(turn) * at(0.0, 0.0, 0.255), |b| {
            b.material(materials::rubber(0x2B2C30));
            b.band(WHEEL, 0.066, 0.056, 0.014, 26);
            b.material(tin()).tint(CREAM);
            b.place(at(0.0, 0.0, 0.011), |b| {
                let disc = Curve::circle(0.069, 20);
                b.extrude(&disc.into(), Extrude::new(0.022, 0.0).front_only())
            });
            b.tint(PINK);
            b.place(at(0.0, -0.012, 0.022), |b| {
                b.place(Mat4::from_scale(Vec3::new(1.15, 0.9, 1.0)), |b| {
                    b.dome(0.024, 0.006, 2, 14)
                });
                for a in [35.0f32, 90.0, 145.0] {
                    let p = Vec2::from_angle(a.to_radians()) * 0.043;
                    b.place(at(p.x, p.y, 0.0), |b| b.dome(0.0125, 0.005, 2, 10));
                }
            });
        });
    }
}

/// What the screens of the eyes show, on the head.
fn eyes(b: &mut MeshBuilder, mood: CatMood, sockets: [Mat4; 2]) {
    let color = match mood {
        CatMood::Asleep => 0x9FB4C4,
        CatMood::Alert => 0xFFC83A,
        CatMood::Chasing => 0x7CFF4A,
        CatMood::Scared => 0x62D4FF,
        CatMood::Pleased => 0xFF86B8,
    };
    b.material(materials::lamp(color, 4.0));
    let arc = |b: &mut MeshBuilder, up: f32| {
        // A curved stroke, as in a drawn smile.
        let line = Path::open((0..=10).map(|i| {
            let x = -1.0 + 0.2 * i as f32;
            Vec3::new(0.036 * x, up * 0.022 * (0.5 - x * x), 0.0)
        }));
        b.tube(&line, 0.0065, 5);
    };
    for (side, socket) in [-1.0f32, 1.0].into_iter().zip(sockets) {
        b.place(socket, |b| match mood {
            CatMood::Asleep => arc(b, -1.0),
            CatMood::Pleased => arc(b, 1.0),
            CatMood::Alert => pupil(b, 0.045, Vec2::new(0.010, 0.034)),
            CatMood::Scared => pupil(b, 0.052, Vec2::new(0.012, 0.012)),
            CatMood::Chasing => {
                // Narrowed towards the nose.
                let narrow = Mat4::from_scale(Vec3::new(1.0, 0.55, 1.0));
                b.place(rot_z(-side * 0.38) * narrow, |b| {
                    pupil(b, 0.050, Vec2::new(0.009, 0.040))
                });
            }
        });
    }
}

/// Glowing disc around a dark pupil.
fn pupil(b: &mut MeshBuilder, radius: f32, dark: Vec2) {
    let hole = Curve::ellipse(dark.x, dark.y, 14);
    let iris = Shape::new(Curve::circle(radius, 26)).hole(hole);
    b.extrude(&iris, Extrude::new(0.006, 0.0).front_only());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_only_breathes_while_the_machine_runs() {
        let at = |running, time| Posture::new(CatMood::Asleep, 0.0, running, time);
        assert_eq!(at(false, 1.0), at(false, 2.7));
        assert_ne!(at(true, 1.0), at(true, 2.7));
    }

    #[test]
    fn moods_can_be_told_apart() {
        let of = |mood, power| Posture::new(mood, power, true, 1.0);
        let scared = of(CatMood::Scared, 1.0);
        let chasing = of(CatMood::Chasing, 1.0);
        assert!(scared.arch > 0.9 && scared.bristles > 0.9 && scared.fluff > 1.5);
        assert!(chasing.arch == 0.0 && chasing.pitch < -0.03);
        // Its back rises, but the ends of the body stay where the legs are.
        let (middle, ends) = (scared.spine(0.0).0, scared.spine(1.0).0);
        assert!(middle.y - ends.y > 0.08 && ends.distance(CHEST) < 0.05);
        assert!(scared.tail[3].y > 0.5 && chasing.tail[3].x < -0.7);
    }
}
