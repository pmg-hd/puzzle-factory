//! Looks for shortcuts through a level, for parts that do nothing, and
//! measures how hard it is:
//!
//! ```text
//! cargo run --release -p pf-core --example explore -- levels/campaign --out found
//! ```
//!
//! docs/LEVEL_DESIGN.md explains the output.

mod attempt;
mod difficulty;
mod machinery;
mod search;
mod trial;

use attempt::Build;
use machinery::{Need, is_machinery, needs};
use pf_core::{Level, Link, LinkKind, Machine, PartId};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const HELP: &str = "\
Usage: explore LEVEL.json|DIRECTORY... [options]

  --only WORD,WORD  only levels with one of these numbers in the campaign, or
                    with one of these words in their file name
  --time N          seconds to search for shortcuts in each level (default 60)
  --tries N         search until N attempts were made instead: the same result
                    on every computer
  --seed N          start of the random numbers (default 1)
  --out DIR         write each shortcut as a level file with the shortcut as its
                    solution, for the simulate example
  --json FILE       write everything that was measured
  --no-search       only judge the machinery and the difficulty of the solutions
  --no-difficulty   leave out the difficulty

A directory is taken as a campaign: its index.json gives the order.
Exit code: 0 no cheap ways, 1 cheap ways found, 2 a file or the options are wrong.";

/// Solutions that work in a smaller share of the places around are luck.
const FLUKE: f32 = 0.25;
/// Share of the difficulty of the intended solution below which another one is
/// a cheap way out and not just another way.
const CHEAP: f32 = 0.7;

struct Options {
    files: Vec<PathBuf>,
    only: Vec<String>,
    search: search::Options,
    out: Option<PathBuf>,
    json: Option<PathBuf>,
    find: bool,
    measure: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        files: Vec::new(),
        only: Vec::new(),
        search: search::Options {
            time: Duration::from_secs(60),
            tries: None,
            seed: 1,
        },
        out: None,
        json: None,
        find: true,
        measure: true,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        let number = |text: String| {
            let number = text.parse::<u32>();
            number.map_err(|_| format!("{text} is not a number"))
        };
        match arg.as_str() {
            "--only" => options.only = value()?.split(',').map(str::to_owned).collect(),
            "--time" => options.search.time = Duration::from_secs(number(value()?)?.into()),
            "--tries" => options.search.tries = Some(number(value()?)? as usize),
            "--seed" => options.search.seed = number(value()?)?.into(),
            "--out" => options.out = Some(value()?.into()),
            "--json" => options.json = Some(value()?.into()),
            "--no-search" => options.find = false,
            "--no-difficulty" => options.measure = false,
            _ if arg.starts_with('-') => return Err(HELP.into()),
            _ => options.files.push(arg.into()),
        }
    }
    if options.files.is_empty() {
        return Err(HELP.into());
    }
    Ok(options)
}

