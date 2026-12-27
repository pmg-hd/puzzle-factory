//! Lifts: what they carry, how they are driven and what gets in their way.

mod common;

use common::{Builder, Run};
use pf_core::PartKind::{self, *};
use pf_core::{PartId, Placed, SimEvent};

/// A lift standing on the floor whose shaft is driven by a motor, which has power
/// from the start. Returns the ids of the lift, the motor and its wire.
fn driven(b: &mut Builder, x: f32, height: f32, forward: bool) -> (u32, u32, usize) {
    let lift = b.long(Lift, x, height * 0.5, height);
    let motor = if forward {
        b.add(Motor, x - 2.5, 0.5)
    } else {
        b.flipped(Motor, x - 2.5, 0.5)
    };
    let outlet = b.add(Outlet, x - 4.0, 0.5);
    b.belt(motor, lift);
    let wire = b.wire(outlet, motor);
    (lift, motor, wire)
}

/// Kinds that a person would put on a lift.
fn cargo() -> Vec<PartKind> {
    PartKind::all()
        .filter(|kind| {
            kind.def().dynamic && kind.def().size.x <= 1.0 && !matches!(kind, Balloon | ToyMouse)
        })
        .collect()
}

#[test]
fn lift_delivers_everything_at_the_top() {
    for flip in [false, true] {
        for kind in cargo() {
            let side = if flip { -1.0 } else { 1.0 };
            let mut b = Builder::new();
            let lift = b.place(Placed {
                flip,
                ..Placed::new(0, Lift, 10.0, 1.5).with_length(3.0)
            });
            let motor = b.add(Motor, 10.0 - side * 3.0, 0.5);
            let outlet = b.add(Outlet, 10.0 - side * 4.5, 0.5);
            b.belt(motor, lift);
            b.wire(outlet, motor);
            // A shelf on the other side of the mast.
            b.long(WoodPlank, 10.0 - side * 2.0, 2.5, 2.5);
            let size = kind.def().size;
            let thing = b.add(kind, 10.0 + side * 0.2, 0.15 + size.y * 0.5);
            b.activate(lift);
            let mut run = b.run();
            let over = |r: &Run| (10.0 - r.pos(thing).x) * side > 0.8 && r.pos(thing).y > 2.6;
            assert!(
                run.until(12.0, over),
                "{kind:?} (flip {flip}) got to {}",
                run.pos(thing)
            );
            assert!(run.goal(0).met);
        }
    }
}

#[test]
fn lift_sinks_slowly_without_a_drive() {
    let mut b = Builder::new();
    let (lift, motor, wire) = driven(&mut b, 10.0, 4.0, true);
    let outlet = b.machine.links[wire].a.part.0;
    b.machine.links.remove(wire);
    let switch = b.add(Switch, 6.8, 3.0);
    b.wire(outlet, switch);
    b.wire(switch, motor);
    b.add(SteelBall, 6.8, 4.0);
    let mut run = b.run();
    let arrived = |r: &Run, wanted: bool| {
        r.saw(|e| matches!(e, SimEvent::LiftArrived { top, .. } if *top == wanted))
    };
    assert!(run.until(12.0, |r| arrived(r, true)));
    assert!((3.95..4.1).contains(&run.part(lift).pose));
    assert!(!arrived(&run, false));
    // Stays there as long as the motor turns.
    run.seconds(3.0);
    assert!(run.part(lift).pose > 3.95);

    let mut b = Builder::new();
    let (lift, _, _) = driven(&mut b, 10.0, 4.0, false);
    let mut run = b.run();
    run.seconds(3.0);
    assert!(run.part(lift).pose < 0.01, "turned backwards");
    assert_eq!(run.part(lift).power, 0.0);
}

#[test]
fn hamster_lift_comes_down_again() {
    let mut b = Builder::new();
    let wheel = b.add(HamsterWheel, 6.0, 1.0);
    let lift = b.long(Lift, 10.0, 2.0, 4.0);
    b.belt(wheel, lift);
    b.add(SteelBall, 6.0, 3.5);
    let weight = b.add(Weight, 10.4, 0.6);
    let mut run = b.run();
    run.seconds(4.0);
    let up = run.part(lift).pose;
    assert!(up > 1.5, "{up}");
    assert!(run.pos(weight).y > 1.5);
    run.seconds(12.5);
    let start = run.part(lift).pose;
    run.seconds(2.0);
    let speed = (start - run.part(lift).pose) * 0.5;
    assert!((0.2..0.4).contains(&speed), "{speed}");
    assert!(run.until(20.0, |r| r.part(lift).pose < 0.01));
}

