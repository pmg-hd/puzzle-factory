//! Looks for solutions that the author of a level did not think of.

use crate::attempt::{Build, Clues, Rng, part_choices, wirings};
use crate::machinery::{needed_machinery, simplify};
use crate::trial::{self, Trace, parallel};
use glam::Vec2;
use pf_core::edit::{self, GRID};
use pf_core::{Level, Link, PartId, PartKind, Placed};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::{Duration, Instant};

pub struct Options {
    pub time: Duration,
    /// Ends the search after so many attempts, for reproducible results.
    pub tries: Option<usize>,
    pub seed: u64,
}

/// Solutions that use the same items and parts of the level in the same way.
pub struct Class {
    /// The most robust one that was found.
    pub build: Build,
    pub trace: Trace,
    /// Machinery of the level that it needs.
    pub needed: BTreeSet<PartId>,
    /// Share of attempts that still work when everything is dropped up to one
    /// step of the grid away.
    pub robust: f32,
    /// How often it was found.
    pub hits: usize,
}

pub struct Found {
    /// The intended solution, if it works.
    pub intended: Option<(Build, Trace, BTreeSet<PartId>)>,
    pub classes: Vec<Class>,
    pub tries: usize,
    pub seconds: f32,
}

/// A choice of parts and all ways to link them.
struct Kit {
    parts: Vec<(PartId, PartKind)>,
    wirings: Vec<Vec<Link>>,
    weight: f32,
    /// The best builds by which parts they set in motion.
    elites: BTreeMap<Vec<PartId>, Elite>,
    solutions: usize,
}

struct Elite {
    build: Build,
    clues: Clues,
    score: f32,
}

const BATCH: usize = 96;
/// Different machines kept for each kit.
const ELITES: usize = 40;
/// Ideas per class and kit after which a kit gets less attention.
const ENOUGH: usize = 3;
/// How often solutions that look alike are examined.
const LOOKS: usize = 3;
/// Classes that are reported.
const MAX_CLASSES: usize = 20;

pub fn intended(level: &Level) -> Build {
    let solution = level.solution.clone().unwrap_or_default();
    Build {
        parts: solution.parts,
        links: solution.links,
    }
}

pub fn search(level: &Level, options: &Options) -> Found {
    let start = Instant::now();
    let model = intended(level);
    let model_trace = model.machine(level).map(|m| trial::run(level, &m, 40.0));
    let limit = trial::patience(model_trace.as_ref().and_then(|t| t.solved));
    let known = model_trace.filter(|t| t.solved.is_some()).map(|trace| {
        let machine = model.machine(level).unwrap_or_default();
        let needed = needed_machinery(level, &machine, limit);
        (model.clone(), trace, needed)
    });
    let size = model.parts.len() + model.links.len();

    let untouched = trial::run(level, &level.machine, limit);
    let clues = Clues::new(level, &untouched);
    let mut rng = Rng(options.seed);
    let mut kits: Vec<Kit> = Vec::new();
    for parts in part_choices(level) {
        let mut wirings = wirings(level, &parts);
        // More than the author used is no shortcut, but may avoid machinery.
        wirings.retain(|links| parts.len() + links.len() <= size + 1);
        if !wirings.is_empty() {
            let smallest = parts.len() + wirings.iter().map(Vec::len).min().unwrap_or(0);
            kits.push(Kit {
                weight: 1.0 / (1.0 + smallest as f32),
                parts,
                wirings,
                elites: BTreeMap::new(),
                solutions: 0,
            });
        }
    }

    let mut state = State {
        level,
        limit,
        untouched: &untouched,
        seen: HashSet::new(),
        classes: BTreeMap::new(),
        judged: BTreeMap::new(),
        tries: 0,
    };
    let done = |tries: usize| match options.tries {
        Some(max) => tries >= max,
        None => start.elapsed() >= options.time,
    };
    // Links alone, completely. Whatever else is added to links that are enough
    // is of no interest.
    let mut enough: Vec<Vec<Link>> = Vec::new();
    let includes = |enough: &[Vec<Link>], links: &[Link]| {
        let mut sets = enough.iter();
        sets.any(|set| set.iter().all(|link| links.contains(link)))
    };
    if let Some(bare) = kits.iter().position(|kit| kit.parts.is_empty()) {
        let wirings = std::mem::take(&mut kits[bare].wirings);
        for count in 1..=size {
            let sets = wirings.iter().filter(|links| links.len() == count);
            let sets = sets.filter(|links| !includes(&enough, links));
            let builds: Vec<(usize, Build)> = sets
                .map(|links| {
                    let (parts, links) = (Vec::new(), links.clone());
                    (bare, Build { parts, links })
                })
                .collect();
            for batch in builds.chunks(BATCH) {
                state.attempt(&mut kits, batch.to_vec());
            }
            enough = (state.classes.values().map(|c| &c.build))
                .filter(|build| build.parts.is_empty())
                .map(|build| build.links.clone())
                .collect();
        }
    }
    for kit in &mut kits {
        kit.wirings.retain(|links| !includes(&enough, links));
    }
    kits.retain(|kit| !kit.parts.is_empty() && !kit.wirings.is_empty());
    // A single part, everywhere on a coarse grid.
    let sweep = sweep(level, &kits);
    let share = options.tries.map_or(usize::MAX, |max| max / 4);
    for batch in sweep.chunks(BATCH) {
        let late = options.tries.is_none() && start.elapsed() > options.time / 4;
        if state.tries > share || late {
            break;
        }
        state.attempt(&mut kits, batch.to_vec());
    }
    // Everything else by variation of what looks promising.
    let mut idle = 0;
    while !kits.is_empty() && !done(state.tries) {
        let mut batch = Vec::new();
        for _ in 0..20 * BATCH {
            if batch.len() == BATCH {
                break;
            }
            let index = choose(&mut rng, &kits);
            let kit = &kits[index];
            if let Some(build) = propose(&mut rng, level, &clues, kit, &model) {
                batch.push((index, build));
            }
        }
        idle = match state.attempt(&mut kits, batch) {
            0 => idle + 1,
            _ => 0,
        };
        // Everything that differs has been tried.
        if idle >= 40 {
            break;
        }
    }
    let tries = state.tries;
    let classes = state.finish(&mut rng);
    Found {
        intended: known,
        classes,
        tries,
        seconds: start.elapsed().as_secs_f32(),
    }
}

