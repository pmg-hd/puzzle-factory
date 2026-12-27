//! Electromagnets: what they attract, how far, and that they let go.

mod common;

use common::{Builder, Run};
use pf_core::PartKind::{self, *};
use pf_core::shape::MAGNET_REACH;
use pf_core::{PartId, SimEvent};

fn magnetic() -> Vec<PartKind> {
    PartKind::all().filter(|k| k.is_magnetic()).collect()
}

/// A magnet at the given height with power from the start.
fn powered(b: &mut Builder, x: f32, y: f32, angle: f32) -> u32 {
    let magnet = b.angled(Electromagnet, x, y, angle);
    let outlet = b.add(Outlet, x - 3.0, y);
    b.wire(outlet, magnet);
    magnet
}

fn caught(run: &Run) -> usize {
    run.count(|e| matches!(e, SimEvent::MagnetCaught { .. }))
}

#[test]
fn magnet_lifts_iron_and_nothing_else() {
    for kind in PartKind::all().filter(|k| k.def().dynamic) {
        let mut b = Builder::new();
        let half = kind.def().size.y * 0.5;
        let magnet = powered(&mut b, 10.0, 2.0 * half + 1.5 + 0.375, 0.0);
        let thing = b.add(kind, 10.0, half);
        b.activate(magnet);
        let mut run = b.run();
        run.seconds(3.0);
        assert!(run.goal(0).met);
        assert_eq!(caught(&run), usize::from(kind.is_magnetic()), "{kind:?}");
        if !kind.is_magnetic() {
            assert!(
                kind == Balloon || run.pos(thing).y < half + 0.01,
                "{kind:?}"
            );
            continue;
        }
        assert!(run.pos(thing).y > 1.4 + half, "{kind:?}");
        let place = run.pos(thing);
        run.each(2.0, |r| {
            assert_eq!(r.pos(thing), place, "{kind:?} trembles")
        });
    }
}

#[test]
fn magnet_has_a_clear_limit() {
    for kind in magnetic() {
        for (gap, attracted) in [(MAGNET_REACH - 0.1, true), (MAGNET_REACH + 0.1, false)] {
            let mut b = Builder::new();
            b.add(kind, 10.0, kind.def().size.y * 0.5);
            // What counts is the closest point of the thing itself.
            let outline = pf_core::edit::outline(&b.machine.parts[0]);
            let away = |y: f32| {
                let face = glam::Vec2::new(10.0, y);
                let distances = outline.iter().map(|s| s.signed_distance(face));
                let nearest = distances.fold(f32::INFINITY, f32::min);
                // The handle of a bucket counts as well.
                let bucket = &b.machine.parts[0];
                let handle = (kind == Bucket).then(|| bucket.socket_pos(0).unwrap());
                handle.map_or(nearest, |handle| nearest.min(handle.distance(face)))
            };
            let face = (0..1000)
                .map(|i| i as f32 * 0.005)
                .find(|y| away(*y) >= gap);
            powered(&mut b, 10.0, face.unwrap() + 0.375, 0.0);
            let mut run = b.run();
            run.seconds(3.0);
            assert_eq!(caught(&run) == 1, attracted, "{kind:?} at {gap} m");
        }
    }
    // Nothing happens behind it.
    let mut b = Builder::new();
    powered(&mut b, 10.0, 2.0, 180.0);
    b.add(SteelBall, 10.0, 0.2);
    let mut run = b.run();
    run.seconds(2.0);
    assert_eq!(caught(&run), 0);
}

#[test]
fn magnet_works_in_every_direction() {
    for angle in (0..8).map(|i| i as f32 * 45.0) {
        let mut b = Builder::new();
        let magnet = powered(&mut b, 10.0, 5.0, angle);
        let ahead = b
            .machine
            .part(PartId(magnet))
            .unwrap()
            .to_world(glam::Vec2::NEG_Y)
            - glam::Vec2::new(10.0, 5.0);
        let start = glam::Vec2::new(10.0, 5.0) + ahead * 1.4;
        let ball = b.add(SteelBall, start.x, start.y);
        let mut run = b.run();
        run.seconds(2.0);
        assert_eq!(caught(&run), 1, "at {angle}");
        assert!(run.pos(ball).distance(glam::Vec2::new(10.0, 5.0)) < 0.8);
    }
}

