//! Flames, light, fuses, explosions, rockets and cannons.

mod common;

use common::{Builder, Run};
use pf_core::PartKind::{self, *};
use pf_core::{Goal, LinkKind, PartId, SimEvent};

fn exploded(run: &Run) -> bool {
    run.saw(|e| matches!(e, SimEvent::Explosion { .. }))
}

fn shattered(run: &Run, id: u32) -> bool {
    run.saw(|e| matches!(e, SimEvent::PartShattered { part, .. } if part.0 == id))
}

#[test]
fn candle_pops_balloons() {
    let mut b = Builder::new();
    b.add(Candle, 7.4, 4.3);
    // Slides up along the plank into the flame.
    b.angled(WoodPlank, 6.0, 5.0, 15.0);
    let balloon = b.add(Balloon, 5.0, 2.0);
    let far = b.add(Balloon, 10.0, 2.0);
    b.goal(Goal::Destroy {
        part: PartId(balloon),
    });
    let mut run = b.run();
    assert!(run.until(5.0, |r| r.goal(0).met), "{}", run.pos(balloon));
    assert!(run.find(far).is_some());
}

#[test]
fn dynamite_goes_off_two_seconds_after_lighting() {
    let mut b = Builder::new();
    let dynamite = b.add(Dynamite, 5.0, 0.45);
    b.add(Candle, 5.5, 0.45);
    let plank = b.add(WoodPlank, 5.0, 2.5);
    let beam = b.add(SteelBeam, 5.0, 3.0);
    let wall = b.angled(BrickWall, 3.3, 1.0, 90.0);
    let crate_ = b.add(Crate, 6.6, 0.4);
    let ball = b.add(BowlingBall, 6.7, 1.23);
    let far = b.add(Crate, 9.5, 0.4);
    b.activate(dynamite);
    b.goal(Goal::Destroy {
        part: PartId(dynamite),
    });
    let mut run = b.run();
    run.seconds(0.1);
    assert!(run.goal(0).met);
    assert!(run.part(dynamite).burning);
    run.seconds(0.9);
    let burnt = run.part(dynamite).pose;
    assert!((0.4..0.6).contains(&burnt), "{burnt}");
    assert!(run.until(1.5, exploded));
    assert!((1.9..2.1).contains(&run.sim.time()), "{}", run.sim.time());
    for id in [plank, wall, crate_] {
        assert!(run.find(id).is_none());
        assert!(shattered(&run, id));
    }
    assert!(run.goal(1).met && run.sim.solved());
    assert!(run.find(beam).is_some() && run.find(far).is_some());
    assert!(run.pos(ball).x < 7.0);
    run.seconds(0.5);
    assert!(run.pos(ball).x > 7.3, "{}", run.pos(ball));
}

#[test]
fn explosions_set_off_other_explosives() {
    let mut b = Builder::new();
    b.add(Candle, 2.5, 0.45);
    for i in 0..4 {
        b.add(Dynamite, 3.0 + 2.0 * i as f32, 0.45);
    }
    let mut run = b.run();
    run.seconds(9.0);
    let count = run.count(|e| matches!(e, SimEvent::Explosion { .. }));
    assert_eq!(count, 4);
    assert_eq!(run.sim.parts().count(), 1);
}

#[test]
fn walls_dampen_a_blast() {
    let thrown = |wall: bool| {
        let mut b = Builder::new();
        b.add(Dynamite, 5.0, 0.45);
        b.add(Candle, 4.5, 0.45);
        if wall {
            b.angled(SteelBeam, 5.8, 1.5, 90.0);
        }
        let ball = b.add(SteelBall, 6.8, 0.25);
        let mut run = b.run();
        assert!(run.until(3.0, exploded));
        let start = run.pos(ball);
        run.seconds(0.1);
        run.pos(ball).distance(start) / 0.1
    };
    let (open, shielded) = (thrown(false), thrown(true));
    assert!(open > 3.0 && shielded < 0.5 * open, "{open} {shielded}");
}

