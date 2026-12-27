//! Plays with the whole game by script, without a window.

use crate::app::play_script;
use crate::assets::GameAssets;
use crate::game::Game;
use crate::input::InputState;
use crate::options::{Options, StartScreen};
use crate::save::{Settings, Store};
use crate::script::Script;
use crate::share;
use glam::vec2;
use pf_core::{Goal, Level, LinkKind, PartId, PartKind, StockKind};
use pf_models::Models;
use pf_ui::{ClipboardRequest, Fonts, Ui};
use std::path::PathBuf;

/// A folder of its own for every test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn store(&self) -> Store {
        Store::new(Some(self.0.clone()))
    }

    fn levels(&self) -> Vec<(String, Level)> {
        self.store().own_levels()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn game(folder: &Folder) -> Game {
    let ui = Ui::new(Fonts::load(&GameAssets).unwrap());
    let settings = Settings::default();
    Game::new(ui, Models::build(), settings, folder.store())
}

/// Runs a script on a fresh game. Returns the clipboard.
fn play(folder: &Folder, screen: StartScreen, touch: bool, script: &str) -> String {
    let mut script = Script::parse(script).unwrap();
    let size = if touch { (960, 432) } else { (1280, 720) };
    let mut input = InputState::new(size, 1.0);
    input.ui().is_touch = touch;
    let tips = ["build", "puzzle", "goals", "room"].map(|mode| format!("editor.{mode}"));
    let settings = Settings {
        tips: tips.into_iter().collect(),
        ..Settings::default()
    };
    let ui = Ui::new(Fonts::load(&GameAssets).unwrap());
    let mut game = Game::new(ui, Models::build(), settings, folder.store());
    let options = Options {
        screen: Some(screen),
        ..Options::default()
    };
    game.open(&options).unwrap();
    let mut clipboard = String::new();
    // The names of controls are known after the first frame.
    game.update(&input.take(1.0 / 60.0));
    while !script.finished() {
        play_script(&mut script, &game, &mut input, touch).unwrap();
        assert!(game.update(&input.take(1.0 / 60.0)));
        for request in game.ui.drain_clipboard() {
            match request {
                ClipboardRequest::Copy(text) => clipboard = text,
                ClipboardRequest::Paste => input.ui().paste = Some(clipboard.clone()),
            }
        }
    }
    game.save();
    clipboard
}

const LAMP: &str = "
    wait 30
    tap category:balls
    drag part:tennis_ball world:12,6
    tap category:power
    drag part:outlet world:4,5
    tap search
    text lamp
    wait 5
    drag part:lamp world:9,0.5
    key escape
    wait 3
    tap search
    key ctrl+a
    text wire
    wait 5
";

#[test]
fn a_level_is_made_from_scratch() {
    crate::i18n::set(crate::i18n::Lang::En);
    let folder = Folder::new("scratch");
    let script = format!(
        "{LAMP}
        tap link:wire
        tap world:4,5
        tap world:9,0.7
        wait 3
        tap mode:puzzle
        wait 5
        tap add-stock
        wait 5
        tap search
        key ctrl+a
        text rope
        wait 5
        tap link:rope
        tap add-stock
        tap mode:goals
        wait 5
        tap add-goal
        wait 5
        tap goal:activate
        tap world:9,0.7
        wait 5
        tap add-goal
        wait 5
        tap goal:reach
        tap world:12,6
        drag world:7,1 world:11,4
        wait 5
        tap mode:room
        wait 5
        tap gravity:moon
        tap texts
        wait 20
        tap text:title
        key ctrl+a
        text Light
        tap generate
        wait 3
        tap done
        wait 10
        key ctrl+s
        wait 5"
    );
    play(&folder, StartScreen::Editor, false, &script);
    let levels = folder.levels();
    let [(name, level)] = &levels[..] else {
        panic!("{} levels", levels.len());
    };
    assert_eq!((name.as_str(), level.title.as_str()), ("light", "Light"));
    let kinds: Vec<PartKind> = level.machine.parts.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [PartKind::TennisBall, PartKind::Outlet, PartKind::Lamp]
    );
    assert_eq!(level.machine.links[0].kind, LinkKind::Wire);
    let lamp = level.machine.parts[2].id;
    assert_eq!(level.goals[0], Goal::Activate { part: lamp });
    let Goal::Reach { min, max, .. } = level.goals[1] else {
        panic!("{:?}", level.goals);
    };
    assert_eq!((min, max), (vec2(7.0, 1.0), vec2(11.0, 4.0)));
    assert_eq!(level.stock[0].item, StockKind::Link(LinkKind::Rope));
    assert!(level.room.gravity < 2.0);
    assert!(
        level.objective.starts_with("Switch on"),
        "{}",
        level.objective
    );
    assert_eq!(level.validate(), []);
    // Everything is saved, so there is nothing to recover.
    assert!(folder.store().unsaved().is_none());
}

