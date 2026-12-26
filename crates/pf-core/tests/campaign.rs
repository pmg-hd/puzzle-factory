//! Checks every level of the campaign, so that no change to a level or to the
//! simulation can make one unsolvable or solve it by itself.
//!
//! `PF_LEVELS=05,seesaw cargo test -p pf-core --test campaign -- --nocapture`
//! checks only the files whose name contains one of the words and lists the
//! outcome of every nudge, which helps while designing a level.

use glam::Vec2;
use pf_core::edit;
use pf_core::level::Theme;
use pf_core::{Goal, Level, LinkKind, Machine, PartId, PartKind, Sim, StockKind};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Time after which a level counts as not solved.
const TIME_LIMIT: f32 = 40.0;
const AUTHOR: &str = "Pablo Medina";
const CHAPTERS: [(&str, Theme); 4] = [
    ("workshop", Theme::Workshop),
    ("loft", Theme::Loft),
    ("factory", Theme::Factory),
    ("night", Theme::Night),
];
const LEVELS_PER_CHAPTER: usize = 8;

/// Solution parts that may be more sensitive to their position than others,
/// with the reason.
const RELAXED: &[(&str, u32, &str)] = &[];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    chapters: Vec<Chapter>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chapter {
    id: String,
    title: String,
    translations: BTreeMap<String, String>,
    theme: Theme,
    levels: Vec<String>,
}

fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../levels/campaign")
}

