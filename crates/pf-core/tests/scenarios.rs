//! Combinations of parts that players are bound to build. Each one checks that
//! things move the way they would in a real workshop: nothing gains energy,
//! trembles, gets stuck or passes through something else.

mod common;

use common::{Builder, Run, length};
use glam::Vec2;
use pf_core::PartKind::{self, *};
use pf_core::{Goal, LinkKind, PartId, Placed, SimEvent, SocketKind};

const BALLS: [PartKind; 4] = [BowlingBall, Basketball, TennisBall, SteelBall];

fn movable() -> impl Iterator<Item = PartKind> {
    PartKind::all().filter(|kind| kind.def().dynamic)
}

fn radius(kind: PartKind) -> f32 {
    kind.def().size.x * 0.5
}

/// Sum of all changes of velocity over a time, which is large for something
/// that trembles even if it never gets anywhere.
fn trembling(run: &mut Run, id: u32, seconds: f32) -> f32 {
    let mut last = run.pos(id);
    let mut velocity = None;
    let mut sum = 0.0;
    run.each(seconds, |run| {
        let pos = run.pos(id);
        let now = (pos - last) * 120.0;
        sum += velocity.map_or(0.0, |before: Vec2| before.distance(now));
        (last, velocity) = (pos, Some(now));
    });
    sum
}

// --- Ropes -----------------------------------------------------------------

#[test]
fn ropes_over_pulleys_hold_for_a_minute() {
    for (left, right) in [
        (Weight, Bucket),
        (Bucket, Weight),
        (Weight, Weight),
        (Weight, Balloon),
        (Weight, Rocket),
    ] {
        for pulleys in 1..=3 {
            let mut b = Builder::new();
            let via: Vec<u32> = (0..pulleys)
                .map(|i| b.add(Pulley, 5.0 + 2.0 * i as f32, 7.5 - (i % 2) as f32))
                .collect();
            let l = b.add(left, 4.2, 5.0);
            let r = b.add(right, 3.8 + 2.0 * pulleys as f32, 5.0);
            let rope = b.rope(l, r, &via);
            let mut run = b.run();
            let rest = length(&run.link(rope).unwrap().points);
            let name = format!("{left:?} and {right:?} over {pulleys}");
            run.each(60.0, |run| {
                let now = length(&run.link(rope).unwrap().points);
                assert!(now < rest + 0.08, "{name}: {now} instead of {rest}");
            });
            let speed = trembling(&mut run, l, 1.0) + trembling(&mut run, r, 1.0);
            assert!(speed < 3.0, "{name}: still trembling, {speed}");
            if left == right {
                let lowest = run.pos(l).y.min(run.pos(r).y);
                assert!(lowest > 3.5, "{name}: equal weights stay up");
            }
        }
    }
}

/// The rope lifts off the wheel at the ends of the swing.
#[test]
fn swinging_around_a_pulley_creates_no_energy() {
    let mut b = Builder::new();
    let pulley = b.add(Pulley, 8.0, 6.0);
    let hook = b.add(Hook, 5.0, 6.5);
    let weight = b.add(Weight, 10.4, 9.5);
    b.rope(hook, weight, &[pulley]);
    let mut run = b.run();
    let top = run.pos(weight).y;
    run.each(40.0, |run| {
        let y = run.pos(weight).y;
        assert!(y < top + 0.05, "swings higher than it started: {y}");
    });
}

#[test]
fn balloon_lifts_a_bucket_until_something_falls_in() {
    let lifted = |load: Option<PartKind>| {
        let mut b = Builder::new();
        let bucket = b.add(Bucket, 4.6, 0.6);
        let balloon = b.add(Balloon, 4.6, 3.0);
        b.rope(bucket, balloon, &[]);
        let load = load.map(|kind| b.add(kind, 4.6, 0.15 + radius(kind)));
        let mut run = b.run();
        run.seconds(25.0);
        if let Some(load) = load {
            assert!(run.pos(load).distance(run.pos(bucket)) < 0.6, "fell out");
        }
        run.pos(bucket).y
    };
    assert!(lifted(None) > 5.0);
    assert!(lifted(Some(TennisBall)) > 5.0);
    assert!(lifted(Some(Basketball)) < 0.7);
    assert!(lifted(Some(SteelBall)) < 0.7);
}