/// A level with a ball, a basket and a ramp.
fn simple() -> Level {
    let mut level = Level::empty("Simple", "Me");
    level.machine.parts = vec![
        pf_core::Placed::new(1, PartKind::TennisBall, 5.0, 9.0),
        pf_core::Placed::new(2, PartKind::Ramp, 5.0, 5.0),
        pf_core::Placed::new(3, PartKind::Basket, 12.0, 0.6),
    ];
    level.goals = vec![Goal::Inside {
        part: PartId(1),
        container: PartId(3),
    }];
    level
}

#[test]
fn parts_are_left_to_the_player_by_a_tap() {
    for touch in [false, true] {
        let folder = Folder::new(if touch { "tap-touch" } else { "tap" });
        folder.store().save_level("simple", &simple()).unwrap();
        play(
            &folder,
            StartScreen::MyLevels,
            touch,
            "wait 10
            tap edit:1
            wait 60
            tap mode:puzzle
            wait 5
            tap world:5,5
            wait 3
            tap world:12,0.7
            wait 3
            tap save
            wait 5",
        );
        let level = &folder.levels()[0].1;
        let solution = level.solution.as_ref().unwrap();
        // The basket is needed by the goal and stays.
        assert_eq!(solution.parts.len(), 1, "touch: {touch}");
        assert_eq!(solution.parts[0].id, PartId(2));
        assert_eq!(level.stock.len(), 1);
        assert_eq!(level.validate(), []);
    }
}

#[test]
fn copies_keep_their_marks_and_undo_takes_them_back() {
    let folder = Folder::new("copies");
    let mut level = simple();
    let ramp = level.machine.parts.remove(1);
    level.solution = Some(pf_core::Machine {
        parts: vec![ramp],
        links: Vec::new(),
    });
    level.stock = vec![pf_core::StockItem {
        item: StockKind::Part(PartKind::Ramp),
        count: 1,
    }];
    folder.store().save_level("simple", &level).unwrap();
    let open = "wait 10\n tap edit:1\n wait 60\n";
    let copy = "tap world:5,5\n key ctrl+c\n move world:13,8\n wait 2\n key ctrl+v\n wait 3\n";
    let save = "key ctrl+s\n wait 5\n";
    let script = format!("{open}{copy}{save}");
    play(&folder, StartScreen::MyLevels, false, &script);
    let changed = folder.levels()[0].1.clone();
    let count = changed.solution.as_ref().unwrap().parts.len();
    assert_eq!((count, changed.stock[0].count), (2, 2));
    let script = format!(
        "{open}key ctrl+a\n key delete\n wait 3\n key ctrl+z\n wait 3\n
        tap world:5,5\n hold shift\n tap world:13,8\n release shift\n key delete\n wait 3\n{save}"
    );
    play(&folder, StartScreen::MyLevels, false, &script);
    let last = &folder.levels()[0].1;
    assert_eq!(last.solution, None);
    assert_eq!(last.machine.parts.len(), 2);
    assert_eq!(last.goals.len(), 1);
}

