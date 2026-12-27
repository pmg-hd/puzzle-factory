//! The board on which machines are built: camera, picking, editing with undo,
//! the link tool and their drawing.
//!
//! It knows nothing about levels. What may be changed and how much is in the
//! parts bin is up to [`Rules`], so the workshop and the level editor share it.

mod aim;
pub mod camera;
mod draw;
pub mod group;
pub mod history;
pub mod links;

use crate::i18n::{self, t, tf};
use crate::input::{Frame, Key};
use camera::BoardCamera;
use glam::{Vec2, vec2};
use history::History;
use links::{Draft, Reached};
use pf_core::edit::{self, GRID, LinkProblem, PlacementProblem};
use pf_core::level::{MAX_LINKS, MAX_PARTS, Room};
use pf_core::{LinkKind, Machine, PartId, PartKind, Placed, SocketRef, StockKind};
use pf_ui::{Rect, Ui};

/// What the user may do with the machine.
pub trait Rules {
    fn part_editable(&self, _id: PartId) -> bool {
        true
    }

    /// `index` is the position in [`Machine::links`].
    fn link_editable(&self, _index: usize) -> bool {
        true
    }

    /// How many more of an item can be added; `None` is any number.
    fn remaining(&self, _machine: &Machine, _item: StockKind) -> Option<u32> {
        None
    }

    /// Whether the machine is made for others: copies of parts can be made,
    /// and parts left for the player to add.
    fn authoring(&self) -> bool {
        false
    }
}

/// Everything is allowed.
pub struct Free;

impl Rules for Free {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Part(PartId),
    /// Position in [`Machine::links`].
    Link(usize),
}

/// Why something did not work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    Placement(PlacementProblem),
    /// A rope, belt or wire does not reach that far.
    LinkTooLong,
    Link(LinkProblem),
    /// The part belongs to the level.
    Locked,
    /// There is no angle at which the part fits.
    NoRoomToTurn,
    CannotTurn,
    CannotFlip,
    NoneLeft,
    /// The machine has as many parts or links as a level can have.
    TooMany,
    /// There is no free place for copies.
    NoRoomForCopy,
}

impl Refusal {
    /// Explanation in the current language.
    pub fn text(self) -> String {
        let key = match self {
            Refusal::Placement(PlacementProblem::OutsideRoom) => "refusal.outside",
            Refusal::Placement(PlacementProblem::Overlaps(_)) => "refusal.overlap",
            Refusal::LinkTooLong => "refusal.link_too_long",
            Refusal::Locked => "refusal.locked",
            Refusal::NoRoomToTurn => "refusal.no_room_to_turn",
            Refusal::CannotTurn => "refusal.cannot_turn",
            Refusal::CannotFlip => "refusal.cannot_flip",
            Refusal::NoneLeft => "refusal.none_left",
            Refusal::TooMany => "refusal.too_many",
            Refusal::NoRoomForCopy => "refusal.no_room_for_copy",
            Refusal::Link(problem) => match problem {
                LinkProblem::Missing => "refusal.link_missing",
                LinkProblem::WrongSocket => "refusal.link_wrong_socket",
                LinkProblem::SamePart => "refusal.link_same_part",
                LinkProblem::Duplicate => "refusal.link_duplicate",
                LinkProblem::SocketInUse => "refusal.link_in_use",
                LinkProblem::TooLong { length, max } => {
                    return tf(
                        "refusal.link_length",
                        &[
                            ("length", &i18n::number(length, 1)),
                            ("max", &i18n::number(max, 0)),
                        ],
                    );
                }
            },
        };
        t(key).to_owned()
    }
}

/// Feedback for sound and messages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoardEvent {
    /// Something was selected.
    Selected,
    /// A part was lifted from the board or the bin.
    Picked,
    Placed(PartKind),
    /// A part was turned, flipped, resized or moved a little.
    Adjusted,
    Removed,
    Linked(LinkKind),
    Refused(Refusal),
    /// The user wants a copy of what is selected. Up to the owner.
    WantsCopy,
    /// The user wants to leave what is selected to the player, or to take it
    /// back. Up to the owner.
    WantsToggle,
}

/// A part on its way.
#[derive(Clone, Copy, Debug)]
struct PartDrag {
    /// Where it would go now.
    part: Placed,
    /// Where it was; `None` for a part from the bin.
    origin: Option<Placed>,
    /// From the pointer to the centre of the part.
    grab: Vec2,
    /// How far the part is held above the finger that would hide it.
    lift: f32,
    /// Whether the user chose the angle, which then stays.
    turned: bool,
    /// Over the interface, where dropping puts it back into the bin.
    away: bool,
    fits: Result<(), Refusal>,
}

#[derive(Clone, Copy, Debug)]
struct HandleDrag {
    part: Placed,
    origin: Placed,
    /// Dragged end in the local frame, -1 or 1.
    side: f32,
    fits: Result<(), Refusal>,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    Part(PartDrag),
    Handle(HandleDrag),
    /// Several parts at once; see [`Board::moving`].
    Group,
    /// Selects what is inside a frame.
    Marquee,
    View,
}

/// A press that may still become a click or a drag. Screen coordinates.
#[derive(Clone, Copy, Debug)]
struct Press {
    start: Vec2,
    last: Vec2,
    target: Option<Selection>,
    /// Adds to what is selected instead of replacing it.
    add: bool,
    /// A rope, belt or wire was started here.
    starts_link: bool,
}