/// The weight wins, so the bucket is pulled up until it wedges under a plank
/// and has to come to rest there.
#[test]
fn a_bucket_jammed_by_a_heavy_weight_does_not_tremble() {
    for i in 0..12 {
        let mut b = Builder::new();
        let pulley = b.add(Pulley, 6.0, 8.0);
        let x = 5.4 + 0.05 * (i % 7) as f32;
        let bucket = b.add(Bucket, x, 3.0);
        let weight = b.add(Weight, 6.4 + 0.07 * (i % 5) as f32, 6.0);
        b.rope(bucket, weight, &[pulley]);
        b.long(WoodPlank, 4.6 + 0.11 * (i % 11) as f32, 5.2, 1.0);
        let ball = BALLS[i % 4];
        b.add(ball, x, 2.51 + radius(ball));
        let mut run = b.run();
        run.seconds(18.0);
        let speed = trembling(&mut run, bucket, 2.0);
        assert!(speed < 4.0, "case {i}: {speed}");
    }
}

#[test]
fn scissors_drop_a_hanging_weight() {
    for (angle, flip) in [(0.0, false), (0.0, true), (180.0, false), (180.0, true)] {
        let mut b = Builder::new();
        let mut scissors = Placed::new(0, Scissors, 8.0, 5.0).angled(angle);
        scissors.flip = flip;
        b.place(scissors);
        let blades = scissors.to_world(Vec2::new(0.35, 0.0));
        let handles = scissors.to_world(Vec2::new(-0.4, 0.0));
        let hook = b.add(Hook, blades.x, 9.0);
        let weight = b.add(Weight, blades.x, 2.0);
        let rope = b.rope(hook, weight, &[]);
        b.add(SteelBall, handles.x, 8.0);
        let mut run = b.run();
        run.seconds(0.3);
        assert!(run.pos(weight).y > 1.9);
        run.seconds(6.0);
        let cut = run.saw(|e| matches!(e, SimEvent::RopeCut { link, .. } if *link == rope));
        assert!(cut, "at {angle} degrees, flipped: {flip}");
        assert!(run.pos(weight).y < 0.6);
    }
}

#[test]
fn a_rocket_tows_things_without_tearing_the_rope() {
    for load in [Bucket, Balloon] {
        let mut b = Builder::new();
        b.long(WoodPlank, 6.0, 3.2, 3.0);
        b.add(Candle, 5.5, 3.775);
        let rocket = b.add(Rocket, 6.0, 4.05);
        let load = b.add(load, 9.0, 4.0);
        let rope = b.rope(rocket, load, &[]);
        let mut run = b.run();
        let rest = length(&run.link(rope).unwrap().points);
        run.each(6.0, |run| {
            if let Some(link) = run.link(rope) {
                assert!(length(&link.points) < rest + 0.15);
            }
        });
        assert!(run.saw(|e| matches!(e, SimEvent::RocketLaunched { .. })));
    }
}

// --- Rolling and falling ---------------------------------------------------

#[test]
fn a_seesaw_launches_every_kind_of_thing() {
    for kind in movable().filter(|kind| *kind != Balloon) {
        let mut b = Builder::new();
        b.add(Seesaw, 8.0, 0.5);
        let size = kind.def().size;
        let load = b.add(kind, 6.45, 0.45 + size.y * 0.5);
        b.add(Weight, 9.6, 8.0);
        let mut run = b.run();
        run.seconds(0.6);
        let start = run.pos(load).y;
        let mut top = start;
        run.each(3.0, |run| {
            top = top.max(run.find(load).map_or(0.0, |p| p.pos.y));
        });
        assert!(top > start + 0.5, "{kind:?} rose by {}", top - start);
        assert!(top < 11.25, "{kind:?} left the room");
    }
}

