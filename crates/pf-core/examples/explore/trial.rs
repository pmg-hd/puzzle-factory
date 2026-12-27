//! Runs a machine and records what matters for judging it. Shared by the
//! explorer and the campaign test.

use glam::Vec2;
use pf_core::shape;
use pf_core::sim::STEPS_PER_SECOND;
use pf_core::{Goal, Level, Machine, PartId, PartKind, PartView, Sim, SimEvent};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// Steps between two looks at the machine.
const POLL: u32 = 6;
/// A machine in which nothing moves for so many seconds is done.
const REST_TIME: f32 = 2.0;
/// Movement that does not count as such, in metres, over that time.
const REST_DISTANCE: f32 = 0.01;
/// How far something has to get to count as set in motion.
const WAKE_DISTANCE: f32 = 0.25;

/// What happened in a run.
#[derive(Clone, Debug, Default)]
pub struct Trace {
    /// When all goals were met.
    pub solved: Option<f32>,
    /// When each part first moved or did its thing.
    pub awake: BTreeMap<PartId, f32>,
    /// The way of everything that can move, at points at least 0.1 m apart.
    pub paths: BTreeMap<PartId, (PartKind, Vec<Vec2>)>,
    /// Every beam of light that was seen, as a line.
    pub beams: Vec<[Vec2; 2]>,
    /// How close each goal came to being met, from 0 to 1.
    pub closeness: Vec<f32>,
}

impl Trace {
    /// Guides a search: goals first, then the length of the chain.
    pub fn score(&self) -> f32 {
        self.closeness.iter().sum::<f32>() + 0.02 * self.awake.len() as f32
    }
}

/// Seconds after which it is no use to wait any longer for a level.
pub fn patience(solution_time: Option<f32>) -> f32 {
    (1.5 * solution_time.unwrap_or(20.0) + 6.0).clamp(12.0, 40.0)
}

/// Only whether and when the machine solves the level.
pub fn solve_time(level: &Level, machine: &Machine, limit: f32) -> Option<f32> {
    run(level, machine, limit).solved
}

/// Runs until the level is solved, nothing moves any more or `limit` seconds
/// have passed.
pub fn run(level: &Level, machine: &Machine, limit: f32) -> Trace {
    let mut sim = Sim::new(&level.room, machine, &level.goals);
    let mut trace = Trace::default();
    let start: BTreeMap<PartId, PartView> = sim.parts().map(|p| (p.id, p)).collect();
    let mut nearest = vec![f32::INFINITY; level.goals.len()];
    let first: Vec<f32> = level.goals.iter().map(|g| distance(g, &start)).collect();
    // Where each part was when it was last seen moving, and its power.
    let mut anchors: BTreeMap<PartId, (Vec2, f32, f32)> = BTreeMap::new();
    let mut last_motion = 0.0;
    let steps = (limit * STEPS_PER_SECOND as f32) as u32;
    for step in 1..=steps {
        sim.step();
        let time = sim.time();
        for event in sim.drain_events() {
            if let Some(part) = doer(&event) {
                trace.awake.entry(part).or_insert(time);
                last_motion = time;
            }
        }
        if sim.solved() {
            trace.solved = Some(time);
        }
        if step % POLL != 0 && trace.solved.is_none() {
            continue;
        }
        let now: BTreeMap<PartId, PartView> = sim.parts().map(|p| (p.id, p)).collect();
        for beam in sim.light_beams() {
            let line = [beam.from, beam.to];
            if trace.beams.len() < 50 && !trace.beams.contains(&line) {
                trace.beams.push(line);
            }
        }
        for part in now.values() {
            let from = start.get(&part.id).unwrap_or(part);
            if part.pos.distance(from.pos) > WAKE_DISTANCE || is_working(part, from) {
                trace.awake.entry(part.id).or_insert(time);
            }
            let anchor = anchors
                .entry(part.id)
                .or_insert((part.pos, part.angle, part.power));
            let busy = part.burning
                || match part.kind {
                    PartKind::HamsterWheel
                    | PartKind::ToyMouse
                    | PartKind::Lift
                    | PartKind::RobotCat => part.power > 0.0,
                    PartKind::Timer => part.pose > 0.0,
                    _ => false,
                };
            if busy
                || part.pos.distance(anchor.0) > REST_DISTANCE
                || (part.angle - anchor.1).abs() > 0.05
                || (part.power - anchor.2).abs() > 0.02
            {
                *anchor = (part.pos, part.angle, part.power);
                last_motion = time;
            }
            if part.kind.def().dynamic {
                let entry = trace.paths.entry(part.id);
                let path = &mut entry.or_insert_with(|| (part.kind, vec![from.pos])).1;
                if path.last().is_none_or(|p| p.distance(part.pos) > 0.1) {
                    path.push(part.pos);
                }
            }
        }
        for (goal, near) in level.goals.iter().zip(&mut nearest) {
            *near = near.min(distance(goal, &now));
        }
        if trace.solved.is_some() || time - last_motion > REST_TIME {
            break;
        }
    }
    trace.closeness = (level.goals.iter().zip(sim.goals()).enumerate())
        .map(|(i, (_, progress))| {
            let covered = 1.0 - nearest[i] / first[i].max(0.5);
            match progress.met {
                true => 1.0,
                false if covered.is_finite() => 0.9 * covered.clamp(0.0, 1.0),
                false => 0.0,
            }
        })
        .collect();
    trace
}

