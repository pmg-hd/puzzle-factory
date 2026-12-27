//! What a player can build: which items of the bin, how they are linked, and
//! where they are put. Shared by the explorer and the campaign test.

use crate::trial::Trace;
use glam::Vec2;
use pf_core::edit::{self, GRID};
use pf_core::part::{Category, SocketKind};
use pf_core::shape;
use pf_core::{Level, Link, LinkKind, Machine, PartId, PartKind, Placed, SocketRef, StockKind};
use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;

/// Small deterministic generator (SplitMix64).
#[derive(Clone, Debug)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    pub fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    pub fn chance(&mut self, probability: f32) -> bool {
        self.unit() < probability
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }

    /// Roughly normally distributed around zero.
    fn spread(&mut self, deviation: f32) -> f32 {
        (0..6).map(|_| self.unit() - 0.5).sum::<f32>() * 1.414 * deviation
    }

    fn spread2(&mut self, deviation: f32) -> Vec2 {
        Vec2::new(self.spread(deviation), self.spread(deviation))
    }
}

/// Every part of the bin with an id of its own, solution or not.
pub fn stock_parts(level: &Level) -> Vec<(PartId, PartKind)> {
    let mut id = level.machine.next_id().0.max(101);
    let mut parts = Vec::new();
    for stock in &level.stock {
        if let StockKind::Part(kind) = stock.item {
            for _ in 0..stock.count {
                parts.push((PartId(id), kind));
                id += 1;
            }
        }
    }
    parts
}

pub fn stock_links(level: &Level, kind: LinkKind) -> usize {
    let same = level.stock.iter();
    same.filter(|s| s.item == StockKind::Link(kind))
        .map(|s| s.count as usize)
        .sum()
}

/// All different ways to take parts out of the bin, the empty one included.
pub fn part_choices(level: &Level) -> Vec<Vec<(PartId, PartKind)>> {
    let mut choices: Vec<Vec<(PartId, PartKind)>> = vec![Vec::new()];
    let mut by_kind: BTreeMap<PartKind, Vec<PartId>> = BTreeMap::new();
    for (id, kind) in stock_parts(level) {
        by_kind.entry(kind).or_default().push(id);
    }
    for (kind, ids) in by_kind {
        choices = choices
            .iter()
            .flat_map(|taken| {
                (0..=ids.len()).map(|count| {
                    let more = ids[..count].iter().map(|id| (*id, kind));
                    taken.iter().copied().chain(more).collect()
                })
            })
            .collect();
    }
    choices.sort_by_key(Vec::len);
    choices
}

/// Most sets of links to consider for one choice of parts.
const MAX_WIRINGS: usize = 6000;