#[test]
fn balls_pass_pipes_at_every_angle() {
    for kind in BALLS {
        for step in 1..12 {
            let angle = 15.0 * step as f32;
            let mut b = Builder::new();
            let pipe = Placed::new(0, Pipe, 8.0, 4.0)
                .angled(-angle)
                .with_length(4.0);
            b.place(pipe);
            let mut start = pipe.to_world(Vec2::new(-2.0, 0.0));
            if (3..=9).contains(&step) {
                start.y += 0.55;
            } else {
                start = pipe.to_world(Vec2::new(-1.9, 0.0));
            }
            let ball = b.add(kind, start.x, start.y);
            let mut run = b.run();
            let mut inside = false;
            let through = run.until(15.0, |run| {
                let offset = run.pos(ball) - pipe.pos;
                let along = offset.dot(Vec2::from_angle(-angle.to_radians()));
                inside |= along.abs() < 0.5;
                along > 2.0
            });
            assert!(through, "{kind:?} at {angle}: ends at {}", run.pos(ball));
            assert!(inside, "{kind:?} at {angle}: went around");
        }
    }
}

#[test]
fn balls_pass_elbows_in_every_rotation() {
    for kind in BALLS {
        // Dropped into the opening on top; the other one faces sideways.
        for (angle, sideways) in [(180.0, 1.0f32), (270.0, -1.0f32)] {
            let mut b = Builder::new();
            let elbow = Placed::new(0, PipeElbow, 8.0, 4.0).angled(angle);
            b.place(elbow);
            let ball = b.add(kind, 8.0 - 0.2 * sideways, 5.2);
            let mut run = b.run();
            let out = run.until(10.0, |run| run.pos(ball).y < 3.0);
            assert!(out, "{kind:?} at {angle}: stuck at {}", run.pos(ball));
            assert!(
                (run.pos(ball).x - 8.0) * sideways > 0.6,
                "{kind:?} at {angle}: left through the wall at {}",
                run.pos(ball)
            );
        }
        // Rolled in from the side, falls out at the bottom.
        for (angle, side) in [(0.0, -1.0f32), (90.0, 1.0f32)] {
            let mut b = Builder::new();
            b.angled(PipeElbow, 8.0, 4.0, angle);
            let tilt = 15f32.to_radians();
            let edge = Vec2::new(8.0 + side * 0.83, 3.73);
            let along = Vec2::new(side * tilt.cos(), tilt.sin());
            let up = Vec2::new(-side * tilt.sin(), tilt.cos());
            let plank = edge + along * 1.5 - up * 0.125;
            b.angled(WoodPlank, plank.x, plank.y, side * 15.0);
            let start = edge + along * 2.4 + up * (radius(kind) + 0.01);
            let ball = b.add(kind, start.x, start.y);
            let mut run = b.run();
            let out = run.until(10.0, |run| run.pos(ball).y < 2.8);
            assert!(out, "{kind:?} at {angle}: stuck at {}", run.pos(ball));
            assert!(
                (run.pos(ball).x - 8.0).abs() < 0.9,
                "{kind:?} at {angle}: missed the pipe at {}",
                run.pos(ball)
            );
        }
    }
}

#[test]
fn balls_come_to_rest_in_corners() {
    for kind in movable().filter(|kind| !matches!(kind, Balloon | ToyMouse)) {
        let mut b = Builder::new();
        // A valley of two planks, a wall with a ramp and the room's corner.
        b.angled(WoodPlank, 3.0, 4.0, -45.0);
        b.angled(WoodPlank, 5.0, 4.0, 45.0);
        b.add(BrickWall, 10.0, 2.0);
        b.add(Ramp, 12.0, 2.25);
        let balls = [
            b.add(kind, 3.2, 7.0),
            b.add(kind, 11.05, 6.0),
            b.add(kind, 0.6, 9.0),
            b.add(kind, 19.4, 9.0),
        ];
        let mut run = b.run();
        run.seconds(20.0);
        for ball in balls {
            let speed = trembling(&mut run, ball, 0.5);
            assert!(speed < 0.8, "{kind:?} at {}: {speed}", run.pos(ball));
        }
    }
}

// --- Machines --------------------------------------------------------------

