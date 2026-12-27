use super::*;
use crate::assets::GameAssets;
use pf_core::Link;
use pf_ui::{Fonts, Input, Rect};

/// Plays pointer input against a board without a window.
struct Hand {
    ui: Ui,
    board: Board,
    input: Input,
    shift: bool,
}

struct Fixed(Vec<u32>);

impl Rules for Fixed {
    fn part_editable(&self, id: PartId) -> bool {
        !self.0.contains(&id.0)
    }
    fn remaining(&self, _machine: &Machine, _item: StockKind) -> Option<u32> {
        Some(1)
    }
}

impl Hand {
    fn new(parts: Vec<Placed>) -> Self {
        let machine = Machine {
            parts,
            links: Vec::new(),
        };
        let mut board = Board::new(Room::default(), machine);
        let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
        board.camera.layout(screen, screen);
        Self {
            ui: Ui::new(Fonts::load(&GameAssets).unwrap()),
            board,
            input: Input::default(),
            shift: false,
        }
    }

    fn step(&mut self, rules: &dyn Rules) -> Vec<BoardEvent> {
        self.ui.begin(&self.input);
        let frame = Frame {
            ui: self.input.clone(),
            pinch: 1.0,
            shift: self.shift,
            ..Frame::default()
        };
        let events = self.board.update(&self.ui, &frame, rules);
        self.ui.end();
        self.input.end_frame();
        events
    }

    fn at(&mut self, world: Vec2) {
        self.input.pointer = Some(self.board.camera.to_screen(world));
    }

    fn drag(&mut self, from: Vec2, to: Vec2, rules: &dyn Rules) -> Vec<BoardEvent> {
        self.at(from);
        let mut events = self.step(rules);
        // A finger has no position between touches.
        self.at(from);
        (self.input.pressed, self.input.down) = (true, true);
        events.extend(self.step(rules));
        for i in 1..=4 {
            self.at(from.lerp(to, i as f32 / 4.0));
            events.extend(self.step(rules));
        }
        (self.input.released, self.input.down) = (true, false);
        events.extend(self.step(rules));
        events
    }

    fn click(&mut self, at: Vec2, rules: &dyn Rules) -> Vec<BoardEvent> {
        self.drag(at, at, rules)
    }
}

fn crate_at(id: u32, x: f32, y: f32) -> Placed {
    Placed::new(id, PartKind::Crate, x, y)
}

#[test]
fn a_part_is_dragged_and_brought_back() {
    let mut hand = Hand::new(vec![crate_at(1, 5.0, 0.4)]);
    let events = hand.drag(vec2(5.0, 0.4), vec2(9.03, 0.7), &Free);
    assert!(
        events.contains(&BoardEvent::Placed(PartKind::Crate)),
        "{events:?}"
    );
    // On the grid and standing on the floor.
    let part = hand.board.machine.parts[0];
    assert!(
        (part.pos.x - 9.0).abs() < 1e-3 && part.pos.y < 0.7,
        "{part:?}"
    );
    assert_eq!(hand.board.selection(), Some(Selection::Part(PartId(1))));
    assert!(hand.board.undo() && !hand.board.can_undo());
    assert_eq!(hand.board.machine.parts[0].pos, vec2(5.0, 0.4));
    assert!(hand.board.redo());
    assert_eq!(hand.board.machine.parts[0], part);
}