/// All sets of links between the machine and the chosen parts in which every
/// link could be of use: electricity comes from somewhere and goes somewhere,
/// shafts are driven and drive something, ropes hold something that moves.
/// Links between parts of the level that are too far apart are left out.
pub fn wirings(level: &Level, parts: &[(PartId, PartKind)]) -> Vec<Vec<Link>> {
    let mut machine = level.machine.clone();
    let fixed = machine.parts.len();
    for (id, kind) in parts {
        machine.parts.push(Placed {
            id: *id,
            ..Placed::new(0, *kind, 0.0, 0.0)
        });
    }
    let mut sockets: BTreeMap<u8, Vec<(SocketRef, bool)>> = BTreeMap::new();
    let class = |kind: SocketKind| match kind {
        SocketKind::Rope => 0,
        SocketKind::RopeGuide => 1,
        SocketKind::Shaft => 2,
        SocketKind::PowerOut => 3,
        SocketKind::PowerIn => 4,
    };
    for (index, part) in machine.parts.iter().enumerate() {
        for (number, socket) in part.kind.def().sockets.iter().enumerate() {
            let own = SocketRef {
                part: part.id,
                socket: number as u8,
            };
            let list = sockets.entry(class(socket.kind)).or_default();
            list.push((own, index < fixed));
        }
    }
    let of = |kind: SocketKind| sockets.get(&class(kind)).cloned().unwrap_or_default();
    // Whether the level's own links leave room for this one, whose ends are
    // near enough if both are fixed.
    let possible = |link: &Link, fixed_ends: bool| {
        use edit::LinkProblem::TooLong;
        match edit::can_link(&machine, link) {
            Ok(()) => true,
            Err(TooLong { .. }) => !fixed_ends,
            Err(_) => false,
        }
    };
    let link = |kind, a, b, via| Link { kind, a, b, via };
    let pairs = |from: &[(SocketRef, bool)], to: &[(SocketRef, bool)], kind, ordered: bool| {
        let mut found = Vec::new();
        for (i, a) in from.iter().enumerate() {
            for b in to.iter().skip(if ordered { 0 } else { i + 1 }) {
                let candidate = link(kind, a.0, b.0, Vec::new());
                if possible(&candidate, a.1 && b.1) {
                    found.push(candidate);
                }
            }
        }
        found
    };

    let (outputs, inputs) = (of(SocketKind::PowerOut), of(SocketKind::PowerIn));
    let wires = pairs(&outputs, &inputs, LinkKind::Wire, true);
    let shafts = of(SocketKind::Shaft);
    let belts = pairs(&shafts, &shafts, LinkKind::Belt, false);
    let kind_of = |id: PartId| machine.part(id).map_or(PartKind::Hook, |p| p.kind);
    let moves = |s: &SocketRef| {
        let kind = kind_of(s.part);
        kind.def().dynamic || kind == PartKind::Seesaw
    };
    let ends = of(SocketKind::Rope);
    let pulleys = of(SocketKind::RopeGuide);
    let mut ropes = Vec::new();
    for (i, a) in ends.iter().enumerate() {
        for b in &ends[i + 1..] {
            if !moves(&a.0) && !moves(&b.0) {
                continue;
            }
            for via in orders(&pulleys) {
                let fixed_ends = a.1 && b.1 && via.iter().all(|v| v.1);
                let candidate = link(
                    LinkKind::Rope,
                    a.0,
                    b.0,
                    via.iter().map(|v| v.0).collect::<Vec<_>>(),
                );
                if possible(&candidate, fixed_ends) {
                    ropes.push(candidate);
                }
            }
        }
    }

    let mut result: Vec<Vec<Link>> = vec![Vec::new()];
    for (kind, candidates) in [
        (LinkKind::Rope, &ropes),
        (LinkKind::Belt, &belts),
        (LinkKind::Wire, &wires),
    ] {
        let sets = subsets(candidates, stock_links(level, kind), &|set: &[&Link]| {
            fits_sockets(&machine, set)
        });
        let mut combined = Vec::new();
        'all: for links in &result {
            for set in &sets {
                let more = set.iter().map(|l| (*l).clone());
                combined.push(links.iter().cloned().chain(more).collect());
                if combined.len() >= 20 * MAX_WIRINGS {
                    break 'all;
                }
            }
        }
        result = combined;
    }
    result.retain(|links| is_useful(level, &machine, links));
    result.sort_by_key(Vec::len);
    result.truncate(MAX_WIRINGS);
    result
}

/// Sequences of up to three of the pulleys.
fn orders(pulleys: &[(SocketRef, bool)]) -> Vec<Vec<(SocketRef, bool)>> {
    let mut found: Vec<Vec<(SocketRef, bool)>> = vec![Vec::new()];
    let mut start = 0;
    for _ in 0..3 {
        let end = found.len();
        for index in start..end {
            for pulley in pulleys {
                if !found[index].contains(pulley) {
                    let mut longer = found[index].clone();
                    longer.push(*pulley);
                    found.push(longer);
                }
            }
        }
        start = end;
    }
    found
}

/// All subsets of up to `max` items that `fits` accepts.
fn subsets<'a, T>(items: &'a [T], max: usize, fits: &dyn Fn(&[&T]) -> bool) -> Vec<Vec<&'a T>> {
    let mut found: Vec<(usize, Vec<&T>)> = vec![(0, Vec::new())];
    let mut start = 0;
    for _ in 0..max {
        let end = found.len();
        for index in start..end {
            let (first, taken) = found[index].clone();
            for (next, item) in items.iter().enumerate().skip(first) {
                let mut set = taken.clone();
                set.push(item);
                if fits(&set) && found.len() < 20 * MAX_WIRINGS {
                    found.push((next + 1, set));
                }
            }
        }
        start = end;
    }
    found.into_iter().map(|(_, set)| set).collect()
}

