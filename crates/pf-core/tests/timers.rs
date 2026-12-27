//! Kitchen timers: power later.

mod common;

use common::Builder;
use pf_core::PartKind::*;
use pf_core::SimEvent;
use pf_core::sim::{TIMER_DELAY, TIMER_POWERS, TIMER_TIME};

#[test]
fn timer_gives_power_after_a_while() {
    let mut b = Builder::new();
    let timer = b.add(Timer, 10.0, 0.5);
    let lamp = b.add(Lamp, 13.0, 4.0);
    b.wire(timer, lamp);
    b.add(TennisBall, 10.0, 2.0);
    b.activate(lamp);
    let mut run = b.run();
    assert_eq!(run.part(timer).pose, 0.0);
    assert!(run.until(1.0, |r| {
        r.saw(|e| matches!(e, SimEvent::TimerStarted { .. }))
    }));
    let start = run.sim.time();
    assert!(run.until(6.0, |r| r.part(lamp).power > 0.0));
    let delay = run.sim.time() - start;
    assert!((delay - TIMER_DELAY).abs() < 0.05, "{delay}");
    assert!((run.part(timer).pose - TIMER_POWERS).abs() < 0.01);
    assert!(run.goal(0).met);
    assert!(run.until(10.0, |r| r.part(timer).pose == 0.0));
    let total = run.sim.time() - start;
    assert!((total - TIMER_TIME).abs() < 0.05, "{total}");
    run.seconds(1.0);
    assert_eq!(run.part(lamp).power, 0.0);
    let ticks: Vec<u32> = run
        .events
        .iter()
        .filter_map(|e| match e {
            SimEvent::TimerTicked { left, .. } => Some(*left),
            _ => None,
        })
        .collect();
    assert_eq!(ticks, (0..TIMER_TIME as u32).rev().collect::<Vec<_>>());
    // The bouncing ball and what lies on top do not start it again.
    run.seconds(20.0);
    assert_eq!(run.count(|e| matches!(e, SimEvent::TimerStarted { .. })), 1);
}

#[test]
fn timer_needs_no_outlet_and_can_run_again() {
    let mut b = Builder::new();
    let first = b.add(Timer, 4.0, 0.5);
    b.add(TennisBall, 4.0, 2.0);
    // Its power moves a conveyor that drops a ball on the second one.
    let motor = b.add(Motor, 6.0, 5.5);
    let belt = b.long(Conveyor, 10.0, 5.5, 3.0);
    b.wire(first, motor);
    b.belt(motor, belt);
    b.add(BowlingBall, 10.0, 6.1);
    let second = b.add(Timer, 12.7, 0.5);
    b.activate(second);
    let mut run = b.run();
    assert!(run.until(20.0, |r| r.goal(0).met));
}

#[test]
fn boxes_leaning_on_a_timer_do_not_start_it() {
    let mut b = Builder::new();
    b.add(Timer, 10.0, 0.5);
    b.add(Crate, 11.01, 0.5);
    let mut run = b.run();
    run.seconds(3.0);
    assert!(!run.saw(|e| matches!(e, SimEvent::TimerStarted { .. })));
}