#[test]
fn a_sloppy_drop_finds_the_place_next_to_it() {
    for touch in [false, true] {
        let floor = Placed::new(1, PartKind::WoodPlank, 9.0, 3.875);
        let mut hand = Hand::new(vec![floor, crate_at(2, 5.0, 0.4)]);
        (hand.input.is_touch, hand.input.dt) = (touch, 1.0 / 60.0);
        hand.board.arm(Some(PartKind::Candle));
        // A little inside the plank.
        let events = hand.drag(vec2(8.9, 4.2), vec2(9.05, 4.2), &Free);
        assert!(
            events.contains(&BoardEvent::Placed(PartKind::Candle)),
            "{events:?}"
        );
        let bottom = edit::bounds(&hand.board.machine.parts[2]).0.y;
        assert!((bottom - 4.0).abs() < 2e-3 || touch, "{bottom}");
        // A crate against another one, with a corner in it.
        hand.board.machine.parts.push(crate_at(9, 2.0, 0.4));
        hand.drag(vec2(2.0, 0.4), vec2(4.45, 0.4), &Free);
        let moved = hand.board.machine.part(PartId(9)).unwrap();
        assert_eq!(hand.board.check(moved), Ok(()), "{moved:?}");
        assert!(
            touch || moved.pos.distance(vec2(4.2, 0.4)) < 0.3,
            "{moved:?}"
        );
        assert!(moved.pos.x > 3.9, "{moved:?}");
    }
}

#[test]
fn authors_keep_a_part_on_the_grid_with_shift() {
    let crates = vec![crate_at(1, 5.0, 0.4), crate_at(2, 9.0, 5.0)];
    for shift in [false, true] {
        let mut hand = Hand::new(crates.clone());
        hand.shift = shift;
        hand.drag(vec2(9.0, 5.0), vec2(5.0, 1.42), &Author);
        let bottom = edit::bounds(&hand.board.machine.parts[1]).0.y;
        let wanted = if shift { 1.0 } else { 0.8 };
        assert!((bottom - wanted).abs() < 2e-3, "{bottom}");
    }
    // A gap of a whole step stays without it, also for a finger.
    for touch in [false, true] {
        let mut hand = Hand::new(crates.clone());
        hand.input.is_touch = touch;
        hand.drag(vec2(9.0, 5.0), vec2(5.0, 1.65), &Author);
        let bottom = edit::bounds(&hand.board.machine.parts[1]).0.y;
        assert!(bottom > 1.2, "{bottom}");
    }
}

#[test]
fn blocked_places_are_refused() {
    let mut hand = Hand::new(vec![crate_at(1, 5.0, 0.4), crate_at(2, 9.0, 0.4)]);
    let before = hand.board.machine.clone();
    let events = hand.drag(vec2(5.0, 0.4), vec2(9.0, 0.4), &Free);
    let refused = Refusal::Placement(PlacementProblem::Overlaps(PartId(2)));
    assert!(events.contains(&BoardEvent::Refused(refused)), "{events:?}");
    assert_eq!(hand.board.machine, before);
    assert!(!hand.board.can_undo());
}

#[test]
fn parts_of_the_level_do_not_move() {
    let mut hand = Hand::new(vec![crate_at(1, 5.0, 0.4)]);
    let rules = Fixed(vec![1]);
    let events = hand.drag(vec2(5.0, 0.4), vec2(8.0, 0.4), &rules);
    assert!(events.contains(&BoardEvent::Refused(Refusal::Locked)));
    assert_eq!(hand.board.machine.parts[0].pos.x, 5.0);
    hand.click(vec2(5.0, 0.4), &rules);
    assert!(hand.board.selection().is_some());
    for event in [hand.board.delete(&rules), hand.board.nudge(Vec2::X, &rules)] {
        assert_eq!(event, Some(BoardEvent::Refused(Refusal::Locked)));
    }
}

#[test]
fn an_armed_part_goes_where_the_user_clicks() {
    let mut hand = Hand::new(Vec::new());
    hand.board.arm(Some(PartKind::Bell));
    let events = hand.click(vec2(6.0, 4.0), &Free);
    assert!(
        events.contains(&BoardEvent::Placed(PartKind::Bell)),
        "{events:?}"
    );
    assert_eq!(hand.board.machine.parts.len(), 1);
    assert_eq!(hand.board.armed(), None);
}

