//! Determinism, hostile machines and speed.

mod common;

use common::Builder;
use glam::Vec2;
use pf_core::PartKind::*;
use pf_core::level::{Level, Room};
use pf_core::sim::CatMood;
use pf_core::{
    Goal, Link, LinkKind, Machine, PartId, PartKind, Placed, Sim, SimEvent, SocketKind, SocketRef,
};
use std::time::Instant;

/// A room full of different mechanisms that all do something.
fn big_machine() -> Builder {
    let mut b = Builder::new();
    b.room.width = 40.0;
    b.room.height = 15.0;
    // Fire: rocket, dynamite and cannon in a chain.
    b.add(Candle, 2.0, 0.45);
    b.add(Dynamite, 2.5, 0.45);
    b.add(Rocket, 4.5, 0.7);
    b.add(Cannon, 6.0, 0.6);
    b.add(BrickWall, 3.0, 2.5);
    b.add(Crate, 3.0, 3.2);
    // Hamster, conveyor, gears.
    let wheel = b.add(HamsterWheel, 10.0, 0.9);
    b.add(SteelBall, 10.1, 6.0);
    let conveyor = b.add(Conveyor, 13.0, 4.0);
    b.belt(wheel, conveyor);
    let gear = b.add(LargeGear, 12.0, 1.5);
    b.belt(wheel, gear);
    b.add(SmallGear, 13.35, 1.5);
    for i in 0..4 {
        b.add(BowlingBall, 12.0 + 0.5 * i as f32, 5.0 + i as f32);
    }
    // Electricity.
    let outlet = b.add(Outlet, 18.0, 6.0);
    let switch = b.add(Switch, 20.0, 5.0);
    let fan = b.add(Fan, 22.0, 5.0);
    let mill = b.add(Windmill, 25.0, 5.25);
    let generator = b.add(Generator, 28.0, 5.0);
    let lamp = b.add(Lamp, 31.0, 5.0);
    b.wire(outlet, switch);
    b.wire(switch, fan);
    b.belt(mill, generator);
    b.wire(generator, lamp);
    b.add(SteelBall, 20.0, 9.0);
    b.add(Balloon, 23.5, 3.0);
    // Ropes and seesaws.
    let bucket = b.add(Bucket, 33.0, 4.0);
    let pulley = b.add(Pulley, 33.35, 8.0);
    let weight = b.add(Weight, 33.7, 3.0);
    b.rope(bucket, weight, &[pulley]);
    b.add(Seesaw, 36.0, 0.5);
    b.add(Weight, 37.5, 6.0);
    b.add(TennisBall, 34.5, 0.9);
    for i in 0..10 {
        b.add(Domino, 15.0 + 0.6 * i as f32, 0.5);
    }
    let mouse = b.add(ToyMouse, 25.0, 0.225);
    b.add(Basketball, 25.0, 3.0);
    b.add(Trampoline, 28.0, 0.25);
    b.add(Basketball, 28.0, 3.5);
    let flashlight = b.add(Flashlight, 24.0, 10.0);
    b.add(SteelBall, 24.0, 12.0);
    b.add(Magnifier, 27.0, 9.65);
    let hook = b.add(Hook, 29.0, 12.0);
    let load = b.add(Bucket, 29.0, 8.0);
    b.rope(hook, load, &[]);
    for i in 0..4 {
        b.add(Crate, 31.0, 0.4 + 0.8 * i as f32);
    }
    for i in 0..4 {
        b.add(WoodPlank, 7.0 + 3.5 * i as f32, 9.0 + 0.5 * i as f32);
        b.add(TennisBall, 7.0 + 3.5 * i as f32, 10.0 + 0.5 * i as f32);
    }
    b.add(Bell, 32.5, 1.0);
    b.add(Basket, 21.5, 0.55);
    b.activate(lamp);
    b.activate(mouse);
    b.activate(flashlight);
    b
}

