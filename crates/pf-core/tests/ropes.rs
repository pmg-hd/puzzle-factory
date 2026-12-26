//! Ropes, pulleys and everything that hangs from them.

mod common;

use common::{Builder, length};
use glam::Vec2;
use pf_core::PartKind::*;
use pf_core::{LinkKind, SimEvent};

#[test]
fn hanging_weight_does_not_stretch_the_rope() {
    let mut b = Builder::new();
    let hook = b.add(Hook, 5.0, 8.0);
    let weight = b.add(Weight, 5.0, 4.0);
    let rope = b.rope(hook, weight, &[]);
    let mut run = b.run();
    let start = run.pos(weight);
    run.each(20.0, |r| {
        assert!(r.pos(weight).distance(start) < 0.02, "{}", r.pos(weight));
    });
    let view = run.link(rope).unwrap();
    assert_eq!(view.kind, LinkKind::Rope);
    assert!(view.state > 0.95);
    assert!(run.sim.activity() < 0.1);
}

#[test]
fn pendulum_keeps_its_length() {
    let mut b = Builder::new();
    let hook = b.add(Hook, 10.0, 9.0);
    let weight = b.add(Weight, 6.0, 8.0);
    let rope = b.rope(hook, weight, &[]);
    let mut run = b.run();
    let initial = length(&run.link(rope).unwrap().points);
    let mut reach = 0.0f32;
    run.each(10.0, |r| {
        let now = length(&r.link(rope).unwrap().points);
        assert!((now - initial).abs() < 0.05, "{now} instead of {initial}");
        reach = reach.max(r.pos(weight).x);
        assert!(r.pos(weight).y < 8.1, "gains no energy");
    });
    assert!(reach > 12.0, "{reach}");
}

/// Two loads on one rope over the given pulleys.
fn balance(left: pf_core::PartKind, right: pf_core::PartKind, pulleys: &[Vec2]) -> (Vec2, Vec2) {
    let mut b = Builder::new();
    let first = b.add(left, 5.0, 3.0);
    let via: Vec<u32> = pulleys.iter().map(|p| b.add(Pulley, p.x, p.y)).collect();
    let x = pulleys.last().unwrap().x + 0.35;
    let second = b.add(right, x, 3.0);
    let rope = b.rope(first, second, &via);
    let mut run = b.run();
    let initial = length(&run.link(rope).unwrap().points);
    run.each(8.0, |r| {
        let now = length(&r.link(rope).unwrap().points);
        assert!(now < initial + 0.03, "{now} instead of {initial}");
        for id in [first, second] {
            let pos = r.pos(id);
            assert!(pos.y < 9.5 && pos.y > 0.2, "{pos}");
        }
    });
    (run.pos(first), run.pos(second))
}

#[test]
fn heavy_side_goes_down_over_pulleys() {
    let one = [Vec2::new(5.35, 7.0)];
    let three = [
        Vec2::new(5.35, 6.0),
        Vec2::new(6.9, 4.6),
        Vec2::new(8.4, 6.0),
    ];
    for pulleys in [&one[..], &three[..]] {
        let (weight, bucket) = balance(Weight, Bucket, pulleys);
        assert!(weight.y < 1.0, "{weight}");
        assert!(bucket.y > 4.4, "{bucket}");
        let (bucket, weight) = balance(Bucket, Weight, pulleys);
        assert!(weight.y < 1.0 && bucket.y > 4.4);
        // Equal loads stay where they are.
        let (a, b) = balance(Weight, Weight, pulleys);
        assert!(
            (a.y - 3.0).abs() < 0.1 && (b.y - 3.0).abs() < 0.1,
            "{a} {b}"
        );
    }
}