/// Whether no socket gets more links than it can hold.
fn fits_sockets(machine: &Machine, set: &[&Link]) -> bool {
    let mut uses: BTreeMap<(PartId, u8), usize> = BTreeMap::new();
    let all = machine.links.iter().chain(set.iter().copied());
    for link in all.filter(|l| l.kind == set[0].kind) {
        let from = (link.kind != LinkKind::Wire).then_some(&link.a);
        for socket in from.into_iter().chain([&link.b]).chain(&link.via) {
            *uses.entry((socket.part, socket.socket)).or_default() += 1;
        }
    }
    let limit = match set[0].kind {
        LinkKind::Belt => edit::MAX_BELTS_PER_SHAFT,
        _ => 1,
    };
    uses.values().all(|n| *n <= limit)
}

fn is_gear(kind: PartKind) -> bool {
    matches!(kind, PartKind::SmallGear | PartKind::LargeGear)
}

/// Whether no link is obviously dead.
fn is_useful(level: &Level, machine: &Machine, links: &[Link]) -> bool {
    use PartKind::*;
    let kind_of = |id: PartId| machine.part(id).map_or(Hook, |p| p.kind);
    let all = || machine.links.iter().chain(links);
    let wires = || all().filter(|l| l.kind == LinkKind::Wire);
    let is_goal = |id: PartId| level.goals.iter().any(|g| g.parts().any(|p| p == id));
    // Gears may touch each other, wherever they are put.
    let gears = machine.parts.iter().filter(|p| is_gear(p.kind)).count();
    let train = |id: PartId| -> BTreeSet<PartId> {
        let mut train = BTreeSet::from([id]);
        loop {
            let before = train.len();
            for link in all().filter(|l| l.kind == LinkKind::Belt) {
                if train.contains(&link.a.part) || train.contains(&link.b.part) {
                    train.extend([link.a.part, link.b.part]);
                }
            }
            if train.iter().any(|p| is_gear(kind_of(*p))) {
                let gears = machine.parts.iter().filter(|p| is_gear(p.kind));
                train.extend(gears.map(|p| p.id));
            }
            if train.len() == before {
                return train;
            }
        }
    };
    let has_input = |id: PartId| wires().any(|w| w.b.part == id);
    let drives = |id: PartId| match kind_of(id) {
        HamsterWheel | Windmill => true,
        Motor => has_input(id),
        _ => false,
    };
    links.iter().all(|link| match link.kind {
        LinkKind::Rope => true,
        LinkKind::Belt => {
            let train = train(link.a.part);
            let loose_gear = |id: PartId| {
                let belts = all().filter(|l| l.kind == LinkKind::Belt && l.touches(id));
                is_gear(kind_of(id)) && gears < 2 && belts.count() < 2 && !is_goal(id)
            };
            train.iter().any(|id| drives(*id))
                && train
                    .iter()
                    .any(|id| matches!(kind_of(*id), Conveyor | Lift | Generator) || is_goal(*id))
                && ![link.a.part, link.b.part].into_iter().any(loose_gear)
        }
        LinkKind::Wire => {
            let (from, to) = (link.a.part, link.b.part);
            let source = match kind_of(from) {
                Switch | Button => has_input(from),
                Generator => train(from).iter().any(|id| drives(*id)),
                _ => true,
            };
            let sink = match kind_of(to) {
                Switch | Button => wires().any(|w| w.a.part == to),
                Motor => train(to).len() > 1 || is_goal(to),
                _ => true,
            };
            source && sink
        }
    })
}

/// Parts out of the bin where they were dropped, and links.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Build {
    pub parts: Vec<Placed>,
    pub links: Vec<Link>,
}

impl Build {
    pub fn as_machine(&self) -> Machine {
        Machine {
            parts: self.parts.clone(),
            links: self.links.clone(),
        }
    }

    /// The machine with everything in it, if the game allows to build it.
    pub fn machine(&self, level: &Level) -> Option<Machine> {
        let mut machine = level.machine.clone();
        for part in &self.parts {
            let taken = machine.part(part.id).is_some();
            if taken || edit::can_place(&machine, part, &level.room).is_err() {
                return None;
            }
            machine.parts.push(*part);
        }
        for link in &self.links {
            edit::can_link(&machine, link).ok()?;
            machine.links.push(link.clone());
        }
        Some(machine)
    }

