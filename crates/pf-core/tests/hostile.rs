//! Level files that were damaged or written with bad intentions. Reading,
//! checking, drawing and running them must neither panic nor take forever.

use glam::Vec2;
use pf_core::PartKind::{self, *};
use pf_core::level::{Level, LevelError, MAX_JSON_BYTES, MAX_PARTS, Room};
use pf_core::{Goal, Link, LinkKind, Machine, PartId, Placed, Sim, SocketRef};
use std::fmt::Write;
use std::time::{Duration, Instant};

/// Generous, as tests run on busy machines and without full optimisation.
const PATIENCE: Duration = Duration::from_secs(20);

fn level(machine: &str, goals: &str) -> String {
    format!(r#"{{"format":1,"title":"x","objective":"y","machine":{machine},"goals":{goals}}}"#)
}

/// Does everything the game does with a level.
fn play(level: &Level) -> Vec<pf_core::LevelProblem> {
    let problems = level.validate();
    let machine = level.solved_machine();
    pf_core::sim::rest_views(&machine);
    let mut sim = Sim::new(&level.room, &machine, &level.goals);
    for _ in 0..120 {
        sim.step();
    }
    assert!(
        sim.parts()
            .all(|p| p.pos.is_finite() && p.angle.is_finite())
    );
    assert!(
        sim.links()
            .all(|(_, l)| l.points.iter().all(|p| p.is_finite()))
    );
    Level::from_json(&level.to_json()).ok();
    problems
}

#[test]
fn impossible_numbers() {
    // JSON has no NaN, but numbers can be too large for their type.
    for number in [
        "-1", "0", "1e-30", "1e9", "-1e9", "3.4e38", "1e39", "-1e39", "1e400",
    ] {
        for part in ["wood_plank", "conveyor", "pipe", "brick_wall", "steel_ball"] {
            for field in ["length", "angle"] {
                let machine = format!(
                    r#"{{"parts":[{{"id":1,"kind":"{part}","pos":[5,5],"{field}":{number}}},
                       {{"id":2,"kind":"bowling_ball","pos":[5,7]}}]}}"#
                );
                if let Ok(level) = Level::from_json(&level(&machine, "[]")) {
                    play(&level);
                }
            }
            let machine = format!(
                r#"{{"parts":[{{"id":1,"kind":"{part}","pos":[{number},5]}},
                   {{"id":2,"kind":"{part}","pos":[5,{number}]}}]}}"#
            );
            if let Ok(level) = Level::from_json(&level(&machine, "[]")) {
                assert!(!play(&level).is_empty(), "{part} at {number}");
            }
        }
        for field in ["width", "height", "gravity"] {
            let text = format!(
                r#"{{"format":1,"title":"x","objective":"y","goals":[],
                   "room":{{"width":20,"height":10,"{field}":{number}}},
                   "machine":{{"parts":[{{"id":1,"kind":"weight","pos":[5,5]}}]}}}}"#
            );
            // A repeated field is an error of its own.
            let text = text
                .replace(&format!("\"{field}\":20,"), "")
                .replace(&format!("\"{field}\":10,"), "");
            if let Ok(level) = Level::from_json(&text) {
                play(&level);
            }
        }
    }
    for number in ["NaN", "nan", "Infinity", "-Infinity", "null", "\"5\""] {
        let machine =
            format!(r#"{{"parts":[{{"id":1,"kind":"pipe","pos":[5,5],"length":{number}}}]}}"#);
        assert!(
            Level::from_json(&level(&machine, "[]")).is_err(),
            "{number}"
        );
    }
}

#[test]
fn numbers_that_are_not() {
    let special = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        -0.0,
        1e-40,
    ];
    for kind in PartKind::all() {
        for value in special {
            for field in 0..4 {
                let mut level = Level::empty("x", "y");
                let mut part = Placed::new(1, kind, 8.0, 5.0);
                match field {
                    0 => part.pos.x = value,
                    1 => part.pos.y = value,
                    2 => part.angle = value,
                    _ => part.length = value,
                }
                level.machine.parts = vec![part, Placed::new(2, SteelBall, 8.2, 8.0)];
                level.goals = vec![Goal::Reach {
                    part: PartId(2),
                    min: Vec2::splat(value),
                    max: Vec2::splat(9.0),
                }];
                play(&level);
            }
        }
    }
}