pub struct Board {
    pub machine: Machine,
    pub room: Room,
    pub camera: BoardCamera,
    history: History<Machine>,
    selection: Option<Selection>,
    /// Allows selecting several parts at once.
    pub multi: bool,
    /// Taps and drags select, for touch screens without a shift key.
    pub selecting: bool,
    /// Two or more selected parts; `selection` is empty then.
    group: Vec<PartId>,
    moving: Option<group::GroupDrag>,
    marquee: Option<group::Marquee>,
    /// What is outlined besides the selection.
    pub lit: Vec<Selection>,
    /// Where the buttons next to the selection stay for now.
    held_bar: Option<draw::HeldBar>,
    /// How often they went to where the selection is after that.
    bar_moves: u32,
    /// The buttons of the last frame, for scripts.
    pub buttons: Vec<(&'static str, Rect)>,
    /// Whether the explanation of the selected part is unfolded on a small
    /// screen.
    pub info_open: bool,
    /// Where that explanation is, so that nothing else is put on it.
    pub info_card: Option<Rect>,
    hover: Option<Selection>,
    drag: Option<Drag>,
    press: Option<Press>,
    /// Part chosen in the bin that goes where the user clicks next.
    armed: Option<PartKind>,
    tool: Option<LinkKind>,
    draft: Option<Draft>,
    /// Socket under the pointer while linking, and what it would do.
    aimed: Option<(SocketRef, Result<Reached, LinkProblem>)>,
    pointer: Option<Vec2>,
    touch: bool,
    /// How far parts go to a place where they fit. With `None` they go to the
    /// grid and nowhere else, for whoever wants a gap where they would close it.
    magnet: Option<f32>,
    /// Locked part that was touched, and for how long to show it.
    lock_flash: Option<(PartId, f32)>,
    /// Where light and magnets reach.
    sights: aim::Sights,
    clock: f32,
}

/// Packs a bin item into the payload of a card. See [`pf_ui::PartCard`].
pub fn payload(item: StockKind) -> u64 {
    match item {
        StockKind::Part(kind) => kind as u64,
        StockKind::Link(kind) => 1000 + kind as u64,
    }
}

fn item_of(payload: u64) -> Option<StockKind> {
    match payload {
        1000.. => [LinkKind::Rope, LinkKind::Belt, LinkKind::Wire]
            .into_iter()
            .find(|kind| 1000 + *kind as u64 == payload)
            .map(StockKind::Link),
        _ => PartKind::all()
            .find(|kind| *kind as u64 == payload)
            .map(StockKind::Part),
    }
}

/// Brings an angle into the range -180 to 180, excluding -180.
fn normal_angle(degrees: f32) -> f32 {
    let angle = degrees.rem_euclid(360.0);
    if angle > 180.0 { angle - 360.0 } else { angle }
}

impl Board {
    pub fn new(room: Room, machine: Machine) -> Self {
        Self {
            camera: BoardCamera::new(&room),
            machine,
            room,
            history: History::default(),
            selection: None,
            multi: false,
            selecting: false,
            group: Vec::new(),
            moving: None,
            marquee: None,
            lit: Vec::new(),
            held_bar: None,
            bar_moves: 0,
            buttons: Vec::new(),
            info_open: false,
            info_card: None,
            hover: None,
            drag: None,
            press: None,
            armed: None,
            tool: None,
            draft: None,
            aimed: None,
            pointer: None,
            touch: false,
            magnet: None,
            lock_flash: None,
            sights: aim::Sights::default(),
            clock: 0.0,
        }
    }

    pub fn selection(&self) -> Option<Selection> {
        self.selection
    }

    pub fn select(&mut self, selection: Option<Selection>) {
        self.selection = selection;
        self.group.clear();
    }

    pub fn selected_part(&self) -> Option<&Placed> {
        match self.selection? {
            Selection::Part(id) => self.machine.part(id),
            Selection::Link(_) => None,
        }
    }

    /// How much of the parts something at `rect` would hide, in square pixels.
    /// What is selected, its buttons and the ends of a link that is being drawn
    /// count a lot more.
    pub fn hidden_by(&self, rect: Rect) -> f32 {
        let overlap = |other: Rect| {
            let Rect { w, h, .. } = other.intersect(rect);
            w.max(0.0) * h.max(0.0)
        };
        let parts = self.machine.parts.iter().map(|part| {
            let (lo, hi) = edit::bounds(part);
            let mut wanted = self.selection == Some(Selection::Part(part.id));
            if let Some(tool) = self.tool {
                let mut sockets = part.kind.def().sockets.iter();
                wanted |= sockets.any(|s| links::fits(tool, s.kind));
            }
            let place = self.camera.rect(lo, hi);
            if wanted {
                // The marks on its sockets stand out a little.
                100.0 * overlap(place.expand(8.0))
            } else {
                overlap(place)
            }
        });
        let buttons = self.buttons.iter();
        let buttons = buttons.map(|(_, button)| 100.0 * overlap(button.expand(6.0)));
        let card = self.info_card.map(|card| 100.0 * overlap(card));
        let aims = self.aimed_areas();
        let aims = aims.iter().map(|area| 10.0 * overlap(*area));
        parts.chain(buttons).chain(card).chain(aims).sum()
    }

    /// Kind of the part that is being dragged or about to be placed.
    pub fn carried(&self) -> Option<PartKind> {
        match self.drag {
            Some(Drag::Part(drag)) => Some(drag.part.kind),
            _ => self.armed,
        }
    }

    pub fn is_dragging(&self) -> bool {
        matches!(
            self.drag,
            Some(Drag::Part(_) | Drag::Handle(_) | Drag::Group)
        )
    }

    pub fn tool(&self) -> Option<LinkKind> {
        self.tool
    }

    /// Chooses a kind of link to draw, or none.
    pub fn set_tool(&mut self, tool: Option<LinkKind>) {
        self.stop();
        self.tool = tool;
        if tool.is_some() {
            self.select(None);
        }
    }

    pub fn armed(&self) -> Option<PartKind> {
        self.armed
    }

    /// Chooses a part of the bin to be placed with the next click.
    pub fn arm(&mut self, kind: Option<PartKind>) {
        self.stop();
        self.armed = kind;
        if kind.is_some() {
            self.select(None);
        }
    }

    /// Outlines what the mouse is on, for modes in which things are pointed at.
    pub fn point_at(&mut self, at: Option<Vec2>, wanted: impl Fn(Selection) -> bool) {
        self.hover = at
            .filter(|_| !self.touch)
            .and_then(|at| self.target_at(at))
            .filter(|target| wanted(*target));
    }