fn choose(rng: &mut Rng, kits: &[Kit]) -> usize {
    let weight = |kit: &Kit| {
        let done = kit.solutions >= ENOUGH;
        kit.weight * if done { 0.3 } else { 1.0 }
    };
    let total: f32 = kits.iter().map(weight).sum();
    let mut at = rng.unit() * total;
    for (index, kit) in kits.iter().enumerate() {
        at -= weight(kit);
        if at <= 0.0 {
            return index;
        }
    }
    kits.len() - 1
}

fn propose(rng: &mut Rng, level: &Level, clues: &Clues, kit: &Kit, model: &Build) -> Option<Build> {
    let wiring = |rng: &mut Rng| {
        let pair = [rng.pick(&kit.wirings), rng.pick(&kit.wirings)];
        let simpler = pair.into_iter().flatten().min_by_key(|links| links.len());
        simpler.cloned().unwrap_or_default()
    };
    // Some start from the intended solution without the rest of it.
    if rng.chance(0.08) {
        let ids: Vec<&Placed> = model.parts.iter().collect();
        let mut parts = Vec::new();
        for (id, kind) in &kit.parts {
            let taken = |p: &&&Placed| !parts.iter().any(|q: &Placed| q.pos == p.pos);
            let same = ids.iter().find(|p| p.kind == *kind && taken(p));
            parts.push(match same {
                Some(part) => Placed { id: *id, ..**part },
                None => clues.suggest(rng, *id, *kind, &parts),
            });
        }
        let links = wiring(rng);
        return clues.vary(rng, level, &Build { parts, links });
    }
    let elites: Vec<&Elite> = kit.elites.values().collect();
    if elites.is_empty() || rng.chance(0.4) {
        let links = wiring(rng);
        return clues.build(rng, level, &kit.parts, &links);
    }
    // The better of two.
    let (a, b) = (
        elites[rng.below(elites.len())],
        elites[rng.below(elites.len())],
    );
    let elite = if a.score >= b.score { a } else { b };
    let mut build = elite.clues.vary(rng, level, &elite.build)?;
    if rng.chance(0.3) {
        build = elite.clues.vary(rng, level, &build)?;
    }
    if kit.wirings.len() > 1 && rng.chance(0.2) {
        build.links = wiring(rng);
    }
    Some(build)
}

