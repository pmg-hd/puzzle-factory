//! Checks on every mesh and on the size of every part.

use glam::{Mat4, Vec2, Vec3};
use pf_core::{PartId, PartKind, PartView, shape};
use pf_models::kit::{mirrored, validate};
use pf_models::{Emit, Models};
use pf_scene::{Camera, MeshData, Scene};
use std::sync::LazyLock;

static MODELS: LazyLock<Models> = LazyLock::new(Models::build);

/// Details such as screw heads and felt may stand out of the catalogue size
/// by this much on every side, in metres.
const OUTSIDE: f32 = 0.012;
/// The model must reach the sides of its box within this distance. Rounded
/// tips and gears, which roll on their pitch circle, stay a little inside.
const INSIDE: f32 = 0.055;

fn lengths(kind: PartKind) -> Vec<f32> {
    match kind.def().resize {
        Some(r) => {
            let count = ((r.max - r.min) / r.step).round() as usize;
            (0..=count).map(|i| r.min + r.step * i as f32).collect()
        }
        None => vec![kind.def().size.x],
    }
}

fn at_rest(kind: PartKind, length: f32) -> PartView {
    PartView {
        id: PartId(0),
        kind,
        pos: Vec2::ZERO,
        angle: 0.0,
        flip: false,
        length,
        spin: 0.0,
        power: 0.0,
        pose: 0.0,
        burning: false,
    }
}

fn draw(view: &PartView, time: f32) -> Scene {
    let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 10.0, 0.5));
    MODELS.emit_part(view, &mut Emit::new(&mut scene, time));
    scene
}

/// World positions of all vertices of a scene.
fn points(scene: &Scene) -> impl Iterator<Item = Vec3> + '_ {
    scene.instances.iter().flat_map(|i| {
        let vertices = &MODELS.meshes()[i.mesh.0 as usize].vertices;
        vertices
            .iter()
            .map(|v| i.transform.transform_point3(v.position.into()))
    })
}

fn bounds(scene: &Scene) -> (Vec3, Vec3) {
    points(scene).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| {
        (a.min(p), b.max(p))
    })
}

fn triangles(mesh: &MeshData) -> usize {
    mesh.indices.len() / 3
}

#[test]
fn every_mesh_is_valid() {
    for (index, mesh) in MODELS.meshes().iter().enumerate() {
        if let Err(problem) = validate(mesh) {
            panic!("mesh {index}: {problem}");
        }
        if let Err(problem) = validate(&mirrored(mesh)) {
            panic!("mirror image of mesh {index}: {problem}");
        }
    }
}