    /// Whether a rope, belt or wire has been started.
    pub fn is_linking(&self) -> bool {
        self.draft.is_some()
    }

    /// Ends whatever is going on without changing the machine.
    pub fn stop(&mut self) {
        self.let_go();
        self.drag = None;
        self.press = None;
        self.armed = None;
        self.tool = None;
        self.draft = None;
        self.aimed = None;
    }

    /// Steps back once, for Escape and the back button. `false` when there was
    /// nothing to leave.
    pub fn back(&mut self) -> bool {
        if self.is_dragging() {
            self.let_go();
            self.drag = None;
            self.press = None;
        } else if self.draft.is_some() {
            self.draft = None;
            self.aimed = None;
        } else if self.tool.is_some() || self.armed.is_some() {
            self.stop();
        } else if self.selection.is_some() || !self.group.is_empty() {
            self.select(None);
        } else if self.selecting {
            self.selecting = false;
        } else {
            return false;
        }
        true
    }

    // --- Changing the machine -----------------------------------------------

    /// Applies a change that can be undone.
    pub fn change(&mut self, change: impl FnOnce(&mut Machine)) {
        let before = self.machine.clone();
        change(&mut self.machine);
        if self.machine != before {
            self.history.record(before);
        }
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn undo(&mut self) -> bool {
        self.stop();
        let done = self.history.undo(&mut self.machine);
        self.forget_missing();
        done
    }

    pub fn redo(&mut self) -> bool {
        self.stop();
        let done = self.history.redo(&mut self.machine);
        self.forget_missing();
        done
    }

    fn forget_missing(&mut self) {
        let exists = match self.selection {
            Some(Selection::Part(id)) => self.machine.part(id).is_some(),
            // Positions of links shift.
            Some(Selection::Link(_)) => false,
            None => true,
        };
        if !exists {
            self.selection = None;
        }
        let mut ids = std::mem::take(&mut self.group);
        if !ids.is_empty() {
            ids.retain(|id| self.machine.part(*id).is_some());
            self.select_parts(ids);
        }
    }

    /// Replaces the machine by another version of it, such as an earlier one.
    pub fn set_machine(&mut self, machine: Machine) {
        self.stop();
        self.machine = machine;
        self.forget_missing();
    }

    /// Whether a part, new or already in the machine, can be where it is.
    pub fn check(&self, placed: &Placed) -> Result<(), Refusal> {
        edit::can_place(&self.machine, placed, &self.room).map_err(Refusal::Placement)?;
        self.check_links(placed)
    }

    /// Whether the links of a part reach it where it is.
    fn check_links(&self, placed: &Placed) -> Result<(), Refusal> {
        if !self.machine.links.iter().any(|l| l.touches(placed.id)) {
            return Ok(());
        }
        let mut moved = self.machine.clone();
        if let Some(part) = moved.part_mut(placed.id) {
            *part = *placed;
        }
        links_reach(&moved, &[placed.id])
    }

    /// Whether the machine has room for another part.
    fn has_space(&self) -> bool {
        self.machine.parts.len() < MAX_PARTS
    }

    fn replace(&mut self, placed: Placed) {
        self.change(|machine| match machine.part_mut(placed.id) {
            Some(part) => *part = placed,
            None => machine.parts.push(placed),
        });
    }

    /// The selected part, if it may be changed.
    fn editable(&mut self, rules: &dyn Rules) -> Result<Option<Placed>, Refusal> {
        let Some(part) = self.selected_part().copied() else {
            return Ok(None);
        };
        if rules.part_editable(part.id) {
            Ok(Some(part))
        } else {
            self.lock_flash = Some((part.id, 1.0));
            Err(Refusal::Locked)
        }
    }

    /// Turns the carried or selected part to the next angle where it fits.
    /// `direction` is 1 for counter-clockwise and -1 for clockwise.
    pub fn turn(&mut self, direction: f32, rules: &dyn Rules) -> Option<BoardEvent> {
        self.turn_to(direction, 0.0, rules)
    }

    /// Turns the selected part to the next eighth of a full turn that fits.
    pub fn turn_far(&mut self, direction: f32, rules: &dyn Rules) -> Option<BoardEvent> {
        self.turn_to(direction, 45.0, rules)
    }

    /// Turns to a multiple of `grid` degrees, if that is more than one step.
    fn turn_to(&mut self, direction: f32, grid: f32, rules: &dyn Rules) -> Option<BoardEvent> {
        if let Some(Drag::Part(drag)) = &mut self.drag {
            let step = drag.part.kind.def().rotate_step;
            if step <= 0.0 {
                return Some(BoardEvent::Refused(Refusal::CannotTurn));
            }
            drag.part.angle = normal_angle(drag.part.angle + direction * step);
            drag.turned = true;
            return Some(BoardEvent::Adjusted);
        }
        let part = match self.editable(rules) {
            Ok(part) => part?,
            Err(refusal) => return Some(BoardEvent::Refused(refusal)),
        };
        let step = part.kind.def().rotate_step;
        if step <= 0.0 {
            return Some(BoardEvent::Refused(Refusal::CannotTurn));
        }
        let on_grid = |angle: f32| {
            let off = angle.rem_euclid(grid);
            grid <= step || off.min(grid - off) < 0.01
        };
        let angles = (360.0 / step).round() as i32;
        let angles = (1..angles).map(|n| normal_angle(part.angle + direction * step * n as f32));
        for angle in angles.filter(|angle| on_grid(*angle)) {
            let turned = part.angled(angle);
            // Its lower edge may no longer be on the grid.
            let mut settled = turned;
            settled.pos = edit::snap(&self.machine, &turned);
            for candidate in [turned, settled] {
                if self.check(&candidate).is_ok() {
                    self.replace(candidate);
                    return Some(BoardEvent::Adjusted);
                }
            }
        }
        Some(BoardEvent::Refused(Refusal::NoRoomToTurn))
    }

    pub fn flip(&mut self, rules: &dyn Rules) -> Option<BoardEvent> {
        if let Some(Drag::Part(drag)) = &mut self.drag {
            if !drag.part.kind.def().can_flip {
                return Some(BoardEvent::Refused(Refusal::CannotFlip));
            }
            drag.part.flip = !drag.part.flip;
            return Some(BoardEvent::Adjusted);
        }
        let mut part = match self.editable(rules) {
            Ok(part) => part?,
            Err(refusal) => return Some(BoardEvent::Refused(refusal)),
        };
        if !part.kind.def().can_flip {
            return Some(BoardEvent::Refused(Refusal::CannotFlip));
        }
        part.flip = !part.flip;
        Some(match self.check(&part) {
            Ok(()) => {
                self.replace(part);
                BoardEvent::Adjusted
            }
            Err(refusal) => BoardEvent::Refused(refusal),
        })
    }

    /// Moves the selected part by grid steps.
    pub fn nudge(&mut self, steps: Vec2, rules: &dyn Rules) -> Option<BoardEvent> {
        if !self.group.is_empty() {
            return Some(self.move_group(steps * GRID, rules));
        }
        let mut part = match self.editable(rules) {
            Ok(part) => part?,
            Err(refusal) => return Some(BoardEvent::Refused(refusal)),
        };
        part.pos += steps * GRID;
        Some(match self.check(&part) {
            Ok(()) => {
                self.replace(part);
                BoardEvent::Adjusted
            }
            Err(refusal) => BoardEvent::Refused(refusal),
        })
    }

    /// Changes the length of the selected part by steps of its catalogue entry.
    pub fn stretch(&mut self, steps: f32, rules: &dyn Rules) -> Option<BoardEvent> {
        let mut part = match self.editable(rules) {
            Ok(part) => part?,
            Err(refusal) => return Some(BoardEvent::Refused(refusal)),
        };
        let resize = part.kind.def().resize?;
        let old = part.extent();
        let length = (old + steps * resize.step).clamp(resize.min, resize.max);
        if (length - old).abs() < 1e-3 {
            return None;
        }
        part.length = length;
        if resize.upright {
            // It keeps standing where it stands.
            part.pos += part.to_world(vec2(0.0, 0.5 * (length - old))) - part.pos;
        }
        Some(match self.check(&part) {
            Ok(()) => {
                self.replace(part);
                BoardEvent::Adjusted
            }
            Err(refusal) => BoardEvent::Refused(refusal),
        })
    }

    /// Removes the selected part with its links, or the selected link.
    pub fn delete(&mut self, rules: &dyn Rules) -> Option<BoardEvent> {
        if !self.group.is_empty() {
            return Some(self.delete_group(rules));
        }
        match self.selection? {
            Selection::Part(_) => {
                let part = match self.editable(rules) {
                    Ok(part) => part?,
                    Err(refusal) => return Some(BoardEvent::Refused(refusal)),
                };
                self.change(|machine| {
                    machine.remove_part(part.id);
                });
            }
            Selection::Link(index) => {
                if !rules.link_editable(index) {
                    return Some(BoardEvent::Refused(Refusal::Locked));
                }
                self.change(|machine| {
                    if index < machine.links.len() {
                        machine.links.remove(index);
                    }
                });
            }
        }
        (self.selection, self.drag, self.press) = (None, None, None);
        Some(BoardEvent::Removed)
    }

    // --- Input --------------------------------------------------------------

    /// Keyboard shortcuts. Returns whether the key was used.
    pub fn key(
        &mut self,
        press: &crate::input::KeyPress,
        rules: &dyn Rules,
        events: &mut Vec<BoardEvent>,
    ) -> bool {
        let step = if press.shift { 4.0 } else { 1.0 };
        let event = match press.key {
            Key::Char('z') if press.ctrl => {
                let done = if press.shift {
                    self.redo()
                } else {
                    self.undo()
                };
                done.then_some(BoardEvent::Adjusted)
            }
            Key::Char('y') if press.ctrl => self.redo().then_some(BoardEvent::Adjusted),
            _ if press.ctrl => return false,
            Key::Char('r') => self.turn(if press.shift { 1.0 } else { -1.0 }, rules),
            Key::Char('f') => self.flip(rules),
            Key::Char('+' | '=') => self.stretch(1.0, rules),
            Key::Char('-') => self.stretch(-1.0, rules),
            Key::Delete => self.delete(rules),
            Key::Left => self.nudge(vec2(-step, 0.0), rules),
            Key::Right => self.nudge(vec2(step, 0.0), rules),
            Key::Up => self.nudge(vec2(0.0, step), rules),
            Key::Down => self.nudge(vec2(0.0, -step), rules),
            _ => return false,
        };
        events.extend(event);
        true
    }

    /// Gestures for the view alone, for while the machine runs or something
    /// is to be pointed at. Returns the screen position of a tap.
    pub fn update_view(&mut self, ui: &Ui, frame: &Frame) -> Option<Vec2> {
        self.clock += frame.ui.dt;
        self.touch = frame.ui.is_touch;
        self.move_view(ui, frame);
        let pointer = frame.ui.pointer.map(|p| p / ui.scale());
        let mut tap = None;
        if frame.ui.cancelled || !frame.ui.down {
            let press = self.press.take();
            if frame.ui.released && !frame.ui.cancelled {
                let slop = self.slop();
                tap = press
                    .map(|p| p.start)
                    .filter(|start| pointer.is_none_or(|at| at.distance(*start) <= slop));
            }
        }
        if let Some(at) = pointer {
            if frame.ui.pressed && !frame.ui.cancelled && !ui.wants_pointer() {
                self.press = Some(Press {
                    start: at,
                    last: at,
                    target: None,
                    add: false,
                    starts_link: false,
                });
            } else if let Some(press) = &mut self.press {
                self.camera.pan(at - press.last);
                press.last = at;
            }
        }
        self.camera.update(frame.ui.dt);
        tap
    }

    /// Pointer travel in pixels before a press is a drag.
    fn slop(&self) -> f32 {
        if self.touch { 9.0 } else { 5.0 }
    }

    fn move_view(&mut self, ui: &Ui, frame: &Frame) {
        self.camera.pan(frame.pan / ui.scale());
        self.camera.zoom(frame.pinch, frame.pinch_at / ui.scale());
        if frame.ui.wheel.y != 0.0
            && !ui.wants_wheel()
            && !self.wheel_turns()
            && let Some(at) = frame.ui.pointer
        {
            let factor = 1.15f32.powf(frame.ui.wheel.y.clamp(-5.0, 5.0));
            self.camera.zoom(factor, at / ui.scale());
        }
    }

    /// The wheel turns what the pointer holds or what is selected under it.
    fn wheel_turns(&self) -> bool {
        let part = match &self.drag {
            Some(Drag::Part(drag)) => Some(drag.part.kind),
            _ if self.selection.is_some() && self.hover == self.selection => {
                self.selected_part().map(|p| p.kind)
            }
            _ => None,
        };
        part.is_some_and(|kind| kind.def().rotate_step > 0.0)
    }

    /// Handles the pointer and the wheel. Call it after the widgets of the
    /// frame, or before them: both work.
    pub fn update(&mut self, ui: &Ui, frame: &Frame, rules: &dyn Rules) -> Vec<BoardEvent> {
        let mut events = Vec::new();
        let input = &frame.ui;
        self.clock += input.dt;
        self.touch = input.is_touch;
        self.magnet = match rules.authoring() {
            true => (!frame.shift).then_some(edit::MAGNET_AUTHOR),
            // A finger hides what it does.
            false if input.is_touch => Some(edit::MAGNET_TOUCH),
            false => Some(edit::MAGNET),
        };
        if let Some((_, left)) = &mut self.lock_flash {
            *left -= input.dt;
            if *left <= 0.0 {
                self.lock_flash = None;
            }
        }
        if input.wheel.y != 0.0 && !ui.wants_wheel() && self.wheel_turns() {
            events.extend(self.turn(input.wheel.y.signum(), rules));
        }
        self.move_view(ui, frame);
        self.pointer = input.pointer.map(|p| p / ui.scale());
        if input.cancelled {
            // The second finger of a gesture lifts nothing.
            self.let_go();
            (self.drag, self.press) = (None, None);
        }
        // Messages and tools float above the board without hiding it: only
        // what is around the board takes parts back.
        let over = ui.pointer_over_ui();
        let view = self.camera.view();
        let away = over && !self.pointer.is_some_and(|at| view.contains(at));
        if let Some(out) = ui.drag_out().copied() {
            self.drag_from_bin(&out, away, rules, &mut events);
        } else if let Some(at) = self.pointer {
            let mine = !ui.wants_pointer();
            if input.pressed && !input.cancelled && mine {
                self.press_at(at, frame.shift, rules, &mut events);
            }
            if self.press.is_some() || self.drag.is_some() {
                if input.down || input.released {
                    self.moved_to(at, away, rules, &mut events);
                }
                if input.released {
                    self.released_at(at, rules, &mut events);
                }
            }
            if !input.down {
                self.hover_at(at, over || !mine, rules);
            }
        } else {
            self.hover = None;
            self.aimed = None;
        }
        self.pan_at_edges(input.dt);
        self.camera.update(input.dt);
        // The view may have moved under the pointer, or the part was turned.
        if let (Some(Drag::Part(drag)), Some(at)) = (self.drag, self.pointer) {
            self.carry(drag, at, away, input.dt);
        }
        if let Some(at) = self.pointer {
            self.follow(at, away);
        }
        events
    }

    fn new_part(&self, kind: PartKind) -> PartDrag {
        PartDrag {
            part: Placed {
                id: self.machine.next_id(),
                ..Placed::new(0, kind, 0.0, 0.0)
            },
            origin: None,
            grab: Vec2::ZERO,
            lift: 0.0,
            turned: false,
            away: true,
            fits: Ok(()),
        }
    }

    fn drag_from_bin(
        &mut self,
        out: &pf_ui::DragOut,
        away: bool,
        rules: &dyn Rules,
        events: &mut Vec<BoardEvent>,
    ) {
        let Some(item) = item_of(out.payload) else {
            return;
        };
        if out.started {
            self.stop();
            self.select(None);
            if matches!(item, StockKind::Part(_)) && !self.has_space() {
                events.push(BoardEvent::Refused(Refusal::TooMany));
                return;
            }
            if rules.remaining(&self.machine, item) == Some(0) {
                events.push(BoardEvent::Refused(Refusal::NoneLeft));
                return;
            }
            match item {
                StockKind::Part(kind) => self.drag = Some(Drag::Part(self.new_part(kind))),
                StockKind::Link(kind) => self.tool = Some(kind),
            }
            events.push(BoardEvent::Picked);
        }
        if out.cancelled {
            self.stop();
            return;
        }
        match item {
            StockKind::Part(_) => {
                if out.released {
                    self.drop_part(events);
                }
            }
            StockKind::Link(_) if self.tool.is_some() => {
                self.aim(out.pos);
                if out.released && !away {
                    self.link_pressed(events);
                }
            }
            StockKind::Link(_) => {}
        }
    }

    fn margin(&self) -> f32 {
        (if self.touch { 14.0 } else { 6.0 }) * self.camera.metres_per_pixel()
    }

    /// What is at a screen position.
    pub fn target_at(&self, at: Vec2) -> Option<Selection> {
        let world = self.camera.to_world(at);
        if let Some(id) = edit::part_at(&self.machine, world, self.margin()) {
            return Some(Selection::Part(id));
        }
        self.link_at(world, self.margin() * 1.5)
            .map(Selection::Link)
    }

    fn link_at(&self, world: Vec2, margin: f32) -> Option<usize> {
        let (_, links) = pf_core::sim::rest_views(&self.machine);
        links
            .iter()
            .map(|(index, view)| {
                let distance = view
                    .points
                    .windows(2)
                    .map(|pair| distance_to_segment(world, pair[0], pair[1]))
                    .fold(f32::INFINITY, f32::min);
                (*index, distance)
            })
            .filter(|(_, distance)| *distance <= margin)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }

    fn hover_at(&mut self, at: Vec2, blocked: bool, rules: &dyn Rules) {
        self.hover = None;
        if blocked || self.touch {
            if self.draft.is_none() || !self.touch {
                self.aimed = None;
            }
            if matches!(self.drag, Some(Drag::Part(_))) && blocked {
                self.drag = None;
            }
            return;
        }
        if self.tool.is_some() {
            self.aim(at);
        } else if let Some(kind) = self.armed {
            if !matches!(self.drag, Some(Drag::Part(_))) {
                self.drag = Some(Drag::Part(self.new_part(kind)));
            }
        } else {
            self.hover = self.target_at(at).filter(|target| match target {
                Selection::Part(_) => true,
                Selection::Link(index) => rules.link_editable(*index),
            });
        }
    }

    fn press_at(&mut self, at: Vec2, shift: bool, rules: &dyn Rules, events: &mut Vec<BoardEvent>) {
        let add = self.multi && (shift || self.selecting);
        self.press = Some(Press {
            start: at,
            last: at,
            target: None,
            add,
            starts_link: false,
        });
        if self.tool.is_some() {
            self.aim(at);
            if self.aimed.is_some() && self.draft.is_none() {
                self.link_pressed(events);
                if let Some(press) = &mut self.press {
                    press.starts_link = self.draft.is_some();
                }
            }
            return;
        }
        if let Some(kind) = self.armed {
            if rules.remaining(&self.machine, StockKind::Part(kind)) == Some(0) {
                self.armed = None;
                events.push(BoardEvent::Refused(Refusal::NoneLeft));
            } else if !self.has_space() {
                self.armed = None;
                events.push(BoardEvent::Refused(Refusal::TooMany));
            } else if !matches!(self.drag, Some(Drag::Part(_))) {
                self.drag = Some(Drag::Part(self.new_part(kind)));
            }
            return;
        }
        if let Some(side) = self.handle_at(at, rules)
            && let Some(part) = self.selected_part().copied()
        {
            self.drag = Some(Drag::Handle(HandleDrag {
                part,
                origin: part,
                side,
                fits: Ok(()),
            }));
            events.push(BoardEvent::Picked);
            return;
        }
        self.press = Some(Press {
            start: at,
            last: at,
            target: self.target_at(at),
            add,
            starts_link: false,
        });
    }

    fn moved_to(&mut self, at: Vec2, away: bool, rules: &dyn Rules, events: &mut Vec<BoardEvent>) {
        // A finger that only taps a socket does not reach for the next one.
        let slop = self.slop();
        if self.tool.is_some() && self.press.is_none_or(|p| p.start.distance(at) > slop) {
            self.link_dragged(at, events);
        }
        match self.drag {
            Some(Drag::View) => {
                if let Some(press) = &mut self.press {
                    self.camera.pan(at - press.last);
                    press.last = at;
                }
            }
            Some(Drag::Handle(drag)) => {
                let drag = self.stretched(drag, at);
                self.drag = Some(Drag::Handle(drag));
            }
            Some(Drag::Part(_) | Drag::Group | Drag::Marquee) => {}
            None => {
                let Some(press) = self.press.filter(|p| p.start.distance(at) > slop) else {
                    return;
                };
                if self.tool.is_some() && self.draft.is_some() {
                    return;
                }
                if self.multi && self.drag_several(press, rules, events) {
                    return;
                }
                self.drag = Some(Drag::View);
                let Some(Selection::Part(id)) = press.target else {
                    return;
                };
                let Some(part) = self.machine.part(id).copied() else {
                    return;
                };
                if !rules.part_editable(id) {
                    self.lock_flash = Some((id, 1.0));
                    events.push(BoardEvent::Refused(Refusal::Locked));
                    return;
                }
                self.select(Some(Selection::Part(id)));
                self.drag = Some(Drag::Part(PartDrag {
                    part,
                    origin: Some(part),
                    grab: part.pos - self.camera.to_world(press.start),
                    lift: 0.0,
                    turned: false,
                    away,
                    fits: Ok(()),
                }));
                events.push(BoardEvent::Picked);
            }
        }
    }

    fn released_at(&mut self, at: Vec2, rules: &dyn Rules, events: &mut Vec<BoardEvent>) {
        let press = self.press.take();
        if self.tool.is_some() {
            if matches!(self.drag, Some(Drag::View)) {
                self.drag = None;
                return;
            }
            self.link_released(at, press, events);
            if let Some(kind) = self.tool
                && self.draft.is_none()
                && rules.remaining(&self.machine, StockKind::Link(kind)) == Some(0)
            {
                self.tool = None;
                self.aimed = None;
            }
            return;
        }
        match self.drag.take() {
            Some(Drag::View) => {}
            Some(Drag::Group) => events.push(self.drop_group()),
            Some(Drag::Marquee) => self.marquee = None,
            Some(Drag::Part(drag)) => {
                self.drag = Some(Drag::Part(drag));
                self.drop_part(events);
            }
            Some(Drag::Handle(drag)) => {
                if drag.part == drag.origin {
                    return;
                }
                match drag.fits {
                    Ok(()) => {
                        self.replace(drag.part);
                        events.push(BoardEvent::Adjusted);
                    }
                    Err(refusal) => events.push(BoardEvent::Refused(refusal)),
                }
            }
            None => {
                let target = press.and_then(|p| p.target);
                if press.is_some_and(|p| p.add) {
                    if let Some(Selection::Part(id)) = target {
                        self.toggle_selected(id);
                        events.push(BoardEvent::Selected);
                    }
                    return;
                }
                if target != self.selection && target.is_some() {
                    events.push(BoardEvent::Selected);
                }
                if let Some(Selection::Part(id)) = target
                    && !rules.part_editable(id)
                {
                    self.lock_flash = Some((id, 1.0));
                }
                self.select(target);
            }
        }
    }

    /// Follows the pointer with the carried part and finds where it would go.
    fn carry(&mut self, mut drag: PartDrag, at: Vec2, away: bool, dt: f32) {
        let mpp = self.camera.metres_per_pixel();
        let half = drag.part.size().y * 0.5;
        // From the bin the part hangs above the finger, a part of the board
        // only rises enough to be seen.
        let wanted = match (self.touch, drag.origin) {
            (false, _) => 0.0,
            (true, None) => 40.0 * mpp + half,
            (true, Some(_)) => (56.0 * mpp - half).max(0.0),
        };
        // The floor is close to the edge of a phone, where no finger gets
        // below it: there the part comes down to the finger.
        const EDGE: f32 = 14.0;
        let below = (self.camera.view().bottom() - EDGE - at.y) * mpp;
        let wanted = wanted.min(below.max(0.0) / 1.5);
        drag.lift += (wanted - drag.lift) * (1.0 - (-14.0 * dt).exp());
        drag.away = away;
        let pos = self.camera.to_world(at) + drag.grab + Vec2::Y * drag.lift;
        let held = (!drag.away && drag.fits.is_ok()).then_some(drag.part.pos);
        let (mut part, mut fits) = self.settled(Placed { pos, ..drag.part }, held);
        // Pipes turn to where they join others: a finger that holds one has no
        // way to turn it.
        if matches!(part.kind, PartKind::Pipe | PartKind::PipeElbow) && !drag.turned {
            let joints = |part: &Placed, fits: bool| if fits { self.joints(part) } else { 0 };
            let mut best = joints(&part, fits.is_ok());
            for angle in [0.0, 90.0, 180.0, -90.0] {
                let (turned, turned_fits) =
                    self.settled(Placed { pos, ..drag.part }.angled(angle), held);
                let joined = joints(&turned, turned_fits.is_ok());
                if joined > best {
                    (part, fits, best) = (turned, turned_fits, joined);
                }
            }
        }
        (drag.part, drag.fits) = (part, fits);
        self.drag = Some(Drag::Part(drag));
    }

    /// The part where it goes when it is held at its position, and whether it
    /// fits there. `held` is where it went last.
    fn settled(&self, part: Placed, held: Option<Vec2>) -> (Placed, Result<(), Refusal>) {
        let reachable = |placed: &Placed| self.check_links(placed).is_ok();
        if let Some(reach) = self.magnet
            && let Some(pos) =
                edit::settle(&self.machine, &self.room, &part, held, reach, reachable)
        {
            return (Placed { pos, ..part }, Ok(()));
        }
        let mut part = part;
        part.pos = edit::keep_in_room(&part, &self.room);
        part.pos = edit::snap(&self.machine, &part);
        // Steps of the grid may lead back into a wall.
        let inside = edit::keep_in_room(&part, &self.room);
        if inside.distance(part.pos) < GRID {
            part.pos = inside;
        }
        (part, self.check(&part))
    }

    /// Number of pipes whose openings meet those of a pipe.
    fn joints(&self, part: &Placed) -> usize {
        let others = self.machine.parts.iter().filter(|other| {
            matches!(other.kind, PartKind::Pipe | PartKind::PipeElbow) && other.id != part.id
        });
        let joined = others.filter(|other| {
            let alone = Machine {
                parts: vec![**other],
                links: Vec::new(),
            };
            edit::snap_pipe(&alone, part).is_some_and(|at| at.distance(part.pos) < 0.01)
        });
        joined.count()
    }

    fn drop_part(&mut self, events: &mut Vec<BoardEvent>) {
        let Some(Drag::Part(drag)) = self.drag.take() else {
            return;
        };
        if drag.away {
            if let Some(origin) = drag.origin {
                self.change(|machine| {
                    machine.remove_part(origin.id);
                });
                self.select(None);
                events.push(BoardEvent::Removed);
            }
            return;
        }
        match drag.fits {
            Ok(()) => {
                self.armed = None;
                if drag.origin != Some(drag.part) {
                    self.replace(drag.part);
                }
                self.select(Some(Selection::Part(drag.part.id)));
                events.push(BoardEvent::Placed(drag.part.kind));
            }
            Err(refusal) => events.push(BoardEvent::Refused(refusal)),
        }
    }

    /// Whether `at` is on a handle of the selected part; which end.
    fn handle_at(&self, at: Vec2, rules: &dyn Rules) -> Option<f32> {
        let reach = if self.touch { 26.0 } else { 14.0 };
        self.handles(rules)?
            .into_iter()
            .map(|(side, pos)| (side, pos.distance(at)))
            .filter(|(_, distance)| *distance <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(side, _)| side)
    }

    /// Screen positions of the handles that change the length.
    fn handles(&self, rules: &dyn Rules) -> Option<[(f32, Vec2); 2]> {
        let part = match self.drag {
            Some(Drag::Handle(drag)) => drag.part,
            Some(Drag::Part(_)) => return None,
            _ => *self.selected_part()?,
        };
        let resize = part.kind.def().resize?;
        if !rules.part_editable(part.id) {
            return None;
        }
        // A little outside, so that short parts can still be dragged.
        let gap = 14.0 * self.camera.metres_per_pixel();
        let half = part.extent() * 0.5 + gap;
        Some([-1.0, 1.0].map(|side| {
            let world = part.to_world(resize.along() * side * half);
            (side, self.camera.to_screen(world))
        }))
    }

    fn stretched(&self, mut drag: HandleDrag, at: Vec2) -> HandleDrag {
        let origin = drag.origin;
        let Some(resize) = origin.kind.def().resize else {
            return drag;
        };
        let end = resize.along() * drag.side * origin.extent() * 0.5;
        let fixed = origin.to_world(-end);
        let direction = (origin.to_world(end) - fixed).normalize_or_zero();
        let gap = 14.0 * self.camera.metres_per_pixel();
        let wanted = (self.camera.to_world(at) - fixed).dot(direction) - gap;
        let steps = ((wanted - resize.min) / resize.step).round();
        let length = (resize.min + steps * resize.step).clamp(resize.min, resize.max);
        if (length - origin.extent()).abs() < 1e-3 {
            drag.part = origin;
        } else {
            drag.part.length = length;
            drag.part.pos = fixed + direction * length * 0.5;
        }
        drag.fits = self.check(&drag.part);
        drag
    }

    /// Moves a zoomed view when something is dragged to its edge.
    fn pan_at_edges(&mut self, dt: f32) {
        const EDGE: f32 = 36.0;
        const SPEED: f32 = 700.0;
        let away = matches!(self.drag, Some(Drag::Part(PartDrag { away: true, .. })))
            || self.moving.as_ref().is_some_and(|m| m.away);
        if !self.is_dragging() && self.draft.is_none() || away || self.press.is_none() {
            return;
        }
        let Some(at) = self.pointer else { return };
        let view = self.camera.view();
        let push = |value: f32, lo: f32, hi: f32| {
            ((value - (hi - EDGE)).max(0.0) - ((lo + EDGE) - value).max(0.0)) / EDGE
        };
        let direction = vec2(
            push(at.x, view.x, view.right()),
            -push(at.y, view.y, view.bottom()),
        );
        let direction = direction.clamp(Vec2::NEG_ONE, Vec2::ONE);
        if direction != Vec2::ZERO {
            let step = direction * SPEED * self.camera.metres_per_pixel() * dt;
            self.camera.drift(step);
        }
    }

    // --- Links --------------------------------------------------------------

    /// Finds the socket at a screen position that suits the current tool.
    fn aim(&mut self, at: Vec2) {
        self.aimed = None;
        let Some(kind) = self.tool else { return };
        let reach = (if self.touch { 34.0 } else { 22.0 }) * self.camera.metres_per_pixel();
        let world = self.camera.to_world(at);
        let draft = self.draft.as_ref();
        let fits = |socket: SocketRef, socket_kind| {
            links::fits(kind, socket_kind)
                && draft.is_none_or(|d| d.from != socket && !d.via.contains(&socket))
        };
        let found = edit::socket_at(&self.machine, world, reach, fits).or_else(|| {
            // Pointing at a part means the closest of its sockets, however far
            // away that is.
            let id = edit::part_at(&self.machine, world, self.margin())?;
            if draft.is_some_and(|d| d.from.part == id) {
                return None;
            }
            edit::socket_at(&self.machine, world, f32::INFINITY, |socket, kind| {
                socket.part == id && fits(socket, kind)
            })
        });
        self.aimed = found.map(|socket| {
            let result = match draft {
                Some(draft) => draft.reach(&self.machine, socket),
                None => Draft::start(&self.machine, kind, socket).map(|_| Reached::Through),
            };
            (socket, result)
        });
    }

    /// Starts, continues or completes a link at the aimed socket.
    fn link_pressed(&mut self, events: &mut Vec<BoardEvent>) {
        let (Some(kind), Some((socket, result))) = (self.tool, self.aimed.take()) else {
            return;
        };
        match (result, &mut self.draft) {
            (Err(problem), _) => {
                events.push(BoardEvent::Refused(Refusal::Link(problem)));
            }
            (Ok(_), None) if self.machine.links.len() >= MAX_LINKS => {
                events.push(BoardEvent::Refused(Refusal::TooMany));
            }
            (Ok(_), None) => {
                self.draft = Draft::start(&self.machine, kind, socket).ok();
                events.push(BoardEvent::Selected);
            }
            (Ok(Reached::Through), Some(draft)) => {
                draft.via.push(socket);
                events.push(BoardEvent::Selected);
            }
            (Ok(Reached::End(link)), Some(_)) => {
                self.draft = None;
                self.change(|machine| machine.links.push(link));
                events.push(BoardEvent::Linked(kind));
            }
        }
    }

    fn link_dragged(&mut self, at: Vec2, events: &mut Vec<BoardEvent>) {
        self.aim(at);
        // A rope that is dragged over a pulley runs over it.
        if self.draft.is_some() && matches!(self.aimed, Some((_, Ok(Reached::Through)))) {
            self.link_pressed(events);
        }
    }

    fn link_released(&mut self, at: Vec2, press: Option<Press>, events: &mut Vec<BoardEvent>) {
        let Some(press) = press else { return };
        let moved = press.start.distance(at) > if self.touch { 16.0 } else { 8.0 };
        if press.starts_link && !moved {
            // Only tapped the socket: the next tap continues. Another socket
            // may be just as close to the finger.
            self.aimed = None;
            return;
        }
        self.aim(at);
        if self.draft.is_none() {
            return;
        }
        if self.aimed.is_some() {
            self.link_pressed(events);
        } else if self.draft_anchor().is_some_and(|p| p.distance(at) < 24.0) {
            // Only tapped the socket: the next tap continues.
        } else if !moved || self.draft.as_ref().is_some_and(|d| d.via.is_empty()) {
            self.draft = None;
        }
    }

    /// Screen position where the free end of the draft begins.
    fn draft_anchor(&self) -> Option<Vec2> {
        let draft = self.draft.as_ref()?;
        let last = draft.via.last().copied().unwrap_or(draft.from);
        let world = edit::rest_socket(&self.machine, last)?;
        Some(self.camera.to_screen(world))
    }
}

/// Whether the links of some parts are not too long.
fn links_reach(machine: &Machine, parts: &[PartId]) -> Result<(), Refusal> {
    let mut links = machine
        .links
        .iter()
        .filter(|l| parts.iter().any(|id| l.touches(*id)));
    let reach = links.all(|link| {
        let max = match link.kind {
            LinkKind::Belt => edit::MAX_BELT_LENGTH,
            _ => edit::MAX_LINE_LENGTH,
        };
        edit::link_length(machine, link).is_some_and(|length| length <= max)
    });
    if reach {
        Ok(())
    } else {
        Err(Refusal::LinkTooLong)
    }
}

fn distance_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a + along * t)
}

#[cfg(test)]
mod tests;