#[test]
fn an_armed_part_is_placed_by_a_short_tap() {
    let mut hand = Hand::new(Vec::new());
    hand.input.is_touch = true;
    hand.board.arm(Some(PartKind::Bell));
    let mut events = Vec::new();
    for (pressed, released) in [(false, false), (true, false), (false, false), (false, true)] {
        hand.at(vec2(6.0, 4.0));
        (hand.input.pressed, hand.input.released) = (pressed, released);
        hand.input.down = (hand.input.down || pressed) && !released;
        events.extend(hand.step(&Free));
    }
    assert!(
        events.contains(&BoardEvent::Placed(PartKind::Bell)),
        "{events:?}"
    );
}

#[test]
fn turning_skips_angles_that_do_not_fit() {
    // The plank lies between floor and ceiling of a narrow gap.
    let mut hand = Hand::new(vec![
        Placed::new(1, PartKind::WoodPlank, 5.0, 1.0),
        Placed::new(2, PartKind::WoodPlank, 5.0, 1.5),
    ]);
    hand.board.select(Some(Selection::Part(PartId(1))));
    let turned = hand.board.turn(1.0, &Free);
    if turned == Some(BoardEvent::Adjusted) {
        let part = *hand.board.selected_part().unwrap();
        assert!(hand.board.check(&part).is_ok() && part.angle != 0.0);
    }
    let mut hand = Hand::new(vec![crate_at(1, 5.0, 5.0)]);
    hand.board.select(Some(Selection::Part(PartId(1))));
    assert_eq!(
        hand.board.turn(1.0, &Free),
        Some(BoardEvent::Refused(Refusal::CannotTurn))
    );
}

#[test]
fn handles_change_the_length_and_keep_the_other_end() {
    let plank = Placed::new(1, PartKind::WoodPlank, 5.0, 5.0);
    let mut hand = Hand::new(vec![plank]);
    hand.board.select(Some(Selection::Part(PartId(1))));
    let [_, (_, right)] = hand.board.handles(&Free).unwrap();
    let from = hand.board.camera.to_world(right);
    hand.drag(from, from + vec2(1.1, 0.0), &Free);
    let part = hand.board.machine.parts[0];
    assert_eq!(part.length, 4.0);
    assert!((part.pos.x - part.length * 0.5 - 3.5).abs() < 1e-3);
}

#[test]
fn upright_parts_grow_upwards() {
    let lift = Placed::new(1, PartKind::Lift, 5.0, 1.5);
    let foot = |part: &Placed| part.pos.y - part.extent() * 0.5;
    let mut hand = Hand::new(vec![lift]);
    hand.board.select(Some(Selection::Part(PartId(1))));
    let [_, (_, top)] = hand.board.handles(&Free).unwrap();
    let from = hand.board.camera.to_world(top);
    assert!(from.x == 5.0 && from.y > 3.0, "{from}");
    hand.drag(from, from + vec2(0.0, 1.1), &Free);
    let part = hand.board.machine.parts[0];
    assert_eq!((part.length, foot(&part), part.pos.x), (4.0, 0.0, 5.0));
    assert_eq!(hand.board.stretch(1.0, &Free), Some(BoardEvent::Adjusted));
    let part = hand.board.machine.parts[0];
    assert_eq!((part.length, foot(&part)), (4.5, 0.0));
}

#[test]
fn a_press_that_is_cancelled_at_once_holds_nothing() {
    let plank = Placed::new(1, PartKind::WoodPlank, 5.0, 5.0);
    let mut hand = Hand::new(vec![plank]);
    hand.board.select(Some(Selection::Part(PartId(1))));
    let [_, (_, right)] = hand.board.handles(&Free).unwrap();
    // Both fingers of a gesture may land within one frame.
    hand.input.pointer = Some(right);
    (hand.input.pressed, hand.input.cancelled) = (true, true);
    hand.step(&Free);
    hand.step(&Free);
    assert!(!hand.board.is_dragging());
    hand.click(vec2(9.0, 8.0), &Free);
    assert_eq!(hand.board.machine.parts, [plank]);
}

