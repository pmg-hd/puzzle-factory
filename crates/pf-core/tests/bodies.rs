//! Balls, structure and other things that just fall, bounce and roll.

mod common;

use common::Builder;
use pf_core::SimEvent;
use pf_core::part::PartKind::{self, *};
use pf_core::sim::MaterialClass;

/// Height that the lowest point of a ball reaches after its first bounce
/// when dropped from 2 m.
fn rebound(kind: PartKind) -> f32 {
    let radius = kind.def().size.x * 0.5;
    let mut b = Builder::new();
    let ball = b.add(kind, 10.0, 2.0 + radius);
    let mut run = b.run();
    assert!(run.until(2.0, |r| r.pos(ball).y < radius + 0.03));
    run.seconds(0.05);
    let mut top = 0.0f32;
    run.each(1.4, |r| top = top.max(r.pos(ball).y - radius));
    top
}

#[test]
fn balls_bounce_according_to_their_material() {
    let heights = [Basketball, TennisBall, SteelBall, BowlingBall].map(rebound);
    println!("rebound heights {heights:?}");
    let [basketball, tennis, steel, bowling] = heights;
    // The height goes with the square of the restitution.
    assert!((1.1..1.4).contains(&basketball));
    assert!((0.8..1.15).contains(&tennis));
    assert!(steel < 0.15);
    assert!(bowling < 0.06);
}

#[test]
fn resting_things_are_silent_and_stay_put() {
    let mut b = Builder::new();
    let kinds = [
        BowlingBall,
        SteelBall,
        Crate,
        Domino,
        Bucket,
        Weight,
        ToyMouse,
        Dynamite,
        Rocket,
    ];
    let ids: Vec<u32> = kinds
        .iter()
        .enumerate()
        .map(|(i, kind)| b.add(*kind, 1.5 + 1.8 * i as f32, kind.def().size.y * 0.5))
        .collect();
    let mut run = b.run();
    run.seconds(1.0);
    let start: Vec<_> = ids.iter().map(|id| run.part(*id)).collect();
    run.events.clear();
    run.seconds(20.0);
    assert_eq!(run.events, []);
    for (id, before) in ids.iter().zip(start) {
        let after = run.part(*id);
        assert!(after.pos.distance(before.pos) < 0.02, "{:?}", after.kind);
        assert!(
            (after.angle - before.angle).abs() < 0.05,
            "{:?}",
            after.kind
        );
    }
    assert!(run.sim.activity() < 0.05);
}

#[test]
fn impacts_are_reported_once_with_their_materials() {
    let mut b = Builder::new();
    b.add(BowlingBall, 5.0, 3.0);
    b.add(SteelBeam, 5.0, 0.5);
    let mut run = b.run();
    run.seconds(1.0);
    let Some(SimEvent::Impact {
        a,
        b,
        strength,
        mass,
        pos,
    }) = run.events.first().copied()
    else {
        panic!("no impact: {:?}", run.events);
    };
    assert_eq!((a, b), (MaterialClass::Metal, MaterialClass::Stone));
    assert!(
        (strength - (2.0f32 * 9.81 * 1.93).sqrt()).abs() < 0.2,
        "{strength}"
    );
    assert_eq!(mass, 7.0);
    assert!((pos.y - 0.65).abs() < 0.05);
    assert!(run.events.len() <= 3, "{:?}", run.events);
}

#[test]
fn balloon_rises_slowly_and_lifts_little() {
    let mut b = Builder::new();
    let free = b.add(Balloon, 3.0, 1.0);
    // Pulls a bucket with a ball that is light or not so light.
    let mut lift = |x: f32, ball: PartKind| {
        let balloon = b.add(Balloon, x, 3.5);
        let bucket = b.add(Bucket, x, 0.55);
        b.rope(balloon, bucket, &[]);
        b.add(ball, x, 0.5);
        bucket
    };
    let light = lift(8.0, TennisBall);
    let heavy = lift(12.0, Basketball);
    let mut run = b.run();
    run.seconds(2.0);
    let before = run.pos(free).y;
    run.seconds(1.0);
    let speed = run.pos(free).y - before;
    assert!((1.2..1.7).contains(&speed), "{speed}");
    run.seconds(20.0);
    assert!(run.pos(free).y > 10.0, "rests under the ceiling");
    assert!(run.pos(light).y > 5.0, "{}", run.pos(light));
    assert!(run.pos(heavy).y < 0.6);
}

#[test]
fn balloon_pops_on_tacks() {
    let mut b = Builder::new();
    let balloon = b.add(Balloon, 5.0, 2.0);
    b.angled(Tacks, 5.0, 5.0, 180.0);
    let mut run = b.run();
    assert!(run.until(5.0, |r| r.find(balloon).is_none()));
    assert!(run.saw(|e| matches!(e, SimEvent::BalloonPopped { part, .. } if part.0 == balloon)));
}

