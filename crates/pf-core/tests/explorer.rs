//! Checks the explorer itself on a small level with known faults.

#[allow(dead_code)]
#[path = "../examples/explore/attempt.rs"]
mod attempt;
#[allow(dead_code)]
#[path = "../examples/explore/difficulty.rs"]
mod difficulty;
#[allow(dead_code)]
#[path = "../examples/explore/machinery.rs"]
mod machinery;
#[allow(dead_code)]
#[path = "../examples/explore/search.rs"]
mod search;
#[allow(dead_code)]
#[path = "../examples/explore/trial.rs"]
mod trial;

use machinery::Need;
use pf_core::{Level, PartId};
use std::collections::BTreeSet;
use std::time::Duration;

/// A ball falls on the switch that the player puts below it, which feeds the
/// lamp. The outlet is close enough to do without, the tennis ball does
/// nothing at all, and the bell would do for another level.
const LEVEL: &str = r#"{
  "format": 1, "title": "Faulty", "objective": "Light the lamp.",
  "room": { "width": 12, "height": 8 },
  "machine": { "parts": [
    { "id": 1, "kind": "bowling_ball", "pos": [5, 5.4] },
    { "id": 2, "kind": "outlet", "pos": [2, 2] },
    { "id": 3, "kind": "lamp", "pos": [9, 0.6] },
    { "id": 4, "kind": "tennis_ball", "pos": [11, 0.2] },
    { "id": 5, "kind": "brick_wall", "pos": [2, 7] }
  ] },
  "stock": [
    { "item": { "part": "switch" }, "count": 1 },
    { "item": { "link": "wire" }, "count": 2 }
  ],
  "goals": [{ "type": "activate", "part": 3 }],
  "solution": {
    "parts": [{ "id": 101, "kind": "switch", "pos": [5, 0.5] }],
    "links": [
      { "kind": "wire", "a": { "part": 2 }, "b": { "part": 101 } },
      { "kind": "wire", "a": { "part": 101, "socket": 1 }, "b": { "part": 3 } }
    ]
  }
}"#;

fn level() -> Level {
    let level = Level::from_json(LEVEL).unwrap();
    assert!(level.validate().is_empty(), "{:?}", level.validate());
    level
}

#[test]
fn finds_the_wire_past_the_switch() {
    let level = level();
    let options = search::Options {
        time: Duration::from_secs(60),
        tries: Some(60),
        seed: 1,
    };
    let found = search::search(&level, &options);
    let first = found.classes.first().expect("there is a shortcut");
    assert!(first.build.parts.is_empty() && first.build.links.len() == 1);
    let difference = search::difference(&found, first).expect("it is another idea");
    assert_eq!(
        (difference.items, difference.bypassed),
        ((1, 3), vec![PartId(1)])
    );
    // The same start gives the same result, however many threads there are.
    let again = search::search(&level, &options);
    let keys = |found: &search::Found| -> Vec<String> {
        found.classes.iter().map(|c| c.build.key()).collect()
    };
    assert_eq!(keys(&found), keys(&again));
}

#[test]
fn tells_what_is_needed() {
    let level = level();
    let build = search::intended(&level);
    let machine = build.machine(&level).unwrap();
    let trace = trial::run(&level, &machine, 40.0);
    assert!(trace.solved.is_some());
    let needs = machinery::needs(&level, &build, &machine, &trace, 20.0, true);
    assert_eq!(needs.useless, BTreeSet::from([PartId(4)]));
    assert_eq!(needs.pointless, BTreeSet::from([PartId(5)]));
    assert_eq!(needs.parts[&PartId(1)], Need::Needed);
    assert_eq!(needs.parts[&PartId(2)], Need::Needed);

    let known = BTreeSet::new();
    let hard = difficulty::measure(&level, &build, &machine, &trace, &needs, &known);
    assert_eq!((hard.parts, hard.links, hard.chain), (1, 2, 3));
    assert!(hard.luck > 0.0 && hard.tolerance > 0.2 && hard.shown == 1.0);
}

#[test]
fn links_go_only_where_they_are_of_use() {
    let level = level();
    // Only the direct wire makes sense without a switch.
    let bare = attempt::wirings(&level, &[]);
    assert_eq!(bare.iter().map(Vec::len).collect::<Vec<_>>(), [0, 1]);
    let switch = attempt::stock_parts(&level);
    let wired = attempt::wirings(&level, &switch);
    assert!(wired.iter().any(|links| links.len() == 2));
    assert!(wired.iter().all(|links| links.len() <= 2));
}