/// Ten lifts, electromagnets, mirrors, timers and cats, all of them busy.
fn ten_of_each() -> Builder {
    let mut b = Builder::new();
    b.room.width = 40.0;
    b.room.height = 20.0;
    let outlet = b.add(Outlet, 1.0, 5.0);
    let motor = b.add(Motor, 1.0, 1.0);
    b.wire(outlet, motor);
    let mut shaft = motor;
    for i in 0..10 {
        let x = 4.0 + 3.5 * i as f32;
        let lift = b.add(Lift, x, 1.5);
        b.belt(shaft, lift);
        shaft = lift;
        b.add([Weight, Crate, BowlingBall, SteelBall][i % 4], x + 0.2, 0.7);

        let timer = b.add(Timer, x, 6.5);
        b.add(TennisBall, x, 7.5 + 0.1 * i as f32);
        let magnet = b.angled(Electromagnet, x + 1.5, 7.0, 45.0 * (i % 3) as f32 - 45.0);
        b.wire(timer, magnet);
        b.long(WoodPlank, x + 1.5, 4.8, 2.0);
        b.add([SteelBall, Weight, Bucket][i % 3], x + 1.5, 5.4);

        b.add(RobotCat, x, 9.95);
        if i % 2 == 0 {
            b.add(ToyMouse, x + 1.7, 9.725);
            b.add(TennisBall, x + 1.7, 10.8);
        } else {
            b.add(Bell, x + 1.7, 11.0);
            b.add(SteelBall, x + 1.7, 14.0 + 0.2 * i as f32);
        }
    }
    b.long(SteelBeam, 11.0, 9.375, 20.0);
    b.long(SteelBeam, 31.0, 9.375, 18.0);
    for i in 0..5 {
        let x = 4.0 + 7.0 * i as f32;
        b.add(Flashlight, x, 16.0);
        b.add(TennisBall, x, 17.0);
        b.add(Mirror, x + 2.0, 16.0);
        b.add(Mirror, x + 2.0, 18.5);
        // Its lens is above the middle of the part.
        b.add(Magnifier, x + 3.5, 18.15);
    }
    b
}

/// Everything observable about a run, bit by bit.
fn fingerprint(sim: &mut Sim, steps: u32) -> Vec<u32> {
    let mut bits = Vec::new();
    let mut events = Vec::new();
    for step in 0..steps {
        sim.step();
        events.extend(sim.drain_events().map(|e| format!("{step} {e:?}")));
        for part in sim.parts() {
            bits.extend([
                part.id.0,
                part.pos.x.to_bits(),
                part.pos.y.to_bits(),
                part.angle.to_bits(),
                part.spin.to_bits(),
                part.pose.to_bits(),
                part.power.to_bits(),
            ]);
        }
    }
    bits.extend(events.concat().bytes().map(u32::from));
    bits
}

#[test]
fn runs_are_bit_identical() {
    for b in [big_machine(), ten_of_each()] {
        run_three_times(&b);
    }
}

fn run_three_times(b: &Builder) {
    assert!(b.machine.parts.len() >= 60, "{}", b.machine.parts.len());
    let level = Level {
        room: b.room.clone(),
        machine: b.machine.clone(),
        goals: b.goals.clone(),
        ..Level::empty("Everything", "")
    };
    let mut first = Sim::new(&b.room, &b.machine, &b.goals);
    let mut second = Sim::new(&b.room, &b.machine, &b.goals);
    let a = fingerprint(&mut first, 20 * 120);
    assert!(a == fingerprint(&mut second, 20 * 120));
    // Saving and loading a level must not change what it does.
    let level = Level::from_json(&level.to_json()).unwrap();
    let mut third = Sim::new(&level.room, &level.machine, &level.goals);
    assert!(a == fingerprint(&mut third, 20 * 120));
}

#[test]
fn the_big_machine_does_what_it_should() {
    let mut run = big_machine().run();
    run.seconds(20.0);
    assert!(run.sim.solved(), "{:?}", run.sim.goals());
    assert!(run.saw(|e| matches!(e, SimEvent::Explosion { .. })));
    assert!(run.saw(|e| matches!(e, SimEvent::CannonFired { .. })));
    assert!(
        run.saw(|e| matches!(e, SimEvent::RopeCut { .. })),
        "beam burns the rope"
    );
    assert!(run.count(|e| matches!(e, SimEvent::Impact { .. })) < 600);
}