/// The part that does something noteworthy in this event.
fn doer(event: &SimEvent) -> Option<PartId> {
    use SimEvent::*;
    match event {
        TrampolineBounce { part, .. }
        | BalloonPopped { part, .. }
        | FuseLit { part, .. }
        | Explosion { part, .. }
        | PartShattered { part, .. }
        | CannonFired { part, .. }
        | RocketLaunched { part, .. }
        | SwitchToggled { part, .. }
        | ButtonChanged { part, .. }
        | PowerChanged { part, .. }
        | HamsterStarted { part, .. }
        | MouseStarted { part, .. }
        | BellRung { part, .. }
        | GlovePunched { part, .. }
        | ScissorsSnapped { part, .. }
        | MagnetCaught { part, .. }
        | TimerStarted { part, .. }
        | CatMoodChanged { part, .. } => Some(*part),
        _ => None,
    }
}

/// Whether something that does not move from its place turns or shines.
fn is_working(now: &PartView, start: &PartView) -> bool {
    match now.kind {
        PartKind::Seesaw => (now.pose - start.pose).abs() > 0.15,
        PartKind::Lift => now.pose > 0.25,
        PartKind::Pulley => (now.spin - start.spin).abs() > 0.3,
        PartKind::Balloon => false,
        kind if kind.def().dynamic => false,
        _ => now.power > 0.3 || (now.spin - start.spin).abs() > 0.5,
    }
}

/// How far the things that a goal is about are from each other, `INFINITY` if
/// that means nothing for it.
fn distance(goal: &Goal, parts: &BTreeMap<PartId, PartView>) -> f32 {
    let find = |id: &PartId| parts.get(id).map(|p| p.pos);
    let between = |a: Option<Vec2>, b: Option<Vec2>| match (a, b) {
        (Some(a), Some(b)) => a.distance(b),
        _ => f32::INFINITY,
    };
    let nearest = |to: &PartId, accept: &dyn Fn(&PartView) -> bool| {
        let others = parts.values().filter(|p| p.id != *to && accept(p));
        others
            .map(|p| between(Some(p.pos), find(to)))
            .fold(f32::INFINITY, f32::min)
    };
    match goal {
        Goal::Inside { part, container } => between(find(part), find(container)),
        Goal::Collect {
            kind,
            count,
            container,
        } => {
            let target = find(container);
            let own = parts.values().filter(|p| p.kind == *kind);
            let mut all: Vec<f32> = own.map(|p| between(Some(p.pos), target)).collect();
            all.sort_by(f32::total_cmp);
            let wanted = (*count as usize).max(1);
            if all.len() < wanted {
                return f32::INFINITY;
            }
            all[..wanted].iter().sum::<f32>() / wanted as f32
        }
        Goal::Reach { part, min, max } => find(part).map_or(f32::INFINITY, |pos| {
            pos.distance(pos.clamp(min.min(*max), max.max(*min)))
        }),
        // Something has to hit it, or at least most of what can be activated.
        Goal::Activate { part } => nearest(part, &|p| p.kind.def().dynamic),
        Goal::Destroy { part } => nearest(part, &|p| {
            use PartKind::*;
            matches!(
                p.kind,
                Tacks | Candle | Scissors | Dynamite | Rocket | Magnifier
            )
        }),
    }
}

/// Whether something in `trace` came so close to the part that they could have
/// touched.
pub fn is_near_path(shapes: &[shape::Shape], trace: &Trace, margin: f32) -> bool {
    trace.paths.values().any(|(kind, path)| {
        let reach = 0.5 * kind.def().size.max_element() + margin;
        let touches = |p: Vec2| shapes.iter().any(|s| s.signed_distance(p) < reach);
        path.first().is_some_and(|p| touches(*p))
            || path.windows(2).any(|w| {
                let steps = (w[0].distance(w[1]) / 0.2).ceil().max(1.0) as u32;
                (1..=steps).any(|n| touches(w[0].lerp(w[1], n as f32 / steps as f32)))
            })
    })
}

/// Calls `f` for every item on all processors; the results are in order.
pub fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        for _ in 0..threads.min(items.len()) {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(index) else { break };
                    let result = f(item);
                    let mut results = results.lock().unwrap_or_else(PoisonError::into_inner);
                    results.push((index, result));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}
