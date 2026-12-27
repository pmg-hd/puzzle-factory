//! What a solution really needs. Shared by the explorer and the campaign test.

use crate::attempt::Build;
use crate::trial::{self, Trace};
use pf_core::part::Category;
use pf_core::{Level, Machine, PartId, PartKind, Placed, edit};
use std::collections::{BTreeMap, BTreeSet};

/// The part that a part of the level plays in a solution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    /// Without it the machine does not solve the level.
    Needed,
    /// It does something, but the level is solved without it as well.
    Spare,
    /// Nothing changes without it.
    Idle,
}

/// Whether the part does something, other than planks and walls.
pub fn is_machinery(kind: PartKind) -> bool {
    kind.def().category != Category::Structure
}

/// Parts that a goal is about cannot be left out.
pub fn in_goal(level: &Level, id: PartId) -> bool {
    level.goals.iter().any(|g| g.parts().any(|p| p == id))
}

/// Leaves out every part and link of the level in turn. Links count under
/// their index in the machine.
pub struct Needs {
    pub parts: BTreeMap<PartId, Need>,
    pub links: BTreeMap<usize, Need>,
    /// Scenery that holds nothing, near which nothing happens and without which
    /// nothing changes.
    pub pointless: BTreeSet<PartId>,
    /// Machinery that can go all at once.
    pub useless: BTreeSet<PartId>,
}

/// `solution` is what the machine does with everything in it. What only keeps
/// something from happening too early, such as the hook that holds a weight,
/// counts as needed: without it the player has less to do. `scenery` tells
/// whether to look at planks, walls and links as well.
pub fn needs(
    level: &Level,
    build: &Build,
    machine: &Machine,
    solution: &Trace,
    limit: f32,
    scenery: bool,
) -> Needs {
    let holds_back = |machine: &Machine| {
        let own = build
            .links
            .iter()
            .filter(|l| machine.links.contains(l))
            .count();
        let fixed = machine.links.len() - own;
        let parts = build.parts.iter().map(|part| {
            let mut less = machine.clone();
            less.remove_part(part.id);
            less
        });
        let links = (0..own).map(|index| {
            let mut less = machine.clone();
            less.links.remove(fixed + index);
            less
        });
        let mut less = parts.chain(links);
        less.any(|machine| trial::solve_time(level, &machine, limit).is_some())
    };
    let judge = |machine: &Machine, without: Option<PartId>| {
        let trace = trial::run(level, machine, limit);
        let (Some(time), Some(usual)) = (trace.solved, solution.solved) else {
            return Need::Needed;
        };
        if holds_back(machine) {
            return Need::Needed;
        }
        let awake = |t: &Trace| -> BTreeSet<PartId> {
            let ids = t.awake.keys().copied();
            ids.filter(|id| Some(*id) != without).collect()
        };
        if (time - usual).abs() < 0.02 && awake(&trace) == awake(solution) {
            Need::Idle
        } else {
            Need::Spare
        }
    };
    let mut parts = BTreeMap::new();
    for part in &level.machine.parts {
        if !in_goal(level, part.id) && (scenery || is_machinery(part.kind)) {
            let mut without = machine.clone();
            without.remove_part(part.id);
            parts.insert(part.id, judge(&without, Some(part.id)));
        }
    }
    let mut links = BTreeMap::new();
    for index in (0..level.machine.links.len()).filter(|_| scenery) {
        let mut without = machine.clone();
        without.links.remove(index);
        links.insert(index, judge(&without, None));
    }
    let is_pointless = |part: &Placed| {
        let holds = |other: &Placed| {
            let mut near = [*part; 2];
            near[0].pos.y += 0.1;
            near[1].pos.y -= 0.1;
            other.id != part.id && near.iter().any(|p| edit::overlaps(p, other))
        };
        parts.get(&part.id) == Some(&Need::Idle)
            && !is_machinery(part.kind)
            && !machine.parts.iter().any(holds)
            && !trial::is_near_path(&edit::outline(part), solution, 0.6)
    };
    let all = level.machine.parts.iter();
    let pointless = all.filter(|p| is_pointless(p)).map(|p| p.id).collect();
    let mut useless = BTreeSet::new();
    let mut rest = machine.clone();
    for part in &level.machine.parts {
        let spare = parts
            .get(&part.id)
            .is_some_and(|need| *need != Need::Needed);
        if spare && is_machinery(part.kind) {
            let mut without = rest.clone();
            without.remove_part(part.id);
            if trial::solve_time(level, &without, limit).is_some() {
                rest = without;
                useless.insert(part.id);
            }
        }
    }
    Needs {
        parts,
        links,
        pointless,
        useless,
    }
}

/// Machinery of the level without which the machine does not solve it.
pub fn needed_machinery(level: &Level, machine: &Machine, limit: f32) -> BTreeSet<PartId> {
    let candidates = level.machine.parts.iter();
    candidates
        .filter(|p| is_machinery(p.kind) && !in_goal(level, p.id))
        .filter(|p| {
            let mut without = machine.clone();
            without.remove_part(p.id);
            trial::solve_time(level, &without, limit).is_none()
        })
        .map(|p| p.id)
        .collect()
}

/// Takes everything out of a build that still solves the level without it.
pub fn simplify(level: &Level, build: &Build, limit: f32) -> Build {
    let mut build = build.clone();
    let works = |build: &Build| {
        let machine = build.machine(level);
        machine.is_some_and(|m| trial::solve_time(level, &m, limit).is_some())
    };
    let mut index = 0;
    while index < build.parts.len() {
        let mut without = build.clone();
        let id = without.parts.remove(index).id;
        without.links.retain(|l| !l.touches(id));
        if works(&without) {
            build = without;
        } else {
            index += 1;
        }
    }
    let mut index = 0;
    while index < build.links.len() {
        let mut without = build.clone();
        without.links.remove(index);
        if works(&without) {
            build = without;
        } else {
            index += 1;
        }
    }
    build
}