#[test]
fn what_a_rope_goes_to_must_not_be_hidden() {
    let mut hand = Hand::new(vec![
        Placed::new(1, PartKind::Pulley, 3.0, 9.0),
        Placed::new(2, PartKind::BrickWall, 3.0, 2.0).with_length(6.0),
    ]);
    let hidden = |hand: &Hand| {
        [1, 2].map(|id| {
            let (lo, hi) = edit::bounds(hand.board.machine.part(PartId(id)).unwrap());
            hand.board.hidden_by(hand.board.camera.rect(lo, hi))
        })
    };
    let [pulley, wall] = hidden(&hand);
    assert!(pulley < wall);
    hand.board.set_tool(Some(LinkKind::Rope));
    let [pulley, wall] = hidden(&hand);
    assert!(pulley > wall);
}

#[test]
fn ropes_are_drawn_over_pulleys() {
    let mut hand = Hand::new(vec![
        Placed::new(1, PartKind::Hook, 3.0, 8.0),
        Placed::new(2, PartKind::Pulley, 6.0, 9.0),
        Placed::new(3, PartKind::Bucket, 9.0, 5.0),
    ]);
    let socket = |id: u32| {
        let kind = [PartKind::Hook, PartKind::Pulley, PartKind::Bucket][id as usize - 1];
        let part = Placed::new(id, kind, 3.0 * id as f32, [8.0, 9.0, 5.0][id as usize - 1]);
        part.socket_pos(0).unwrap()
    };
    hand.board.set_tool(Some(LinkKind::Rope));
    // Tapping one socket after the other.
    for id in 1..=2 {
        hand.click(socket(id), &Free);
        assert!(hand.board.is_linking());
    }
    let events = hand.click(socket(3), &Free);
    assert!(
        events.contains(&BoardEvent::Linked(LinkKind::Rope)),
        "{events:?}"
    );
    let link: Link = hand.board.machine.links[0].clone();
    assert_eq!(link.via, [SocketRef::new(2, 0)]);
    // In one stroke from the bucket to the hook.
    hand.board.undo();
    hand.board.set_tool(Some(LinkKind::Rope));
    let events = hand.drag(socket(3), socket(1), &Free);
    assert!(
        events.contains(&BoardEvent::Linked(LinkKind::Rope)),
        "{events:?}"
    );
    // The last rope is used up: the tool is put away.
    hand.board.undo();
    hand.board.set_tool(Some(LinkKind::Rope));
    hand.drag(socket(3), socket(1), &Fixed(vec![]));
    assert_eq!(hand.board.tool(), Some(LinkKind::Rope));
    // Deleting a part takes its links along.
    hand.board.set_tool(None);
    hand.board.select(Some(Selection::Part(PartId(1))));
    assert_eq!(hand.board.delete(&Free), Some(BoardEvent::Removed));
    assert!(hand.board.machine.links.is_empty());
}

#[test]
fn a_tap_on_a_socket_does_not_reach_the_one_next_to_it() {
    // The two sockets of a switch are closer together than a finger is wide.
    let switch = Placed::new(1, PartKind::Switch, 5.0, 5.0);
    let lamp = Placed::new(2, PartKind::Lamp, 5.9, 5.0);
    for touch in [false, true] {
        let mut hand = Hand::new(vec![switch, lamp]);
        hand.input.is_touch = touch;
        hand.board.set_tool(Some(LinkKind::Wire));
        let events = hand.click(switch.socket_pos(1).unwrap(), &Free);
        assert_eq!(events, [BoardEvent::Selected], "touch: {touch}");
        assert!(hand.board.is_linking() && hand.board.machine.links.is_empty());
        let events = hand.click(lamp.socket_pos(0).unwrap(), &Free);
        assert_eq!(events, [BoardEvent::Linked(LinkKind::Wire)]);
        assert_eq!(hand.board.machine.links[0].a, SocketRef::new(1, 1));
    }
}