fn main() -> ExitCode {
    match parse(std::env::args().skip(1)).and_then(|options| run(&options)) {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::from(1),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// The levels in a directory in the order of their campaign.
fn campaign(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let path = directory.join("index.json");
    let index: Value = serde_json::from_str(&read(&path)?).map_err(|e| e.to_string())?;
    let chapters = index["chapters"].as_array().into_iter().flatten();
    let names = chapters.flat_map(|c| c["levels"].as_array().into_iter().flatten());
    Ok(names
        .filter_map(|name| Some(directory.join(format!("{}.json", name.as_str()?))))
        .collect())
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

fn run(options: &Options) -> Result<bool, String> {
    // With the number that the player sees, if it belongs to a campaign.
    let mut files = Vec::new();
    for file in &options.files {
        if file.is_dir() {
            files.extend((1..).map(Some).zip(campaign(file)?));
        } else {
            files.push((None, file.clone()));
        }
    }
    if let Some(out) = &options.out {
        std::fs::create_dir_all(out).map_err(|error| format!("{}: {error}", out.display()))?;
    }
    let mut known = BTreeSet::new();
    let mut table = Vec::new();
    let mut report = Vec::new();
    let mut any = false;
    for (number, file) in &files {
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let level = Level::from_json(&read(file)?).map_err(|e| format!("{stem}: {e}"))?;
        let asked = |word: &String| match (word.parse::<usize>(), number) {
            (Ok(word), Some(number)) => word == *number,
            _ => stem.contains(word),
        };
        let wanted = options.only.is_empty() || options.only.iter().any(asked);
        let model = search::intended(&level);
        let machine = model.machine(&level);
        let trace = machine.as_ref().map(|m| trial::run(&level, m, 40.0));
        let solution = machine.zip(trace).filter(|(_, t)| t.solved.is_some());
        let Some((machine, trace)) = solution else {
            if wanted {
                println!("\n== {stem}: the solution does not work");
            }
            continue;
        };
        let limit = trial::patience(trace.solved);
        let need = needs(&level, &model, &machine, &trace, limit, true);
        let before = known.clone();
        known.extend(difficulty::mechanisms(&level, &model, &need));
        if !wanted {
            continue;
        }

        let place = number.map_or(String::new(), |n| format!("{n:02} "));
        println!("\n== {place}{stem}: {}", level.title);
        let time = trace.solved.unwrap_or_default();
        println!("   solution: {} ({time:.1} s)", describe(&level, &model));
        let mut entry = json!({ "level": *stem, "number": number, "title": level.title.clone() });
        print_needs(&level, &need, &mut entry);
        let design = options
            .measure
            .then(|| difficulty::measure(&level, &model, &machine, &trace, &need, &before));

        let mut easiest = design.as_ref().map(|d| d.score());
        let mut shortcuts = Vec::new();
        // Cheap ways, shortcuts and others.
        let mut counts = [0; 3];
        if options.find {
            let found = search::search(&level, &options.search);
            println!(
                "   searched: {} attempts in {:.0} s",
                found.tries, found.seconds
            );
            for (number, class) in found.classes.iter().enumerate() {
                let Some(difference) = search::difference(&found, class) else {
                    continue;
                };
                let machine = class.build.machine(&level);
                let score = machine
                    .filter(|_| options.measure && class.robust >= FLUKE)
                    .map(|machine| {
                        let trace = &class.trace;
                        let need = needs(&level, &class.build, &machine, trace, limit, true);
                        difficulty::measure(&level, &class.build, &machine, trace, &need, &before)
                            .score()
                    });
                easiest = easiest.map(|e| e.min(score.unwrap_or(e)));
                let (items, usual) = difference.items;
                // Few items are no cheap way if it takes more to get there.
                let share = if 2 * items <= usual { 1.0 } else { CHEAP };
                let easy = match score.zip(design.as_ref()) {
                    Some((score, design)) => score < share * design.score(),
                    None => share == 1.0,
                };
                let label = if class.robust < FLUKE {
                    "fluke"
                } else if easy {
                    counts[0] += 1;
                    "CHEAP WAY"
                } else if items < usual {
                    counts[1] += 1;
                    "shortcut"
                } else {
                    counts[2] += 1;
                    "other way"
                };
                let mut line = json!({
                    "kind": label,
                    "difficulty": score,
                    "robust": class.robust,
                    "hits": class.hits,
                    "seconds": class.trace.solved,
                    "items": items,
                    "other_parts": difference.other_parts,
                    "bypassed": difference.bypassed,
                    "solution": class.build.as_machine(),
                });
                println!(
                    "   {label}{}: {}{}; works in {:.0} % of the places around, {:.1} s, found {} x",
                    score.map_or(String::new(), |s| format!(" ({s:.1})")),
                    describe(&level, &class.build),
                    if difference.bypassed.is_empty() {
                        String::new()
                    } else {
                        format!(", without {}", names(&level, &difference.bypassed))
                    },
                    100.0 * class.robust,
                    class.trace.solved.unwrap_or_default(),
                    class.hits
                );
                if let Some(out) = &options.out {
                    let mut level = level.clone();
                    level.solution = Some(class.build.as_machine());
                    let path = out.join(format!("{stem}-{number}.json"));
                    write(&path, &level.to_json())?;
                    println!("      {}", path.display());
                    line["file"] = json!(path.display().to_string());
                }
                shortcuts.push(line);
            }
            any |= counts[0] > 0;
            entry["attempts"] = json!(found.tries);
        }
        entry["shortcuts"] = json!(shortcuts);
        if let (Some(design), Some(easiest)) = (design, easiest) {
            let terms: Vec<String> = design
                .terms()
                .iter()
                .map(|(name, value)| format!("{name} {value:.1}"))
                .collect();
            println!(
                "   difficulty: {:.1} as designed, {easiest:.1} by the easiest way ({})",
                design.score(),
                terms.join(", ")
            );
            println!("   {design:?}");
            entry["difficulty"] = json!(design.score());
            entry["easiest"] = json!(easiest);
            entry["terms"] = design
                .terms()
                .iter()
                .map(|(name, value)| (name.to_string(), json!(value)))
                .collect();
            table.push((format!("{place}{stem}"), design, easiest, counts));
        }
        report.push(entry);
        if let Some(path) = &options.json {
            write(path, &format!("{:#}\n", Value::Array(report.clone())))?;
        }
    }
    if !table.is_empty() {
        println!(
            "\n{:<26}{:>8}{:>8}  parts links chain mech new goals decoys  luck  toler shown cheap short other",
            "level", "design", "easiest"
        );
        for (name, d, easiest, [cheap, short, other]) in &table {
            println!(
                "{name:<26}{:>8.1}{easiest:>8.1}{:>7}{:>6}{:>6}{:>5}{:>4}{:>6}{:>7}{:>7.4}{:>6.2}{:>6.2}{cheap:>6}{short:>6}{other:>6}",
                d.score(),
                d.parts,
                d.links,
                d.chain,
                d.mechanisms,
                d.new,
                d.goals,
                d.decoys,
                d.luck,
                d.tolerance,
                d.shown
            );
        }
        let mut order: Vec<_> = table.iter().collect();
        order.sort_by(|a, b| a.2.total_cmp(&b.2));
        let names: Vec<&str> = order.iter().map(|row| row.0.as_str()).collect();
        println!(
            "\nfrom easy to hard by the easiest way: {}",
            names.join(", ")
        );
    }
    Ok(any)
}

fn names(level: &Level, ids: &[PartId]) -> String {
    let name = |id: &PartId| match level.machine.part(*id) {
        Some(part) => format!("{} {}", part.kind.def().id, id.0),
        None => id.0.to_string(),
    };
    ids.iter().map(name).collect::<Vec<_>>().join(", ")
}

fn describe(level: &Level, build: &Build) -> String {
    let mut words = Vec::new();
    for part in &build.parts {
        let mut text = format!(
            "{} {} at {:.2}, {:.2}",
            part.kind.def().id,
            part.id.0,
            part.pos.x,
            part.pos.y
        );
        if part.angle != 0.0 {
            text += &format!(" turned {:.0}", part.angle);
        }
        if part.flip {
            text += " flipped";
        }
        if part.length > 0.0 {
            text += &format!(" {:.1} m long", part.length);
        }
        words.push(text);
    }
    let machine = Machine {
        parts: level
            .machine
            .parts
            .iter()
            .chain(&build.parts)
            .copied()
            .collect(),
        links: Vec::new(),
    };
    for link in &build.links {
        words.push(describe_link(&machine, link));
    }
    if words.is_empty() {
        "nothing".into()
    } else {
        words.join("; ")
    }
}

fn describe_link(machine: &Machine, link: &Link) -> String {
    let end = |id: PartId| match machine.part(id) {
        Some(part) => format!("{} {}", part.kind.def().id, id.0),
        None => id.0.to_string(),
    };
    let kind = match link.kind {
        LinkKind::Rope => "rope",
        LinkKind::Belt => "belt",
        LinkKind::Wire => "wire",
    };
    let mut text = format!("{kind} {} - {}", end(link.a.part), end(link.b.part));
    if !link.via.is_empty() {
        let via: Vec<String> = link.via.iter().map(|s| end(s.part)).collect();
        text += &format!(" over {}", via.join(", "));
    }
    text
}

fn print_needs(level: &Level, needs: &machinery::Needs, entry: &mut Value) {
    let select = |wanted: Need, machinery: bool| -> Vec<PartId> {
        let parts = needs.parts.iter().filter(|(_, need)| **need == wanted);
        parts
            .map(|(id, _)| *id)
            .filter(|id| {
                let part = level.machine.part(*id);
                part.is_some_and(|p| is_machinery(p.kind) == machinery)
            })
            .collect()
    };
    let useless: Vec<PartId> = needs.useless.iter().copied().collect();
    if !useless.is_empty() {
        println!("   USELESS machinery: {}", names(level, &useless));
    }
    let spare = select(Need::Spare, false);
    let pointless: Vec<PartId> = needs.pointless.iter().copied().collect();
    for (label, parts) in [
        ("scenery that is touched but not needed", &spare),
        ("scenery without any purpose", &pointless),
    ] {
        if !parts.is_empty() {
            println!("   {label}: {}", names(level, parts));
        }
    }
    entry["spare_scenery"] = json!(spare);
    entry["pointless_scenery"] = json!(pointless);
    for (index, need) in &needs.links {
        if *need != Need::Needed {
            let link = &level.machine.links[*index];
            println!("   spare link: {}", describe_link(&level.machine, link));
        }
    }
    entry["useless"] = json!(useless);
}
