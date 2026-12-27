//! What parts would reach from where they stand, to help with building.

use super::light::LightBeam;
use super::{Sim, cat};
use crate::level::{Machine, Room};
use crate::math::unit_deg;
use crate::part::{PartId, PartKind};
use crate::shape::{MAGNET_HALF_WIDTH, MAGNET_POLE, MAGNET_REACH, MAGNET_SPREAD};
use glam::Vec2;
use std::collections::BTreeSet;

/// Reach of the light and the magnets of a machine that has not started yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aim {
    /// Beams as if all lamps and flashlights were on.
    pub beams: Vec<LightBeam>,
    /// Solar panels that this light would reach.
    pub sunlit: Vec<PartId>,
    /// Electromagnets and the iron things in their field.
    pub pulled: Vec<(PartId, PartId)>,
}

/// Looks at a machine at rest. This costs about as much as starting it, so it is
/// meant to be done once for every change.
pub fn aim(room: &Room, machine: &Machine) -> Aim {
    let mut sim = Sim::new(room, machine, &[]);
    sim.physics.look_around();
    let kinds: Vec<PartKind> = sim.parts.iter().map(|p| p.kind()).collect();
    let of = |wanted: &[PartKind]| -> Vec<usize> {
        let all = kinds.iter().enumerate();
        let chosen = all.filter(|(_, kind)| wanted.contains(kind));
        chosen.map(|(index, _)| index).collect()
    };
    let targets = of(&[PartKind::SolarPanel, PartKind::Magnifier]);
    let mut reached = BTreeSet::new();
    let mut rays = Vec::new();
    for lamp in of(&[PartKind::Lamp]) {
        sim.trace_lamp(lamp, 0, &targets, &mut reached, &mut rays);
    }
    for flashlight in of(&[PartKind::Flashlight]) {
        sim.trace_flashlight(flashlight, &mut rays);
    }
    let id = |index: usize| sim.parts[index].placed.id;
    let is_hit = |panel: &usize| rays.iter().any(|ray| ray.hit == Some(*panel));
    let mut pulled = Vec::new();
    for magnet in of(&[PartKind::Electromagnet]) {
        let iron = (0..kinds.len()).filter(|i| kinds[*i].is_magnetic());
        let near = iron.filter(|i| sim.pull_of(magnet, *i).is_some());
        pulled.extend(near.map(|i| (id(magnet), id(i))));
    }
    Aim {
        beams: rays.iter().filter_map(|ray| ray.beam).collect(),
        sunlit: of(&[PartKind::SolarPanel])
            .into_iter()
            .filter(is_hit)
            .map(id)
            .collect(),
        pulled,
    }
}

/// Outline in the local frame of the area in which an electromagnet attracts
/// things or a sleeping cat sees mice, `None` for other parts. `share` shortens its
/// reach.
pub fn field(kind: PartKind, share: f32) -> Option<Vec<Vec2>> {
    const STEPS: usize = 24;
    // Straight ahead, the reach, the angle to each side and what is added to it.
    let (from, ahead, reach, spread, width) = match kind {
        PartKind::Electromagnet => (
            MAGNET_POLE,
            Vec2::NEG_Y,
            MAGNET_REACH * share,
            MAGNET_SPREAD,
            MAGNET_HALF_WIDTH,
        ),
        PartKind::RobotCat => {
            let spread = libm::acosf(cat::ATTENTION).to_degrees();
            (Vec2::ZERO, Vec2::X, cat::SIGHT * share, spread, 0.0)
        }
        _ => return None,
    };
    let side = crate::math::left(ahead);
    // Where the straight edge, which starts beside the middle, meets the arc.
    let edge = unit_deg(spread);
    let along = -width * edge.y + (reach * reach - (width * edge.x).powi(2)).max(0.0).sqrt();
    let corner = Vec2::new(along * edge.x, width + along * edge.y);
    let widest = libm::atan2f(corner.y, corner.x).to_degrees();
    let place = |local: Vec2| from + ahead * local.x + side * local.y;
    let mut outline = vec![place(Vec2::new(0.0, -width))];
    outline.extend((0..=STEPS).map(|i| {
        let angle = widest * (2.0 * i as f32 / STEPS as f32 - 1.0);
        place(unit_deg(angle) * reach)
    }));
    if width > 0.0 {
        outline.push(place(Vec2::new(0.0, width)));
    }
    Some(outline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Placed;

    fn look(parts: Vec<Placed>) -> Aim {
        let links = Vec::new();
        aim(&Room::default(), &Machine { parts, links })
    }

    #[test]
    fn beams_are_seen_before_the_start() {
        let mut parts = vec![
            Placed::new(1, PartKind::Flashlight, 3.0, 5.0),
            Placed::new(2, PartKind::Mirror, 8.0, 5.0),
            Placed::new(3, PartKind::SolarPanel, 8.0, 8.0),
        ];
        let bent = look(parts.clone());
        assert_eq!(bent.beams.len(), 2);
        assert!(bent.beams[0].to.distance(Vec2::new(8.0, 5.0)) < 0.01);
        assert!((bent.beams[1].to.x - 8.0).abs() < 0.01);
        assert_eq!(bent.sunlit, [PartId(3)]);
        parts[1].angle = 90.0;
        let away = look(parts);
        assert!(away.beams[1].to.y < 5.0 && away.sunlit.is_empty());
    }

    #[test]
    fn iron_in_the_field_is_known_before_the_start() {
        let seen = look(vec![
            Placed::new(1, PartKind::Electromagnet, 5.0, 6.0),
            Placed::new(2, PartKind::SteelBall, 5.5, 4.2),
            Placed::new(3, PartKind::SteelBall, 5.0, 2.0),
            Placed::new(4, PartKind::TennisBall, 5.0, 4.5),
        ]);
        assert_eq!(seen.pulled, [(PartId(1), PartId(2))]);
        assert_eq!(look(Vec::new()), Aim::default());
    }

    #[test]
    fn fields_are_as_large_as_they_work() {
        let magnet = field(PartKind::Electromagnet, 1.0).unwrap();
        let far = magnet.iter().map(|p| p.distance(MAGNET_POLE));
        assert!((far.fold(0.0, f32::max) - MAGNET_REACH).abs() < 1e-3);
        assert!(magnet.iter().all(|p| p.y <= MAGNET_POLE.y + 1e-3));
        let pulls = |local: Vec2| {
            let at = Vec2::new(5.0, 6.0) + local;
            let ball = Placed::new(2, PartKind::SteelBall, at.x, at.y);
            let magnet = Placed::new(1, PartKind::Electromagnet, 5.0, 6.0);
            !look(vec![magnet, ball]).pulled.is_empty()
        };
        let radius = 0.5 * PartKind::SteelBall.def().size.x;
        for tip in &magnet[1..magnet.len() - 1] {
            let ahead = (*tip - MAGNET_POLE).normalize();
            assert!(
                pulls(*tip) && !pulls(*tip + ahead * (radius + 0.05)),
                "{tip}"
            );
        }
        let cat = field(PartKind::RobotCat, 1.0).unwrap();
        assert!(
            cat.iter()
                .all(|p| p.x >= 0.0 && p.length() <= cat::SIGHT + 1e-3)
        );
        assert!(field(PartKind::Bell, 1.0).is_none());
    }
}