#[test]
fn a_carried_elbow_turns_to_fit_between_two_pipes() {
    let pipes = vec![
        Placed::new(1, PartKind::Pipe, 5.0, 4.0).angled(90.0),
        Placed::new(2, PartKind::Pipe, 7.0, 2.0),
    ];
    let mut hand = Hand::new(pipes);
    let mut placed = Vec::new();
    for turn in [false, true] {
        hand.board.arm(Some(PartKind::PipeElbow));
        hand.at(vec2(5.4, 2.4));
        hand.step(&Free);
        if turn {
            // Whoever turns it by hand knows better.
            hand.board.turn(1.0, &Free);
            hand.step(&Free);
        }
        let Some(Drag::Part(drag)) = hand.board.drag else {
            panic!("nothing is carried");
        };
        placed.push((drag.part.angle, drag.fits.is_ok()));
        hand.board.stop();
    }
    assert_eq!(placed[0], (180.0, true), "{placed:?}");
    assert_ne!(placed[1].0, 180.0, "{placed:?}");
}

#[test]
fn moving_a_part_does_not_tear_its_links() {
    let mut hand = Hand::new(vec![
        Placed::new(1, PartKind::Motor, 3.0, 5.0),
        Placed::new(2, PartKind::SmallGear, 6.0, 5.0),
    ]);
    hand.board.machine.links.push(Link {
        kind: LinkKind::Belt,
        a: SocketRef::new(1, 0),
        b: SocketRef::new(2, 0),
        via: Vec::new(),
    });
    let events = hand.drag(vec2(6.0, 5.0), vec2(14.0, 5.0), &Free);
    assert!(events.contains(&BoardEvent::Refused(Refusal::LinkTooLong)));
    assert_eq!(hand.board.machine.parts[1].pos.x, 6.0);
}

#[test]
fn payloads_name_every_item() {
    let links = [LinkKind::Rope, LinkKind::Belt, LinkKind::Wire].map(StockKind::Link);
    for item in PartKind::all().map(StockKind::Part).chain(links) {
        assert_eq!(item_of(payload(item)), Some(item));
    }
    assert_eq!(item_of(999), None);
}

#[test]
fn angles_stay_normal() {
    assert_eq!(normal_angle(195.0), -165.0);
    assert_eq!(normal_angle(-180.0), 180.0);
    assert_eq!(normal_angle(360.0), 0.0);
}

/// On a phone the floor is close to the edge of the screen, and the part hangs
/// above the finger.
#[test]
fn a_finger_puts_parts_on_the_floor_and_does_not_hide_them() {
    let phone = Rect::new(0.0, 0.0, 960.0, 432.0);
    for from_the_bin in [true, false] {
        let mut hand = Hand::new(vec![crate_at(1, 5.0, 5.0)]);
        hand.board.camera.layout(phone, phone);
        hand.input.is_touch = true;
        hand.at(vec2(5.0, 5.0));
        if from_the_bin {
            hand.board.change(|m| m.parts.clear());
            hand.board.arm(Some(PartKind::Crate));
        }
        (hand.input.pressed, hand.input.down) = (true, true);
        hand.step(&Free);
        for _ in 0..40 {
            hand.at(vec2(8.0, 5.0));
            hand.step(&Free);
        }
        let Some(Drag::Part(drag)) = &hand.board.drag else {
            panic!("nothing is carried");
        };
        let finger = hand.board.camera.to_screen(vec2(8.0, 5.0));
        let part = hand.board.camera.to_screen(drag.part.pos);
        assert!(finger.y - part.y > 30.0, "hidden: {part} at {finger}");

        for _ in 0..40 {
            hand.input.pointer = Some(vec2(480.0, phone.bottom() - 12.0));
            hand.step(&Free);
        }
        (hand.input.released, hand.input.down) = (true, false);
        hand.step(&Free);
        let part = &hand.board.machine.parts[0];
        let bottom = edit::bounds(part).0.y;
        assert!(bottom.abs() < GRID, "{bottom} m above the floor");
    }
}

struct Author;

impl Rules for Author {
    fn authoring(&self) -> bool {
        true
    }
}