fn read(name: &str) -> String {
    let path = directory().join(format!("{name}.json"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn index() -> Index {
    serde_json::from_str(&read("index")).expect("index.json is well-formed")
}

fn levels() -> Vec<(String, Level)> {
    let names = index().chapters.into_iter().flat_map(|c| c.levels);
    names
        .map(|name| {
            let level = Level::from_json(&read(&name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            (name, level)
        })
        .collect()
}

/// When the machine solves the level, `None` if it does not in time.
fn solve_time(level: &Level, machine: &Machine) -> Option<f32> {
    let mut sim = Sim::new(&level.room, machine, &level.goals);
    while sim.time() < TIME_LIMIT {
        sim.step();
        // Nobody reads the events, but they must not pile up.
        sim.drain_events().for_each(drop);
        if sim.solved() {
            return Some(sim.time());
        }
    }
    None
}

/// The machine with one part dropped a little to the side, following the
/// placement rules of the game. `None` if the game would not allow it.
fn nudged(level: &Level, machine: &Machine, id: PartId, offset: Vec2) -> Option<Machine> {
    let mut machine = machine.clone();
    let mut placed = *machine.part(id)?;
    placed.pos += offset;
    placed.pos = edit::snap(&machine, &placed);
    edit::can_place(&machine, &placed, &level.room).ok()?;
    *machine.part_mut(id)? = placed;
    let fits = machine.links.iter().all(|link| {
        let max = match link.kind {
            LinkKind::Belt => edit::MAX_BELT_LENGTH,
            _ => edit::MAX_LINE_LENGTH,
        };
        edit::link_length(&machine, link).is_some_and(|length| length <= max)
    });
    fits.then_some(machine)
}

/// Everything that is wrong with how the level plays.
fn check_play(name: &str, level: &Level, log: &mut String) -> Vec<String> {
    let mut problems = level.validate();
    if !problems.is_empty() {
        return problems;
    }
    if let Some(time) = solve_time(level, &level.machine) {
        problems.push(format!("solves itself after {time:.1} s"));
    }
    let solution = level.solution.clone().unwrap_or_default();
    let machine = level.solved_machine();
    let Some(time) = solve_time(level, &machine) else {
        problems.push("the solution does not work".into());
        return problems;
    };
    let _ = writeln!(log, "{name}: solved after {time:.1} s");

    for part in &solution.parts {
        let what = format!("{} (part {})", part.kind.def().id, part.id.0);
        let snapped = edit::snap(&machine, part);
        if snapped.distance(part.pos) > 2e-3 {
            problems.push(format!("{what} is off the grid; {snapped} is the closest"));
        }
        let mut without = machine.clone();
        without.remove_part(part.id);
        if solve_time(level, &without).is_some() {
            problems.push(format!("{what} is not needed"));
        }

        let (mut tried, mut solved) = (0, 0);
        for (label, x, y) in [
            ("left", -1., 0.),
            ("right", 1., 0.),
            ("down", 0., -1.),
            ("up", 0., 1.),
        ] {
            let offset = Vec2::new(x, y) * edit::GRID;
            let result = nudged(level, &machine, part.id, offset).map(|m| solve_time(level, &m));
            let result = match result {
                None => "-".to_owned(),
                Some(time) => {
                    tried += 1;
                    solved += u32::from(time.is_some());
                    time.map_or("FAILS".into(), |t| format!("{t:.1}"))
                }
            };
            let _ = write!(log, "  {label} {result}");
        }
        let _ = writeln!(log, "  {what}");
        let relaxed = RELAXED.iter().any(|r| (r.0, r.1) == (name, part.id.0));
        if solved * 2 < tried && !relaxed {
            problems.push(format!(
                "{what} works in only {solved} of {tried} places nearby"
            ));
        }
    }
    for index in 0..solution.links.len() {
        let mut without = machine.clone();
        let link = without.links.remove(level.machine.links.len() + index);
        if solve_time(level, &without).is_some() {
            let (a, b) = (link.a.part.0, link.b.part.0);
            problems.push(format!("the {:?} from {a} to {b} is not needed", link.kind));
        }
    }
    problems
}

#[test]
fn every_level_is_playable() {
    let filter = std::env::var("PF_LEVELS").unwrap_or_default();
    let words: Vec<&str> = filter.split(',').filter(|w| !w.is_empty()).collect();
    let mut levels = levels();
    levels.retain(|(name, _)| words.is_empty() || words.iter().any(|w| name.contains(w)));

    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                while let Some((name, level)) = levels.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut log = String::new();
                    let problems = check_play(name, level, &mut log);
                    if !words.is_empty() {
                        print!("{log}");
                    }
                    let mut failures = failures.lock().unwrap();
                    failures.extend(problems.iter().map(|p| format!("{name}: {p}")));
                }
            });
        }
    });
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn index_matches_the_files() {
    let index = index();
    assert_eq!(index.chapters.len(), CHAPTERS.len());
    for (chapter, (id, theme)) in index.chapters.iter().zip(CHAPTERS) {
        assert_eq!((chapter.id.as_str(), chapter.theme), (id, theme));
        assert_eq!(chapter.levels.len(), LEVELS_PER_CHAPTER, "{id}");
        assert!(!chapter.title.is_empty() && !chapter.translations["es"].is_empty());
        for name in &chapter.levels {
            let level = Level::from_json(&read(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(level.room.theme, theme, "{name}");
        }
    }
    let listed: Vec<String> = index.chapters.into_iter().flat_map(|c| c.levels).collect();
    for (at, name) in listed.iter().enumerate() {
        assert!(name.starts_with(&format!("{:02}_", at + 1)), "{name}");
    }
    let mut files: Vec<String> = std::fs::read_dir(directory())
        .expect("the campaign exists")
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|file| file.strip_suffix(".json").map(str::to_owned))
        .filter(|name| name != "index")
        .collect();
    files.sort();
    assert_eq!(files, listed);
}

#[test]
fn texts_are_complete() {
    let mut titles = BTreeSet::new();
    for (name, level) in levels() {
        assert_eq!(level.author, AUTHOR, "{name}");
        let (en, es) = (level.text("en"), level.text("es"));
        assert_ne!(en, es, "{name} has no Spanish translation");
        for text in [en, es] {
            for part in [&text.title, &text.objective, &text.hint] {
                assert!(!part.trim().is_empty() && part.trim() == part, "{name}");
                assert!(part.is_ascii() || !part.contains('\u{fffd}'), "{name}");
            }
            assert!(
                titles.insert(text.title.clone()),
                "{} is used twice",
                text.title
            );
            // They have to fit on a phone.
            assert!(text.title.chars().count() <= 28, "{name}: {}", text.title);
            assert!(text.objective.chars().count() <= 140, "{name}");
            assert!(text.hint.chars().count() <= 200, "{name}");
        }
    }
}

#[test]
fn every_kind_of_part_and_goal_appears() {
    let mut kinds = BTreeSet::new();
    let mut goals = BTreeSet::new();
    for (name, level) in levels() {
        kinds.extend(level.solved_machine().parts.iter().map(|p| p.kind));
        goals.extend(level.goals.iter().map(|goal| match goal {
            Goal::Inside { .. } => "inside",
            Goal::Collect { .. } => "collect",
            Goal::Activate { .. } => "activate",
            Goal::Destroy { .. } => "destroy",
            Goal::Reach { .. } => "reach",
        }));
        assert!(!level.stock.is_empty(), "{name} gives the player nothing");
        assert!(level.stock.iter().all(|s| s.count > 0), "{name}");
        // Too many leftovers would only confuse.
        let solution = level.solution.expect("every level has a solution");
        let used = solution.parts.len() as u32;
        let parts = level
            .stock
            .iter()
            .filter(|s| matches!(s.item, StockKind::Part(_)));
        let offered: u32 = parts.map(|s| s.count).sum();
        assert!(
            (used..=used + 3).contains(&offered),
            "{name}: {offered} parts for {used}"
        );
    }
    let missing: Vec<&str> = PartKind::all()
        .filter(|kind| !kinds.contains(kind))
        .map(|kind| kind.def().id)
        .collect();
    assert!(missing.is_empty(), "never used: {missing:?}");
    assert_eq!(goals.len(), 5, "{goals:?}");
}