    /// Lets go of the part `index` where it is, as the game does it: it goes to
    /// the closest place that has room for it, on the grid or joined to
    /// something. `false` if there is none.
    pub fn drop_part(&mut self, level: &Level, index: usize) -> bool {
        let mut machine = level.machine.clone();
        let others = self.parts.iter().enumerate().filter(|(i, _)| *i != index);
        machine.parts.extend(others.map(|(_, p)| *p));
        // What hangs on a rope is not put on what is below it.
        machine.links.extend(self.links.iter().cloned());
        let part = &mut self.parts[index];
        let place = edit::settle(&machine, &level.room, part, None, edit::MAGNET, |_| true);
        if let Some(pos) = place {
            part.pos = pos;
        }
        place.is_some()
    }

    /// Distinguishes builds that are the same machine.
    pub fn key(&self) -> String {
        let mut key = String::new();
        for p in &self.parts {
            let at = (p.pos * 50.0).round();
            let turn = p.angle.rem_euclid(360.0);
            key += &format!(
                "{} {} {} {turn} {} {};",
                p.id.0, at.x, at.y, p.flip, p.length
            );
        }
        key + &format!("{:?}", self.links)
    }
}

/// Places worth trying.
pub struct Clues {
    /// Points on the way of things that move.
    paths: Vec<Vec2>,
    /// The same for what the wind can move.
    light: Vec<Vec2>,
    /// Points on ropes and on the way that light takes.
    lines: Vec<Vec2>,
    /// Parts of the level that do something, and all of them.
    active: Vec<Placed>,
    all: Vec<Placed>,
    room: Vec2,
}

impl Clues {
    pub fn new(level: &Level, trace: &Trace) -> Self {
        let mut clues = Clues {
            paths: Vec::new(),
            light: Vec::new(),
            lines: Vec::new(),
            active: Vec::new(),
            all: level.machine.parts.clone(),
            room: Vec2::new(level.room.width, level.room.height),
        };
        for (kind, path) in trace.paths.values() {
            let points = path.windows(2).flat_map(|w| [w[0], w[0].midpoint(w[1])]);
            let points: Vec<Vec2> = points.chain(path.last().copied()).collect();
            use PartKind::*;
            if matches!(kind, Balloon | TennisBall | Basketball | Bucket | Domino) {
                clues.light.extend(&points);
            }
            clues.paths.extend(points);
        }
        let (_, views) = pf_core::sim::rest_views(&level.machine);
        let ropes = views.iter().filter(|(_, l)| l.kind == LinkKind::Rope);
        for (_, rope) in ropes {
            for w in rope.points.windows(2) {
                let steps = (w[0].distance(w[1]) / 0.25).ceil() as u32;
                let points = (0..steps).map(|n| w[0].lerp(w[1], n as f32 / steps as f32));
                clues.lines.extend(points);
            }
        }
        for part in &level.machine.parts {
            if part.kind.def().category != Category::Structure {
                clues.active.push(*part);
            }
            if part.kind == PartKind::Flashlight {
                let points = (1..16).map(|n| Vec2::new(0.5 * n as f32, 0.0));
                let points = points.map(|ahead| part.to_world(shape::FLASHLIGHT_LENS + ahead));
                clues.lines.extend(points);
            }
        }
        for beam in &trace.beams {
            let steps = (beam[0].distance(beam[1]) / 0.5).ceil() as u32;
            let points = (1..=steps).map(|n| beam[0].lerp(beam[1], n as f32 / steps as f32));
            clues.lines.extend(points);
        }
        clues
    }

