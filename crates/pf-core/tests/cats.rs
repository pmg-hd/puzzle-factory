//! The robot cat: mice, noise and what is in the way.

mod common;

use common::{Builder, Run};
use pf_core::PartKind::{self, *};
use pf_core::sim::CatMood;
use pf_core::{Placed, SimEvent};

const FLOOR: f32 = 0.45;
const MOUSE: f32 = 0.225;

/// A mouse on the floor that a falling ball winds up.
fn wound_mouse(b: &mut Builder, x: f32, flip: bool) -> u32 {
    let mouse = if flip {
        b.flipped(ToyMouse, x, MOUSE)
    } else {
        b.add(ToyMouse, x, MOUSE)
    };
    b.add(TennisBall, x, 1.5);
    mouse
}

fn moods(run: &Run) -> Vec<CatMood> {
    run.events
        .iter()
        .filter_map(|e| match e {
            SimEvent::CatMoodChanged { mood, .. } => Some(*mood),
            _ => None,
        })
        .collect()
}

#[test]
fn cat_hunts_a_mouse_and_goes_to_sleep_again() {
    use CatMood::*;
    for flip in [false, true] {
        let side = if flip { -1.0 } else { 1.0 };
        let mut b = Builder::new();
        let cat = if flip {
            b.flipped(RobotCat, 10.0, FLOOR)
        } else {
            b.add(RobotCat, 10.0, FLOOR)
        };
        let mouse = wound_mouse(&mut b, 10.0 + side * 2.0, flip);
        b.activate(cat);
        let mut run = b.run();
        assert_eq!(run.part(cat).mood(), Some(Asleep));
        assert!(run.until(12.0, |r| r.part(cat).mood() == Some(Pleased)));
        assert!(run.goal(0).met);
        assert!((run.pos(cat).x - 10.0) * side > 1.0);
        run.seconds(4.0);
        assert_eq!(moods(&run), [Alert, Chasing, Pleased, Asleep]);
        // The mouse stands still, so the cat sleeps on.
        assert_eq!(run.part(mouse).power, 0.0);
        run.seconds(5.0);
        assert_eq!(run.part(cat).mood(), Some(Asleep));
    }
}

#[test]
fn cat_does_not_see_behind_it_or_through_walls() {
    let mut b = Builder::new();
    let cat = b.add(RobotCat, 10.0, FLOOR);
    wound_mouse(&mut b, 7.5, true);
    let mut run = b.run();
    run.seconds(1.5);
    assert_eq!(run.part(cat).mood(), Some(CatMood::Asleep), "behind");

    let mut b = Builder::new();
    let cat = b.add(RobotCat, 10.0, FLOOR);
    b.angled(WoodPlank, 11.5, 1.0, 90.0);
    wound_mouse(&mut b, 13.0, true);
    let mut run = b.run();
    run.seconds(3.0);
    assert_eq!(run.part(cat).mood(), Some(CatMood::Asleep), "wall");

    let mut b = Builder::new();
    let cat = b.add(RobotCat, 5.0, FLOOR);
    wound_mouse(&mut b, 12.0, false);
    let mut run = b.run();
    run.seconds(3.0);
    assert_eq!(run.part(cat).mood(), Some(CatMood::Asleep), "far away");
}

#[test]
fn bell_scares_the_cat_away_from_it() {
    for side in [-1.0f32, 1.0] {
        let mut b = Builder::new();
        let cat = b.add(RobotCat, 10.0, FLOOR);
        b.add(Bell, 10.0 + side * 2.0, 2.0);
        b.add(SteelBall, 10.0 + side * 2.0, 4.0);
        b.activate(cat);
        let mut run = b.run();
        run.seconds(6.0);
        let way = (run.pos(cat).x - 10.0) * -side;
        assert!((4.0..9.6).contains(&way), "{way}");
        assert!(run.goal(0).met);
        assert!(moods(&run).contains(&CatMood::Scared));
        run.seconds(6.0);
        assert_eq!(run.part(cat).mood(), Some(CatMood::Asleep));
    }
}

#[test]
fn cat_pushes_what_it_is_strong_enough_for() {
    let pushed = |kind: PartKind| {
        let mut b = Builder::new();
        b.add(RobotCat, 5.0, FLOOR);
        let half = kind.def().size * 0.5;
        let thing = b.add(kind, 7.0, half.y);
        b.add(Bell, 4.0, 2.0);
        b.add(SteelBall, 4.0, 4.0);
        let mut run = b.run();
        run.seconds(5.0);
        run.pos(thing).x - 7.0
    };
    for kind in [
        Crate,
        BowlingBall,
        Basketball,
        SteelBall,
        TennisBall,
        Domino,
        Bucket,
    ] {
        assert!(pushed(kind) > 1.0, "{kind:?}: {}", pushed(kind));
    }
    assert!(pushed(Weight) < 0.7, "{}", pushed(Weight));
}

#[test]
fn bumped_cat_only_looks_around() {
    let mut b = Builder::new();
    let cat = b.add(RobotCat, 10.0, FLOOR);
    b.add(Basketball, 10.0, 4.0);
    let mut run = b.run();
    run.seconds(6.0);
    assert_eq!(moods(&run)[..2], [CatMood::Alert, CatMood::Asleep]);
    assert!((run.pos(cat).x - 10.0).abs() < 0.2);
}