#[test]
fn rocket_flies_up_and_bursts() {
    let mut b = Builder::new();
    let rocket = b.add(Rocket, 5.0, 0.7);
    b.add(Candle, 5.4, 0.45);
    b.goal(Goal::Destroy {
        part: PartId(rocket),
    });
    let mut run = b.run();
    assert!(run.until(1.5, |r| {
        r.saw(|e| matches!(e, SimEvent::RocketLaunched { .. }))
    }));
    assert!((0.95..1.1).contains(&run.sim.time()));
    assert!(run.part(rocket).burning && run.part(rocket).pose == 1.0);
    assert!(run.until(3.0, |r| r.goal(0).met));
    let Some(SimEvent::Explosion { pos, radius, .. }) = run
        .events
        .iter()
        .find(|e| matches!(e, SimEvent::Explosion { .. }))
    else {
        panic!("no explosion");
    };
    assert_eq!(*radius, 1.2);
    assert!(pos.y > 9.5 && (pos.x - 5.0).abs() < 0.8, "{pos}");
}

#[test]
fn lying_rocket_flies_where_it_points() {
    let mut b = Builder::new();
    let rocket = b.angled(Rocket, 5.0, 3.38, -90.0);
    b.add(WoodPlank, 5.0, 3.0);
    b.add(Candle, 4.1, 3.575);
    let mut run = b.run();
    assert!(run.until(6.0, exploded), "{}", run.pos(rocket));
    let pos = run.events.iter().find_map(|e| match e {
        SimEvent::Explosion { pos, .. } => Some(*pos),
        _ => None,
    });
    assert!(pos.unwrap().x > 12.0, "{pos:?}");
}

#[test]
fn cannon_fires_one_ball() {
    for flip in [false, true] {
        let mut b = Builder::new();
        let cannon = b.add(Cannon, 10.0, 0.6);
        b.machine.parts.last_mut().unwrap().flip = flip;
        let side = if flip { -1.0 } else { 1.0 };
        b.add(Candle, 10.0 - side * 1.3, 0.45);
        let mut run = b.run();
        assert!(run.until(2.0, |r| {
            r.saw(|e| matches!(e, SimEvent::CannonFired { .. }))
        }));
        assert!((0.95..1.1).contains(&run.sim.time()));
        let ball = run
            .sim
            .parts()
            .find(|p| p.kind == SteelBall)
            .expect("a new ball");
        assert!(ball.id > PartId(2));
        let before = ball.pos;
        run.step();
        let speed = (run.pos(ball.id.0) - before) * 120.0;
        assert!((speed.length() - 11.0).abs() < 0.4, "{speed}");
        let slope = speed.y / (speed.x * side);
        assert!((slope - 35f32.to_radians().tan()).abs() < 0.05, "{slope}");
        run.seconds(5.0);
        assert_eq!(run.count(|e| matches!(e, SimEvent::CannonFired { .. })), 1);
        assert_eq!(run.sim.parts().count(), 3);
        assert!(!run.part(cannon).burning);
    }
}

#[test]
fn fired_balls_count_for_collect_goals() {
    let mut b = Builder::new();
    b.add(Cannon, 2.0, 0.6);
    b.add(Candle, 0.7, 0.45);
    // Range on level ground is a little more than 11.6 m.
    let basket = b.add(Basket, 14.5, 0.55);
    b.goal(Goal::Collect {
        kind: SteelBall,
        count: 1,
        container: PartId(basket),
    });
    b.angled(SteelBeam, 15.5, 2.0, 90.0);
    let mut run = b.run();
    let met = run.until(6.0, |r| r.goal(0).met);
    let ball = run.sim.parts().last().unwrap().pos;
    assert!(met, "{ball}");
    assert_eq!(run.goal(0).count, 1);
}

/// Machine with a flashlight at the height of a magnifier's lens.
fn light(b: &mut Builder) -> u32 {
    let flashlight = b.add(Flashlight, 3.0, 3.0);
    b.add(SteelBall, 2.8, 4.5);
    flashlight
}

#[test]
fn flashlight_shines_on_a_solar_panel() {
    for (blocked, expected) in [(false, true), (true, false)] {
        let mut b = Builder::new();
        let flashlight = light(&mut b);
        let panel = b.add(SolarPanel, 9.0, 3.1);
        let lamp = b.add(Lamp, 12.0, 0.6);
        b.wire(panel, lamp);
        b.activate(flashlight);
        b.activate(lamp);
        if blocked {
            b.add(Crate, 6.0, 2.8);
            b.add(WoodPlank, 6.0, 2.275);
        }
        let mut run = b.run();
        run.seconds(0.2);
        assert!(run.sim.light_beams().is_empty());
        run.seconds(2.0);
        assert!(run.goal(0).met);
        assert_eq!(run.goal(1).met, expected);
        let beams = run.sim.light_beams();
        assert_eq!(beams.len(), 1);
        let end = beams[0].to.x;
        assert!(!beams[0].focused && (beams[0].from.x - 3.6).abs() < 1e-3);
        assert!(if blocked { end < 5.7 } else { end > 8.0 }, "{end}");
    }
}