/// One part on every second step of the grid, at the angles that people use.
fn sweep(level: &Level, kits: &[Kit]) -> Vec<(usize, Build)> {
    let mut builds = Vec::new();
    for (index, kit) in kits.iter().enumerate() {
        let [(id, kind)] = kit.parts[..] else {
            continue;
        };
        let def = kind.def();
        let angles: Vec<f32> = match def.rotate_step {
            0.0 => vec![0.0],
            90.0 => vec![0.0, 90.0, 180.0, -90.0],
            _ => vec![0.0, 15.0, -15.0, 30.0, -30.0, 90.0],
        };
        let flips = if def.can_flip { 2 } else { 1 };
        let (columns, rows) = (
            (level.room.width / (2.0 * GRID)) as i32,
            (level.room.height / (2.0 * GRID)) as i32,
        );
        for links in kit.wirings.iter().take(60) {
            for x in 0..=columns {
                for y in 0..=rows {
                    for (angle, flip) in angles
                        .iter()
                        .flat_map(|a| (0..flips).map(move |f| (*a, f == 1)))
                    {
                        let part = Placed {
                            id,
                            kind,
                            pos: Vec2::new(x as f32, y as f32) * 2.0 * GRID,
                            angle,
                            flip,
                            length: 0.0,
                        };
                        let build = Build {
                            parts: vec![part],
                            links: links.clone(),
                        };
                        builds.push((index, build));
                    }
                }
            }
        }
    }
    // In an order that covers everything roughly at first.
    let mut rng = Rng(7);
    for i in (1..builds.len()).rev() {
        builds.swap(i, rng.below(i + 1));
    }
    builds
}

struct State<'a> {
    level: &'a Level,
    limit: f32,
    untouched: &'a Trace,
    seen: HashSet<String>,
    classes: BTreeMap<String, Class>,
    /// How many solutions with the same links that set the same things in
    /// motion were looked at closely.
    judged: BTreeMap<String, usize>,
    tries: usize,
}

impl State<'_> {
    /// Tries all of them at once and returns how many were new.
    fn attempt(&mut self, kits: &mut [Kit], batch: Vec<(usize, Build)>) -> usize {
        let level = self.level;
        let dropped = parallel(&batch, |(index, build)| {
            let mut build = build.clone();
            if build.parts.len() == 1 && !build.drop_part(level, 0) {
                return None;
            }
            let machine = build.machine(level)?;
            Some((*index, build, machine))
        });
        let mut fresh = Vec::new();
        for (index, build, machine) in dropped.into_iter().flatten() {
            if self.seen.insert(build.key()) && self.may_matter(&build) {
                fresh.push((index, build, machine));
            }
        }
        self.tries += fresh.len();
        let tried = fresh.len();
        let limit = self.limit;
        let traces = parallel(&fresh, |(_, _, machine)| trial::run(level, machine, limit));
        let mut solved = Vec::new();
        for ((index, build, _), trace) in fresh.into_iter().zip(traces) {
            let kit = &mut kits[index];
            if trace.solved.is_some() {
                let idea = format!("{:?} {:?}", build.links, trace.awake.keys());
                let count = self.judged.entry(idea).or_default();
                *count += 1;
                if *count <= LOOKS {
                    solved.push((index, build.clone(), trace.clone()));
                }
            }
            // Solved ones are kept as well: from there it is not far to
            // others that need less.
            let score = match trace.solved {
                Some(_) => 0.5 * trace.score(),
                None => trace.score(),
            };
            let cell: Vec<PartId> = trace.awake.keys().copied().collect();
            let better = kit.elites.get(&cell).is_none_or(|e| score > e.score);
            if better && !build.parts.is_empty() {
                let clues = Clues::new(level, &trace);
                let elite = Elite {
                    build,
                    clues,
                    score,
                };
                kit.elites.insert(cell, elite);
                if kit.elites.len() > ELITES {
                    let worst = kit
                        .elites
                        .iter()
                        .min_by(|a, b| a.1.score.total_cmp(&b.1.score))
                        .map(|(cell, _)| cell.clone());
                    worst.and_then(|cell| kit.elites.remove(&cell));
                }
            }
        }
        let judged = parallel(&solved, |(index, build, _)| {
            let build = simplify(level, build, limit);
            let machine = build.machine(level)?;
            let trace = trial::run(level, &machine, limit);
            let needed = needed_machinery(level, &machine, limit);
            Some((*index, build, trace, needed))
        });
        for (index, build, trace, needed) in judged.into_iter().flatten() {
            let key = signature(&build, &needed);
            if let Some(class) = self.classes.get_mut(&key) {
                class.hits += 1;
                continue;
            }
            kits[index].solutions += 1;
            let robust = robustness(level, &build, limit);
            let class = Class {
                build,
                trace,
                needed,
                robust,
                hits: 1,
            };
            self.classes.insert(key, class);
        }
        tried
    }

    /// Parts without a purpose of their own only matter where something
    /// touches them.
    fn may_matter(&self, build: &Build) -> bool {
        let [part] = &build.parts[..] else {
            return true;
        };
        let passive = !part.kind.def().dynamic
            && build.links.is_empty()
            && !matches!(
                part.kind,
                PartKind::Candle | PartKind::Magnifier | PartKind::Mirror | PartKind::Tacks
            );
        !passive || trial::is_near_path(&edit::outline(part), self.untouched, 0.1)
    }

    /// The classes, the simplest and most robust first. Each gets a chance to
    /// be done in a more robust way.
    fn finish(self, rng: &mut Rng) -> Vec<Class> {
        let size = |c: &Class| c.build.parts.len() + c.build.links.len();
        let order = |a: &Class, b: &Class| {
            let fewer = size(a).cmp(&size(b));
            fewer.then(b.robust.total_cmp(&a.robust))
        };
        let mut classes: Vec<Class> = self.classes.into_values().collect();
        classes.sort_by(order);
        classes.truncate(MAX_CLASSES);
        for class in &mut classes {
            if class.build.parts.is_empty() || class.robust > 0.8 {
                continue;
            }
            let varied: Vec<Build> = (0..12)
                .filter_map(|_| shaken(rng, self.level, &class.build, 0.5))
                .collect();
            let better = parallel(&varied, |build| {
                let machine = build.machine(self.level)?;
                let trace = trial::run(self.level, &machine, self.limit);
                trace.solved?;
                let needed = needed_machinery(self.level, &machine, self.limit);
                let robust = robustness(self.level, build, self.limit);
                (needed == class.needed).then(|| (robust, build.clone(), trace))
            });
            for (robust, build, trace) in better.into_iter().flatten() {
                if robust > class.robust {
                    (class.robust, class.build, class.trace) = (robust, build, trace);
                }
            }
        }
        classes.sort_by(order);
        classes
    }
}

