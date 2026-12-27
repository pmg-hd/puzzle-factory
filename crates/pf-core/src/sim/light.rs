//! Lamps, flashlights, magnifiers, mirrors and solar panels.

use super::Sim;
use super::physics::Medium;
use crate::level::LinkKind;
use crate::math::{left, unit_deg};
use crate::part::PartKind;
use crate::shape;
use glam::Vec2;
use std::collections::{BTreeMap, BTreeSet};

const LAMP_REACH: f32 = 4.0;
const FLASHLIGHT_REACH: f32 = 8.0;
const FOCUSED_REACH: f32 = 4.0;
/// How close a lamp must be to a magnifier to be focused.
const LAMP_TO_LENS: f32 = 2.0;
/// Magnifiers that light passes through at most.
const MAX_LENSES: usize = 8;
/// Straight pieces that a beam consists of at most. Between two mirrors it
/// could go on for ever.
const MAX_LEGS: usize = 24;
/// Light that grazes a mirror more flatly is lost.
const MIRROR_GRAZE: f32 = 0.05;

/// A visible beam of light, or one straight piece of it: a mirror starts a new
/// piece where the last one ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightBeam {
    pub from: Vec2,
    pub to: Vec2,
    /// Went through a magnifier and is hot; otherwise the beam of a flashlight.
    pub focused: bool,
}

/// Light on its way from a lamp or flashlight. Kept for unlit lamps too, as
/// their light may matter for whether they get power. Lamps that never matter
/// are left out, see [`Sim::run_light`].
pub(super) struct Ray {
    /// The lamp or flashlight.
    pub source: usize,
    /// `None` for the glow of a lamp on a panel, which is not a beam.
    pub beam: Option<LightBeam>,
    /// The part that is hit.
    pub hit: Option<usize>,
}

impl Sim {
    /// Whether a solar panel gets light, given which lamps have power.
    pub(super) fn is_sunlit(&self, panel: usize, powered: &[bool]) -> bool {
        self.rays
            .iter()
            .any(|ray| ray.hit == Some(panel) && self.shines(ray.source, powered))
    }

    fn shines(&self, source: usize, powered: &[bool]) -> bool {
        let part = &self.parts[source];
        match part.kind() {
            PartKind::Lamp => powered.get(source).copied().unwrap_or(false),
            _ => part.on,
        }
    }

    /// Where each lamp gets its power from. Lamps with the same source are
    /// always lit together, those without a wire never.
    fn lamp_feeds(&self) -> BTreeMap<usize, usize> {
        let mut feeds = BTreeMap::new();
        for link in self.links.iter().flatten() {
            let [from, to] = link.ends;
            if link.alive
                && link.link.kind == LinkKind::Wire
                && self.parts[to].kind() == PartKind::Lamp
            {
                feeds
                    .entry(to)
                    // Two wires, in a damaged level: a case of its own.
                    .and_modify(|feed| *feed = to)
                    .or_insert(from);
            }
        }
        feeds
    }

    /// Traces all light for the current positions. Looking from hundreds of
    /// lamps at hundreds of panels takes longer than everything else in a step,
    /// so a panel is only checked against one visible lamp of each feed.
    pub(super) fn run_light(&mut self) {
        let feeds = self.lamp_feeds();
        let targets: Vec<usize> = (0..self.parts.len())
            .filter(|i| {
                let kind = self.parts[*i].kind();
                matches!(kind, PartKind::SolarPanel | PartKind::Magnifier)
            })
            .collect();
        // Pairs of a feed and a panel it shines on.
        let mut reached = BTreeSet::new();
        let mut rays = Vec::new();
        for source in 0..self.parts.len() {
            match self.parts[source].kind() {
                PartKind::Lamp => {
                    if let Some(feed) = feeds.get(&source) {
                        self.trace_lamp(source, *feed, &targets, &mut reached, &mut rays);
                    }
                }
                PartKind::Flashlight if self.parts[source].on => {
                    self.trace_flashlight(source, &mut rays);
                }
                _ => {}
            }
        }
        let powered: Vec<bool> = self.parts.iter().map(|p| p.powered).collect();
        self.beams = rays
            .iter()
            .filter(|ray| self.shines(ray.source, &powered))
            .filter_map(|ray| ray.beam)
            .collect();
        for index in 0..self.parts.len() {
            if self.parts[index].kind() == PartKind::Mirror {
                self.parts[index].on = rays
                    .iter()
                    .any(|ray| ray.hit == Some(index) && self.shines(ray.source, &powered));
            }
        }
        self.rays = rays;
    }

