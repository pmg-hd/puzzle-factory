//! Checks every level of the campaign, so that no change to a level or to the
//! simulation can make one unsolvable or solve it by itself.
//!
//! `PF_LEVELS=5,seesaw cargo test -p pf-core --test campaign -- --nocapture`
//! checks only the fifth level and those whose file name contains the word, and
//! lists the outcome of every nudge, which helps while designing a level.

// The explorer finds the shortcuts, this test keeps them closed.
#[allow(dead_code)]
#[path = "../examples/explore/attempt.rs"]
mod attempt;
#[allow(dead_code)]
#[path = "../examples/explore/machinery.rs"]
mod machinery;
#[allow(dead_code)]
#[path = "../examples/explore/trial.rs"]
mod trial;

use attempt::Build;
use glam::Vec2;
use pf_core::edit;
use pf_core::level::Theme;
use pf_core::{Goal, Level, Link, LinkKind, Machine, PartId, PartKind, Placed, Sim, StockKind};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Time after which a level counts as not solved.
const TIME_LIMIT: f32 = 40.0;
const AUTHOR: &str = "Pablo Medina";
/// Fewer levels do not make a chapter.
const MIN_LEVELS_PER_CHAPTER: usize = 5;
/// How many neighbouring spots of the grid every part has to work from at least,
/// and how many steps they have to extend in one direction.
const ROOM_FOR_ERROR: (usize, i32) = (9, 2);
/// The same for the first chapter, up to its last level, which leads over to
/// the others.
const ROOM_FOR_BEGINNERS: (usize, i32) = (15, 4);
/// From this chapter on, a part may fail one step of the grid beside its place
/// in one of the directions. Counted from 0.
const CHAPTER_WITH_CARE: usize = 2;
/// Angles of the plank of the first level, and by how many steps of the grid
/// it may be off to the sides and in height.
const FIRST_LEVEL_PLAY: [(f32, RangeInclusive<i32>, RangeInclusive<i32>); 2] =
    [(0.0, -4..=4, -2..=2), (-15.0, -4..=3, -1..=1)];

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

/// A level at its place in the campaign.
struct Entry {
    /// As the player sees it.
    number: usize,
    /// Counted from 0.
    chapter: usize,
    /// Whether it is the last one of the first chapter or a later one.
    advanced: bool,
    name: String,
    level: Level,
}

impl Entry {
    /// Whether `PF_LEVELS` asks for it.
    fn matches(&self, word: &str) -> bool {
        match word.parse::<usize>() {
            Ok(number) => number == self.number,
            Err(_) => self.name.contains(word),
        }
    }
}

