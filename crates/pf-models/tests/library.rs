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

/// Parts of the catalogue size that a model leaves empty on purpose: left,
/// bottom, right and top.
fn spare_room(kind: PartKind, flip: bool) -> [f32; 4] {
    let mut room = match kind {
        // The cage is turned halfway to the viewer.
        PartKind::Fan => [0.03, 0.0, 0.03, 0.0],
        // The flame is a particle.
        PartKind::Candle => [0.0, 0.0, 0.0, 0.2],
        // Nothing sticks out below the muzzle.
        PartKind::Cannon => [0.0, 0.0, 0.2, 0.0],
        // The clapper hangs a little below the mouth.
        PartKind::Bell => [0.0, 0.055, 0.0, 0.0],
        // It lowers its head to sleep.
        PartKind::RobotCat => [0.0, 0.0, 0.0, 0.06],
        _ => [0.0; 4],
    };
    if flip {
        room.swap(0, 2);
    }
    room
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
                let outside = match kind {
                    PartKind::Seesaw => 0.035,
                    // The top of its mast is not level.
                    PartKind::Lift => shape::LIFT_CROWN + OUTSIDE,
                    _ => OUTSIDE,
                };
                let room = spare_room(kind, flip);
                if (0..4).any(|i| !(-outside..=INSIDE + room[i]).contains(&gaps[i])) {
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

/// World positions of the vertices of instances that glow.
fn glowing(scene: &Scene) -> Vec<Vec3> {
    scene
        .instances
        .iter()
        .filter(|i| i.glow > 0.0)
        .flat_map(|i| {
            MODELS.meshes()[i.mesh.0 as usize]
                .vertices
                .iter()
                .map(|v| i.transform.transform_point3(v.position.into()))
        })
        .collect()
}

#[test]
fn fuses_burn_from_the_tip_the_simulation_lights() {
    for kind in PartKind::all() {
        let Some((tip, _)) = shape::fuse(kind) else {
            continue;
        };
        let state = |pose: f32, burning: bool| {
            let view = PartView {
                pose,
                burning,
                ..at_rest(kind, kind.def().size.x)
            };
            draw(&view, 2.0)
        };
        // Unlit: the cord ends at the tip, and nothing sparks.
        let unlit = state(-1.0, false);
        let nearest = points(&unlit)
            .map(|p| p.truncate().distance(tip))
            .fold(f32::INFINITY, f32::min);
        assert!(nearest < 0.02, "{kind:?}: {nearest}");
        assert!(unlit.particles.is_empty() && unlit.lights.is_empty());
        // Burning: an ember that starts at the tip and moves away from it.
        let ember = |scene: &Scene| {
            let ember = glowing(scene);
            assert!(!ember.is_empty() && !scene.particles.is_empty() && !scene.lights.is_empty());
            ember.iter().sum::<Vec3>() / ember.len() as f32
        };
        let start = ember(&state(0.0, true));
        let late = ember(&state(0.9, true));
        assert!(start.truncate().distance(tip) < 0.02, "{kind:?}: {start}");
        assert!(late.distance(start) > 0.05, "{kind:?} does not burn down");
        // Burnt out: no ember.
        assert!(glowing(&state(1.0, false)).is_empty());
    }
}

#[test]
fn rocket_leaves_fire_behind_it() {
    let view = PartView {
        pose: 1.0,
        burning: true,
        angle: -std::f32::consts::FRAC_PI_2,
        ..at_rest(PartKind::Rocket, 0.5)
    };
    // It points to the right, so everything streams to the left.
    let scene = draw(&view, 3.0);
    assert!(scene.particles.len() > 5);
    assert!(scene.particles.iter().all(|p| p.position.x < -0.6));
}

#[test]
fn light_comes_from_where_the_simulation_has_it() {
    for (kind, at) in [
        (PartKind::Lamp, shape::LAMP_BULB),
        (PartKind::Flashlight, shape::FLASHLIGHT_LENS),
        (PartKind::Candle, shape::CANDLE_WICK),
    ] {
        let on = PartView {
            power: 1.0,
            ..at_rest(kind, kind.def().size.x)
        };
        let scene = draw(&on, 1.0);
        let light = scene.lights.first().expect("it shines");
        assert!(light.position.truncate().distance(at) < 0.25, "{kind:?}");
        if kind != PartKind::Candle {
            let off = draw(&at_rest(kind, kind.def().size.x), 1.0);
            assert!(
                off.lights.is_empty() && glowing(&off).is_empty(),
                "{kind:?}"
            );
        }
    }
}

#[test]
fn boxing_glove_travels_as_far_as_the_simulation_punches() {
    let reach = |pose: f32| {
        let view = PartView {
            pose,
            ..at_rest(PartKind::BoxingGlove, 1.4)
        };
        bounds(&draw(&view, 0.0)).1.x
    };
    let front = shape::GLOVE_CENTER.x + shape::GLOVE_RADIUS;
    assert!((reach(0.0) - front).abs() < 0.015);
    assert!((reach(1.0) - front - shape::GLOVE_REACH).abs() < 0.015);
}

#[test]
fn scissors_close() {
    let height = |pose: f32| {
        let view = PartView {
            pose,
            ..at_rest(PartKind::Scissors, 1.2)
        };
        // Opening between the tips of the blades.
        points(&draw(&view, 0.0))
            .filter(|p| p.x > 0.5)
            .fold(0.0f32, |h, p| h.max(p.y.abs()))
    };
    assert!((0.25..0.40).contains(&height(0.0)), "{}", height(0.0));
    assert!(height(1.0) < 0.06, "{}", height(1.0));
}

/// Whether something stands between the viewer and a point of the machine
/// plane.
fn is_hidden(scene: &Scene, point: Vec2) -> bool {
    scene.instances.iter().any(|instance| {
        let mesh = &MODELS.meshes()[instance.mesh.0 as usize];
        mesh.indices.as_chunks::<3>().0.iter().any(|t| {
            let [a, b, c] = t.map(|i| {
                let position = mesh.vertices[i as usize].position.into();
                instance.transform.transform_point3(position)
            });
            let area = |p: Vec2, q: Vec2| (p - point).perp_dot(q - point);
            let [u, v, w] = [
                area(b.truncate(), c.truncate()),
                area(c.truncate(), a.truncate()),
                area(a.truncate(), b.truncate()),
            ];
            let sum = u + v + w;
            let inside = (u >= 0.0 && v >= 0.0 && w >= 0.0) || (u <= 0.0 && v <= 0.0 && w <= 0.0);
            inside && sum.abs() > 1e-9 && (a.z * u + b.z * v + c.z * w) / sum > 0.0
        })
    })
}

#[test]
fn contents_of_containers_can_be_seen() {
    for (kind, low, high, share) in [
        (
            PartKind::Basket,
            Vec2::new(-0.5, -0.26),
            Vec2::new(0.5, 0.18),
            0.7,
        ),
        (
            PartKind::Bucket,
            Vec2::new(-0.3, -0.07),
            Vec2::new(0.3, 0.18),
            0.95,
        ),
    ] {
        let scene = draw(&at_rest(kind, kind.def().size.x), 0.0);
        const N: usize = 24;
        let clear = (0..N * N)
            .filter(|i| {
                let t = Vec2::new((i % N) as f32 + 0.5, (i / N) as f32 + 0.5) / N as f32;
                !is_hidden(&scene, low + (high - low) * t)
            })
            .count() as f32
            / (N * N) as f32;
        assert!(clear > share, "{kind:?}: {clear}");
    }
}

#[test]
fn triangle_budgets() {
    let mut problems = Vec::new();
    for kind in PartKind::all() {
        let scene = draw(&at_rest(kind, kind.extent_for(0.0)), 0.0);
        let count: usize = scene
            .instances
            .iter()
            .map(|i| triangles(&MODELS.meshes()[i.mesh.0 as usize]))
            .sum();
        // Instances of the same mesh share a draw for each of its materials.
        let drawn: std::collections::HashSet<_> =
            scene.instances.iter().map(|i| i.mesh.0).collect();
        let draws: usize = drawn
            .iter()
            .map(|mesh| MODELS.meshes()[*mesh as usize].sections.len())
            .sum();
        println!(
            "{:14} {count:6} triangles, {} instances, {draws} draws",
            kind.def().id,
            scene.instances.len()
        );
        // The basket is what every level is about, and there is only one.
        let budget = if kind == PartKind::Basket {
            18_000
        } else {
            15_000
        };
        if count > budget {
            problems.push(format!("{kind:?} has {count} triangles"));
        }
    }
    let total: usize = MODELS.meshes().iter().map(triangles).sum();
    println!("{} meshes, {total} triangles", MODELS.meshes().len());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn nothing_moves_while_a_machine_is_built() {
    // The flame of a candle does, and is a particle.
    for kind in PartKind::all().filter(|kind| *kind != PartKind::Candle) {
        let view = at_rest(kind, kind.extent_for(0.0));
        let scenes = [0.0, 0.77, 5.3].map(|time| draw(&view, time));
        for scene in &scenes {
            assert_eq!(scene.instances, scenes[0].instances, "{kind:?}");
            assert_eq!(scene.lights, scenes[0].lights, "{kind:?}");
            assert!(scene.particles.is_empty(), "{kind:?}");
        }
    }
}

#[test]
fn lift_carries_its_tray_where_the_simulation_has_it() {
    for height in lengths(PartKind::Lift) {
        let travel = shape::lift_travel(height);
        for pose in [0.0, 0.3 * travel, travel] {
            let view = PartView {
                pose,
                ..at_rest(PartKind::Lift, height)
            };
            // The tip of the tray is all there is on the right.
            let (low, high) = points(&draw(&view, 0.0))
                .filter(|p| p.x > 0.0)
                .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                    (lo.min(p.y), hi.max(p.y))
                });
            let (min, max) = shape::lift_tray().bounds();
            let rest = shape::lift_rest(height).y + pose;
            assert!((low - rest - min.y).abs() < 0.01, "{height} {pose}: {low}");
            assert!(
                (high - rest - max.y).abs() < 0.01,
                "{height} {pose}: {high}"
            );
        }
    }
}

#[test]
fn timer_shows_the_seconds_that_are_left() {
    use pf_core::sim::TIMER_TIME;
    let lamps = |left: f32, power: f32| {
        let view = PartView {
            pose: left / TIMER_TIME,
            power,
            ..at_rest(PartKind::Timer, 1.0)
        };
        let lit = |i: &&pf_scene::Instance| i.glow > 0.0;
        draw(&view, 0.0).instances.iter().filter(lit).count()
    };
    assert_eq!(lamps(0.0, 0.0), 0);
    assert_eq!(lamps(TIMER_TIME, 0.0), 12);
    assert_eq!(lamps(9.0, 0.0), 9);
    // The lamp next to the socket shines as well.
    assert_eq!(lamps(2.5, 1.0), 4);
}

#[test]
fn cat_stands_on_its_wheels_in_every_mood() {
    for mood in pf_core::sim::CatMood::ALL {
        for power in [0.0, 0.5, 1.0] {
            let view = PartView {
                pose: mood as usize as f32,
                power,
                ..at_rest(PartKind::RobotCat, 1.0)
            };
            let scene = draw(&view, 1.0);
            let (min, max) = bounds(&scene);
            // It leaves the ground only to leap on its catch.
            assert!(min.y > -0.47 && min.y < -0.25, "{mood:?} {power}: {min}");
            assert!(max.y < 0.75 && max.x < 0.6, "{mood:?} {power}: {max}");
            let count: usize = scene
                .instances
                .iter()
                .map(|i| triangles(&MODELS.meshes()[i.mesh.0 as usize]))
                .sum();
            assert!(count < 15_000, "{count}");
        }
    }
}