/// What makes two solutions the same idea.
fn signature(build: &Build, needed: &BTreeSet<PartId>) -> String {
    let kinds: Vec<PartKind> = build.parts.iter().map(|p| p.kind).collect();
    let mut links: Vec<String> = build
        .links
        .iter()
        .map(|l| {
            let end = |id: PartId| match build.parts.iter().find(|p| p.id == id) {
                Some(part) => part.kind.def().id.to_owned(),
                None => id.0.to_string(),
            };
            format!("{:?} {} {}", l.kind, end(l.a.part), end(l.b.part))
        })
        .collect();
    links.sort();
    format!("{kinds:?} {links:?} {needed:?}")
}

/// The build with every part dropped up to `reach` metres further to the
/// sides, as somebody would do who has the right idea.
fn shaken(rng: &mut Rng, level: &Level, build: &Build, reach: f32) -> Option<Build> {
    let mut build = build.clone();
    for index in 0..build.parts.len() {
        build.parts[index].pos += Vec2::new(rng.range(-reach, reach), rng.range(-reach, reach));
        if !build.drop_part(level, index) {
            return None;
        }
    }
    Some(build)
}

/// See [`Class::robust`].
pub fn robustness(level: &Level, build: &Build, limit: f32) -> f32 {
    if build.parts.is_empty() {
        return 1.0;
    }
    let mut rng = Rng(11);
    let (mut worked, tries) = (0, 12);
    for _ in 0..tries {
        let machine = shaken(&mut rng, level, build, GRID).and_then(|b| b.machine(level));
        if machine.is_some_and(|m| trial::solve_time(level, &m, limit).is_some()) {
            worked += 1;
        }
    }
    worked as f32 / tries as f32
}

/// How a solution differs from the intended one.
pub struct Difference {
    /// Items that it needs, compared to the intended one.
    pub items: (usize, usize),
    /// It needs other parts from the bin.
    pub other_parts: bool,
    /// Machinery of the level that only the intended solution needs.
    pub bypassed: Vec<PartId>,
}

/// `None` if it is the same idea.
pub fn difference(found: &Found, class: &Class) -> Option<Difference> {
    let (model, _, needed) = found.intended.as_ref()?;
    let size = |b: &Build| b.parts.len() + b.links.len();
    let kinds = |b: &Build| -> BTreeMap<PartKind, usize> {
        let mut kinds = BTreeMap::new();
        for part in &b.parts {
            *kinds.entry(part.kind).or_default() += 1;
        }
        kinds
    };
    let difference = Difference {
        items: (size(&class.build), size(model)),
        other_parts: kinds(&class.build) != kinds(model),
        bypassed: needed.difference(&class.needed).copied().collect(),
    };
    let fewer = difference.items.0 < difference.items.1;
    let same = !fewer && !difference.other_parts && difference.bypassed.is_empty();
    (!same).then_some(difference)
}