#[test]
fn pulleys_turn_with_the_rope() {
    let mut b = Builder::new();
    let weight = b.add(Weight, 5.0, 3.0);
    // The rope turns right over the first wheel and left below the second.
    let over = b.add(Pulley, 5.35, 6.0);
    let under = b.add(Pulley, 6.9, 4.6);
    let last = b.add(Pulley, 8.4, 6.0);
    let bucket = b.add(Bucket, 8.75, 3.0);
    b.rope(weight, bucket, &[over, under, last]);
    let mut run = b.run();
    let start = run.pos(weight).y;
    run.each(1.0, |_| {});
    let fallen = start - run.pos(weight).y;
    assert!(fallen > 0.3, "{fallen}");
    let spin = |id| run.part(id).spin;
    // The weight on the left pulls the first wheel counter-clockwise.
    let expected = fallen / pf_core::shape::PULLEY_RADIUS;
    for (id, sign) in [(over, 1.0), (under, -1.0), (last, 1.0)] {
        let turned = spin(id) * sign;
        assert!(
            (turned - expected).abs() < 0.1 * expected,
            "{turned} instead of {expected}"
        );
    }
}

#[test]
fn bucket_carries_a_bowling_ball_and_lifts_a_weight_when_fuller() {
    let mut b = Builder::new();
    let bucket = b.add(Bucket, 5.0, 3.0);
    let pulley = b.add(Pulley, 5.35, 6.5);
    let weight = b.add(Weight, 5.7, 0.4);
    b.rope(bucket, weight, &[pulley]);
    let ball = b.add(BowlingBall, 5.0, 4.6);
    let mut run = b.run();
    // The impact tears the weight up, but 7 kg cannot hold it.
    run.seconds(10.0);
    assert!(
        (run.pos(bucket).y - 3.0).abs() < 0.15,
        "{}",
        run.pos(bucket)
    );
    assert!(run.pos(ball).distance(run.pos(bucket)) < 0.4);

    let mut b = Builder::new();
    let bucket = b.add(Bucket, 5.0, 3.0);
    let pulley = b.add(Pulley, 5.35, 6.5);
    let weight = b.add(Weight, 5.7, 0.4);
    b.rope(bucket, weight, &[pulley]);
    for i in 0..3 {
        let side = if i % 2 == 0 { -0.15 } else { 0.15 };
        b.add(SteelBall, 5.0 + side, 2.8 + 0.42 * i as f32);
    }
    let mut run = b.run();
    run.seconds(4.0);
    assert!(run.pos(weight).y > 2.0, "{}", run.pos(weight));
}

#[test]
fn slack_rope_sags_and_then_pulls_taut() {
    let mut b = Builder::new();
    let hook = b.add(Hook, 5.0, 6.0);
    let bucket = b.add(Bucket, 8.0, 6.0);
    b.add(WoodPlank, 9.0, 4.0);
    let rope = b.rope(hook, bucket, &[]);
    let weight = b.add(Weight, 13.0, 7.5);
    let other = b.add(Hook, 12.0, 6.0);
    let second = b.rope(other, weight, &[]);
    let mut run = b.run();
    run.seconds(0.4);
    // The weight falls past its hook with a loose rope.
    let loose = run.link(second).unwrap();
    assert!(loose.state < 0.5, "{}", loose.state);
    let [a, .., b] = loose.points[..] else {
        panic!("no polyline")
    };
    let low = loose.points.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    assert!(low < a.y.min(b.y) - 0.1, "it sags");
    run.seconds(3.0);
    assert!(
        run.saw(|e| matches!(e, SimEvent::RopeTaut { link, strength, .. }
        if *link == second && *strength > 3.0))
    );
    assert!(run.link(rope).is_some());
    assert!(run.pos(weight).y > 2.0);
}

