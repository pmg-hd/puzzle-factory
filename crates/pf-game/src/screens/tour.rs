//! Short scenes of machines at work, for the ending. Each machine runs through
//! once behind the scenes, to know when it gets interesting and where.

use crate::campaign::Campaign;
use crate::runner::Runner;
use glam::Vec2;
use pf_core::level::Room;
use pf_core::sim::DT;
use pf_core::{Goal, Machine, PartId, PartKind, Sim};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Scenes in a tour: enough to look back, and as many as anybody wants to see.
const SCENES: (usize, usize) = (5, 6);
/// A machine that takes longer is not waited for, in seconds of its own time.
const PATIENCE: f32 = 45.0;
/// Steps between two looks at what moves.
const LOOK: usize = 12;
/// Part of a scene after which the goal is met.
const CLIMAX: f32 = 0.66;

/// A level with the machine that solved it.
pub struct Subject {
    pub level: usize,
    pub room: Room,
    pub goals: Vec<Goal>,
    /// What the player built, if that is still known.
    pub built: Option<Machine>,
    pub solution: Machine,
    /// Seconds that the scene will take.
    pub length: f32,
}

/// A machine at the moment at which its scene begins.
pub struct Take {
    pub level: usize,
    pub room: Room,
    pub machine: Machine,
    pub run: Runner,
    /// Whether it is the one that the player built.
    pub is_own: bool,
    /// Seconds from the start of the scene until the goal is met, and where.
    pub climax: Option<(f32, Vec2)>,
    /// Where things happen at the start, on the way and at the end.
    pub path: [Vec2; 3],
    /// Size of the area in which things happen.
    pub reach: Vec2,
}

/// How a machine did when nobody watched.
struct Rehearsal {
    /// When and where the last goal was met.
    solved: Option<(f32, Vec2)>,
    /// Middle of what moved, every [`LOOK`] steps.
    walk: Vec<Vec2>,
}

fn rehearse(
    room: &Room,
    machine: &Machine,
    goals: &[Goal],
    going_on: impl Fn() -> bool,
) -> Option<Rehearsal> {
    let mut sim = Sim::new(room, machine, goals);
    let mut before: Vec<(PartId, Vec2)> = Vec::new();
    let mut walk = Vec::new();
    let mut met = vec![false; goals.len()];
    let mut last = 0;
    for step in 0..(PATIENCE / DT) as usize {
        if step % LOOK == 0 {
            if !going_on() {
                return None;
            }
            let now: Vec<(PartId, Vec2)> = sim.parts().map(|p| (p.id, p.pos)).collect();
            let (mut sum, mut weight) = (Vec2::ZERO, 0.0);
            for (id, pos) in &now {
                let old = before.iter().find(|(other, _)| other == id);
                let way = old.map_or(0.0, |(_, old)| old.distance(*pos).min(1.0));
                sum += *pos * way;
                weight += way;
            }
            walk.push(if weight > 0.02 {
                sum / weight
            } else {
                walk.last()
                    .copied()
                    .unwrap_or_else(|| middle(machine, room))
            });
            before = now;
        }
        sim.step();
        for (index, goal) in sim.goals().iter().enumerate() {
            if goal.met && !std::mem::replace(&mut met[index], true) {
                last = index;
            }
        }
        if sim.solved() {
            let at = goals.get(last).map(goal_part).and_then(|id| {
                let part = sim.parts().find(|p| p.id == id).map(|p| p.pos);
                // What was destroyed is seen where it was last.
                let last = before.iter().find(|(other, _)| *other == id);
                part.or(last.map(|(_, pos)| *pos))
            });
            let at = at.or_else(|| {
                let id = goals.get(last).map(goal_part)?;
                machine.part(id).map(|p| p.pos)
            });
            let at = at.unwrap_or_else(|| middle(machine, room));
            return Some(Rehearsal {
                solved: Some((sim.time(), at)),
                walk,
            });
        }
        sim.drain_events().for_each(drop);
    }
    Some(Rehearsal { solved: None, walk })
}

/// The part at which one sees that a goal is met.
pub fn goal_part(goal: &Goal) -> PartId {
    match *goal {
        Goal::Inside { container, .. } | Goal::Collect { container, .. } => container,
        Goal::Activate { part } | Goal::Destroy { part } | Goal::Reach { part, .. } => part,
    }
}

fn middle(machine: &Machine, room: &Room) -> Vec2 {
    let boxes = machine.parts.iter().map(pf_core::edit::bounds);
    let all = boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    all.map_or(Vec2::new(room.width, room.height) * 0.5, |(lo, hi)| {
        (lo + hi) * 0.5
    })
}

