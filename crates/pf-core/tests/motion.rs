//! Shafts, belts, gears, conveyors, wind and electricity.

mod common;

use common::{Builder, Run};
use pf_core::PartKind::{self, *};
use pf_core::SimEvent;
use pf_core::edit::mesh_distance;

/// Turning speed of a part's shaft over the next half second.
fn turning(run: &mut Run, id: u32) -> f32 {
    let before = run.part(id).spin;
    run.seconds(0.5);
    (run.part(id).spin - before) / 0.5
}

#[test]
fn powered_motor_drives_a_conveyor() {
    for flip in [false, true] {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.0);
        let motor = b.add(Motor, 3.0, 1.0);
        b.machine.parts.last_mut().unwrap().flip = flip;
        let conveyor = b.long(Conveyor, 7.0, 3.0, 4.0);
        let wire = b.wire(outlet, motor);
        let belt = b.belt(motor, conveyor);
        let crate_ = b.add(Crate, 7.0, 3.71);
        b.activate(conveyor);
        b.activate(motor);
        let mut run = b.run();
        run.seconds(1.5);
        assert!(run.goal(0).met && run.goal(1).met && run.sim.solved());
        let speed = turning(&mut run, motor);
        let expected = if flip { 2.5 } else { -2.5 };
        assert!((speed - expected).abs() < 0.05, "{speed}");
        let moved = run.pos(crate_).x - 7.0;
        assert!(moved * -expected.signum() > 1.2, "{moved}");
        assert_eq!(run.link(wire).unwrap().state, 1.0);
        let travel = run.link(belt).unwrap().state;
        assert!(travel * expected > 0.0);
        assert!(run.saw(|e| matches!(e, SimEvent::PowerChanged { on: true, .. })));
        assert!(run.sim.activity() > 0.1);
    }
}

#[test]
fn conveyor_carries_a_ball_off_its_end() {
    let mut b = Builder::new();
    let wheel = b.add(HamsterWheel, 3.0, 0.9);
    let conveyor = b.add(Conveyor, 7.0, 3.0);
    b.belt(wheel, conveyor);
    let ball = b.add(BowlingBall, 6.0, 3.75);
    b.add(SteelBall, 3.0, 3.0);
    let mut run = b.run();
    assert!(run.until(6.0, |r| r.pos(ball).x > 9.0), "{}", run.pos(ball));
}

#[test]
fn hamster_runs_for_fifteen_seconds_after_a_bump() {
    let mut b = Builder::new();
    let wheel = b.flipped(HamsterWheel, 5.0, 0.9);
    let ball = b.add(TennisBall, 5.1, 3.0);
    let mut run = b.run();
    run.seconds(2.0);
    assert_eq!(
        run.count(|e| matches!(e, SimEvent::HamsterStarted { .. })),
        1
    );
    assert!(run.pos(ball).y < 1.0, "it rolled off");
    let speed = turning(&mut run, wheel);
    assert!((speed - 2.5).abs() < 0.05, "{speed}");
    run.seconds(10.0);
    assert!(turning(&mut run, wheel) > 2.4);
    run.seconds(5.0);
    assert!(turning(&mut run, wheel).abs() < 0.01);
    assert!(run.part(wheel).power < 0.01);
}

#[test]
fn gears_turn_against_each_other_with_their_ratio() {
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 1.0);
    let motor = b.add(Motor, 3.0, 2.0);
    let large = b.add(LargeGear, 6.0, 3.0);
    let gap = mesh_distance(LargeGear, SmallGear).unwrap();
    assert!((gap - 1.35).abs() < 1e-6);
    let small = b.add(SmallGear, 6.0 + gap + 0.05, 3.0);
    let far = b.add(SmallGear, 6.0 + gap + 0.05 + 1.0, 3.0);
    b.wire(outlet, motor);
    b.belt(motor, large);
    let mut run = b.run();
    run.seconds(2.0);
    assert!((turning(&mut run, large) + 2.5).abs() < 0.05);
    assert!((turning(&mut run, small) - 5.0).abs() < 0.1);
    assert_eq!(turning(&mut run, far), 0.0);
}