#[test]
fn lift_waits_for_what_is_in_the_way() {
    // A plank above the tray.
    let mut b = Builder::new();
    let (lift, _, _) = driven(&mut b, 10.0, 4.0, true);
    b.long(WoodPlank, 10.4, 2.5, 1.0);
    let weight = b.add(Weight, 10.2, 0.6);
    let mut run = b.run();
    run.seconds(6.0);
    let mut range = (f32::INFINITY, 0.0f32);
    run.each(4.0, |r| {
        let y = r.pos(weight).y;
        range = (range.0.min(y), range.1.max(y));
        assert!(y < 2.4, "squeezed through: {y}");
    });
    assert!(run.part(lift).pose > 0.8);
    assert!(range.1 - range.0 < 0.02, "trembles: {range:?}");

    // A ball that has rolled below it.
    let mut b = Builder::new();
    let wheel = b.add(HamsterWheel, 6.0, 1.0);
    let lift = b.long(Lift, 10.0, 2.0, 4.0);
    b.belt(wheel, lift);
    b.add(SteelBall, 6.0, 3.5);
    b.long(Ramp, 15.0, 1.0, 3.0);
    let ball = b.add(BowlingBall, 15.5, 2.5);
    let mut run = b.run();
    run.seconds(33.0);
    let rest = run.part(lift).pose;
    assert!((0.8..0.9).contains(&rest), "lies on the ball at {rest}");
    let place = run.pos(ball);
    run.each(2.0, |r| {
        assert!((r.part(lift).pose - rest).abs() < 0.002);
        assert!(r.pos(ball).distance(place) < 0.002);
    });
}

#[test]
fn floor_things_roll_onto_the_tray() {
    for kind in [TennisBall, SteelBall, BowlingBall, Basketball] {
        let mut b = Builder::new();
        let (_, _, _) = driven(&mut b, 8.0, 3.0, true);
        b.machine.parts[1].flip = false;
        // Starts to turn when the ball is on board.
        b.machine.links.clear();
        let r = kind.def().size.y * 0.5;
        b.long(Ramp, 13.0, 1.0, 3.0);
        let ball = b.add(kind, 13.8, 2.2 + r);
        let mut run = b.run();
        run.seconds(6.0);
        let end = run.pos(ball);
        assert!((7.6..8.8).contains(&end.x), "{kind:?} rests at {end}");
    }
}

#[test]
fn load_on_the_tray_lies_still() {
    for kind in cargo() {
        let mut b = Builder::new();
        b.long(Lift, 10.0, 1.5, 3.0);
        let thing = b.add(kind, 10.2, 0.2 + kind.def().size.y * 0.5);
        let mut run = b.run();
        run.seconds(5.0);
        let mut last = run.pos(thing);
        let mut moved = 0.0f32;
        run.each(2.0, |r| {
            moved = moved.max(r.pos(thing).distance(last));
            last = r.pos(thing);
        });
        assert!(moved < 0.0005, "{kind:?} trembles by {moved}");
    }
}

#[test]
fn upright_length_is_the_height() {
    let short = Placed::new(1, Lift, 5.0, 2.0).with_length(2.0);
    let tall = Placed::new(1, Lift, 5.0, 4.0).with_length(6.0);
    assert_eq!((short.size().x, short.size().y), (1.5, 2.0));
    assert_eq!((tall.size().x, tall.size().y), (1.5, 6.0));
    // The shaft stays at the foot.
    let foot = |lift: &Placed| lift.socket_pos(0).unwrap().y - (lift.pos.y - 0.5 * lift.size().y);
    assert!((foot(&short) - foot(&tall)).abs() < 1e-5);
    let mut b = Builder::new();
    let lift = b.place(tall);
    assert_eq!(b.run().part(lift).length, 6.0);
    assert!(PartId(lift) == PartId(1));
}