#[test]
fn unsaved_work_is_offered_and_never_lost() {
    let folder = Folder::new("unsaved");
    let start = "wait 30\n drag part:tennis_ball world:5,5\n wait 5\n";
    play(&folder, StartScreen::Editor, false, start);
    let kept = folder.store().unsaved().unwrap();
    assert_eq!(kept.level.machine.parts.len(), 1);
    // Going on, then throwing it away on purpose.
    let script = "wait 30\n tap continue\n wait 60\n tap back\n wait 5\n tap discard\n wait 30\n";
    play(&folder, StartScreen::Title, false, script);
    assert!(folder.store().unsaved().is_none());
    assert!(folder.levels().is_empty());
    // Once more, but put aside.
    play(&folder, StartScreen::Editor, false, start);
    play(
        &folder,
        StartScreen::Title,
        false,
        "wait 30\n tap later\n wait 5\n",
    );
    assert_eq!(folder.levels().len(), 1);
}

#[test]
fn levels_travel_as_text() {
    let folder = Folder::new("share");
    folder.store().save_level("simple", &simple()).unwrap();
    let copied = play(
        &folder,
        StartScreen::MyLevels,
        false,
        "wait 10
        tap more:1
        wait 5
        tap share
        wait 5
        tap paste
        wait 30
        tap keep
        wait 5
        tap more:1
        wait 5
        tap rename
        wait 5
        key ctrl+a
        text Other name
        tap confirm
        wait 5",
    );
    assert_eq!(share::decode(&copied).unwrap(), simple());
    let titles: Vec<String> = folder.levels().into_iter().map(|l| l.1.title).collect();
    assert_eq!(titles.len(), 2);
    assert!(titles.contains(&"Other name".to_owned()));
    let script = "wait 10\n paste nonsense\n tap paste\n wait 40\n
        tap more:1\n wait 5\n tap delete\n wait 5\n tap confirm\n wait 5";
    play(&folder, StartScreen::MyLevels, false, script);
    assert_eq!(folder.levels().len(), 1);
}

#[test]
fn undo_keeps_the_name_that_was_saved() {
    let folder = Folder::new("undo-name");
    play(
        &folder,
        StartScreen::Editor,
        false,
        "wait 30
        drag part:tennis_ball world:5,5
        wait 3
        drag world:5,5 world:9,5
        wait 3
        key ctrl+s
        wait 20
        key ctrl+a
        text Foo
        tap confirm
        wait 5
        key ctrl+z
        wait 3
        key ctrl+s
        wait 5",
    );
    let levels = folder.levels();
    assert_eq!(levels.len(), 1);
    let (name, level) = &levels[0];
    assert_eq!((name.as_str(), level.title.as_str()), ("foo", "Foo"));
    assert!((level.machine.parts[0].pos.x - 5.0).abs() < 1.0);
}

#[test]
fn undone_work_is_not_offered() {
    let folder = Folder::new("undone");
    folder.store().save_level("simple", &simple()).unwrap();
    let change = "wait 10\n tap edit:1\n wait 60\n drag world:5,9 world:9,9\n wait 500\n";
    let kept = format!("{change} shot kept.png\n");
    play(&folder, StartScreen::MyLevels, false, &kept);
    assert!(folder.store().unsaved().is_some());
    folder.store().forget_unsaved();
    let undone = format!("{change} key ctrl+z\n wait 5\n");
    play(&folder, StartScreen::MyLevels, false, &undone);
    assert_eq!(folder.store().unsaved(), None);
}