fn author(parts: Vec<Placed>) -> Hand {
    let mut hand = Hand::new(parts);
    hand.board.multi = true;
    hand
}

#[test]
fn a_frame_selects_parts_that_then_move_together() {
    let mut hand = author(vec![
        crate_at(1, 3.0, 3.0),
        crate_at(2, 5.0, 3.0),
        crate_at(3, 9.0, 3.0),
    ]);
    hand.board.selecting = true;
    hand.drag(vec2(1.5, 5.0), vec2(6.5, 1.0), &Author);
    assert_eq!(hand.board.selected_parts(), [PartId(1), PartId(2)]);
    hand.board.selecting = false;
    hand.drag(vec2(5.0, 3.0), vec2(6.0, 5.0), &Author);
    let at = |board: &Board, id| board.machine.part(PartId(id)).unwrap().pos;
    assert_eq!(at(&hand.board, 1), vec2(4.0, 5.0));
    assert_eq!(at(&hand.board, 2), vec2(6.0, 5.0));
    // Into the third crate: nothing moves, not even the part that could.
    hand.drag(vec2(6.0, 5.0), vec2(9.0, 3.0), &Author);
    assert_eq!(at(&hand.board, 1), vec2(4.0, 5.0));
    assert_eq!(at(&hand.board, 2), vec2(6.0, 5.0));
    // One step of undo for all of them.
    assert!(hand.board.undo());
    assert_eq!(at(&hand.board, 1), vec2(3.0, 3.0));
    assert_eq!(at(&hand.board, 2), vec2(5.0, 3.0));
}

#[test]
fn copies_find_a_free_place_and_keep_inner_links() {
    let rope = |a, b| Link {
        kind: LinkKind::Rope,
        a: SocketRef::new(a, 0),
        b: SocketRef::new(b, 0),
        via: Vec::new(),
    };
    let mut hand = author(vec![
        Placed::new(1, PartKind::Hook, 3.0, 9.0),
        Placed::new(2, PartKind::Bucket, 3.0, 6.0),
        Placed::new(3, PartKind::Hook, 6.0, 9.0),
        Placed::new(4, PartKind::Bucket, 6.0, 6.0),
    ]);
    hand.board.machine.links = vec![rope(1, 2), rope(3, 4)];
    // The bucket on its own takes no rope along.
    hand.board.select_parts(vec![PartId(2)]);
    assert!(hand.board.selected_machine().links.is_empty());
    hand.board.select_parts(vec![PartId(1), PartId(2)]);
    let copied = hand.board.selected_machine();
    assert_eq!((copied.parts.len(), copied.links.len()), (2, 1));
    let ids = hand.board.insert(&copied, None).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(hand.board.machine.links.len(), 3);
    for part in &hand.board.machine.parts {
        assert_eq!(hand.board.check(part), Ok(()), "{part:?}");
    }
    // What was put in is selected, to be moved on.
    let new: Vec<PartId> = ids.iter().map(|(_, new)| *new).collect();
    assert_eq!(hand.board.selected_parts(), new);
}

#[test]
fn there_is_an_end_to_copying() {
    let mut hand = author(vec![crate_at(1, 3.0, 3.0)]);
    for _ in 0..2000 {
        hand.board.select_all();
        let copied = hand.board.selected_machine();
        if hand.board.insert(&copied, None).is_err() {
            assert!(hand.board.machine.parts.len() <= MAX_PARTS);
            return;
        }
    }
    panic!("the room is never full");
}