#[test]
fn links_to_nowhere_and_in_circles() {
    let parts = r#"[{"id":1,"kind":"hook","pos":[3,9]},{"id":2,"kind":"weight","pos":[8,3]},
        {"id":3,"kind":"pulley","pos":[5,8]},{"id":4,"kind":"pulley","pos":[7,8]},
        {"id":5,"kind":"switch","pos":[12,1]},{"id":5,"kind":"switch","pos":[14,1]},
        {"id":6,"kind":"motor","pos":[16,1]}]"#;
    let bad = [
        // Dangling.
        r#"{"kind":"rope","a":{"part":1},"b":{"part":99}}"#,
        r#"{"kind":"rope","a":{"part":4294967295},"b":{"part":2}}"#,
        r#"{"kind":"rope","a":{"part":1},"b":{"part":2},"via":[{"part":77}]}"#,
        r#"{"kind":"rope","a":{"part":1,"socket":255},"b":{"part":2}}"#,
        // Around the same pulley again and again.
        r#"{"kind":"rope","a":{"part":1},"b":{"part":2},"via":[{"part":3},{"part":3}]}"#,
        r#"{"kind":"rope","a":{"part":1},"b":{"part":2},"via":[{"part":3},{"part":4},{"part":3}]}"#,
        // Through itself, from a part to itself, and with the wrong ends.
        r#"{"kind":"rope","a":{"part":1},"b":{"part":2},"via":[{"part":2}]}"#,
        r#"{"kind":"rope","a":{"part":2},"b":{"part":2}}"#,
        r#"{"kind":"belt","a":{"part":6},"b":{"part":6}}"#,
        r#"{"kind":"wire","a":{"part":5},"b":{"part":5}}"#,
        r#"{"kind":"belt","a":{"part":1},"b":{"part":6}}"#,
        r#"{"kind":"rope","a":{"part":3},"b":{"part":4}}"#,
    ];
    for link in bad {
        let machine = format!(r#"{{"parts":{parts},"links":[{link}]}}"#);
        let level = Level::from_json(&level(&machine, "[]")).expect("well-formed");
        assert!(!play(&level).is_empty(), "{link}");
    }
    // All of them at once, twice.
    let links = [bad, bad].concat().join(",");
    let machine = format!(r#"{{"parts":{parts},"links":[{links}]}}"#);
    let level = Level::from_json(&level(&machine, "[]")).expect("well-formed");
    assert!(play(&level).len() > bad.len());
}

#[test]
fn goals_about_nothing() {
    let machine = r#"{"parts":[{"id":1,"kind":"basket","pos":[5,1]},
        {"id":2,"kind":"wood_plank","pos":[9,5]}]}"#;
    for goal in [
        r#"{"type":"inside","part":1,"container":1}"#,
        r#"{"type":"inside","part":2,"container":1}"#,
        r#"{"type":"inside","part":8,"container":9}"#,
        r#"{"type":"collect","kind":"crate","count":0,"container":1}"#,
        r#"{"type":"collect","kind":"crate","count":4294967295,"container":1}"#,
        r#"{"type":"collect","kind":"outlet","count":1,"container":2}"#,
        r#"{"type":"activate","part":2}"#,
        r#"{"type":"destroy","part":1}"#,
        r#"{"type":"reach","part":2,"min":[0,0],"max":[9,9]}"#,
        r#"{"type":"reach","part":1,"min":[5,5],"max":[1,1]}"#,
    ] {
        let level = Level::from_json(&level(machine, &format!("[{goal}]"))).expect("well-formed");
        assert!(!play(&level).is_empty(), "{goal}");
    }
}

