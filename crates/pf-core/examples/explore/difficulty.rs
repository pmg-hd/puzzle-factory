//! How hard a level is for a person. See docs/LEVEL_DESIGN.md for the reasons
//! behind the weights.

use crate::attempt::{Build, Clues, Rng, stock_links, stock_parts, wirings};
use crate::machinery::{Need, Needs, in_goal, is_machinery};
use crate::trial::{self, Trace, parallel};
use glam::Vec2;
use pf_core::edit::{self, GRID};
use pf_core::{Level, LinkKind, Machine, PartId, PartKind, Placed};
use std::collections::{BTreeMap, BTreeSet};

/// What the score is made of.
#[derive(Clone, Debug, Default)]
pub struct Difficulty {
    /// Parts and links that the player adds.
    pub parts: usize,
    pub links: usize,
    /// Things that set each other off, one after the other.
    pub chain: usize,
    /// Different mechanisms among them.
    pub mechanisms: usize,
    /// Those that the player gets to handle and no earlier level needed.
    pub new: usize,
    pub goals: usize,
    /// Items that are left in the bin.
    pub decoys: usize,
    /// Different ways to link the same parts that make some sense.
    pub wirings: usize,
    /// Share of plausible attempts, with the right parts and links, that work.
    pub luck: f32,
    /// Share of the places within 1 m of the one in the solution that work, for
    /// the most delicate part.
    pub tolerance: f32,
    /// Share of the parts of the solution that belong where the untouched
    /// machine shows that something is missing.
    pub shown: f32,
}

impl Difficulty {
    /// The parts of the score, with their names.
    pub fn terms(&self) -> [(&'static str, f32); 9] {
        let surprise = -self.luck.max(1e-6).log2();
        [
            ("items", 0.5 * self.parts as f32 + 0.4 * self.links as f32),
            ("chain", 0.4 * self.chain.saturating_sub(1) as f32),
            ("mechanisms", 0.3 * self.mechanisms.saturating_sub(1) as f32),
            ("new", 0.4 * self.new.min(4) as f32),
            ("goals", 1.0 * self.goals.saturating_sub(1).min(2) as f32),
            (
                "choice",
                0.3 * self.decoys as f32 + 0.15 * (self.wirings.max(1) as f32).log2(),
            ),
            ("luck", 0.35 * surprise),
            ("precision", 1.5 * (0.5 - self.tolerance).max(0.0)),
            ("hidden", 0.5 * (1.0 - self.shown)),
        ]
    }

    pub fn score(&self) -> f32 {
        self.terms().iter().map(|(_, value)| value).sum()
    }
}

/// Words for what a part shows, `None` for scenery.
pub fn mechanism(kind: PartKind) -> Option<&'static str> {
    use PartKind::*;
    Some(match kind {
        BowlingBall | Basketball | TennisBall | SteelBall | Crate => "rolling",
        Balloon => "balloon",
        WoodPlank | BrickWall | SteelBeam | Ramp | Basket | Bell => return None,
        Pipe | PipeElbow => "pipes",
        Trampoline => "trampoline",
        Seesaw => "seesaw",
        Conveyor => "conveyor",
        SmallGear | LargeGear => "gears",
        Motor => "motor",
        HamsterWheel => "hamster",
        Windmill => "windmill",
        Generator => "generator",
        Outlet => "wires",
        Switch => "switch",
        Button => "button",
        SolarPanel => "solar",
        Fan => "wind",
        Lamp => "lamp",
        Flashlight => "flashlight",
        Magnifier => "magnifier",
        Candle => "flame",
        Dynamite => "dynamite",
        Rocket => "rocket",
        Cannon => "cannon",
        Hook | Pulley | Bucket | Weight => "ropes",
        Scissors => "scissors",
        BoxingGlove => "glove",
        Tacks => "tacks",
        Domino => "dominoes",
        ToyMouse => "mouse",
        Lift => "lift",
        Mirror => "mirror",
        Electromagnet => "magnet",
        Timer => "timer",
        RobotCat => "cat",
    })
}