#[test]
fn a_message_does_not_take_a_part_away() {
    let mut hand = Hand::new(vec![crate_at(1, 5.0, 5.0)]);
    // The place of the message in the machine.
    let top = hand.board.camera.to_world(vec2(640.0, 36.0));
    hand.ui
        .toast(pf_ui::ToastKind::Warning, "Something is in the way.");
    for _ in 0..30 {
        hand.input.dt = 1.0 / 60.0;
        hand.step(&Fixed(vec![]));
    }
    hand.at(top);
    hand.step(&Fixed(vec![]));
    hand.step(&Fixed(vec![]));
    assert!(hand.ui.pointer_over_ui(), "the message is somewhere else");
    let events = hand.drag(vec2(5.0, 5.0), top, &Fixed(vec![]));
    assert!(!events.contains(&BoardEvent::Removed), "{events:?}");
    assert_eq!(hand.board.machine.parts.len(), 1);
    assert!((hand.board.machine.parts[0].pos.x - top.x).abs() < 0.5);
}

#[test]
fn a_held_button_turns_by_eighths_and_does_not_run_away() {
    for touch in [false, true] {
        let mut plank = Placed::new(1, PartKind::WoodPlank, 8.0, 5.0);
        plank.angle = 15.0;
        let mut hand = Hand::new(vec![plank]);
        (hand.input.is_touch, hand.input.dt) = (touch, 0.05);
        hand.board.select(Some(Selection::Part(PartId(1))));
        let mut step = |hand: &mut Hand| {
            hand.ui.begin(&hand.input);
            hand.board.overlay(&mut hand.ui, &Free);
            let frame = Frame {
                ui: hand.input.clone(),
                pinch: 1.0,
                ..Frame::default()
            };
            hand.board.update(&hand.ui, &frame, &Free);
            hand.ui.end();
            hand.input.end_frame();
            let mut buttons = hand.board.buttons.iter();
            let left = buttons.find(|(name, _)| *name == "board.rotate_left");
            left.unwrap().1.center()
        };
        let angle = |hand: &Hand| hand.board.machine.parts[0].angle;
        for _ in 0..30 {
            step(&mut hand);
        }
        let button = step(&mut hand);
        hand.input.pointer = Some(button);
        let tap = |hand: &mut Hand, frames: usize, step: &mut dyn FnMut(&mut Hand) -> Vec2| {
            (hand.input.pressed, hand.input.down) = (true, true);
            for _ in 0..frames {
                step(hand);
            }
            (hand.input.released, hand.input.down) = (true, false);
            step(hand)
        };
        // Short taps turn by one step each, without looking for the button.
        for wanted in [30.0, 45.0, 60.0] {
            assert_eq!(tap(&mut hand, 1, &mut step), button);
            assert_eq!(angle(&hand), wanted, "touch: {touch}");
        }
        // Held, it stops at the next eighths of a turn.
        assert_eq!(tap(&mut hand, 9, &mut step), button);
        assert_eq!(angle(&hand), 90.0);
        assert_eq!(tap(&mut hand, 16, &mut step), button);
        assert_eq!(angle(&hand), 180.0);
        // Later they follow the part.
        plank.angle = 90.0;
        hand.board.machine.parts[0] = plank;
        for _ in 0..40 {
            step(&mut hand);
        }
        assert_ne!(step(&mut hand), button);
    }
}

/// Quads that the helpers of a board take with a part selected.
fn helpers(parts: Vec<Placed>, selected: u32) -> usize {
    let mut hand = Hand::new(parts);
    hand.board.select(Some(Selection::Part(PartId(selected))));
    hand.ui.begin(&hand.input);
    hand.board.draw_aim(&mut hand.ui);
    hand.ui.end().quads.len()
}