/// Two conveyors in a row, driven to the right or, by a flipped motor, to the
/// left.
fn conveyor_pair(flip: bool, gap: f32) -> Builder {
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 1.0);
    let motor = if flip {
        b.flipped(Motor, 3.0, 1.0)
    } else {
        b.add(Motor, 3.0, 1.0)
    };
    let first = b.long(Conveyor, 6.0, 3.0, 4.0);
    let second = b.long(Conveyor, 10.0 + gap, 3.0, 4.0);
    b.wire(outlet, motor);
    b.belt(motor, first);
    b.belt(first, second);
    b
}

#[test]
fn conveyors_in_a_row_pass_things_on() {
    for flip in [false, true] {
        for gap in [0.0, 0.1] {
            for kind in movable().filter(|kind| *kind != Balloon) {
                let mut b = conveyor_pair(flip, gap);
                let start = if flip { 11.0 } else { 5.0 };
                let thing = b.add(kind, start, 3.3 + kind.def().size.y * 0.5);
                let mut run = b.run();
                let arrived = run.until(12.0, |run| {
                    let x = run.pos(thing).x;
                    if flip { x < 5.0 } else { x > 11.0 }
                });
                assert!(
                    arrived,
                    "{kind:?}, flipped: {flip}, gap {gap}: stuck at {}",
                    run.pos(thing)
                );
            }
        }
    }
}

#[test]
fn a_conveyor_feeds_a_plank_at_its_height() {
    for kind in BALLS {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.0);
        let motor = b.add(Motor, 3.0, 1.0);
        let conveyor = b.long(Conveyor, 6.0, 3.0, 4.0);
        b.wire(outlet, motor);
        b.belt(motor, conveyor);
        b.long(WoodPlank, 9.5, 3.175, 3.0);
        let ball = b.add(kind, 5.0, 3.3 + radius(kind));
        let mut run = b.run();
        let past = run.until(10.0, |run| run.pos(ball).x > 8.0 + radius(kind));
        assert!(past, "{kind:?} stuck at {}", run.pos(ball));
    }
}

#[test]
fn conveyors_carry_stacks_both_ways() {
    for flip in [false, true] {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.0);
        let motor = if flip {
            b.flipped(Motor, 3.0, 1.0)
        } else {
            b.add(Motor, 3.0, 1.0)
        };
        let conveyor = b.long(Conveyor, 8.0, 3.0, 6.0);
        b.wire(outlet, motor);
        b.belt(motor, conveyor);
        let crates = [0, 1].map(|i| b.add(Crate, 8.0, 3.705 + 0.805 * i as f32));
        let mut run = b.run();
        run.seconds(1.5);
        let [low, high] = crates.map(|id| run.pos(id));
        let way = if flip { -1.0 } else { 1.0 };
        assert!((low.x - 8.0) * way > 0.5, "moved to {low}");
        assert!((high - low - Vec2::new(0.0, 0.8)).length() < 0.15);
        run.seconds(6.0);
        let ends = crates.map(|id| run.pos(id));
        assert!(
            ends.iter().all(|pos| pos.y < 2.0),
            "carried off to {ends:?}"
        );
    }
}

#[test]
fn power_goes_around_a_loop_of_switches_and_starts_elsewhere() {
    // Two switches in series light a lamp and a motor that drives a generator
    // with a lamp of its own.
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 1.0);
    let first = b.add(Switch, 4.0, 0.5);
    let second = b.add(Switch, 6.0, 0.5);
    let motor = b.add(Motor, 9.0, 0.5);
    let generator = b.add(Generator, 12.0, 0.5);
    let lamp = b.add(Lamp, 15.0, 0.6);
    b.wire(outlet, first);
    b.wire(first, second);
    b.wire(second, motor);
    b.belt(motor, generator);
    b.wire(generator, lamp);
    b.add(SteelBall, 4.0, 2.0);
    b.add(SteelBall, 6.0, 8.0);
    b.activate(lamp);
    let mut run = b.run();
    run.seconds(0.8);
    assert!(!run.sim.solved(), "the second switch is still off");
    assert!(run.until(6.0, |run| run.sim.solved()));

    // Switches that only feed each other never come alive.
    let mut b = Builder::new();
    let first = b.add(Switch, 4.0, 0.5);
    let second = b.add(Switch, 6.0, 0.5);
    b.wire(first, second);
    b.wire(second, first);
    b.add(SteelBall, 4.0, 2.0);
    b.add(SteelBall, 6.0, 2.0);
    let mut run = b.run();
    run.seconds(5.0);
    assert!((0..2).all(|link| run.link(link).unwrap().state == 0.0));
}

