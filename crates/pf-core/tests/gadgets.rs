//! Boxing glove, mouse, bell, basket and goals.

mod common;

use common::{Builder, Run};
use pf_core::PartKind::{self, *};
use pf_core::{Goal, PartId, Placed, SimEvent};

/// Greatest sideways speed of a part over the coming half second.
fn top_speed(run: &mut Run, id: u32) -> f32 {
    let mut last = run.pos(id);
    let mut top = 0.0f32;
    run.each(0.5, |r| {
        let pos = r.pos(id);
        let speed = (pos.x - last.x) * 120.0;
        if speed.abs() > top.abs() {
            top = speed;
        }
        last = pos;
    });
    top
}

#[test]
fn boxing_glove_punches_once() {
    for flip in [false, true] {
        let side = if flip { -1.0 } else { 1.0 };
        let speed = |kind: PartKind| {
            let mut b = Builder::new();
            let glove = b.add(BoxingGlove, 10.0, 0.4);
            b.machine.parts.last_mut().unwrap().flip = flip;
            let half = kind.def().size * 0.5;
            let target = b.add(kind, 10.0 + side * (0.75 + half.x), half.y);
            b.add(SteelBall, 10.0 - side * 0.3, 2.0);
            b.activate(glove);
            let mut run = b.run();
            assert!(run.until(1.0, |r| {
                r.saw(|e| matches!(e, SimEvent::GlovePunched { .. }))
            }));
            assert!(run.goal(0).met);
            let speed = top_speed(&mut run, target);
            assert!(run.part(glove).pose > 0.3);
            run.seconds(3.0);
            assert_eq!(run.part(glove).pose, 0.0);
            assert_eq!(run.count(|e| matches!(e, SimEvent::GlovePunched { .. })), 1);
            speed * side
        };
        let bowling = speed(BowlingBall);
        assert!((4.5..5.5).contains(&bowling), "{bowling}");
        let light = speed(Basketball);
        assert!((8.0..10.0).contains(&light), "{light}");
        let tennis = speed(TennisBall);
        assert!((8.0..10.0).contains(&tennis), "{tennis}");
    }
}

#[test]
fn mouse_runs_and_turns_around_at_walls() {
    let mut b = Builder::new();
    let mouse = b.add(ToyMouse, 15.0, 0.225);
    b.add(TennisBall, 15.0, 2.0);
    b.activate(mouse);
    let mut run = b.run();
    run.seconds(0.3);
    assert!(!run.goal(0).met);
    run.seconds(1.0);
    assert!(run.goal(0).met);
    let before = run.pos(mouse).x;
    run.seconds(1.0);
    let speed = run.pos(mouse).x - before;
    assert!((1.7..2.2).contains(&speed), "{speed}");
    assert!(!run.part(mouse).flip);
    run.seconds(4.0);
    assert!(run.part(mouse).flip, "turned at the wall");
    let back = run.pos(mouse).x;
    assert!(back < 19.0);
    run.seconds(8.0);
    let stopped = run.pos(mouse).x;
    assert!(stopped < back - 3.0);
    run.seconds(2.0);
    assert!(
        (run.pos(mouse).x - stopped).abs() < 0.1,
        "clockwork has run down"
    );
    assert!(run.part(mouse).angle.abs() < 0.1);
    assert_eq!(run.count(|e| matches!(e, SimEvent::MouseStarted { .. })), 1);
}

#[test]
fn mouse_upsets_dominoes_and_climbs_gentle_slopes() {
    let mut b = Builder::new();
    b.add(ToyMouse, 3.0, 0.225);
    b.add(TennisBall, 3.0, 2.0);
    let domino = b.add(Domino, 6.0, 0.5);
    b.place(
        Placed::new(0, WoodPlank, 14.0, 3.0)
            .angled(15.0)
            .with_length(6.0),
    );
    let climber = b.angled(ToyMouse, 12.5, 2.97, 15.0);
    b.add(TennisBall, 12.5, 4.0);
    let mut run = b.run();
    run.seconds(2.0);
    assert!(run.pos(climber).y > 3.6, "{}", run.pos(climber));
    run.seconds(2.0);
    assert!(run.part(domino).angle.abs() > 0.5);
}