#[test]
fn parts_fill_their_bounding_box() {
    let mut problems = Vec::new();
    for kind in PartKind::all() {
        for length in lengths(kind) {
            for flip in [false, kind.def().can_flip] {
                let view = PartView {
                    flip,
                    ..at_rest(kind, length)
                };
                // Wheels fill their box while they turn.
                let states: Vec<PartView> = match kind {
                    // The catalogue gives the size with a level plank.
                    PartKind::Seesaw => vec![view],
                    PartKind::Switch => {
                        [0.0, 0.5, 1.0].map(|pose| PartView { pose, ..view }).into()
                    }
                    _ => (0..12)
                        .map(|i| PartView {
                            spin: i as f32 * 0.1,
                            ..view
                        })
                        .collect(),
                };
                let (min, max) = states
                    .iter()
                    .map(|view| bounds(&draw(view, 0.0)))
                    .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
                    .expect("there are states");
                let half = kind.size_for(length) * 0.5;
                let gaps = [
                    min.x + half.x,
                    min.y + half.y,
                    half.x - max.x,
                    half.y - max.y,
                ];
                // Its lips stand above the level plank.
                let outside = if kind == PartKind::Seesaw {
                    0.035
                } else {
                    OUTSIDE
                };
                if gaps.iter().any(|gap| !(-outside..=INSIDE).contains(gap)) {
                    problems.push(format!(
                        "{kind:?} of {length} m, flip {flip}: gaps {gaps:.3?}"
                    ));
                }
                if min.z < -0.75 || max.z > 0.62 {
                    problems.push(format!("{kind:?} spans z from {} to {}", min.z, max.z));
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn flipped_parts_are_mirror_images() {
    for kind in PartKind::all().filter(|kind| kind.def().can_flip) {
        // A flipped machine turns and tilts the other way.
        let view = PartView {
            spin: 0.7,
            pose: 0.2,
            power: 0.5,
            ..at_rest(kind, kind.def().size.x)
        };
        let articulated = if kind == PartKind::Seesaw { -1.0 } else { 1.0 };
        let twin = PartView {
            flip: true,
            spin: -0.7,
            pose: 0.2 * articulated,
            ..view
        };
        let (a, b) = (draw(&view, 1.0), draw(&twin, 1.0));
        assert_eq!(a.instances.len(), b.instances.len());
        for (p, q) in points(&a).zip(points(&b)) {
            let mirrored = Vec3::new(-p.x, p.y, p.z);
            assert!(mirrored.distance(q) < 1e-3, "{kind:?}: {p} became {q}");
        }
        for instance in b.instances {
            assert!(
                instance.transform.determinant() > 0.0,
                "{kind:?} is turned inside out"
            );
        }
    }
}

#[test]
fn parts_follow_position_and_angle() {
    let view = at_rest(PartKind::WoodPlank, 3.0);
    let moved = PartView {
        pos: Vec2::new(3.0, 4.0),
        angle: 0.5,
        ..view
    };
    let place = Mat4::from_translation(Vec3::new(3.0, 4.0, 0.0)) * Mat4::from_rotation_z(0.5);
    for (p, q) in points(&draw(&view, 0.0)).zip(points(&draw(&moved, 0.0))) {
        assert!(place.transform_point3(p).distance(q) < 1e-4);
    }
}

#[test]
fn every_state_can_be_drawn() {
    for kind in PartKind::all() {
        for pose in [-1.0, 0.0, 0.5, 1.0] {
            for power in [0.0, 1.0] {
                let mut view = at_rest(kind, kind.def().size.x);
                (view.pose, view.power, view.burning) = (pose, power, power > 0.0);
                view.spin = 123.0;
                let scene = draw(&view, 5.0);
                assert!(
                    scene
                        .instances
                        .iter()
                        .all(|i| i.transform.is_finite() && i.glow.is_finite())
                );
                assert!(
                    scene
                        .lights
                        .iter()
                        .all(|l| l.radius > 0.0 && l.color.is_finite())
                );
            }
        }
    }
}

#[test]
fn seesaw_plank_ends_where_physics_has_it() {
    let tilt = shape::SEESAW_TILT;
    let view = PartView {
        pose: tilt,
        ..at_rest(PartKind::Seesaw, 4.0)
    };
    let (min, max) = bounds(&draw(&view, 0.0));
    let half = shape::SEESAW_PLANK.x * tilt.cos();
    assert!(min.x > -half - 0.07 && max.x < half + 0.07, "{min} {max}");
    // The lower end touches the floor without sinking in.
    assert!((-0.52..-0.40).contains(&min.y), "{min}");
}

#[test]
fn triangle_budgets() {
    let mut problems = Vec::new();
    for kind in PartKind::all() {
        let scene = draw(&at_rest(kind, kind.def().size.x), 0.0);
        let count: usize = scene
            .instances
            .iter()
            .map(|i| triangles(&MODELS.meshes()[i.mesh.0 as usize]))
            .sum();
        println!(
            "{:14} {count:6} triangles, {} instances",
            kind.def().id,
            scene.instances.len()
        );
        // The hamster wheel is a machine and an animal.
        let budget = if kind == PartKind::HamsterWheel {
            21_000
        } else {
            17_500
        };
        if count > budget {
            problems.push(format!("{kind:?} has {count} triangles"));
        }
    }
    let total: usize = MODELS.meshes().iter().map(triangles).sum();
    println!("{} meshes, {total} triangles", MODELS.meshes().len());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