#[test]
fn contradictory_gears_jam_once() {
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 1.0);
    let motor = b.add(Motor, 3.0, 2.0);
    let first = b.add(SmallGear, 6.0, 3.0);
    let second = b.add(SmallGear, 6.9, 3.0);
    b.wire(outlet, motor);
    b.belt(motor, first);
    // The belt wants them to turn the same way, the teeth do not.
    b.belt(first, second);
    let mut run = b.run();
    run.seconds(5.0);
    assert_eq!(run.count(|e| matches!(e, SimEvent::GearsJammed { .. })), 1);
    assert_eq!(turning(&mut run, first), 0.0);
}

#[test]
fn fan_turns_a_windmill_that_lights_a_lamp() {
    let build = |wall: bool| {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 3.0);
        let fan = b.add(Fan, 3.0, 3.0);
        let mill = b.add(Windmill, 6.0, 3.25);
        let generator = b.add(Generator, 9.0, 3.0);
        let lamp = b.add(Lamp, 12.0, 3.0);
        b.wire(outlet, fan);
        b.belt(mill, generator);
        b.wire(generator, lamp);
        b.activate(lamp);
        if wall {
            b.angled(BrickWall, 4.5, 3.25, 90.0);
        }
        let mut run = b.run();
        run.seconds(4.0);
        (run.goal(0).met, run.part(lamp).power)
    };
    assert_eq!(build(false), (true, 1.0));
    assert_eq!(build(true), (false, 0.0));
}

#[test]
fn a_generator_cannot_feed_its_own_motor() {
    let mut b = Builder::new();
    let motor = b.add(Motor, 3.0, 1.0);
    let generator = b.add(Generator, 6.0, 1.0);
    let wheel = b.add(HamsterWheel, 9.0, 0.9);
    b.belt(motor, generator);
    b.belt(generator, wheel);
    b.wire(generator, motor);
    b.add(SteelBall, 9.0, 3.0);
    let mut run = b.run();
    run.seconds(8.0);
    assert!(run.part(motor).power > 0.9, "runs along with the hamster");
    run.seconds(12.0);
    assert!(turning(&mut run, motor).abs() < 0.01);
    assert_eq!(run.part(motor).power, 0.0);
}

#[test]
fn wire_loops_without_a_source_stay_dead() {
    let mut b = Builder::new();
    let first = b.add(Switch, 3.0, 1.0);
    let second = b.add(Switch, 6.0, 1.0);
    let lamp = b.add(Lamp, 9.0, 1.0);
    b.wire(first, second);
    b.wire(second, first);
    b.wire(second, lamp);
    b.add(SteelBall, 3.0, 3.0);
    b.add(SteelBall, 6.0, 3.0);
    let mut run = b.run();
    run.seconds(2.0);
    assert_eq!(run.part(first).pose.round(), 1.0);
    assert_eq!(run.part(lamp).power, 0.0);
}

/// Distance a ball in front of a running fan is blown in two seconds.
fn blown(kind: PartKind, distance: f32) -> f32 {
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 1.0);
    let fan = b.add(Fan, 3.0, 0.75);
    b.wire(outlet, fan);
    let x = 3.0 + distance;
    // The ball rests on a pedestal at the height of the fan.
    let radius = kind.def().size.x * 0.5;
    b.add(WoodPlank, x, 0.6);
    let ball = b.add(kind, x, 0.725 + radius);
    let mut run = b.run();
    run.seconds(2.0);
    run.pos(ball).x - x
}

#[test]
fn wind_moves_light_things() {
    for kind in [TennisBall, Basketball] {
        let near = blown(kind, 1.6);
        assert!(near > 1.0, "{kind:?} {near}");
        assert!(blown(kind, 5.6).abs() < 0.02, "out of reach");
    }
    let heavy = blown(BowlingBall, 1.6);
    assert!((0.0..0.3).contains(&heavy), "{heavy}");
}