/// The motor would stop the generator that powers it. This must settle rather
/// than switch on and off many times a second.
#[test]
fn a_motor_against_its_own_generator_jams_for_good() {
    let mut b = Builder::new();
    let wheel = b.add(HamsterWheel, 3.0, 0.9);
    b.add(SteelBall, 3.0, 3.0);
    let generator = b.add(Generator, 6.0, 0.5);
    let motor = b.flipped(Motor, 9.0, 0.5);
    b.belt(wheel, generator);
    b.belt(generator, motor);
    b.wire(generator, motor);
    let mut run = b.run();
    run.seconds(25.0);
    let changes = run.count(|e| matches!(e, SimEvent::PowerChanged { .. }));
    assert!(changes <= 4, "{changes} changes");
    assert_eq!(
        run.count(|e| matches!(e, SimEvent::GearsJammed { .. })),
        1,
        "{:?}",
        run.events
    );
}

#[test]
fn gears_in_a_ring_of_four_turn_and_of_three_jam() {
    let ring = |corners: &[(f32, f32)]| {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.0);
        let motor = b.add(Motor, 3.0, 5.0);
        b.wire(outlet, motor);
        let gears: Vec<u32> = corners
            .iter()
            .map(|(x, y)| b.add(SmallGear, 8.0 + x, 5.0 + y))
            .collect();
        b.belt(motor, gears[0]);
        let mut run = b.run();
        run.seconds(3.0);
        let spins: Vec<f32> = gears.iter().map(|id| run.part(*id).spin).collect();
        (
            spins,
            run.saw(|e| matches!(e, SimEvent::GearsJammed { .. })),
        )
    };
    let distance = pf_core::edit::mesh_distance(SmallGear, SmallGear).unwrap();
    let d = distance;
    let (spins, jammed) = ring(&[(0.0, 0.0), (d, 0.0), (d, d), (0.0, d)]);
    assert!(!jammed);
    assert!(spins[0].abs() > 3.0);
    for i in 0..4 {
        assert!((spins[i] + spins[(i + 1) % 4]).abs() < 0.05, "{spins:?}");
    }
    let (spins, jammed) = ring(&[(0.0, 0.0), (d, 0.0), (d * 0.5, d * 0.75f32.sqrt())]);
    assert!(jammed);
    assert!(spins.iter().all(|spin| spin.abs() < 0.5), "{spins:?}");
}

#[test]
fn a_fan_blows_away_light_things_only() {
    for kind in movable().filter(|kind| *kind != ToyMouse) {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.5);
        let fan = b.add(Fan, 3.0, 0.75);
        b.wire(outlet, fan);
        let thing = b.add(kind, 5.0, kind.def().size.y * 0.5);
        let mut run = b.run();
        run.seconds(10.0);
        let way = run.pos(thing).x - 5.0;
        match kind {
            BowlingBall | SteelBall | Weight | Crate | RobotCat => {
                assert!(way.abs() < 0.05, "{kind:?} moved {way} m");
            }
            _ => assert!(way > 0.4, "{kind:?} moved {way} m"),
        }
    }
}

#[test]
fn a_glove_punches_everything_away() {
    for kind in movable() {
        let mut b = Builder::new();
        b.add(BoxingGlove, 5.0, 0.4);
        b.add(TennisBall, 4.7, 2.0);
        let size = kind.def().size;
        let thing = b.add(kind, 6.0 + size.x * 0.5, size.y * 0.5);
        let start = 6.0 + size.x * 0.5;
        let mut run = b.run();
        run.seconds(3.0);
        assert_eq!(
            run.count(|e| matches!(e, SimEvent::GlovePunched { .. })),
            1,
            "{kind:?}"
        );
        // Balloons may have risen out of reach by then.
        if kind != Balloon {
            let way = run.pos(thing).x - start;
            assert!(way > 0.9, "{kind:?} moved {way} m");
        }
    }
}

