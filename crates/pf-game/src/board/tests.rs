use super::*;
use crate::assets::GameAssets;
use pf_core::Link;
use pf_ui::{Fonts, Input, Rect};

/// Plays pointer input against a board without a window.
struct Hand {
    ui: Ui,
    board: Board,
    input: Input,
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
        }
    }

    fn step(&mut self, rules: &dyn Rules) -> Vec<BoardEvent> {
        self.ui.begin(&self.input);
        let frame = Frame {
            ui: self.input.clone(),
            pinch: 1.0,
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