#[test]
fn aims_are_shown_for_what_can_be_aimed() {
    let light = |mirror: bool| {
        let mut parts = vec![
            Placed::new(1, PartKind::Flashlight, 3.0, 5.0),
            Placed::new(2, PartKind::SolarPanel, 12.0, 1.0),
            Placed::new(3, PartKind::Crate, 14.0, 1.0),
        ];
        if mirror {
            parts.push(Placed::new(4, PartKind::Mirror, 8.0, 5.0));
        }
        parts
    };
    // Without a mirror there is nothing to aim: a flashlight shows its direction.
    assert_eq!(helpers(light(false), 1), 0);
    for part in [1, 2, 4] {
        assert!(helpers(light(true), part) > 0, "{part}");
    }
    assert_eq!(helpers(light(true), 3), 0);

    let iron = |y: f32| {
        vec![
            Placed::new(1, PartKind::Electromagnet, 5.0, 7.0),
            Placed::new(2, PartKind::SteelBall, 5.0, y),
            Placed::new(3, PartKind::TennisBall, 5.0, 3.0),
        ]
    };
    let (near, far) = (helpers(iron(5.5), 1), helpers(iron(1.0), 1));
    assert!(near > far && far > 0);
    assert_eq!(helpers(iron(5.5), 2), near);
    assert_eq!(helpers(iron(5.5), 3), 0);
    let cat = vec![
        Placed::new(1, PartKind::RobotCat, 5.0, 0.5),
        Placed::new(2, PartKind::ToyMouse, 8.0, 0.3),
    ];
    assert_eq!(helpers(cat.clone(), 1), helpers(cat, 2));
}

#[test]
fn aims_follow_what_is_carried() {
    let parts = vec![
        Placed::new(1, PartKind::Flashlight, 3.0, 5.0),
        Placed::new(2, PartKind::Mirror, 8.0, 7.0),
    ];
    let mut hand = Hand::new(parts);
    let legs = |hand: &mut Hand| {
        let machine = hand.board.shown();
        let room = hand.board.room.clone();
        pf_core::sim::aim(&room, &machine).beams.len()
    };
    assert_eq!(legs(&mut hand), 1);
    hand.at(vec2(8.0, 7.0));
    (hand.input.pressed, hand.input.down) = (true, true);
    hand.step(&Free);
    hand.at(vec2(8.0, 5.0));
    hand.step(&Free);
    assert!(hand.board.is_dragging());
    // The mirror in the hand bends the light before it is let go.
    assert_eq!(legs(&mut hand), 2);
}

#[test]
fn buttons_leave_the_handles_free() {
    let post = |y| Placed {
        angle: 90.0,
        ..Placed::new(1, PartKind::WoodPlank, 5.0, y)
    };
    let lift = |y| Placed::new(1, PartKind::Lift, 5.0, y);
    for touch in [false, true] {
        // With the buttons above the part and below it.
        for part in [lift(1.5), post(3.0), lift(7.4), post(7.4)] {
            let mut hand = Hand::new(vec![part]);
            hand.input.is_touch = touch;
            hand.board.select(Some(Selection::Part(PartId(1))));
            hand.step(&Free);
            hand.ui.begin(&hand.input);
            hand.board.overlay(&mut hand.ui, &Free);
            hand.ui.end();
            let handles = hand.board.handles(&Free).unwrap();
            assert!(!hand.board.buttons.is_empty());
            for (name, button) in &hand.board.buttons {
                let free = |at| button.distance(at) > hand.board.handle_radius() + 4.0;
                assert!(handles.iter().all(|h| free(h.1)), "{name} {touch} {part:?}");
            }
        }
    }
}

#[test]
fn nothing_hides_what_a_magnet_reaches() {
    for (y, angle) in [(9.2, 0.0), (9.2, 45.0), (3.0, 180.0), (5.0, 90.0)] {
        let part = Placed::new(1, PartKind::Electromagnet, 9.0, y).angled(angle);
        let mut hand = Hand::new(vec![part]);
        hand.input.is_touch = true;
        hand.board.select(Some(Selection::Part(PartId(1))));
        hand.step(&Free);
        hand.ui.begin(&hand.input);
        hand.board.overlay(&mut hand.ui, &Free);
        hand.ui.end();
        let field = hand.board.magnet_field().unwrap();
        for (name, button) in &hand.board.buttons {
            assert!(!button.intersects(field), "{name} {y} {angle}");
        }
        // Tips are put where less is hidden.
        let far = field.translate(vec2(field.w + 80.0, 0.0));
        assert!(hand.board.hidden_by(field) > 5.0 * hand.board.hidden_by(far));
    }
}