fn entries() -> Vec<Entry> {
    let sizes: Vec<usize> = index().chapters.iter().map(|c| c.levels.len()).collect();
    let chapters = sizes
        .iter()
        .enumerate()
        .flat_map(|(at, n)| std::iter::repeat_n(at, *n));
    (1..)
        .zip(chapters)
        .zip(levels())
        .map(|((number, chapter), (name, level))| Entry {
            number,
            chapter,
            advanced: number >= sizes[0],
            name,
            level,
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

/// The machine with one part dropped somewhere else, following the placement
/// rules of the game. `None` if the game would not allow it.
fn dropped(level: &Level, machine: &Machine, dropped: Placed) -> Option<Machine> {
    let with = |placed: &Placed| {
        let mut machine = machine.clone();
        *machine.part_mut(dropped.id)? = *placed;
        Some(machine)
    };
    let links_reach = |placed: &Placed| {
        with(placed).is_some_and(|machine| {
            machine.links.iter().all(|link| {
                let max = match link.kind {
                    LinkKind::Belt => edit::MAX_BELT_LENGTH,
                    _ => edit::MAX_LINE_LENGTH,
                };
                edit::link_length(&machine, link).is_some_and(|length| length <= max)
            })
        })
    };
    let room = &level.room;
    let pos = edit::settle(machine, room, &dropped, None, edit::MAGNET, links_reach)?;
    with(&Placed { pos, ..dropped })
}

/// The machine with one part dropped a little to the side.
fn nudged(level: &Level, machine: &Machine, id: PartId, offset: Vec2) -> Option<Machine> {
    let mut placed = *machine.part(id)?;
    placed.pos += offset;
    dropped(level, machine, placed)
}

/// Where a part of the solution may be dropped while everything else stays.
struct Play {
    /// Spots on the grid that solve the level, linked to the place in the
    /// solution by steps of the grid that all do.
    spots: usize,
    /// Different places at which the part ends up from there: it stands on
    /// what is below it and joins pipes and gears.
    places: usize,
    /// Extent of the spots in steps of the grid.
    width: i32,
    height: i32,
    /// `@` is the place in the solution, `#` solves the level, `.` does not,
    /// at a space the part does not fit; the rows go from top to bottom.
    map: String,
}

/// Looks for spots up to `reach` steps away. `enough` ends the search early.
fn play(
    level: &Level,
    machine: &Machine,
    id: PartId,
    reach: i32,
    enough: impl Fn(usize, i32, i32) -> bool,
) -> Play {
    let origin = machine.part(id).expect("the part exists").pos;
    let mut results: BTreeMap<(i32, i32), char> = BTreeMap::from([((0, 0), '@')]);
    // Many spots lead to the same place.
    let mut places: Vec<(Vec2, bool)> = vec![(origin, true)];
    let mut open = VecDeque::from([(0i32, 0i32)]);
    let (mut spots, mut lo, mut hi) = (1, (0, 0), (0, 0));
    while let Some((x, y)) = open.pop_front() {
        for (x, y) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
            if x.abs() > reach || y.abs() > reach || results.contains_key(&(x, y)) {
                continue;
            }
            let offset = Vec2::new(x as f32, y as f32) * edit::GRID;
            let Some(moved) = nudged(level, machine, id, offset) else {
                results.insert((x, y), ' ');
                continue;
            };
            let at = moved.part(id).expect("it was only moved").pos;
            let known = places.iter().find(|(p, _)| p.distance(at) < 0.01);
            let solved = match known {
                Some((_, solved)) => *solved,
                None => {
                    let solved = solve_time(level, &moved).is_some();
                    places.push((at, solved));
                    solved
                }
            };
            results.insert((x, y), if solved { '#' } else { '.' });
            if solved {
                open.push_back((x, y));
                spots += 1;
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x), hi.1.max(y));
            }
        }
        if enough(spots, hi.0 - lo.0, hi.1 - lo.1) {
            break;
        }
    }
    let mut map = String::new();
    for y in (-reach..=reach).rev() {
        let row: String = (-reach..=reach)
            .map(|x| results.get(&(x, y)).copied().unwrap_or(' '))
            .collect();
        if !row.trim().is_empty() {
            let _ = writeln!(map, "      |{row}|");
        }
    }
    Play {
        spots,
        places: places.iter().filter(|(_, solved)| *solved).count(),
        width: hi.0 - lo.0,
        height: hi.1 - lo.1,
        map,
    }
}

/// Everything that is wrong with how the level plays.
fn check_play(chapter: usize, name: &str, level: &Level, log: &mut String) -> Vec<String> {
    let mut problems: Vec<String> = level.validate().iter().map(ToString::to_string).collect();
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
        let settled = nudged(level, &machine, part.id, Vec2::ZERO).expect("the solution is valid");
        let settled = settled.part(part.id).expect("it was only moved").pos;
        if settled.distance(part.pos) > 2e-3 {
            problems.push(format!("{what} cannot be put there but only at {settled}"));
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
        let may_fail = u32::from(chapter >= CHAPTER_WITH_CARE);
        if solved + may_fail < tried {
            problems.push(format!(
                "{what} works in only {solved} of {tried} places next to it"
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

/// Checks the levels that `PF_LEVELS` asks for on all processors.
fn check_levels(check: impl Fn(&Entry, &mut String) -> Vec<String> + Sync) {
    let filter = std::env::var("PF_LEVELS").unwrap_or_default();
    let words: Vec<&str> = filter.split(',').filter(|w| !w.is_empty()).collect();
    let mut levels = entries();
    levels.retain(|entry| words.is_empty() || words.iter().any(|w| entry.matches(w)));

    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let logs = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                while let Some(entry) = levels.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut log = String::new();
                    let problems = check(entry, &mut log);
                    if !log.is_empty() {
                        logs.lock().unwrap().insert(entry.number, log);
                    }
                    let mut failures = failures.lock().unwrap();
                    let line = |p| format!("{:02} {}: {p}", entry.number, entry.name);
                    failures.extend(problems.iter().map(line));
                }
            });
        }
    });
    for log in logs.into_inner().unwrap().values() {
        print!("{log}");
    }
    let mut failures = failures.into_inner().unwrap();
    failures.sort();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn every_level_is_playable() {
    check_levels(|entry, log| check_play(entry.chapter, &entry.name, &entry.level, log));
}