/// The mouse is too low to push dominoes over: it kicks their feet away, so
/// that they lean back on it. How many of a row fall depends on the spacing,
/// but the first one is always upset and nothing keeps trembling.
#[test]
fn a_mouse_ploughs_into_dominoes() {
    for gap in [0.4, 0.5, 0.6, 0.7, 0.8] {
        for x in [6.5, 7.0, 7.3] {
            for ball in [TennisBall, SteelBall] {
                let mut b = Builder::new();
                b.add(ToyMouse, 3.0, 0.225);
                b.add(ball, 3.0, 2.0);
                let row = [0, 1, 2, 3, 4, 5].map(|i| b.add(Domino, x + gap * i as f32, 0.5));
                let mut run = b.run();
                let mut lean = 0.0f32;
                run.each(14.0, |run| lean = lean.max(run.part(row[0]).angle.abs()));
                let name = format!("{ball:?}, row at {x} every {gap}");
                assert!(lean > 0.2, "{name}: first domino leaned {lean}");
                for domino in row {
                    let speed = trembling(&mut run, domino, 0.2);
                    assert!(speed < 0.5, "{name}: {speed}");
                }
            }
        }
    }
}

// --- Fire and light --------------------------------------------------------

#[test]
fn explosions_run_through_a_mixed_chain() {
    let mut b = Builder::new();
    b.add(Candle, 1.0, 0.45);
    let first: Vec<u32> = (0..3)
        .map(|i| b.add(Dynamite, 1.5 + 1.5 * i as f32, 0.45))
        .collect();
    let rocket = b.add(Rocket, 6.0, 0.7);
    let cannon = b.add(Cannon, 7.6, 0.6);
    let mut run = b.run();
    run.seconds(20.0);
    for id in first.into_iter().chain([rocket]) {
        assert!(run.find(id).is_none(), "part {id} is still there");
    }
    assert!(run.saw(|e| matches!(e, SimEvent::RocketLaunched { .. })));
    assert_eq!(
        run.count(|e| matches!(e, SimEvent::CannonFired { part, .. } if part.0 == cannon)),
        1
    );
    let lit = |run: &Run, id: u32| {
        run.count(|e| matches!(e, SimEvent::FuseLit { part, .. } if part.0 == id))
    };
    assert_eq!(lit(&run, rocket), 1, "a fuse burns only once");
}

/// A flashlight that is switched on by a ball, some magnifiers and a target.
fn light_chain(flip: bool, magnifiers: usize, target: PartKind) -> (Run, u32) {
    let way = if flip { -1.0 } else { 1.0 };
    let mut b = Builder::new();
    let mut put = |kind, x: f32, y: f32| {
        let mut placed = Placed::new(0, kind, 10.0 + x * way, y);
        placed.flip = flip && kind.def().can_flip;
        b.place(placed)
    };
    put(Flashlight, -4.0, 1.25);
    put(TennisBall, -4.2, 3.0);
    for i in 0..magnifiers {
        put(Magnifier, 1.5 * i as f32, 0.9);
    }
    let x = 1.5 * (magnifiers as f32 - 1.0);
    let id = match target {
        Balloon => put(Balloon, x + 2.0, 1.3),
        Cannon => put(Cannon, x + 2.85, 1.2),
        kind => put(kind, x + 2.0, if kind == Rocket { 1.7 } else { 1.1 }),
    };
    if target != Balloon {
        let height = target.def().size.y;
        let y = b.machine.part(PartId(id)).unwrap().pos.y - 0.5 * height - 0.13;
        let x = b.machine.part(PartId(id)).unwrap().pos.x;
        b.long(WoodPlank, x, y, 2.0);
    }
    (b.run(), id)
}