    /// A place, angle and length for a part that somebody who looks at the
    /// machine might try. `others` are the parts placed so far.
    pub fn suggest(&self, rng: &mut Rng, id: PartId, kind: PartKind, others: &[Placed]) -> Placed {
        let mut part = Placed {
            id,
            ..Placed::new(0, kind, 0.0, 0.0)
        };
        self.turn(rng, &mut part);
        let everything = || self.active.iter().chain(others);
        let of_kind = |rng: &mut Rng, wanted: &dyn Fn(PartKind) -> bool| {
            let found: Vec<Placed> = everything().filter(|p| wanted(p.kind)).copied().collect();
            rng.pick(&found).copied()
        };
        // Parts with a purpose go where they can fulfil it, mostly.
        if rng.chance(0.5) {
            let special = match kind {
                PartKind::Fan => {
                    let mill = of_kind(rng, &|k| k == PartKind::Windmill).map(|p| p.pos);
                    let target = match mill {
                        Some(mill) if rng.chance(0.5) => Some(mill),
                        _ => rng.pick(&self.light).copied(),
                    };
                    target.map(|target| {
                        let away = Vec2::new(rng.range(0.7, 4.0), 0.0);
                        part.to_world(-away - shape::FAN_HUB) + target
                    })
                }
                PartKind::Windmill => of_kind(rng, &|k| k == PartKind::Fan)
                    .map(|fan| fan.to_world(shape::FAN_HUB + Vec2::new(rng.range(1.2, 4.5), 0.0))),
                PartKind::SmallGear | PartKind::LargeGear => of_kind(rng, &is_gear).map(|gear| {
                    let mesh = edit::mesh_distance(kind, gear.kind).unwrap_or(1.0);
                    gear.pos + mesh * Vec2::from_angle(rng.range(0.0, TAU))
                }),
                PartKind::Flashlight => {
                    let lit = |k| {
                        use PartKind::*;
                        matches!(k, SolarPanel | Magnifier | Mirror)
                    };
                    of_kind(rng, &lit).map(|panel| {
                        let away = Vec2::new(rng.range(1.0, 7.0), 0.0);
                        part.to_world(-away - shape::FLASHLIGHT_LENS) + panel.pos
                    })
                }
                PartKind::Electromagnet => of_kind(rng, &PartKind::is_magnetic).map(|iron| {
                    let below = Vec2::new(0.0, -rng.range(0.3, shape::MAGNET_REACH));
                    iron.pos - part.to_world(shape::MAGNET_POLE + below)
                }),
                PartKind::RobotCat => of_kind(rng, &|k| k == PartKind::ToyMouse)
                    .map(|mouse| mouse.pos + Vec2::new(rng.range(-4.0, 4.0), 0.3)),
                PartKind::SolarPanel | PartKind::Magnifier => {
                    let shines = |k| matches!(k, PartKind::Lamp | PartKind::Flashlight);
                    of_kind(rng, &shines).map(|lamp| match lamp.kind {
                        PartKind::Lamp => {
                            let bulb = lamp.to_world(shape::LAMP_BULB);
                            bulb + Vec2::from_angle(rng.range(0.0, TAU)) * rng.range(0.7, 2.0)
                        }
                        _ => lamp.to_world(Vec2::new(rng.range(1.0, 7.0), 0.0)),
                    })
                }
                _ => None,
            };
            if let Some(pos) = special {
                part.pos = pos + rng.spread2(0.15);
                return part;
            }
        }
        let point = match rng.below(12) {
            0..=4 => rng.pick(&self.paths).copied(),
            5 | 6 if !self.lines.is_empty() => rng.pick(&self.lines).copied(),
            7 | 8 => rng.pick(&self.active).map(|p| near(rng, p)),
            9 => rng.pick(&self.all).map(|p| near(rng, p)),
            10 => rng.pick(others).map(|p| near(rng, p)),
            _ => None,
        };
        let point = point
            .unwrap_or_else(|| Vec2::new(rng.range(0.0, self.room.x), rng.range(0.0, self.room.y)));
        // The point is where the part works, or somewhere on or beside it.
        let spots = working_points(kind);
        let local = match rng.pick(&spots) {
            Some(spot) if rng.chance(0.6) => *spot,
            _ => {
                let half = 0.5 * part.size() + 0.4;
                Vec2::new(rng.range(-half.x, half.x), rng.range(-half.y, half.y))
            }
        };
        part.pos = point - part.to_world(local) + rng.spread2(0.15);
        part
    }

    /// Turns, flips and stretches a part as the game allows it. Small angles
    /// and the usual length are more likely.
    fn turn(&self, rng: &mut Rng, part: &mut Placed) {
        let def = part.kind.def();
        part.flip = def.can_flip && rng.chance(0.5);
        if def.rotate_step > 0.0 && !rng.chance(0.4) {
            let steps = (360.0 / def.rotate_step) as i32;
            let step = if steps > 8 && rng.chance(0.6) {
                [-2, -1, 1, 2][rng.below(4)]
            } else {
                rng.below(steps as usize) as i32
            };
            part.angle = normal(step as f32 * def.rotate_step);
        }
        if let Some(resize) = def.resize
            && rng.chance(0.5)
        {
            let steps = ((resize.max - resize.min) / resize.step).round() as usize;
            part.length = resize.min + rng.below(steps + 1) as f32 * resize.step;
        }
    }

