//! Several parts at once: selecting, moving, removing and copying them.

use super::{Board, BoardEvent, Drag, Press, Refusal, Rules, Selection, links_reach};
use glam::{Vec2, vec2};
use pf_core::edit::{self, GRID};
use pf_core::level::{MAX_LINKS, MAX_PARTS};
use pf_core::{Link, Machine, PartId, Placed, SocketRef};

/// Parts on their way.
#[derive(Clone, Debug)]
pub(super) struct GroupDrag {
    /// World position of the press.
    from: Vec2,
    pub offset: Vec2,
    /// Over the interface, where dropping removes them.
    pub away: bool,
    pub fits: Result<(), Refusal>,
}

/// A frame that selects what it touches. World coordinates, so that it stays
/// in place when the view moves.
#[derive(Clone, Debug)]
pub(super) struct Marquee {
    pub from: Vec2,
    pub to: Vec2,
    /// What was selected before.
    base: Vec<PartId>,
}

/// How far around the wanted place copies may end up, in metres.
const SEARCH: f32 = 14.0;
const SEARCH_STEP: f32 = 2.0 * GRID;

impl Board {
    /// Selected parts, in no particular order.
    pub fn selected_parts(&self) -> Vec<PartId> {
        match self.selection {
            Some(Selection::Part(id)) => vec![id],
            _ => self.group.clone(),
        }
    }

    pub fn select_parts(&mut self, ids: Vec<PartId>) {
        self.select(None);
        match ids[..] {
            [] => {}
            [id] => self.selection = Some(Selection::Part(id)),
            _ => self.group = ids,
        }
    }

    pub fn select_all(&mut self) {
        self.stop();
        self.select_parts(self.machine.parts.iter().map(|p| p.id).collect());
    }

    pub(super) fn is_in_group(&self, id: PartId) -> bool {
        self.group.contains(&id)
    }

    pub(super) fn toggle_selected(&mut self, id: PartId) {
        let mut ids = self.selected_parts();
        match ids.iter().position(|other| *other == id) {
            Some(index) => {
                ids.remove(index);
            }
            None => ids.push(id),
        }
        self.select_parts(ids);
    }

    /// Ends a drag of several parts or a frame without effect.
    pub(super) fn let_go(&mut self) {
        self.moving = None;
        self.marquee = None;
    }

    /// Decides whether a drag moves the selected parts or draws a frame.
    pub(super) fn drag_several(
        &mut self,
        press: Press,
        rules: &dyn Rules,
        events: &mut Vec<BoardEvent>,
    ) -> bool {
        let from = self.camera.to_world(press.start);
        let on_part = match press.target {
            Some(Selection::Part(id)) => Some(id),
            _ => None,
        };
        if on_part.is_some_and(|id| self.is_in_group(id)) {
            if !self.group.iter().all(|id| rules.part_editable(*id)) {
                self.drag = Some(Drag::View);
                events.push(BoardEvent::Refused(Refusal::Locked));
                return true;
            }
            self.moving = Some(GroupDrag {
                from,
                offset: Vec2::ZERO,
                away: false,
                fits: Ok(()),
            });
            self.drag = Some(Drag::Group);
            events.push(BoardEvent::Picked);
            return true;
        }
        let selected = on_part.is_some_and(|id| self.selection == Some(Selection::Part(id)));
        let frame = (press.add && !selected) || (on_part.is_none() && !self.touch);
        if frame {
            let base = if press.add {
                self.selected_parts()
            } else {
                Vec::new()
            };
            self.marquee = Some(Marquee {
                from,
                to: from,
                base,
            });
            self.drag = Some(Drag::Marquee);
        }
        frame
    }

    /// Lets several parts or the frame follow the pointer.
    pub(super) fn follow(&mut self, at: Vec2, away: bool) {
        let world = self.camera.to_world(at);
        if let Some(moving) = &self.moving {
            let offset = edit::snap_to_grid(world - moving.from);
            let fits = self.check_group(offset);
            self.moving = Some(GroupDrag {
                from: moving.from,
                offset,
                away,
                fits,
            });
        }
        if let Some(mut marquee) = self.marquee.take() {
            marquee.to = world;
            let (lo, hi) = (marquee.from.min(world), marquee.from.max(world));
            let mut ids = marquee.base.clone();
            for part in &self.machine.parts {
                let (a, b) = edit::bounds(part);
                let touched = a.cmple(hi).all() && b.cmpge(lo).all();
                if touched && !ids.contains(&part.id) {
                    ids.push(part.id);
                }
            }
            self.select_parts(ids);
            self.marquee = Some(marquee);
        }
    }

    fn moved_group(&self, offset: Vec2) -> Machine {
        let mut machine = self.machine.clone();
        for part in &mut machine.parts {
            if self.group.contains(&part.id) {
                part.pos += offset;
            }
        }
        machine
    }

    fn check_group(&self, offset: Vec2) -> Result<(), Refusal> {
        let moved = self.moved_group(offset);
        for part in moved.parts.iter().filter(|p| self.is_in_group(p.id)) {
            edit::can_place(&moved, part, &self.room).map_err(Refusal::Placement)?;
        }
        links_reach(&moved, &self.group)
    }