#[test]
fn trampoline_keeps_a_ball_going() {
    for (kind, share) in [(Basketball, 0.8), (BowlingBall, 0.8), (TennisBall, 0.75)] {
        let radius = kind.def().size.x * 0.5;
        let mut b = Builder::new();
        let ball = b.add(kind, 5.0, 3.0 + radius);
        let mat = b.add(Trampoline, 5.0, 0.25);
        b.activate(mat);
        let mut run = b.run();
        assert!(run.until(2.0, |r| {
            r.saw(|e| matches!(e, SimEvent::TrampolineBounce { .. }))
        }));
        assert!(run.goal(0).met);
        let mut deflection = 0.0f32;
        let mut top = 0.0f32;
        run.each(1.6, |r| {
            top = top.max(r.pos(ball).y - radius);
            deflection = deflection.min(r.part(mat).pose);
        });
        assert!(top > 0.5 + 2.5 * share && top < 3.05, "{kind:?} {top}");
        assert!(deflection < -0.03 && deflection > -0.2, "{deflection}");
    }
}

#[test]
fn trampoline_throws_along_its_normal() {
    let mut b = Builder::new();
    let ball = b.add(Basketball, 5.0, 4.0);
    b.angled(Trampoline, 5.0, 1.0, -30.0);
    let mut run = b.run();
    run.seconds(1.3);
    assert!(run.pos(ball).x > 6.5, "{}", run.pos(ball));
}

#[test]
fn slow_landing_still_gets_a_minimum_bounce() {
    let mut b = Builder::new();
    let ball = b.add(BowlingBall, 5.0, 0.5 + 0.42 + 0.05);
    b.add(Trampoline, 5.0, 0.25);
    let mut run = b.run();
    let mut top = 0.0f32;
    run.each(1.0, |r| top = top.max(r.pos(ball).y));
    assert!(top > 0.92 + 0.35, "{top}");
}

#[test]
fn balls_roll_down_a_ramp_and_slide_on_steel() {
    let mut b = Builder::new();
    let ball = b.add(BowlingBall, 6.0, 2.0);
    b.add(Ramp, 5.5, 0.5);
    let mut run = b.run();
    run.seconds(2.5);
    assert!(run.pos(ball).x < 3.0, "{}", run.pos(ball));

    // A crate stays on wood where it slides off steel.
    let slide = |surface: PartKind| {
        let mut b = Builder::new();
        b.angled(surface, 5.0, 2.0, 15.0);
        let a = 15f32.to_radians();
        let offset = 0.55 + 0.01;
        let id = b.angled(Crate, 5.0 - offset * a.sin(), 2.0 + offset * a.cos(), 15.0);
        let mut run = b.run();
        run.seconds(2.0);
        run.pos(id).x
    };
    assert!(slide(WoodPlank) > 4.7);
    assert!(slide(SteelBeam) < 3.0);
}

#[test]
fn bowling_ball_rolls_through_pipe_and_elbow() {
    // Down a sloped pipe.
    let mut b = Builder::new();
    let a = -30f32.to_radians();
    let along = |d: f32| glam::Vec2::new(5.0 + d * a.cos(), 5.0 + d * a.sin());
    b.place(
        pf_core::Placed::new(0, Pipe, 5.0, 5.0)
            .angled(-30.0)
            .with_length(4.0),
    );
    let start = along(-1.8);
    let ball = b.add(BowlingBall, start.x, start.y);
    let mut run = b.run();
    assert!(run.until(3.0, |r| r.pos(ball).x > 7.5), "{}", run.pos(ball));

    // Falls into the elbow's upper opening and leaves sideways. Turned by
    // 180 degrees, the openings are at the right and at the top.
    let mut b = Builder::new();
    b.angled(PipeElbow, 5.0, 2.0, 180.0);
    let ball = b.add(BowlingBall, 5.0 + 0.8 - 0.95, 5.0);
    b.goal(pf_core::Goal::Reach {
        part: pf_core::PartId(ball),
        min: glam::Vec2::new(6.5, 0.0),
        max: glam::Vec2::new(20.0, 3.0),
    });
    let mut run = b.run();
    assert!(
        run.until(3.0, |r| r.goal(0).met) || {
            println!("{}", run.pos(ball));
            false
        }
    );
    assert!(run.sim.solved());
}

#[test]
fn fast_balls_do_not_tunnel() {
    let mut b = Builder::new();
    b.room.height = 40.0;
    let ball = b.add(TennisBall, 5.0, 39.0);
    b.long(WoodPlank, 5.0, 1.0, 6.0);
    let mut run = b.run();
    run.seconds(3.0);
    run.each(3.0, |r| assert!(r.pos(ball).y > 1.2));
}

#[test]
fn dominoes_topple_in_a_row() {
    let mut b = Builder::new();
    b.add(Domino, 5.0, 0.5);
    let ids: Vec<u32> = (1..8)
        .map(|i| b.add(Domino, 5.0 + 0.6 * i as f32, 0.5))
        .collect();
    b.flipped(Ramp, 3.0, 0.5);
    b.add(SteelBall, 2.4, 1.6);
    let mut run = b.run();
    run.seconds(5.0);
    for id in ids {
        let angle = run.part(id).angle;
        assert!(angle < -0.6, "domino {id} still stands: {angle}");
    }
}

#[test]
fn stacked_crates_stand() {
    let mut b = Builder::new();
    let ids: Vec<u32> = (0..5)
        .map(|i| b.add(Crate, 5.0, 0.4 + 0.8 * i as f32))
        .collect();
    let mut run = b.run();
    run.seconds(10.0);
    for (i, id) in ids.iter().enumerate() {
        let pos = run.pos(*id);
        assert!((pos.y - 0.4 - 0.8 * i as f32).abs() < 0.03, "{pos}");
        assert!((pos.x - 5.0).abs() < 0.05, "{pos}");
    }
}