#[test]
fn light_passes_through_glass_pipes() {
    let mut b = Builder::new();
    light(&mut b);
    b.angled(Pipe, 6.0, 3.0, 90.0);
    let panel = b.add(SolarPanel, 9.0, 3.1);
    b.activate(panel);
    let mut run = b.run();
    run.seconds(2.0);
    assert!(run.goal(0).met);
}

#[test]
fn lamp_light_charges_panels_in_sight_only() {
    let charged = |x: f32, wall: bool| {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.0);
        let lamp = b.add(Lamp, 3.0, 0.6);
        b.wire(outlet, lamp);
        let panel = b.add(SolarPanel, x, 0.4);
        b.activate(panel);
        if wall {
            b.angled(BrickWall, 4.3, 1.0, 90.0);
        }
        let mut run = b.run();
        run.seconds(1.0);
        run.goal(0).met
    };
    assert!(charged(5.5, false));
    assert!(!charged(5.5, true));
    assert!(!charged(9.0, false));
}

#[test]
fn a_solar_panel_cannot_light_its_own_lamp() {
    let mut b = Builder::new();
    let lamp = b.add(Lamp, 3.0, 0.6);
    let panel = b.add(SolarPanel, 5.5, 0.4);
    b.wire(panel, lamp);
    let mut run = b.run();
    run.seconds(2.0);
    assert_eq!(run.part(lamp).power, 0.0);
}

#[test]
fn magnifier_focuses_light_on_fuses_ropes_and_balloons() {
    let hot = |target: &mut dyn FnMut(&mut Builder)| {
        let mut b = Builder::new();
        light(&mut b);
        b.add(Magnifier, 6.0, 2.65);
        target(&mut b);
        let mut run = b.run();
        run.seconds(2.5);
        let beam = run.sim.light_beams().iter().find(|l| l.focused);
        assert!(beam.is_some_and(|l| (l.from.x - 6.0).abs() < 0.1));
        run
    };
    let run = hot(&mut |b| {
        b.add(WoodPlank, 9.0, 2.0);
        b.add(Dynamite, 8.5, 2.58);
    });
    assert!(run.saw(|e| matches!(e, SimEvent::FuseLit { .. })));
    let run = hot(&mut |b| {
        let hook = b.add(Hook, 8.0, 5.0);
        let weight = b.add(Weight, 8.0, 1.0);
        b.rope(hook, weight, &[]);
    });
    assert!(run.saw(|e| matches!(e, SimEvent::RopeCut { .. })));
    let run = hot(&mut |b| {
        let hook = b.add(Hook, 8.0, 1.0);
        let balloon = b.add(Balloon, 8.0, 3.0);
        b.rope(hook, balloon, &[]);
    });
    assert!(run.saw(|e| matches!(e, SimEvent::BalloonPopped { .. })));
    assert!(run.saw(|e| matches!(
        e,
        SimEvent::LinkRemoved {
            kind: LinkKind::Rope,
            ..
        }
    )));
}

#[test]
fn only_nearby_lamps_are_focused() {
    let lit = |x: f32| {
        let mut b = Builder::new();
        let outlet = b.add(Outlet, 1.0, 1.0);
        let lamp = b.add(Lamp, 3.0, 2.0);
        b.wire(outlet, lamp);
        b.add(Magnifier, x, 1.85);
        b.add(WoodPlank, x + 2.0, 1.2);
        b.add(Dynamite, x + 1.5, 1.8);
        let mut run = b.run();
        run.seconds(1.0);
        run.saw(|e| matches!(e, SimEvent::FuseLit { .. }))
    };
    assert!(lit(4.5));
    assert!(!lit(6.5));
}

#[test]
fn explosion_cuts_ropes_and_leaves_no_dangling_links() {
    let mut b = Builder::new();
    b.add(Dynamite, 5.0, 0.45);
    b.add(Candle, 4.5, 0.45);
    let hook = b.add(Hook, 6.0, 5.0);
    let bucket = b.add(Bucket, 6.0, 1.5);
    b.rope(hook, bucket, &[]);
    let mut run = b.run();
    run.seconds(3.0);
    assert_eq!(run.sim.links().count(), 0);
    let kinds: Vec<PartKind> = run.sim.parts().map(|p| p.kind).collect();
    assert_eq!(kinds, [Candle, Hook, Bucket]);
}