#[test]
fn magnifiers_light_fuses_even_one_behind_the_other() {
    for flip in [false, true] {
        for target in [Dynamite, Rocket, Cannon] {
            let (mut run, id) = light_chain(flip, 0, target);
            run.seconds(6.0);
            let lit = |run: &Run| {
                run.saw(|e| matches!(e, SimEvent::FuseLit { part, .. } if part.0 == id))
            };
            assert!(!lit(&run), "{target:?} lit without a magnifier");
            for magnifiers in 1..=3 {
                let (mut run, _) = light_chain(flip, magnifiers, target);
                run.seconds(6.0);
                let (mut fresh, id) = light_chain(flip, magnifiers, target);
                fresh.seconds(6.0);
                assert!(
                    fresh.saw(|e| matches!(e, SimEvent::FuseLit { part, .. } if part.0 == id)),
                    "{target:?} behind {magnifiers} magnifiers, flipped: {flip}"
                );
            }
        }
    }
}

/// Light must not get lost, or go round forever, between piled up lenses.
#[test]
fn a_heap_of_magnifiers_is_harmless() {
    let mut b = Builder::new();
    b.add(Flashlight, 4.0, 1.25);
    b.add(TennisBall, 3.8, 3.0);
    for i in 0..30 {
        b.add(Magnifier, 8.0 + 0.01 * (i % 3) as f32, 0.9);
    }
    let mut run = b.run();
    run.seconds(3.0);
    let beams = run.sim.light_beams();
    assert!((2..40).contains(&beams.len()), "{} beams", beams.len());
}

/// The ball used to appear on the other side of whatever was in front.
#[test]
fn a_blocked_cannon_does_not_shoot_through_the_wall() {
    let aim = Vec2::from_angle(35f32.to_radians());
    for kind in [SteelBeam, WoodPlank] {
        for gap in [0.05, 0.2, 0.35, 0.5, 0.8] {
            let mut b = Builder::new();
            b.room.height = 15.0;
            b.long(SteelBeam, 5.0, 2.85, 8.0);
            b.add(Candle, 2.9, 3.45);
            b.add(Cannon, 4.0, 3.6);
            let wall = Vec2::new(3.8, 3.5) + aim * (0.92 + 0.15 + gap);
            b.angled(kind, wall.x, wall.y, 120.0);
            let mut run = b.run();
            assert!(run.until(3.0, |run| {
                run.saw(|e| matches!(e, SimEvent::CannonFired { .. }))
            }));
            let ball = run
                .sim
                .parts()
                .find(|p| p.kind == SteelBall)
                .expect("a ball");
            run.each(1.0, |run| {
                let depth = (run.pos(ball.id.0) - wall).dot(aim);
                assert!(depth < 0.0, "{kind:?} at {gap}: {depth} m behind it");
            });
        }
    }
}

// --- Goals -----------------------------------------------------------------

/// Everything that can be activated can really be activated.
#[test]
fn every_kind_of_part_that_can_be_activated_is() {
    let power_in = |kind: PartKind| {
        kind.def()
            .sockets
            .iter()
            .any(|s| s.kind == SocketKind::PowerIn)
    };
    for kind in PartKind::all().filter(|kind| Goal::can_activate(*kind)) {
        let mut b = Builder::new();
        let y = kind.def().size.y * 0.5 + if kind == Conveyor { 1.0 } else { 0.0 };
        let part = b.add(kind, 8.0, y);
        b.activate(part);
        match kind {
            Dynamite | Rocket | Cannon => {
                let left = kind.def().size.x * 0.5 + 0.25;
                b.add(Candle, 8.0 - left, 0.45);
            }
            Conveyor | SmallGear | LargeGear | Generator | Lift => {
                let outlet = b.add(Outlet, 1.0, 1.0);
                let motor = b.add(Motor, 4.0, 1.5);
                b.wire(outlet, motor);
                b.belt(motor, part);
            }
            Windmill => {
                let outlet = b.add(Outlet, 1.0, 1.5);
                let fan = b.add(Fan, 5.0, y);
                b.wire(outlet, fan);
            }
            SolarPanel => {
                let outlet = b.add(Outlet, 1.0, 1.5);
                let lamp = b.add(Lamp, 6.0, 1.8);
                b.wire(outlet, lamp);
            }
            Switch | Button if power_in(kind) => {
                b.add(SteelBall, 8.0, 4.0);
            }
            RobotCat => {
                b.add(ToyMouse, 10.0, 0.225);
                b.add(SteelBall, 10.0, 2.0);
            }
            _ if power_in(kind) => {
                let outlet = b.add(Outlet, 1.0, 1.0);
                b.wire(outlet, part);
            }
            Scissors => {
                b.add(SteelBall, 7.6, 4.0);
            }
            BoxingGlove | Flashlight => {
                b.add(SteelBall, 7.75, 4.0);
            }
            _ => {
                b.add(SteelBall, 8.0, 4.0);
            }
        }
        let mut run = b.run();
        assert!(!run.sim.solved(), "{kind:?} starts out activated");
        assert!(run.until(10.0, |run| run.sim.solved()), "{kind:?}");
        run.seconds(1.0);
        assert_eq!(run.count(|e| matches!(e, SimEvent::GoalMet { .. })), 1);
    }
}