/// Nobody should fail because of a hand's breadth, least of all at the start.
/// `PF_TOLERANCE=1` measures everything 2 m around instead of stopping when a
/// part has enough room, and with `--nocapture` draws maps of the places.
#[test]
fn parts_have_room_for_error() {
    let full = std::env::var_os("PF_TOLERANCE").is_some();
    check_levels(|entry, log| {
        let Entry { name, level, .. } = entry;
        let machine = level.solved_machine();
        let mut problems = Vec::new();
        for part in level.solution.iter().flat_map(|s| &s.parts) {
            // Pipes and gears end up where they join others, so what counts is
            // that they are dropped near enough.
            let joins = matches!(
                part.kind,
                PartKind::Pipe | PartKind::PipeElbow | PartKind::SmallGear | PartKind::LargeGear
            );
            let (min_spots, min_steps) = if entry.advanced || joins {
                ROOM_FOR_ERROR
            } else {
                ROOM_FOR_BEGINNERS
            };
            let enough = |spots: usize, width: i32, height: i32| {
                spots >= min_spots && width.max(height) >= min_steps
            };
            let reach = if full { 8 } else { 4 };
            let play = play(level, &machine, part.id, reach, |spots, width, height| {
                !full && enough(spots, width, height)
            });
            let line = format!(
                "{} (part {}) works from {} spots over {:.2} x {:.2} m, in {} places",
                part.kind.def().id,
                part.id.0,
                play.spots,
                play.width as f32 * edit::GRID,
                play.height as f32 * edit::GRID,
                play.places,
            );
            let _ = write!(log, "{name}: {line}\n{}", play.map);
            if !enough(play.spots, play.width, play.height) {
                problems.push(format!(
                    "{line}; {min_spots} and {min_steps} steps are needed"
                ));
            }
        }
        problems
    });
}

/// The very first level works wherever the plank lies across the gap, and
/// nowhere else.
#[test]
fn the_first_level_is_hard_to_get_wrong() {
    let (name, level) = levels().swap_remove(0);
    let machine = level.solved_machine();
    let plank = level.solution.as_ref().unwrap().parts[0];
    // Where the plank is dropped, and whether that solves the level.
    let drops = |angle, xs: RangeInclusive<i32>, ys: RangeInclusive<i32>| -> Vec<(Vec2, bool)> {
        xs.flat_map(|x| ys.clone().map(move |y| (x, y)))
            .filter_map(|(x, y)| {
                let offset = Vec2::new(x as f32, y as f32) * edit::GRID;
                let held = Placed {
                    pos: plank.pos + offset,
                    angle,
                    ..plank
                };
                let machine = dropped(&level, &machine, held)?;
                Some((held.pos, solve_time(&level, &machine).is_some()))
            })
            .collect()
    };
    for (angle, x, y) in FIRST_LEVEL_PLAY {
        let wanted = x.clone().count() * y.clone().count();
        let mut around = drops(angle, x, y);
        assert_eq!(around.len(), wanted, "{name}: the plank does not fit");
        around.retain(|(_, solved)| !solved);
        assert!(around.is_empty(), "{name} at {angle} degrees: {around:?}");
    }
    // On the floor, below the ceiling and beyond the gap.
    for (xs, ys) in [(-20..=8, -23..=-20), (0..=16, 6..=9), (12..=16, 0..=4)] {
        let mut elsewhere = drops(0.0, xs, ys);
        assert!(!elsewhere.is_empty());
        elsewhere.retain(|(_, solved)| *solved);
        assert!(elsewhere.is_empty(), "{name} is solved by {elsewhere:?}");
    }
}