#[test]
fn wind_carries_a_balloon_away() {
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 1.0);
    let fan = b.add(Fan, 3.0, 4.0);
    b.wire(outlet, fan);
    let balloon = b.add(Balloon, 4.5, 2.5);
    let mut run = b.run();
    run.seconds(3.0);
    assert!(run.pos(balloon).x > 5.5, "{}", run.pos(balloon));
}

#[test]
fn switch_toggles_once_per_hit() {
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 1.0);
    let switch = b.add(Switch, 5.0, 0.5);
    let lamp = b.add(Lamp, 8.0, 0.6);
    b.wire(outlet, switch);
    b.wire(switch, lamp);
    b.activate(switch);
    b.add(SteelBall, 4.57, 3.0);
    let late = b.add(SteelBall, 5.43, 10.5);
    let mut run = b.run();
    run.seconds(0.2);
    assert_eq!(run.part(lamp).power, 0.0);
    run.seconds(0.8);
    assert!(run.saw(|e| matches!(e, SimEvent::SwitchToggled { on: true, .. })));
    assert!(run.part(lamp).power > 0.9);
    assert!(run.goal(0).met);
    // The second ball switches it off again.
    run.seconds(2.0);
    assert!(run.pos(late).y < 2.0);
    assert_eq!(
        run.count(|e| matches!(e, SimEvent::SwitchToggled { .. })),
        2
    );
    assert_eq!(run.part(lamp).power, 0.0);
}

#[test]
fn button_passes_power_while_something_heavy_lies_on_it() {
    let pressed = |kind: PartKind| {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.0);
        let button = b.add(Button, 5.0, 0.2);
        let lamp = b.add(Lamp, 8.0, 0.6);
        b.wire(outlet, button);
        b.wire(button, lamp);
        b.add(kind, 5.0, 0.42 + kind.def().size.y * 0.5);
        let mut run = b.run();
        run.seconds(2.0);
        let changes = run.count(|e| matches!(e, SimEvent::ButtonChanged { .. }));
        (
            run.part(button).pose > 0.5,
            run.part(lamp).power > 0.5,
            changes,
        )
    };
    assert_eq!(pressed(Crate), (true, true, 1));
    assert_eq!(pressed(Weight), (true, true, 1));
    assert_eq!(pressed(TennisBall), (false, false, 0));
}

#[test]
fn a_rolling_ball_presses_a_sideways_button() {
    let mut b = Builder::new();
    let outlet = b.add(Outlet, 1.0, 5.0);
    let button = b.angled(Button, 5.0, 0.6, 90.0);
    b.wire(outlet, button);
    b.activate(button);
    b.flipped(Ramp, 1.5, 0.5);
    b.add(BowlingBall, 1.0, 1.6);
    let mut run = b.run();
    run.seconds(4.0);
    assert!(run.goal(0).met);
}

#[test]
fn seesaw_stays_down_until_loaded_and_launches() {
    let mut b = Builder::new();
    let seesaw = b.add(Seesaw, 6.0, 0.5);
    let ball = b.add(TennisBall, 4.45, 0.65);
    let weight = b.add(BowlingBall, 7.0, 5.0);
    let idle = b.flipped(Seesaw, 14.0, 0.5);
    let mut run = b.run();
    let mut top = 0.0f32;
    let mut before = 0.0;
    let mut low = 0.0f32;
    run.each(3.0, |r| {
        low = low.min(r.part(seesaw).pose);
        if r.sim.time() < 0.5 {
            before = r.part(seesaw).pose;
        }
        top = top.max(r.pos(ball).y);
    });
    assert!(before > 0.3, "{before}");
    assert!(low < -0.3 && low > -0.34, "{low}");
    assert!(top > 3.5, "{top}");
    assert!(run.pos(weight).x > 7.0 && run.pos(weight).y < 1.2);
    assert!(run.part(idle).pose < -0.3);
}