#[test]
fn magnet_lets_go_when_the_power_goes() {
    let mut b = Builder::new();
    let magnet = b.add(Electromagnet, 10.0, 5.0);
    let outlet = b.add(Outlet, 4.0, 5.0);
    let switch = b.add(Switch, 7.0, 3.0);
    b.wire(outlet, switch);
    b.wire(switch, magnet);
    b.long(WoodPlank, 10.0, 3.5, 2.0);
    let ball = b.add(Weight, 10.0, 4.0);
    // One ball switches it on, the next one off.
    b.add(TennisBall, 7.0, 4.5);
    b.add(TennisBall, 7.0, 10.5);
    let mut run = b.run();
    assert!(run.until(2.0, |r| caught(r) == 1));
    let high = run.pos(ball).y;
    assert!(run.until(4.0, |r| {
        r.saw(|e| matches!(e, SimEvent::MagnetReleased { .. }))
    }));
    run.seconds(1.0);
    assert!(run.pos(ball).y < high - 0.2);
    assert_eq!(run.part(magnet).power, 0.0);
}

#[test]
fn magnet_holds_several_things_and_a_punch_frees_them() {
    let mut b = Builder::new();
    let magnet = powered(&mut b, 10.0, 3.0, 0.0);
    let balls: Vec<u32> = (0..6)
        .map(|i| b.add(SteelBall, 9.0 + 0.4 * i as f32, 1.0))
        .collect();
    b.long(WoodPlank, 10.0, 0.6, 4.0);
    let mut run = b.run();
    run.seconds(4.0);
    assert_eq!(caught(&run), 6);
    let places: Vec<_> = balls.iter().map(|b| run.pos(*b)).collect();
    run.seconds(1.0);
    for (ball, place) in balls.iter().zip(places) {
        assert_eq!(run.pos(*ball), place);
        assert!(place.distance(run.pos(magnet)) < 1.9);
    }

    let mut b = Builder::new();
    powered(&mut b, 10.0, 3.0, 0.0);
    let ball = b.add(SteelBall, 10.0, 1.5);
    b.add(BoxingGlove, 9.2, 2.4);
    let trigger = b.add(TennisBall, 8.95, 9.0);
    let _ = trigger;
    let mut run = b.run();
    assert!(run.until(1.0, |r| caught(r) == 1));
    assert!(run.until(3.0, |r| {
        r.saw(|e| matches!(e, SimEvent::GlovePunched { .. }))
    }));
    run.seconds(2.0);
    assert!(run.pos(ball).x > 11.0, "{}", run.pos(ball));
}

#[test]
fn held_things_carry_ropes() {
    let mut b = Builder::new();
    powered(&mut b, 10.0, 5.0, 0.0);
    let bucket = b.add(Bucket, 10.0, 4.0);
    let crate_ = b.add(Crate, 10.0, 0.5);
    let hanging = b.add(Weight, 10.6, 2.0);
    b.rope(bucket, hanging, &[]);
    let mut run = b.run();
    run.seconds(4.0);
    let high = run.pos(hanging);
    assert!(high.y > 1.2, "{high}");
    let place = run.pos(bucket);
    run.each(2.0, |r| {
        assert_eq!(r.pos(bucket), place);
    });
    assert!(run.pos(crate_).is_finite());
}

#[test]
fn two_magnets_do_not_quarrel() {
    let mut b = Builder::new();
    powered(&mut b, 9.4, 3.0, 45.0);
    powered(&mut b, 10.6, 3.0, -45.0);
    let ball = b.add(SteelBall, 10.0, 1.4);
    let mut run = b.run();
    run.seconds(4.0);
    let place = run.pos(ball);
    run.each(1.0, |r| assert!(r.pos(ball).distance(place) < 1e-3));
}

#[test]
fn something_in_between_does_not_make_things_dance() {
    let mut b = Builder::new();
    powered(&mut b, 10.0, 4.0, 0.0);
    b.add(Windmill, 10.0, 2.65);
    let ball = b.add(SteelBall, 10.5, 2.3);
    let mut run = b.run();
    run.seconds(4.0);
    let place = run.pos(ball);
    run.each(2.0, |r| assert!(r.pos(ball).distance(place) < 0.001));
}

#[test]
fn full_bucket_is_lifted_too() {
    for (gap, load) in [(0.5, BowlingBall), (1.5, BowlingBall), (1.5, SteelBall)] {
        let mut b = Builder::new();
        powered(&mut b, 10.0, 1.1 + gap + 0.375, 0.0);
        let bucket = b.add(Bucket, 10.0, 0.55);
        let load = b.add(load, 10.0, 0.06 + load.def().size.y * 0.5);
        let mut run = b.run();
        run.seconds(3.0);
        assert!(run.pos(bucket).y > 0.45 + gap, "{gap}: {}", run.pos(bucket));
        assert!(run.pos(load).y > gap, "{gap}: {}", run.pos(load));
    }
}