#[test]
fn index_matches_the_files() {
    let index = index();
    let mut ids = BTreeSet::new();
    for chapter in &index.chapters {
        let id = &chapter.id;
        assert!(ids.insert(id), "{id} is there twice");
        assert!(chapter.levels.len() >= MIN_LEVELS_PER_CHAPTER, "{id}");
        assert!(!chapter.title.is_empty() && !chapter.translations["es"].is_empty());
        for name in &chapter.levels {
            let level = Level::from_json(&read(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(level.room.theme, chapter.theme, "{name}");
        }
    }
    let mut listed: Vec<String> = index.chapters.into_iter().flat_map(|c| c.levels).collect();
    for name in &listed {
        // Progress is kept under the name, and the place comes from the index.
        assert!(name.starts_with(|c: char| c.is_ascii_lowercase()), "{name}");
    }
    listed.sort();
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

/// The magnet may only lead to places where the game would let the part stay,
/// also near the floor and among other parts.
#[test]
fn dropped_parts_end_up_where_they_are_allowed() {
    check_levels(|Entry { level, .. }, _| {
        let room = &level.room;
        let mut problems = Vec::new();
        let kinds = level.stock.iter().filter_map(|stock| match stock.item {
            StockKind::Part(kind) => Some(kind),
            StockKind::Link(_) => None,
        });
        for (kind, flip) in kinds.flat_map(|kind| [(kind, false), (kind, true)]) {
            let columns = (room.width / 0.17) as i32;
            for (x, y) in (0..columns).flat_map(|x| (-2..7).map(move |y| (x, y))) {
                let (x, y) = (x as f32 * 0.17, y as f32 * 0.23);
                let mut part = Placed::new(9000, kind, x, y);
                part.flip = flip;
                for reach in [edit::MAGNET, edit::MAGNET_TOUCH] {
                    let place = edit::settle(&level.machine, room, &part, None, reach, |_| true);
                    let Some(pos) = place else { continue };
                    let there = Placed { pos, ..part };
                    if let Err(problem) = edit::can_place(&level.machine, &there, room) {
                        problems.push(format!("{} goes to {pos}: {problem:?}", kind.def().id));
                    }
                }
            }
        }
        problems.truncate(5);
        problems
    });
}

/// What `tests/data/shortcuts.json` knows about a level.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Shortcuts {
    /// Machinery that the solution does not need, but that is meant to be
    /// there: a trap, for example.
    decoration: Vec<PartId>,
    /// Cheap attempts that must not solve the level.
    must_fail: Vec<Cheap>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cheap {
    note: String,
    /// Dropped here or one step of the grid beside it.
    #[serde(default)]
    parts: Vec<Placed>,
    #[serde(default)]
    links: Vec<Link>,
}

fn shortcuts() -> BTreeMap<String, Shortcuts> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/shortcuts.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Whether the attempt solves the level, dropped where it says or a little to
/// one side. Attempts that a level no longer allows do not.
fn works_nearby(level: &Level, cheap: &Cheap, limit: f32) -> bool {
    let steps: &[(f32, f32)] = match cheap.parts.len() {
        0 => &[(0., 0.)],
        _ => &[(0., 0.), (-1., 0.), (1., 0.), (0., 1.), (0., -1.)],
    };
    steps.iter().any(|&(x, y)| {
        let mut build = Build {
            parts: cheap.parts.clone(),
            links: cheap.links.clone(),
        };
        for index in 0..build.parts.len() {
            build.parts[index].pos += Vec2::new(x, y) * edit::GRID;
            if !build.drop_part(level, index) {
                return false;
            }
        }
        let machine = build.machine(level);
        machine.is_some_and(|m| trial::solve_time(level, &m, limit).is_some())
    })
}

/// Cheap ways through a level that were found once stay closed, and links
/// alone are never enough where parts are meant to be needed.
#[test]
fn shortcuts_stay_closed() {
    let shortcuts = shortcuts();
    let names: BTreeSet<String> = levels().into_iter().map(|(name, _)| name).collect();
    for name in shortcuts.keys() {
        assert!(names.contains(name), "shortcuts.json: there is no {name}");
    }
    check_levels(|Entry { name, level, .. }, _| {
        let limit = trial::patience(solve_time(level, &level.solved_machine()));
        let known = shortcuts.get(name);
        let mut problems: Vec<String> = known
            .iter()
            .flat_map(|s| &s.must_fail)
            .filter(|cheap| works_nearby(level, cheap, limit))
            .map(|cheap| format!("still solved by a shortcut: {}", cheap.note))
            .collect();
        if level.solution.iter().any(|s| !s.parts.is_empty()) {
            for links in attempt::wirings(level, &[]) {
                let parts = Vec::new();
                let machine = Build { parts, links }.machine(level);
                let time = machine.and_then(|m| trial::solve_time(level, &m, limit));
                if time.is_some() {
                    problems.push("links alone solve it".into());
                    break;
                }
            }
        }
        problems
    });
}

/// Machinery that the solution would work without only misleads. Shelves,
/// walls and the like may be there for the looks or to catch something.
#[test]
fn machinery_has_a_purpose() {
    let shortcuts = shortcuts();
    check_levels(|Entry { name, level, .. }, _| {
        let solution = level.solution.clone().unwrap_or_default();
        let machine = level.solved_machine();
        let trace = trial::run(level, &machine, TIME_LIMIT);
        let build = Build {
            parts: solution.parts,
            links: solution.links,
        };
        let limit = trial::patience(trace.solved);
        let needs = machinery::needs(level, &build, &machine, &trace, limit, false);
        let meant = shortcuts.get(name).map_or(&[][..], |s| &s.decoration);
        let useless = needs.useless.iter().filter(|id| !meant.contains(id));
        useless
            .filter_map(|id| level.machine.part(*id))
            .map(|p| format!("{} (part {}) has no purpose", p.kind.def().id, p.id.0))
            .collect()
    });
}