#[test]
fn ten_of_each_all_work() {
    let mut run = ten_of_each().run();
    run.seconds(20.0);
    let top = |e: &SimEvent| matches!(e, SimEvent::LiftArrived { top: true, .. });
    assert_eq!(run.count(top), 10);
    assert!(run.count(|e| matches!(e, SimEvent::TimerStarted { .. })) >= 10);
    let caught = run.count(|e| matches!(e, SimEvent::MagnetCaught { .. }));
    let released = run.count(|e| matches!(e, SimEvent::MagnetReleased { .. }));
    // What falls down may start a timer again.
    assert!(released >= 10 && caught >= released, "{caught} {released}");
    for wanted in [CatMood::Chasing, CatMood::Pleased, CatMood::Scared] {
        let felt =
            |e: &SimEvent| matches!(e, SimEvent::CatMoodChanged { mood, .. } if *mood == wanted);
        let count = run.count(felt);
        // The bells of the neighbours interrupt many a hunt.
        println!("{wanted:?} {count} times");
        assert!(count >= 1, "{wanted:?}");
    }
    let focused = run.sim.light_beams().iter().filter(|b| b.focused).count();
    assert!(focused >= 5, "{focused}");
}

/// Small xorshift generator, so that failures can be reproduced.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.next() % 10_000) as f32 / 10_000.0
    }
}

/// Parts thrown together without any regard for the placement rules.
fn random_machine(random: &mut Random, room: &Room, count: usize) -> Machine {
    let kinds: Vec<PartKind> = PartKind::all().collect();
    let mut machine = Machine::default();
    for id in 0..count {
        machine.parts.push(Placed {
            id: PartId(id as u32),
            kind: kinds[random.below(kinds.len())],
            pos: Vec2::new(
                random.range(0.5, room.width - 0.5),
                random.range(0.5, room.height - 0.5),
            ),
            angle: 15.0 * random.below(24) as f32,
            flip: random.below(2) == 0,
            length: random.range(0.0, 6.0),
        });
    }
    for _ in 0..count * 2 {
        let kind = [
            LinkKind::Rope,
            LinkKind::Rope,
            LinkKind::Belt,
            LinkKind::Wire,
        ][random.below(4)];
        let mut end = || SocketRef::new(random.below(count) as u32, random.below(3) as u8);
        let (a, b) = (end(), end());
        let pulleys: Vec<SocketRef> = machine
            .parts
            .iter()
            .filter(|p| {
                p.kind
                    .def()
                    .sockets
                    .iter()
                    .any(|s| s.kind == SocketKind::RopeGuide)
            })
            .map(|p| SocketRef::new(p.id.0, 0))
            .collect();
        let mut via = Vec::new();
        if kind == LinkKind::Rope && !pulleys.is_empty() && random.below(2) == 0 {
            via.push(pulleys[random.below(pulleys.len())]);
        }
        let link = Link { kind, a, b, via };
        // Mostly legal links, with some nonsense in between.
        if pf_core::edit::can_link(&machine, &link).is_ok() || random.below(8) == 0 {
            machine.links.push(link);
        }
    }
    machine
}

#[test]
fn random_machines_stay_sane() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for round in 0..60 {
        let room = Room {
            width: random.range(8.0, 30.0),
            height: random.range(5.0, 20.0),
            ..Room::default()
        };
        let machine = random_machine(&mut random, &room, 50);
        let mut sim = Sim::new(&room, &machine, &[Goal::Activate { part: PartId(3) }]);
        let mut events = 0;
        for step in 0..8 * 120 {
            sim.step();
            events += sim.drain_events().count();
            for part in sim.parts() {
                let ok = part.pos.is_finite()
                    && part.angle.is_finite()
                    && part.pose.is_finite()
                    && part.pos.cmpge(Vec2::ZERO).all()
                    && part.pos.cmple(Vec2::new(room.width, room.height)).all();
                assert!(ok, "round {round} step {step}: {part:?}");
            }
            for (_, link) in sim.links() {
                assert!(link.points.len() >= 2 && link.points.iter().all(|p| p.is_finite()));
            }
            assert!((0.0..=1.0).contains(&sim.activity()));
        }
        assert!(events < 20_000, "round {round}: {events} events");
    }
}