/// Prepares a scene that ends soon after the machine has done its work. `None`
/// when it was called off.
fn film(subject: Subject, going_on: impl Fn() -> bool) -> Option<Take> {
    let Subject {
        level,
        room,
        goals,
        built,
        solution,
        length,
    } = subject;
    let mut shown = None;
    if let Some(built) = built {
        // The player may have taken it apart after it had worked.
        let rehearsal = rehearse(&room, &built, &goals, &going_on)?;
        if rehearsal.solved.is_some() {
            shown = Some((built, rehearsal, true));
        }
    }
    let (machine, rehearsal, is_own) = match shown {
        Some(shown) => shown,
        None => {
            let rehearsal = rehearse(&room, &solution, &goals, &going_on)?;
            (solution, rehearsal, false)
        }
    };
    let end = rehearsal.solved.map_or(length, |(time, _)| time);
    let start = (end - CLIMAX * length).max(0.0);
    let mut run = Runner::new(&room, &machine, &[]);
    while run.sim().time() + DT < start {
        if !going_on() {
            return None;
        }
        run.update((start - run.sim().time()).min(0.3));
    }
    let look = |time: f32| {
        let first = (time / (LOOK as f32 * DT)) as usize;
        let places = rehearsal.walk.iter().skip(first).take(5);
        let count = places.clone().count().max(1) as f32;
        let sum: Vec2 = places.sum();
        (sum != Vec2::ZERO).then(|| sum / count)
    };
    let rest = middle(&machine, &room);
    let goal = rehearsal.solved.map(|(_, at)| at);
    let first = look(start + 0.1).unwrap_or(rest);
    let last = goal.unwrap_or(rest);
    let way = look(start + 0.4 * length).unwrap_or(first.lerp(last, 0.5));
    let from = (start / (LOOK as f32 * DT)) as usize;
    let count = (length / (LOOK as f32 * DT)) as usize;
    let places = rehearsal.walk.iter().skip(from).take(count).copied();
    let places = places.chain([first, last]);
    let (lo, hi) = places.fold((first, first), |(lo, hi), p| (lo.min(p), hi.max(p)));
    Some(Take {
        level,
        reach: hi - lo,
        climax: rehearsal.solved.map(|(time, at)| (time - start, at)),
        path: [first, way, last],
        room,
        machine,
        run,
        is_own,
    })
}

/// Prepares scenes on another thread, one after the other. Stops when it is
/// dropped.
pub struct Crew {
    receiver: Receiver<Take>,
    cancelled: Arc<AtomicBool>,
}

impl Crew {
    pub fn start(subjects: Vec<Subject>) -> Self {
        let (sender, receiver) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let work = move || {
            for subject in subjects {
                let Some(take) = film(subject, || !stop.load(Relaxed)) else {
                    return;
                };
                if sender.send(take).is_err() {
                    return;
                }
            }
        };
        let started = std::thread::Builder::new()
            .name("tour".into())
            .stack_size(8 << 20)
            .spawn(work);
        if let Err(error) = started {
            log::error!("there will be no tour: {error}");
        }
        Self {
            receiver,
            cancelled,
        }
    }