    /// The machine with the parts that are being moved at their new place.
    pub(super) fn with_group_moved(&self) -> Option<Machine> {
        let moving = self.moving.as_ref()?;
        let mut machine = if moving.away {
            self.machine.clone()
        } else {
            self.moved_group(moving.offset)
        };
        if moving.away {
            for id in &self.group {
                machine.remove_part(*id);
            }
        }
        Some(machine)
    }

    pub(super) fn drop_group(&mut self) -> BoardEvent {
        let Some(moving) = self.moving.take() else {
            return BoardEvent::Adjusted;
        };
        if moving.away {
            return self.remove_group();
        }
        match moving.fits {
            Ok(()) => {
                let moved = self.moved_group(moving.offset);
                self.change(|machine| *machine = moved);
                BoardEvent::Adjusted
            }
            Err(refusal) => BoardEvent::Refused(refusal),
        }
    }

    pub(super) fn move_group(&mut self, offset: Vec2, rules: &dyn Rules) -> BoardEvent {
        if !self.group.iter().all(|id| rules.part_editable(*id)) {
            return BoardEvent::Refused(Refusal::Locked);
        }
        match self.check_group(offset) {
            Ok(()) => {
                let moved = self.moved_group(offset);
                self.change(|machine| *machine = moved);
                BoardEvent::Adjusted
            }
            Err(refusal) => BoardEvent::Refused(refusal),
        }
    }

    pub(super) fn delete_group(&mut self, rules: &dyn Rules) -> BoardEvent {
        if !self.group.iter().all(|id| rules.part_editable(*id)) {
            return BoardEvent::Refused(Refusal::Locked);
        }
        self.stop();
        self.remove_group()
    }

    fn remove_group(&mut self) -> BoardEvent {
        let ids = std::mem::take(&mut self.group);
        self.change(|machine| {
            for id in ids {
                machine.remove_part(id);
            }
        });
        BoardEvent::Removed
    }

    /// The selected parts with the links between them, for copying.
    pub fn selected_machine(&self) -> Machine {
        let ids = self.selected_parts();
        let inside = |s: &SocketRef| ids.contains(&s.part);
        let part_of =
            |link: &&Link| inside(&link.a) && inside(&link.b) && link.via.iter().all(inside);
        Machine {
            parts: self
                .machine
                .parts
                .iter()
                .filter(|p| ids.contains(&p.id))
                .copied()
                .collect(),
            links: self.machine.links.iter().filter(part_of).cloned().collect(),
        }
    }

    /// Adds copies of parts and links as close as possible to `wanted`, the
    /// middle of the copies, or beside the originals. Selects them and returns
    /// the old and new ids.
    pub fn insert(
        &mut self,
        copied: &Machine,
        wanted: Option<Vec2>,
    ) -> Result<Vec<(PartId, PartId)>, Refusal> {
        let Some((lo, hi)) = bounds(&copied.parts) else {
            return Ok(Vec::new());
        };
        if self.machine.parts.len() + copied.parts.len() > MAX_PARTS
            || self.machine.links.len() + copied.links.len() > MAX_LINKS
        {
            return Err(Refusal::TooMany);
        }
        let step = wanted.map_or_else(
            || vec2(((hi.x - lo.x) / GRID).ceil() * GRID, 0.0),
            |at| edit::snap_to_grid(at - (lo + hi) * 0.5),
        );
        let size = vec2(self.room.width, self.room.height);
        let rings = (SEARCH / SEARCH_STEP) as i32;
        let mut offsets: Vec<Vec2> = (-rings..=rings)
            .flat_map(|x| (-rings..=rings).map(move |y| vec2(x as f32, y as f32) * SEARCH_STEP))
            .collect();
        offsets.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        let offset = offsets
            .into_iter()
            .map(|offset| step + offset)
            .filter(|offset| (lo + offset).cmpgt(Vec2::splat(-GRID)).all())
            .filter(|offset| (hi + offset).cmplt(size + GRID).all())
            .find(|offset| {
                copied.parts.iter().all(|part| {
                    // The ids of the originals must not hide overlaps.
                    let part = Placed {
                        id: PartId(u32::MAX),
                        pos: part.pos + *offset,
                        ..*part
                    };
                    edit::can_place(&self.machine, &part, &self.room).is_ok()
                })
            })
            .ok_or(Refusal::NoRoomForCopy)?;

        let mut machine = self.machine.clone();
        let mut ids = Vec::new();
        for part in &copied.parts {
            let id = machine.next_id();
            ids.push((part.id, id));
            machine.parts.push(Placed {
                id,
                pos: part.pos + offset,
                ..*part
            });
        }
        let new = |socket: SocketRef| SocketRef {
            part: ids
                .iter()
                .find(|(old, _)| *old == socket.part)
                .map_or(socket.part, |(_, new)| *new),
            ..socket
        };
        for link in &copied.links {
            let link = Link {
                kind: link.kind,
                a: new(link.a),
                b: new(link.b),
                via: link.via.iter().copied().map(new).collect(),
            };
            if edit::can_link(&machine, &link).is_ok() {
                machine.links.push(link);
            }
        }
        self.stop();
        self.change(|now| *now = machine);
        self.select_parts(ids.iter().map(|(_, new)| *new).collect());
        Ok(ids)
    }
}

/// Area covered by some parts.
pub fn bounds(parts: &[Placed]) -> Option<(Vec2, Vec2)> {
    parts
        .iter()
        .map(edit::bounds)
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}