#[test]
fn everything_destructible_can_be_destroyed() {
    for kind in PartKind::all().filter(|kind| Goal::can_destroy(*kind)) {
        let mut b = Builder::new();
        b.add(Candle, 5.0, 0.45);
        b.add(Dynamite, 5.5, 0.45);
        let half = kind.def().size * 0.5;
        let part = b.add(kind, 6.0 + half.x, half.y);
        if kind == Balloon {
            b.machine.parts.pop();
            b.add(SteelBeam, 7.0, 1.4);
            b.add(Balloon, 6.45, 0.6);
        }
        let part = if kind == Balloon { part + 1 } else { part };
        b.goal(Goal::Destroy { part: PartId(part) });
        let mut run = b.run();
        assert!(run.until(20.0, |run| run.sim.solved()), "{kind:?}");
        assert!(run.find(part).is_none(), "{kind:?}");
    }
}

#[test]
fn inside_collect_and_reach_goals_with_every_thing() {
    // Whatever fits into a basket must count once it is in there.
    for kind in [
        BowlingBall,
        Basketball,
        TennisBall,
        SteelBall,
        Domino,
        Crate,
    ] {
        for container in [Basket, Bucket] {
            if container == Bucket && matches!(kind, Crate | Domino) {
                continue;
            }
            let mut b = Builder::new();
            let height = container.def().size.y;
            let holder = b.add(container, 8.0, height * 0.5);
            let thing = b.add(kind, 8.0, height + kind.def().size.y * 0.5 + 0.3);
            b.goal(Goal::Inside {
                part: PartId(thing),
                container: PartId(holder),
            });
            b.goal(Goal::Collect {
                kind,
                count: 1,
                container: PartId(holder),
            });
            b.goal(Goal::Reach {
                part: PartId(thing),
                min: Vec2::new(7.0, 0.0),
                max: Vec2::new(9.0, height),
            });
            let mut run = b.run();
            assert!(
                run.until(6.0, |run| run.sim.solved()),
                "{kind:?} in {container:?}"
            );
            assert_eq!(run.goal(1).count, 1);
        }
    }
}

/// Belts and wires may not be mixed up with ropes on the way.
#[test]
fn every_link_kind_survives_its_parts_being_destroyed() {
    let mut b = Builder::new();
    b.add(Candle, 5.0, 0.45);
    b.add(Dynamite, 5.5, 0.45);
    let outlet = b.add(Outlet, 2.0, 1.0);
    let motor = b.add(Motor, 8.0, 0.5);
    let gear = b.add(SmallGear, 8.0, 3.0);
    let balloon = b.add(Balloon, 6.2, 2.5);
    let hook = b.add(Hook, 6.2, 0.9);
    b.wire(outlet, motor);
    b.belt(motor, gear);
    let rope = b.link(LinkKind::Rope, (hook, 0), (balloon, 0), &[]);
    let mut run = b.run();
    run.seconds(6.0);
    assert!(run.saw(|e| matches!(e, SimEvent::Explosion { .. })));
    assert!(run.link(rope).is_none(), "the rope went with the balloon");
    assert!(run.part(gear).spin.abs() > 1.0, "the rest keeps working");
}
