//! Mirrors: beams around corners.

mod common;

use common::Builder;
use pf_core::PartKind::*;
use pf_core::{LinkKind, SimEvent};

/// A flashlight at the left that shines to the right along `y` once a ball has
/// fallen on it.
fn flashlight(b: &mut Builder, x: f32, y: f32) -> u32 {
    let light = b.add(Flashlight, x, y);
    b.add(TennisBall, x, y + 1.0);
    light
}

#[test]
fn mirror_turns_the_beam_around_the_corner() {
    for (angle, up) in [(0.0, 1.0f32), (90.0, -1.0), (180.0, 1.0)] {
        let mut b = Builder::new();
        flashlight(&mut b, 4.0, 5.0);
        let mirror = b.angled(Mirror, 9.0, 5.0, angle);
        let mut run = b.run();
        run.seconds(2.0);
        let beams = run.sim.light_beams();
        assert_eq!(beams.len(), 2, "{beams:?}");
        assert_eq!(beams[0].to, beams[1].from);
        let way = beams[1].to - beams[1].from;
        assert!(way.x.abs() < 0.01 && way.y * up > 3.0, "{way}");
        // Exactly on the grid, so that several mirrors in a row stay easy.
        assert!((beams[1].from.x - 9.0).abs() < 1e-3, "{}", beams[1].from);
        assert_eq!(run.part(mirror).power, 1.0);
    }
}

#[test]
fn mirrors_in_a_row_feed_a_solar_panel() {
    let mut b = Builder::new();
    flashlight(&mut b, 2.0, 5.0);
    // Up, to the right, down, to the right.
    b.angled(Mirror, 6.0, 5.0, 0.0);
    b.angled(Mirror, 6.0, 9.0, 0.0);
    b.angled(Mirror, 12.0, 9.0, 90.0);
    let last = b.angled(Mirror, 12.0, 3.0, 90.0);
    let panel = b.add(SolarPanel, 16.0, 3.0);
    let lamp = b.add(Lamp, 17.0, 7.0);
    b.wire(panel, lamp);
    b.activate(lamp);
    let mut run = b.run();
    run.seconds(2.0);
    assert_eq!(run.sim.light_beams().len(), 5);
    assert!(run.part(last).power > 0.9);
    assert!(run.goal(0).met);
}

#[test]
fn mirror_and_magnifier_burn_a_rope() {
    // The magnifier in front of the mirror and behind it.
    for (lens_x, lens_y, angle) in [(6.0, 5.0, 0.0), (9.0, 6.5, 90.0)] {
        let mut b = Builder::new();
        flashlight(&mut b, 3.0, 5.0);
        let lens = b.angled(Magnifier, lens_x, lens_y, angle);
        // The lens is not in the middle of the part.
        let part = b.machine.parts.last_mut().unwrap();
        part.pos -= part.to_world(pf_core::shape::MAGNIFIER_LENS) - part.pos;
        b.add(Mirror, 9.0, 5.0);
        let hook = b.add(Hook, 8.0, 8.0);
        let other = b.add(Hook, 10.0, 8.0);
        let rope = b.link(LinkKind::Rope, (hook, 0), (other, 0), &[]);
        let mut run = b.run();
        run.seconds(3.0);
        assert!(run.link(rope).is_none(), "lens {lens} at {lens_x}");
        assert!(run.saw(|e| matches!(e, SimEvent::RopeCut { .. })));
    }
}

#[test]
fn mirrors_facing_each_other_end_the_beam() {
    let mut b = Builder::new();
    flashlight(&mut b, 4.0, 5.0);
    b.angled(Mirror, 12.0, 5.0, 45.0);
    b.angled(Mirror, 8.0, 5.5, 45.0);
    b.angled(Mirror, 12.0, 5.5, 50.0);
    let mut run = b.run();
    run.seconds(2.0);
    assert!((1..=24).contains(&run.sim.light_beams().len()));
}

#[test]
fn edge_of_the_mirror_does_not_reflect() {
    let mut b = Builder::new();
    flashlight(&mut b, 4.0, 5.0);
    // The plate lies along the beam.
    b.angled(Mirror, 9.0, 5.0, -45.0);
    let mut run = b.run();
    run.seconds(2.0);
    assert_eq!(run.sim.light_beams().len(), 1);
}