/// The mechanisms that a solution needs.
pub fn mechanisms(level: &Level, build: &Build, needs: &Needs) -> BTreeSet<&'static str> {
    let fixed = level.machine.parts.iter().filter(|p| {
        in_goal(level, p.id) || needs.parts.get(&p.id).is_none_or(|n| *n == Need::Needed)
    });
    let mut found: BTreeSet<&str> = fixed
        .chain(&build.parts)
        .filter_map(|p| mechanism(p.kind))
        .collect();
    found.extend(handled(build));
    found
}

/// The mechanisms among what the player adds.
fn handled(build: &Build) -> BTreeSet<&'static str> {
    let links = build.links.iter().map(|link| match link.kind {
        LinkKind::Rope => "ropes",
        LinkKind::Belt => "belts",
        LinkKind::Wire => "wires",
    });
    let parts = build.parts.iter().filter_map(|p| mechanism(p.kind));
    links.chain(parts).collect()
}

pub fn measure(
    level: &Level,
    build: &Build,
    machine: &Machine,
    trace: &Trace,
    needs: &Needs,
    known: &BTreeSet<&'static str>,
) -> Difficulty {
    let limit = trial::patience(trace.solved);
    let untouched = trial::run(level, &level.machine, limit);
    let used = mechanisms(level, build, needs);
    let handled = handled(build);
    let offered: usize = stock_parts(level).len()
        + [LinkKind::Rope, LinkKind::Belt, LinkKind::Wire]
            .map(|kind| stock_links(level, kind))
            .iter()
            .sum::<usize>();
    let kinds: Vec<(PartId, PartKind)> = build.parts.iter().map(|p| (p.id, p.kind)).collect();
    let same = wirings(level, &kinds);
    let (luck, tolerance) = places(level, build, &untouched, limit);
    let near = |part: &Placed| {
        trial::is_near_path(&edit::outline(part), &untouched, 1.0) || is_beside_flow(level, part)
    };
    let shown = build.parts.iter().filter(|p| near(p)).count();
    let count = build.parts.len().max(1) as f32;
    let moves = !untouched.paths.values().all(|(_, p)| p.len() < 3);
    Difficulty {
        parts: build.parts.len(),
        links: build.links.len(),
        chain: chain(level, build, machine, trace, needs, limit),
        mechanisms: used.len(),
        new: handled.difference(known).count(),
        goals: level.goals.len(),
        decoys: offered.saturating_sub(build.parts.len() + build.links.len()),
        wirings: same.iter().filter(|w| w.len() == build.links.len()).count(),
        luck,
        tolerance,
        shown: match (build.parts.is_empty(), moves) {
            (true, _) => 1.0,
            (false, true) => shown as f32 / count,
            (false, false) => 0.5 * shown as f32 / count,
        },
    }
}

/// Whether the part is at the end of a pipe, which shows where it goes just as
/// well.
fn is_beside_flow(level: &Level, part: &Placed) -> bool {
    let pipes = |k: PartKind| matches!(k, PartKind::Pipe | PartKind::PipeElbow);
    level.machine.parts.iter().any(|p| {
        pipes(p.kind) && pipes(part.kind) && p.pos.distance(part.pos) < p.size().x * 0.5 + 1.5
    })
}