#[test]
fn scissors_cut_a_rope() {
    for flip in [false, true] {
        let mut b = Builder::new();
        let hook = b.add(Hook, 5.0, 8.0);
        let weight = b.add(Weight, 5.0, 2.5);
        let rope = b.rope(hook, weight, &[]);
        let side = if flip { 1.0 } else { -1.0 };
        let scissors = b.add(Scissors, 5.0 + side * 0.35, 5.0);
        b.machine.parts.last_mut().unwrap().flip = flip;
        b.add(SteelBall, 5.0 + side * 0.75, 7.0);
        b.activate(scissors);
        let mut run = b.run();
        assert!(run.until(1.0, |r| r.link(rope).is_none()));
        assert!(run.goal(0).met);
        assert!(run.saw(|e| matches!(e, SimEvent::ScissorsSnapped { .. })));
        assert!(run.saw(
            |e| matches!(e, SimEvent::RopeCut { link, pos } if *link == rope && (pos.y - 5.0).abs() < 0.4)
        ));
        assert_eq!(run.count(|e| matches!(e, SimEvent::LinkRemoved { .. })), 1);
        run.seconds(2.0);
        assert!(run.pos(weight).y < 0.45);
        assert!(run.part(scissors).pose > 0.99);
    }
}

#[test]
fn candle_burns_a_rope_after_a_moment() {
    let mut b = Builder::new();
    let hook = b.add(Hook, 3.0, 5.0);
    let pulley = b.add(Pulley, 8.0, 5.4);
    let bucket = b.add(Bucket, 8.35, 3.0);
    let rope = b.rope(hook, bucket, &[pulley]);
    // The rope runs level at y = 4.9 to 5.65; put the flame across it.
    b.add(Candle, 4.0, 4.7);
    let mut run = b.run();
    assert!(run.until(3.0, |r| r.link(rope).is_none()));
    assert!((0.4..0.7).contains(&run.sim.time()), "{}", run.sim.time());
}

#[test]
fn rocket_tows_a_rope() {
    let mut b = Builder::new();
    let rocket = b.add(Rocket, 5.3, 3.7);
    b.add(WoodPlank, 6.6, 2.87);
    b.add(Candle, 4.95, 2.95);
    let bucket = b.add(Bucket, 7.2, 3.55);
    let rope = b.link(LinkKind::Rope, (rocket, 0), (bucket, 0), &[]);
    let mut run = b.run();
    let mut top = 0.0f32;
    run.each(2.5, |r| top = top.max(r.pos(bucket).y));
    assert!(run.saw(|e| matches!(e, SimEvent::RocketLaunched { .. })));
    assert!(top > 7.0, "{top} {:?}", run.events);
    assert!(!run.saw(|e| matches!(e, SimEvent::RopeCut { link, .. } if *link == rope)));
}

#[test]
fn rope_works_on_a_seesaw() {
    // The weight pulls up the low end over a pulley.
    let mut b = Builder::new();
    let seesaw = b.add(Seesaw, 8.0, 0.5);
    let pulley = b.add(Pulley, 6.5, 7.0);
    let weight = b.add(Weight, 6.95, 4.0);
    b.link(LinkKind::Rope, (seesaw, 0), (weight, 0), &[pulley]);
    let mut run = b.run();
    assert!(run.part(seesaw).pose > 0.3);
    run.seconds(3.0);
    assert!(run.part(seesaw).pose < -0.28, "{}", run.part(seesaw).pose);
    // Held by the stop, the weight hangs in the air.
    let y = run.pos(weight).y;
    assert!(y > 2.0 && y < 3.6, "{y}");
    run.seconds(10.0);
    assert!((run.pos(weight).y - y).abs() < 0.02);
}

#[test]
fn rope_between_two_bodies_in_the_air() {
    let mut b = Builder::new();
    let balloon = b.add(Balloon, 5.0, 6.0);
    let bucket = b.add(Bucket, 5.0, 3.0);
    let rope = b.rope(balloon, bucket, &[]);
    let mut run = b.run();
    run.each(15.0, |r| {
        let points = r.link(rope).unwrap().points;
        assert!(length(&points) < 2.0);
    });
}