    /// The next scene if it is ready, or `Err` when there will be no more.
    pub fn next(&self, wait: bool) -> Result<Option<Take>, ()> {
        if wait {
            return self.receiver.recv().map(Some).map_err(|_| ());
        }
        match self.receiver.try_recv() {
            Ok(take) => Ok(Some(take)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }
}

impl Drop for Crew {
    fn drop(&mut self) {
        self.cancelled.store(true, Relaxed);
    }
}

/// How much there is to see in a level.
fn spectacle(machine: &Machine) -> usize {
    let kinds: HashSet<PartKind> = machine.parts.iter().map(|p| p.kind).collect();
    let loud = kinds.iter().filter(|kind| {
        matches!(
            kind,
            PartKind::Dynamite
                | PartKind::Cannon
                | PartKind::Rocket
                | PartKind::HamsterWheel
                | PartKind::Balloon
                | PartKind::BoxingGlove
        )
    });
    kinds.len() + 3 * loud.count()
}

/// Levels for a tour through the campaign, in its order: from every chapter
/// one, and some more if there are few chapters. The level at `except` is
/// shown elsewhere.
pub fn choose(campaign: &Campaign, except: usize) -> Vec<usize> {
    let mut left: Vec<Vec<usize>> = campaign
        .chapters
        .iter()
        .map(|chapter| {
            let mut levels: Vec<usize> = chapter.levels.clone().filter(|i| *i != except).collect();
            // The best one is last.
            levels.sort_by_key(|i| spectacle(&campaign.entries[*i].level.solved_machine()));
            levels
        })
        .filter(|levels| !levels.is_empty())
        .collect();
    let chapters = left.len();
    let mut chosen: Vec<usize> = if chapters <= SCENES.1 {
        left.iter_mut().filter_map(Vec::pop).collect()
    } else {
        let step = (chapters - 1) as f32 / (SCENES.1 - 1) as f32;
        (0..SCENES.1)
            .filter_map(|i| left[(i as f32 * step).round() as usize].pop())
            .collect()
    };
    while chosen.len() < SCENES.0 {
        let Some(level) = left.iter_mut().max_by_key(|l| l.len()).and_then(Vec::pop) else {
            break;
        };
        chosen.push(level);
    }
    chosen.sort_unstable();
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(campaign: &Campaign, level: usize, built: Option<Machine>) -> Subject {
        let entry = &campaign.entries[level];
        Subject {
            level,
            room: entry.level.room.clone(),
            goals: entry.level.goals.clone(),
            built,
            solution: entry.level.solved_machine(),
            length: 2.5,
        }
    }

    #[test]
    fn a_tour_visits_every_chapter() {
        let mut campaign = Campaign::load();
        let chosen = choose(&campaign, campaign.entries.len() - 1);
        assert!((SCENES.0..=SCENES.1).contains(&chosen.len()));
        assert!(chosen.is_sorted_by(|a, b| a < b));
        assert!(!chosen.contains(&(campaign.entries.len() - 1)));
        let visited: HashSet<_> = chosen.iter().map(|i| campaign.chapter_of(*i)).collect();
        assert_eq!(visited.len(), campaign.chapters.len().min(SCENES.1));
        // One chapter with three levels, then ten with one each.
        campaign.entries.truncate(3);
        campaign.chapters.truncate(1);
        campaign.chapters[0].levels = 0..3;
        assert_eq!(choose(&campaign, 1), [0, 2]);
        let mut campaign = Campaign::load();
        let chapter = campaign.chapters[0].clone();
        campaign.chapters = (0..10)
            .map(|i| crate::campaign::Chapter {
                levels: i..i + 1,
                ..chapter.clone()
            })
            .collect();
        assert_eq!(choose(&campaign, 99).len(), SCENES.1);
        assert!(choose(&Campaign::default(), 0).is_empty());
    }

    #[test]
    fn scenes_show_the_moment_that_counts() {
        let campaign = Campaign::load();
        let take = film(subject(&campaign, 0, None), || true).unwrap();
        let (climax, at) = take.climax.unwrap();
        assert!(!take.is_own && climax > 0.0 && climax < 2.0, "{climax}");
        assert_eq!(take.path[2], at);
        assert!(take.path[0].is_finite());
    }

    #[test]
    fn what_is_destroyed_is_seen_where_that_happens() {
        let campaign = Campaign::load();
        for (level, entry) in campaign.entries.iter().enumerate() {
            let [Goal::Destroy { part }] = entry.level.goals[..] else {
                continue;
            };
            let start = entry.level.solved_machine().part(part).unwrap().pos;
            let take = film(subject(&campaign, level, None), || true).unwrap();
            let (_, at) = take.climax.unwrap();
            let last = {
                let mut sim = Sim::new(&take.room, &take.machine, &entry.level.goals);
                let mut last = start;
                while !sim.solved() {
                    if let Some(view) = sim.parts().find(|p| p.id == part) {
                        last = view.pos;
                    }
                    sim.step();
                }
                last
            };
            assert!(at.distance(last) < 1.0, "{}: {at} for {last}", entry.id);
        }
    }

    #[test]
    fn a_build_that_does_not_work_gives_way_to_the_solution() {
        let campaign = Campaign::load();
        let entry = &campaign.entries[0];
        let own = |machine: Machine| {
            let take = film(subject(&campaign, 0, Some(machine)), || true).unwrap();
            (take.is_own, take.climax.is_some())
        };
        assert_eq!(own(entry.level.solved_machine()), (true, true));
        assert_eq!(own(entry.level.machine.clone()), (false, true));
        assert_eq!(own(Machine::default()), (false, true));
    }

    #[test]
    fn a_crew_ends_with_its_work_or_when_it_is_sent_home() {
        let campaign = Campaign::load();
        let crew = Crew::start(vec![subject(&campaign, 0, None)]);
        assert!(crew.next(true).unwrap().is_some());
        assert!(crew.next(true).is_err());
        assert!(film(subject(&campaign, 0, None), || false).is_none());
    }
}