#[test]
fn nonsense_does_not_panic() {
    let room = Room {
        width: f32::NAN,
        height: -5.0,
        gravity: f32::INFINITY,
        ..Room::default()
    };
    let mut machine = Machine::default();
    for (i, kind) in PartKind::all().enumerate() {
        machine.parts.push(Placed {
            id: PartId(if i % 5 == 0 { 7 } else { u32::MAX - i as u32 }),
            kind,
            pos: Vec2::new(if i % 7 == 0 { f32::NAN } else { 1e30 }, -3.0),
            angle: 1e20,
            flip: true,
            length: -1e10,
        });
    }
    let end = SocketRef::new(u32::MAX, 200);
    machine.links.push(Link {
        kind: LinkKind::Rope,
        a: end,
        b: end,
        via: vec![end; 5],
    });
    let mut sim = Sim::new(
        &room,
        &machine,
        &[Goal::Inside {
            part: PartId(1234),
            container: PartId(1234),
        }],
    );
    for _ in 0..200 {
        sim.step();
    }
    pf_core::sim::rest_views(&machine);

    // Every part in the same place, in a tiny room.
    let mut machine = Machine::default();
    let kinds: Vec<PartKind> = PartKind::all().collect();
    for (i, kind) in kinds.iter().copied().cycle().take(200).enumerate() {
        machine.parts.push(Placed::new(i as u32, kind, 1.0, 1.0));
    }
    let mut sim = Sim::new(&Room::default(), &machine, &[]);
    for _ in 0..200 {
        sim.step();
    }
    assert!(sim.parts().all(|p| p.pos.is_finite()));
    assert!(!sim.solved(), "a level without goals is never solved");
}

/// Prints timings with `cargo test --release -- --nocapture`. The limit is
/// generous, as tests run on busy machines and without full optimisation.
#[test]
fn stepping_is_fast() {
    for b in [big_machine(), ten_of_each()] {
        time_steps(&b);
    }
}

fn time_steps(b: &Builder) {
    let mut sim = Sim::new(&b.room, &b.machine, &b.goals);
    let start = Instant::now();
    let steps = 10 * 120;
    let mut slowest = (0.0f64, 0);
    for step in 0..steps {
        let begin = Instant::now();
        sim.step();
        let time = begin.elapsed().as_secs_f64();
        if time > slowest.0 {
            slowest = (time, step);
        }
    }
    let average = start.elapsed().as_secs_f64() / f64::from(steps);
    println!(
        "{} parts: {:.3} ms per step on average, {:.3} ms at most (step {})",
        b.machine.parts.len(),
        average * 1e3,
        slowest.0 * 1e3,
        slowest.1
    );
    assert!(average < 4e-3, "{average} s per step");
}

#[test]
fn the_editor_shows_what_the_simulation_starts_with() {
    let mut b = big_machine();
    b.flipped(Seesaw, 8.0, 12.0);
    b.long(Lift, 38.0, 12.0, 4.0);
    b.flipped(RobotCat, 30.0, 12.0);
    b.add(Timer, 26.0, 12.0);
    b.add(Mirror, 27.0, 12.0);
    b.add(Electromagnet, 28.0, 13.0);
    let sim = Sim::new(&b.room, &b.machine, &b.goals);
    let (parts, links) = pf_core::sim::rest_views(&b.machine);
    let running: Vec<_> = sim.parts().collect();
    assert_eq!(parts.len(), running.len());
    for (rest, start) in parts.iter().zip(&running) {
        assert_eq!(rest, start);
    }
    let running: Vec<_> = sim.links().collect();
    assert_eq!(links.len(), running.len());
    for ((i, rest), (j, start)) in links.iter().zip(&running) {
        assert_eq!((i, rest.kind, rest.radii), (j, start.kind, start.radii));
        // Ropes hang a little looser in the editor, but between the same ends.
        for (a, b) in [
            (rest.points.first(), start.points.first()),
            (rest.points.last(), start.points.last()),
        ] {
            assert!(a.unwrap().distance(*b.unwrap()) < 0.01);
        }
    }
}