    /// A random build with these parts and links, dropped as in the game.
    pub fn build(
        &self,
        rng: &mut Rng,
        level: &Level,
        parts: &[(PartId, PartKind)],
        links: &[Link],
    ) -> Option<Build> {
        let mut build = Build {
            parts: Vec::new(),
            links: links.to_vec(),
        };
        let mut order = parts.to_vec();
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        for (id, kind) in order {
            let part = self.suggest(rng, id, kind, &build.parts);
            build.parts.push(part);
            if !build.drop_part(level, build.parts.len() - 1) {
                return None;
            }
        }
        build.parts.sort_by_key(|p| p.id);
        Some(build)
    }

    /// A build that differs a little, in one respect.
    pub fn vary(&self, rng: &mut Rng, level: &Level, build: &Build) -> Option<Build> {
        let mut new = build.clone();
        if new.parts.is_empty() {
            return None;
        }
        let index = rng.below(new.parts.len());
        let part = &mut new.parts[index];
        let def = part.kind.def();
        match rng.below(10) {
            0..=3 => part.pos += rng.spread2(0.3) + nudge(rng),
            4 | 5 => part.pos += rng.spread2(1.0),
            6 if def.rotate_step > 0.0 => {
                let step = if rng.chance(0.5) { 1.0 } else { -1.0 };
                part.angle = normal(part.angle + step * def.rotate_step);
            }
            7 if def.can_flip => part.flip = !part.flip,
            8 if def.resize.is_some() => {
                let pos = part.pos;
                let angle = part.angle;
                self.turn(rng, part);
                (part.pos, part.angle) = (pos, angle);
            }
            _ => {
                let (id, kind) = (part.id, part.kind);
                let others: Vec<Placed> =
                    new.parts.iter().filter(|p| p.id != id).copied().collect();
                new.parts[index] = self.suggest(rng, id, kind, &others);
            }
        }
        new.drop_part(level, index).then_some(new)
    }
}

/// One step of the grid in some direction.
fn nudge(rng: &mut Rng) -> Vec2 {
    [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y][rng.below(4)] * GRID
}

/// A point on the part or up to half a metre beside it.
fn near(rng: &mut Rng, part: &Placed) -> Vec2 {
    let half = 0.5 * part.size() + 0.5;
    part.to_world(Vec2::new(
        rng.range(-half.x, half.x),
        rng.range(-half.y, half.y),
    ))
}

fn normal(angle: f32) -> f32 {
    let angle = angle.rem_euclid(360.0);
    if angle > 180.0 { angle - 360.0 } else { angle }
}

/// Where parts touch, burn, cut or focus what they are made for.
fn working_points(kind: PartKind) -> Vec<Vec2> {
    let v = Vec2::new;
    match kind {
        PartKind::Candle => vec![v(0.0, 0.35)],
        PartKind::Scissors => vec![v(0.3, 0.0), v(-0.4, 0.2)],
        PartKind::Magnifier => vec![shape::MAGNIFIER_LENS],
        PartKind::BoxingGlove => vec![v(0.0, 0.6), v(1.2, 0.0)],
        PartKind::Trampoline => vec![v(0.0, 0.4)],
        PartKind::Switch => vec![v(0.0, 0.7)],
        PartKind::Button => vec![v(0.0, 0.4)],
        PartKind::Tacks => vec![v(0.0, 0.4)],
        PartKind::Dynamite | PartKind::Rocket => vec![v(0.0, 0.3), v(0.0, -0.6)],
        PartKind::Cannon => vec![v(-0.7, 0.2)],
        PartKind::WoodPlank | PartKind::SteelBeam | PartKind::BrickWall => {
            vec![v(-0.7, 0.5), v(0.0, 0.5), v(0.7, 0.5)]
        }
        PartKind::Balloon => vec![v(0.0, -0.6)],
        // On the tray, and where it unloads.
        PartKind::Lift => vec![v(0.2, -1.2), v(-1.0, 1.7)],
        PartKind::Mirror => vec![Vec2::ZERO],
        PartKind::Electromagnet => vec![v(0.0, -1.0)],
        PartKind::Timer => vec![v(0.0, 0.7)],
        PartKind::RobotCat => vec![v(0.0, 0.6), v(0.7, 0.0)],
        _ => Vec::new(),
    }
}