#[test]
fn text_that_is_no_level() {
    for text in [
        "",
        "null",
        "[]",
        "{}",
        "\u{feff}",
        r#"{"format":-1}"#,
        r#"{"format":1}"#,
        r#"{"format":1e99}"#,
        r#"{"format":4294967295,"title":3}"#,
    ] {
        assert!(Level::from_json(text).is_err(), "{text}");
    }
    for bracket in ["[", "{\"a\":"] {
        assert!(Level::from_json(&bracket.repeat(200_000)).is_err());
    }
    // Every way to cut a good file short.
    let mut good = Level::empty("Título", "ñ");
    good.machine.parts.push(Placed::new(1, Crate, 5.0, 5.0));
    let text = good.to_json();
    for (end, _) in text.char_indices() {
        assert!(Level::from_json(&text[..end]).is_err());
    }
}

/// As many parts as fit into a file, all linked to each other.
#[test]
fn a_file_full_of_parts() {
    let started = Instant::now();
    let mut parts = String::new();
    let mut links = String::new();
    let mut count = 0;
    while parts.len() + links.len() < MAX_JSON_BYTES - 1000 {
        count += 1;
        let _ = write!(
            parts,
            r#"{{"id":{count},"kind":"weight","pos":[{},{}]}},"#,
            count % 20,
            count % 11
        );
        let _ = write!(
            links,
            r#"{{"kind":"rope","a":{{"part":{count}}},"b":{{"part":{}}}}},"#,
            count + 1
        );
    }
    let machine = format!(
        r#"{{"parts":[{}],"links":[{}]}}"#,
        parts.trim_end_matches(','),
        links.trim_end_matches(',')
    );
    let level = Level::from_json(&level(&machine, "[]")).expect("just small enough");
    assert_eq!(level.machine.parts.len(), count);
    assert!(!level.validate().is_empty());
    assert!(
        level.validate().len() < 10_000,
        "a readable list of problems"
    );
    pf_core::sim::rest_views(&level.machine);
    let mut sim = Sim::new(&level.room, &level.machine, &level.goals);
    for _ in 0..3 {
        sim.step();
    }
    assert!(started.elapsed() < PATIENCE, "{:?}", started.elapsed());
}

#[test]
fn a_heap_of_parts_has_a_readable_list_of_problems() {
    let mut level = Level::empty("Heap", "x");
    level.machine.parts = (1..=MAX_PARTS as u32)
        .map(|id| Placed::new(id, PipeElbow, 5.0, 5.0))
        .collect();
    let problems = level.validate();
    assert!(problems.iter().all(|p| !p.is_damage()));
    let overlaps = problems
        .iter()
        .filter(|p| p.to_string().contains("overlaps"));
    // The last one has nobody left to complain about.
    assert_eq!(overlaps.count(), MAX_PARTS - 1);
}

#[test]
fn a_million_parts() {
    // Too large as a file.
    let part = r#"{"id":1,"kind":"crate","pos":[5,5]},"#;
    let machine = format!(
        r#"{{"parts":[{}]}}"#,
        part.repeat(1_000_000).trim_end_matches(',')
    );
    assert!(matches!(
        Level::from_json(&level(&machine, "[]")),
        Err(LevelError::TooLarge)
    ));

    // And even when built directly.
    let started = Instant::now();
    let kinds: Vec<PartKind> = PartKind::all().collect();
    let machine = Machine {
        parts: (0..1_000_000u32)
            .map(|i| {
                let kind = kinds[i as usize % kinds.len()];
                Placed::new(i, kind, (i % 977) as f32 * 0.02, (i % 503) as f32 * 0.02)
            })
            .collect(),
        links: (0..100_000u32)
            .map(|i| Link {
                kind: [LinkKind::Rope, LinkKind::Belt, LinkKind::Wire][i as usize % 3],
                a: SocketRef::new(999_999 - i, 0),
                b: SocketRef::new(i, 0),
                via: vec![SocketRef::new(i + 7, 0); 3],
            })
            .collect(),
    };
    let mut level = Level::empty("Huge", "x");
    level.machine = machine;
    assert!(!level.validate().is_empty());
    let mut sim = Sim::new(&Room::default(), &level.machine, &[]);
    for _ in 0..3 {
        sim.step();
    }
    assert!(started.elapsed() < PATIENCE, "{:?}", started.elapsed());
}