    pub(super) fn trace_lamp(
        &self,
        lamp: usize,
        feed: usize,
        targets: &[usize],
        reached: &mut BTreeSet<(usize, usize)>,
        rays: &mut Vec<Ray>,
    ) {
        let bulb = self.parts[lamp].point(shape::LAMP_BULB);
        for &index in targets {
            let part = &self.parts[index];
            let near = |reach: f32, target: Vec2| {
                bulb.distance(target) <= reach
                    && self.clear(bulb, target, &[lamp, index], Medium::Light)
            };
            match part.kind() {
                PartKind::SolarPanel if !reached.contains(&(feed, index)) => {
                    // Any visible corner of the panel will do.
                    let spots = [Vec2::ZERO, Vec2::new(-0.5, 0.3), Vec2::new(0.55, -0.15)];
                    if spots.iter().any(|spot| near(LAMP_REACH, part.point(*spot))) {
                        reached.insert((feed, index));
                        rays.push(Ray {
                            source: lamp,
                            beam: None,
                            hit: Some(index),
                        });
                    }
                }
                PartKind::Magnifier => {
                    let lens = part.point(shape::MAGNIFIER_LENS);
                    let dir = (lens - bulb).normalize_or_zero();
                    if near(LAMP_TO_LENS, lens) && dir.dot(part.rot).abs() > 0.5 {
                        self.trace(lamp, lens, dir, index, true, rays);
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn trace_flashlight(&self, source: usize, rays: &mut Vec<Ray>) {
        let from = self.parts[source].point(shape::FLASHLIGHT_LENS);
        let dir = self.parts[source].direction(Vec2::X);
        self.trace(source, from, dir, source, false, rays);
    }

    /// Centre of the lens that light arriving at `to` passes through, `None`
    /// when the part is no magnifier or the light misses the lens.
    fn lens_at(&self, part: usize, to: Vec2, dir: Vec2) -> Option<Vec2> {
        let part = self.parts.get(part)?;
        if part.kind() != PartKind::Magnifier {
            return None;
        }
        let lens = part.point(shape::MAGNIFIER_LENS);
        let height = (to - lens).dot(left(part.rot)).abs();
        (height <= shape::MAGNIFIER_RADIUS && dir.dot(part.rot).abs() > 0.5).then_some(lens)
    }

    /// Where light that arrives at `to` turns in a mirror and its direction after
    /// that, `None` when the part is no mirror or the light hits the edge of its
    /// plate. It turns in the middle of the plate, so that light on the grid stays
    /// on the grid from mirror to mirror.
    fn reflected(&self, part: usize, to: Vec2, dir: Vec2) -> Option<(Vec2, Vec2)> {
        let part = self.parts.get(part)?;
        if part.kind() != PartKind::Mirror {
            return None;
        }
        let along = part.direction(unit_deg(shape::MIRROR_ANGLE));
        let normal = left(along);
        let steep = dir.dot(normal);
        let depth = (part.pos - to).dot(normal);
        if steep.abs() < MIRROR_GRAZE || depth * steep <= 0.0 {
            return None;
        }
        let turn = to + dir * (depth / steep);
        let on_face = |point: Vec2| (point - part.pos).dot(along).abs() < shape::MIRROR_PLATE.x;
        (on_face(to) && on_face(turn))
            .then(|| (turn, (dir - normal * (2.0 * steep)).normalize_or(dir)))
    }

    /// Follows light from a lamp, a lens or a mirror, through magnifiers and from
    /// mirror to mirror. Each of them makes it reach as far as at the start.
    /// `ignore` is what the light comes out of.
    fn trace(
        &self,
        source: usize,
        mut from: Vec2,
        mut dir: Vec2,
        mut ignore: usize,
        mut focused: bool,
        rays: &mut Vec<Ray>,
    ) {
        let mut lenses = usize::from(focused);
        // The limits are for mirrors facing each other and for magnifiers piled
        // up in the same place.
        for _ in 0..MAX_LEGS {
            let reach = if focused {
                FOCUSED_REACH
            } else {
                FLASHLIGHT_REACH
            };
            let hit = self.cast(from, dir, reach, &[ignore], Medium::Light);
            let to = from + dir * hit.map_or(reach, |h| h.1);
            rays.push(Ray {
                source,
                beam: Some(LightBeam { from, to, focused }),
                hit: hit.map(|h| h.0),
            });
            let Some((part, _)) = hit else {
                break;
            };
            if let Some(lens) = self.lens_at(part, to, dir) {
                let onward = !focused || (lens - from).dot(dir) > 0.0;
                if !onward || lenses == MAX_LENSES {
                    break;
                }
                lenses += 1;
                (from, focused) = (lens, true);
            } else if let Some(turn) = self.reflected(part, to, dir) {
                (from, dir) = turn;
                if let Some(beam) = rays.last_mut().and_then(|ray| ray.beam.as_mut()) {
                    beam.to = from;
                }
            } else {
                break;
            }
            ignore = part;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::{Link, LinkKind, Machine, Placed, Room, SocketRef};
    use crate::part::PartId;

    /// A row of lamps above a row of panels. `feed` tells which outlet or
    /// switch, 1 or 2, each lamp is wired to.
    fn hall(feed: impl Fn(u32) -> Option<u32>) -> Sim {
        let mut parts = vec![
            Placed::new(1, PartKind::Outlet, 1.0, 5.0),
            // Has no power, so what is wired to it stays dark.
            Placed::new(2, PartKind::Switch, 3.0, 5.0),
        ];
        let mut links = Vec::new();
        for i in 0..8 {
            let x = 1.0 + i as f32;
            parts.push(Placed::new(10 + i, PartKind::Lamp, x, 3.0));
            parts.push(Placed::new(20 + i, PartKind::SolarPanel, x, 1.0));
            if let Some(from) = feed(i) {
                links.push(Link {
                    kind: LinkKind::Wire,
                    // The first socket of a switch takes power in.
                    a: SocketRef::new(from, u8::from(from == 2)),
                    b: SocketRef::new(10 + i, 0),
                    via: Vec::new(),
                });
            }
        }
        let mut sim = Sim::new(&Room::default(), &Machine { parts, links }, &[]);
        for _ in 0..3 {
            sim.step();
        }
        sim
    }

    fn lit(sim: &Sim) -> usize {
        (20..28)
            .filter(|id| sim.parts[sim.index[&PartId(*id)]].on)
            .count()
    }

    #[test]
    fn lamps_only_look_for_panels_when_it_matters() {
        let dark = hall(|_| None);
        assert_eq!((lit(&dark), dark.rays.len()), (0, 0));
        let bright = hall(|_| Some(1));
        assert_eq!((lit(&bright), bright.rays.len()), (8, 8));
        // A dark lamp that is found first must not hide a lit one.
        let mixed = hall(|i| Some(if i % 2 == 0 { 2 } else { 1 }));
        assert_eq!(lit(&mixed), 8);
        assert!((9..=16).contains(&mixed.rays.len()));
        let off = hall(|_| Some(2));
        assert_eq!((lit(&off), off.rays.len()), (0, 8));
    }
}