#[test]
fn recovered_work_stays_until_there_is_newer_work() {
    let folder = Folder::new("recovered");
    let unsaved = crate::save::Unsaved {
        file: None,
        level: simple(),
    };
    folder.store().keep_unsaved(&unsaved);
    let mut game = game(&folder);
    let editor = super::Editor::recover(&game.core, unsaved.clone());
    // As if the game ended here.
    assert_eq!(folder.store().unsaved(), Some(unsaved.clone()));
    assert!(folder.levels().is_empty());
    let mut editor: Box<dyn crate::game::Screen> = Box::new(editor);
    editor.save(&mut game.core);
    assert_eq!(folder.store().unsaved(), Some(unsaved));
}

#[test]
fn damaged_levels_get_no_picture() {
    let folder = Folder::new("damaged");
    let mut level = simple();
    let part = level.machine.parts[0];
    level
        .machine
        .parts
        .extend((10..2000).map(|id| pf_core::Placed {
            id: PartId(id),
            ..part
        }));
    level.title = "Many\nlines\n".repeat(20_000);
    folder.store().save_level("huge", &level).unwrap();
    let path = folder.0.join("levels/huge.json");
    let mut game = game(&folder);
    let mut input = InputState::new((1280, 720), 1.0);
    game.receive(&path);
    for _ in 0..5 {
        game.update(&input.take(1.0 / 60.0));
    }
    assert!(game.locate("keep").is_some());
    assert!(!game.core.pictures.is_waiting());
    let options = Options {
        screen: Some(StartScreen::MyLevels),
        ..Options::default()
    };
    game.open(&options).unwrap();
    for _ in 0..5 {
        game.update(&input.take(1.0 / 60.0));
    }
    assert!(game.locate("edit:1").is_some());
    assert!(!game.core.pictures.is_waiting());
}

/// Finds a part in the bin and drags it into the room.
fn put(kind: PartKind, x: f32, y: f32) -> String {
    let (id, name) = (kind.def().id, crate::screens::part_name(kind));
    format!(
        "
        tap search
        key ctrl+a
        text {name}
        wait 5
        drag part:{id} world:{x},{y}
        wait 5"
    )
}

#[test]
fn the_powered_parts_are_built_turned_and_stretched() {
    crate::i18n::set(crate::i18n::Lang::En);
    for touch in [false, true] {
        let folder = Folder::new(if touch { "gadgets-touch" } else { "gadgets" });
        let script = [
            "wait 30".to_owned(),
            put(PartKind::Electromagnet, 4.0, 7.0),
            "
            tap board.rotate_left
            wait 80"
                .to_owned(),
            put(PartKind::Lift, 7.0, 2.0),
            "
            tap board.flip
            wait 5
            key =
            wait 80"
                .to_owned(),
            put(PartKind::Mirror, 10.0, 6.0),
            "
            tap board.rotate_right
            wait 5
            tap board.rotate_right
            wait 80"
                .to_owned(),
            put(PartKind::Timer, 12.0, 1.0),
            put(PartKind::RobotCat, 4.0, 1.0),
            "
            tap board.flip
            wait 5
            key ctrl+s
            wait 30"
                .to_owned(),
        ]
        .join("\n");
        play(&folder, StartScreen::Editor, touch, &script);
        let kept = folder.levels();
        let level = match &kept[..] {
            [(_, level)] => level.clone(),
            _ => folder.store().unsaved().expect("nothing was kept").level,
        };
        let part = |kind| {
            let mut parts = level.machine.parts.iter();
            *parts.find(|p| p.kind == kind).unwrap()
        };
        assert_eq!(level.machine.parts.len(), 5, "touch {touch}");
        assert_eq!(part(PartKind::Electromagnet).angle, 45.0);
        assert_eq!(part(PartKind::Mirror).angle, -30.0);
        // Its middle stays on the grid of the beams.
        let quarters = part(PartKind::Mirror).pos * 4.0;
        assert!((quarters - quarters.round()).length() < 1e-3);
        let lift = part(PartKind::Lift);
        assert!(lift.flip && lift.extent() == 3.5, "{lift:?}");
        assert!(part(PartKind::RobotCat).flip);
    }
}