#[test]
fn cat_gets_on_its_paws_again() {
    for angle in [90.0, 180.0, -90.0] {
        let mut b = Builder::new();
        let cat = b.angled(RobotCat, 10.0, 1.0, angle);
        let mut run = b.run();
        run.seconds(4.0);
        let lean = run.part(cat).angle.sin().abs() + (1.0 - run.part(cat).angle.cos());
        assert!(lean < 0.02, "{angle}: {}", run.part(cat).angle.to_degrees());
    }
}

#[test]
fn cat_lies_still() {
    let mut b = Builder::new();
    let cat = b.add(RobotCat, 10.0, FLOOR);
    b.add(Fan, 8.0, 0.75);
    let mut run = b.run();
    run.seconds(1.0);
    let place = run.pos(cat);
    run.each(3.0, |r| assert!(r.pos(cat).distance(place) < 1e-3));
}

#[test]
fn caught_mouse_stays_caught() {
    // It runs towards the cat, which bumps into it at full speed.
    let mut b = Builder::new();
    b.add(RobotCat, 6.0, FLOOR);
    let mouse = wound_mouse(&mut b, 10.5, true);
    let mut run = b.run();
    let pleased = |r: &Run| {
        r.saw(|e| matches!(e, SimEvent::CatMoodChanged { mood, .. } if *mood == CatMood::Pleased))
    };
    assert!(run.until(6.0, pleased));
    run.seconds(8.0);
    assert_eq!(run.count(|e| matches!(e, SimEvent::MouseStarted { .. })), 1);
    assert_eq!(run.part(mouse).power, 0.0);
}

#[test]
fn cat_climbs_a_ramp_and_pushes_a_ball_up() {
    for ball in [None, Some(TennisBall), Some(SteelBall), Some(BowlingBall)] {
        let mut b = Builder::new();
        let cat = b.add(RobotCat, 5.0, FLOOR);
        b.add(Bell, 3.5, 2.0);
        b.add(SteelBall, 3.4, 3.6);
        b.add(Ramp, 9.0, 0.5);
        let ball = ball.map(|kind| b.add(kind, 6.5, kind.def().size.y * 0.5));
        let mut run = b.run();
        let mut top = 0.0f32;
        run.each(5.0, |r| top = top.max(r.pos(cat).y));
        assert!(top > 1.1, "{ball:?}: the cat got to {top}");
        if let Some(ball) = ball {
            assert!(run.pos(ball).x > 10.5, "{}", run.pos(ball));
        }
    }
}

#[test]
fn cat_does_not_get_wedged() {
    // The opening of a pipe is a little too low for it, and the foot of a timer
    // tempts it to rear up.
    for (kind, y) in [(Pipe, 0.6), (Timer, 0.5)] {
        let mut b = Builder::new();
        let cat = b.add(RobotCat, 5.0, FLOOR);
        b.add(Bell, 3.4, 2.2);
        b.add(SteelBall, 3.4, 4.0);
        b.add(kind, 7.5, y);
        let mut run = b.run();
        let mut last = run.pos(cat);
        run.each(8.0, |r| {
            let speed = r.pos(cat).distance(last) * 120.0;
            assert!(speed < 4.0, "{kind:?} throws it with {speed} m/s");
            last = r.pos(cat);
        });
        assert!(run.part(cat).angle.abs() < 0.05, "{kind:?}");
        assert_eq!(run.part(cat).mood(), Some(CatMood::Asleep));
    }
}

#[test]
fn a_noise_wakes_a_cat_that_has_slept_for_long() {
    let mut b = Builder::new();
    b.room.height = 11.25;
    let cat = b.add(RobotCat, 8.0, FLOOR);
    b.add(Bell, 10.0, 0.5);
    // A long way for the ball that rings it.
    b.add(SteelBall, 14.5, 6.1);
    b.place(
        Placed::new(0, WoodPlank, 16.25, 5.0)
            .with_length(5.0)
            .angled(-15.0),
    );
    b.place(
        Placed::new(0, WoodPlank, 17.0, 2.25)
            .with_length(6.0)
            .angled(15.0),
    );
    let mut run = b.run();
    let rung = |r: &Run| r.saw(|e| matches!(e, SimEvent::BellRung { .. }));
    assert!(run.until(12.0, rung));
    assert!(run.sim.time() > 4.0, "{}", run.sim.time());
    run.seconds(2.0);
    assert_eq!(run.part(cat).mood(), Some(CatMood::Scared));
    run.seconds(4.0);
    assert!(run.pos(cat).x < 2.0, "{}", run.pos(cat));
}

#[test]
fn a_noise_turns_a_cat_round_at_full_speed() {
    // The mouse runs past the bell and the cat, right behind it, hits it.
    for place in 0..12 {
        let bell = 13.5 + 0.25 * place as f32;
        let mut b = Builder::new();
        let cat = b.add(RobotCat, 10.0, FLOOR);
        wound_mouse(&mut b, 12.5, false);
        b.add(Bell, bell, 0.5);
        let mut run = b.run();
        let scared = |r: &Run| r.part(cat).mood() == Some(CatMood::Scared);
        assert!(run.until(6.0, scared), "{bell}");
        let from = run.pos(cat).x;
        run.seconds(3.2);
        let way = from - run.pos(cat).x;
        assert!(way > 5.0, "bell at {bell}: it fled {way} m");
    }
}