/// The longest row of things of which each needs the one before. To find out,
/// everything that counts is left out in turn.
fn chain(
    level: &Level,
    build: &Build,
    machine: &Machine,
    trace: &Trace,
    needs: &Needs,
    limit: f32,
) -> usize {
    let nodes: Vec<PartId> = machine
        .parts
        .iter()
        .filter(|p| {
            let own = build.parts.iter().any(|b| b.id == p.id);
            let needed = needs.parts.get(&p.id) == Some(&Need::Needed);
            let container = matches!(p.kind, PartKind::Basket);
            (own || (needed || in_goal(level, p.id)) && is_machinery(p.kind)) && !container
        })
        .map(|p| p.id)
        .collect();
    let traces = parallel(&nodes, |id| {
        let mut without = machine.clone();
        without.remove_part(*id);
        trial::run(level, &without, limit)
    });
    // Planks and what else never moves counts from the start.
    let wakes = |trace: &Trace, id: &PartId| trace.awake.get(id).copied();
    let depends = |a: usize, b: usize| {
        let Some(time) = wakes(trace, &nodes[b]) else {
            return false;
        };
        let earlier = wakes(trace, &nodes[a]).is_none_or(|t| t <= time);
        let changed = wakes(&traces[a], &nodes[b]).is_none_or(|t| (t - time).abs() > 0.15);
        a != b && earlier && changed
    };
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by(|a, b| {
        let time = |i: &usize| wakes(trace, &nodes[*i]).unwrap_or(-1.0);
        time(a).total_cmp(&time(b))
    });
    // A row of dominoes is one idea, however long it is.
    let kind = |node: usize| machine.part(nodes[node]).map(|p| p.kind);
    let mut depth = vec![1; nodes.len()];
    for (at, &b) in order.iter().enumerate() {
        for &a in &order[..at] {
            if depends(a, b) {
                let further = usize::from(kind(a) != kind(b));
                depth[b] = depth[b].max(depth[a] + further);
            }
        }
    }
    depth.into_iter().max().unwrap_or(0)
}

/// Attempts per part for the share that works.
const ATTEMPTS: usize = 160;

/// Tries every part in places that seem to make sense, and all around the one
/// in the solution, while the others are where they belong. The first number
/// is the chance to get all of them right, the second the share of places near
/// the solution that work for the most delicate part.
fn places(level: &Level, build: &Build, untouched: &Trace, limit: f32) -> (f32, f32) {
    let clues = Clues::new(level, untouched);
    let (mut luck, mut tolerance) = (1.0, 1.0f32);
    for (index, part) in build.parts.iter().enumerate() {
        let others: Vec<_> = build
            .parts
            .iter()
            .filter(|p| p.id != part.id)
            .copied()
            .collect();
        let mut rng = Rng(u64::from(part.id.0));
        let guesses = (0..ATTEMPTS).filter_map(|_| {
            let mut guess = build.clone();
            guess.parts[index] = clues.suggest(&mut rng, part.id, part.kind, &others);
            guess.drop_part(level, index).then_some(guess)
        });
        let guesses: Vec<Build> = guesses.collect();
        let steps = (1.0 / GRID) as i32;
        let around = (-steps..=steps).flat_map(|x| (-steps..=steps).map(move |y| (x, y)));
        let around: Vec<Build> = around
            .filter_map(|(x, y)| {
                let mut moved = build.clone();
                moved.parts[index].pos += Vec2::new(x as f32, y as f32) * GRID;
                moved.drop_part(level, index).then_some(moved)
            })
            .collect();
        let share = |builds: &[Build], prior: f32| {
            let mut count: BTreeMap<String, (usize, &Build)> = BTreeMap::new();
            for build in builds {
                count.entry(build.key()).or_insert((0, build)).0 += 1;
            }
            let unique: Vec<(usize, &Build)> = count.into_values().collect();
            let worked = parallel(&unique, |(times, build)| {
                let machine = build.machine(level)?;
                trial::solve_time(level, &machine, limit).map(|_| *times)
            });
            let worked: usize = worked.into_iter().flatten().sum();
            (worked as f32 + prior) / (builds.len() as f32 + 1.0)
        };
        // Whoever knows where one of several equal parts goes has an idea for
        // the others.
        let again = build.parts[..index].iter().any(|p| p.kind == part.kind);
        let share_of_guesses = share(&guesses, 0.5);
        luck *= share_of_guesses.powf(if again { 0.5 } else { 1.0 });
        tolerance = tolerance.min(share(&around, 1.0));
    }
    (luck, tolerance)
}