#[test]
fn bell_rings_when_hit_but_not_when_touched() {
    let ring = |height: f32| {
        let mut b = Builder::new();
        let bell = b.add(Bell, 5.0, 2.0);
        b.add(TennisBall, 5.05, 2.7 + height);
        b.activate(bell);
        let mut run = b.run();
        run.seconds(0.6);
        run.events
            .iter()
            .find_map(|e| match e {
                SimEvent::BellRung { strength, .. } => Some(*strength),
                _ => None,
            })
            .inspect(|_| assert!(run.goal(0).met))
    };
    assert_eq!(ring(0.02), None);
    let strength = ring(1.0).expect("rings");
    assert!((4.0..5.0).contains(&strength), "{strength}");
}

#[test]
fn basket_holds_a_ball_until_the_goal_is_met() {
    let mut b = Builder::new();
    let basket = b.add(Basket, 5.0, 0.55);
    let ball = b.add(Basketball, 5.0, 2.0);
    b.goal(Goal::Inside {
        part: PartId(ball),
        container: PartId(basket),
    });
    // Passes through the inner area too quickly to count.
    let other = b.add(Basket, 10.0, 0.55);
    b.goal(Goal::Inside {
        part: PartId(ball),
        container: PartId(other),
    });
    let mut run = b.run();
    assert!(run.until(0.6, |r| r.pos(ball).y < 1.0));
    let entered = run.sim.time();
    assert!(!run.goal(0).met);
    assert!(run.until(5.0, |r| r.goal(0).met));
    assert!(run.sim.time() - entered > 0.45);
    assert!(!run.goal(1).met && !run.sim.solved());
    assert_eq!(
        run.count(|e| matches!(e, SimEvent::GoalMet { index: 0 })),
        1
    );
}

#[test]
fn collect_counts_what_is_inside_right_now() {
    let mut b = Builder::new();
    let basket = b.add(Basket, 5.0, 0.55);
    for i in 0..3 {
        b.add(TennisBall, 4.7 + 0.3 * i as f32, 1.5 + 0.5 * i as f32);
    }
    b.add(BowlingBall, 12.0, 1.0);
    b.goal(Goal::Collect {
        kind: TennisBall,
        count: 3,
        container: PartId(basket),
    });
    b.goal(Goal::Collect {
        kind: BowlingBall,
        count: 1,
        container: PartId(basket),
    });
    let mut run = b.run();
    run.seconds(4.0);
    assert!(run.goal(0).met);
    assert_eq!((run.goal(0).count, run.goal(1).count), (3, 0));
    assert!(!run.goal(1).met);
}

#[test]
fn a_bucket_is_a_container_too_and_keeps_its_load() {
    let mut b = Builder::new();
    let hook = b.add(Hook, 5.0, 8.0);
    let bucket = b.add(Bucket, 5.0, 4.0);
    b.rope(hook, bucket, &[]);
    let ball = b.add(BowlingBall, 5.0, 6.0);
    b.goal(Goal::Inside {
        part: PartId(ball),
        container: PartId(bucket),
    });
    let mut run = b.run();
    run.seconds(5.0);
    assert!(run.sim.solved(), "{} {}", run.pos(ball), run.pos(bucket));
    assert_eq!(run.count(|e| matches!(e, SimEvent::Solved)), 1);
}

#[test]
fn reach_and_flashlight_goals() {
    let mut b = Builder::new();
    let ball = b.add(TennisBall, 5.0, 5.0);
    b.goal(Goal::Reach {
        part: PartId(ball),
        min: glam::Vec2::new(4.0, 2.0),
        max: glam::Vec2::new(6.0, 3.0),
    });
    let mut run = b.run();
    assert!(run.until(2.0, |r| r.goal(0).met));
    assert!((2.5..3.01).contains(&run.pos(ball).y));
    // Leaving the area does not take the goal back.
    run.seconds(1.0);
    assert!(run.sim.solved());
}
