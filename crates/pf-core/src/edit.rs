//! Placement rules shared by the game and the level editor.

use crate::level::{Link, LinkKind, Machine, Placed, Room, SocketRef};
use crate::math::{rotate, unit, unit_deg};
use crate::part::{PartId, PartKind, SocketKind};
use crate::route::{Route, guides};
use crate::shape::{self, Shape, gear_radius};
use glam::Vec2;
use std::fmt;

pub use crate::shape::Piece;

/// Grid that part centres snap to, in metres.
pub const GRID: f32 = 0.25;
/// How far the centre distance of two gears may be off while they still mesh.
pub const MESH_TOLERANCE: f32 = 0.06;
/// Overlaps up to this depth still count as touching.
pub const TOUCH_TOLERANCE: f32 = 0.02;
/// Largest distance between two belted shafts.
pub const MAX_BELT_LENGTH: f32 = 6.0;
/// Longest rope or wire.
pub const MAX_LINE_LENGTH: f32 = 12.0;
/// Belts that fit on one shaft.
pub const MAX_BELTS_PER_SHAFT: usize = 2;

/// Convex pieces of a placed part in world space.
pub fn outline(placed: &Placed) -> Vec<Shape> {
    to_world(
        placed,
        shape::pieces(placed.kind, placed.length)
            .into_iter()
            .map(|p| p.shape),
    )
}

/// Like [`outline`], but also tells what each piece is for.
pub fn pieces(placed: &Placed) -> Vec<Piece> {
    let pieces = shape::pieces(placed.kind, placed.length);
    let roles: Vec<_> = pieces.iter().map(|p| p.role).collect();
    to_world(placed, pieces.into_iter().map(|p| p.shape))
        .into_iter()
        .zip(roles)
        .map(|(shape, role)| Piece { shape, role })
        .collect()
}

fn to_world(placed: &Placed, shapes: impl Iterator<Item = Shape>) -> Vec<Shape> {
    let rot = unit_deg(placed.angle);
    shapes
        .map(|s| {
            s.map(placed.flip, |p| {
                let p = if placed.flip { Vec2::new(-p.x, p.y) } else { p };
                placed.pos + rotate(rot, p)
            })
        })
        .collect()
}

/// Axis-aligned box around a placed part.
pub fn bounds(placed: &Placed) -> (Vec2, Vec2) {
    outline(placed)
        .iter()
        .map(Shape::bounds)
        .fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(lo, hi), (a, b)| {
            (lo.min(a), hi.max(b))
        })
}

/// Whether `point` selects the part, being at most `margin` metres off.
pub fn hit_test(placed: &Placed, point: Vec2, margin: f32) -> bool {
    touch_distance(placed, point) <= margin
}

fn touch_distance(placed: &Placed, point: Vec2) -> f32 {
    distance_to(
        &to_world(
            placed,
            shape::touch_area(placed.kind, placed.length).into_iter(),
        ),
        point,
    )
}

fn distance_to(shapes: &[Shape], point: Vec2) -> f32 {
    shapes
        .iter()
        .map(|s| s.signed_distance(point))
        .fold(f32::INFINITY, f32::min)
}

/// The part that a click at `point` selects. Solid material wins over the
/// inside of containers, then the closest part, then the last one placed.
pub fn part_at(machine: &Machine, point: Vec2, margin: f32) -> Option<PartId> {
    let mut best: Option<((bool, f32), PartId)> = None;
    for placed in &machine.parts {
        let area = touch_distance(placed, point);
        if area <= margin {
            let missed = distance_to(&outline(placed), point) > 0.0;
            let key = (missed, area.max(0.0));
            if best.is_none_or(|(b, _)| key <= b) {
                best = Some((key, placed.id));
            }
        }
    }
    best.map(|(_, id)| id)
}

/// Whether the solid material of two parts overlaps by more than
/// [`TOUCH_TOLERANCE`].
pub fn overlaps(a: &Placed, b: &Placed) -> bool {
    let reach = |p: &Placed| 0.6 + 0.5 * p.size().length();
    if a.pos.distance(b.pos) > reach(a) + reach(b) {
        return false;
    }
    shapes_overlap(&outline(a), &outline(b))
}

fn shapes_overlap(a: &[Shape], b: &[Shape]) -> bool {
    a.iter()
        .any(|s| b.iter().any(|t| s.penetration(t) > TOUCH_TOLERANCE))
}

/// Whether the part is completely inside the playable area.
pub fn fits_room(placed: &Placed, room: &Room) -> bool {
    let (lo, hi) = bounds(placed);
    lo.x >= -TOUCH_TOLERANCE
        && lo.y >= -TOUCH_TOLERANCE
        && hi.x <= room.width + TOUCH_TOLERANCE
        && hi.y <= room.height + TOUCH_TOLERANCE
}

/// Why a part cannot be placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementProblem {
    OutsideRoom,
    /// It overlaps this part.
    Overlaps(PartId),
}

impl fmt::Display for PlacementProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlacementProblem::OutsideRoom => write!(f, "It does not fit in the room"),
            PlacementProblem::Overlaps(_) => write!(f, "There is something in the way"),
        }
    }
}

/// Whether `placed` can be put (or moved, if its id is already in the
/// machine) where it is.
pub fn can_place(machine: &Machine, placed: &Placed, room: &Room) -> Result<(), PlacementProblem> {
    if !fits_room(placed, room) {
        return Err(PlacementProblem::OutsideRoom);
    }
    match machine
        .parts
        .iter()
        .find(|other| other.id != placed.id && overlaps(placed, other))
    {
        Some(other) => Err(PlacementProblem::Overlaps(other.id)),
        None => Ok(()),
    }
}

/// Why two sockets cannot be linked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LinkProblem {
    /// A part or socket does not exist.
    Missing,
    /// The link does not fit the sockets.
    WrongSocket,
    /// Both ends are on the same part.
    SamePart,
    /// The same connection already exists.
    Duplicate,
    /// A socket has no room for another link.
    SocketInUse,
    TooLong {
        length: f32,
        max: f32,
    },
}

impl fmt::Display for LinkProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkProblem::Missing => write!(f, "There is nothing to connect to"),
            LinkProblem::WrongSocket => write!(f, "These do not connect"),
            LinkProblem::SamePart => write!(f, "Connect two different parts"),
            LinkProblem::Duplicate => write!(f, "They are already connected"),
            LinkProblem::SocketInUse => write!(f, "Something is already connected there"),
            LinkProblem::TooLong { length, max } => {
                write!(f, "Too far: {length:.1} m of {max:.0} m")
            }
        }
    }
}

/// Whether `link` could be added to the machine.
pub fn can_link(machine: &Machine, link: &Link) -> Result<(), LinkProblem> {
    check_link(machine, &machine.links, link)
}

/// Checks `link` against the parts of `machine` and the `others` links.
pub(crate) fn check_link(
    machine: &Machine,
    others: &[Link],
    link: &Link,
) -> Result<(), LinkProblem> {
    let kind_of = |s: &SocketRef| {
        let part = machine.part(s.part).ok_or(LinkProblem::Missing)?;
        let socket = part.kind.def().sockets.get(s.socket as usize);
        socket.map(|s| s.kind).ok_or(LinkProblem::Missing)
    };
    let (wants_a, wants_b) = match link.kind {
        LinkKind::Rope => (SocketKind::Rope, SocketKind::Rope),
        LinkKind::Belt => (SocketKind::Shaft, SocketKind::Shaft),
        LinkKind::Wire => (SocketKind::PowerOut, SocketKind::PowerIn),
    };
    if kind_of(&link.a)? != wants_a || kind_of(&link.b)? != wants_b {
        return Err(LinkProblem::WrongSocket);
    }
    for (i, via) in link.via.iter().enumerate() {
        if kind_of(via)? != SocketKind::RopeGuide || link.kind != LinkKind::Rope {
            return Err(LinkProblem::WrongSocket);
        }
        if link.via[..i].contains(via) {
            return Err(LinkProblem::Duplicate);
        }
    }
    if link.a.part == link.b.part {
        return Err(LinkProblem::SamePart);
    }
    let same_kind = || others.iter().filter(|other| other.kind == link.kind);
    if same_kind().any(|o| (o.a, o.b) == (link.a, link.b) || (o.a, o.b) == (link.b, link.a)) {
        return Err(LinkProblem::Duplicate);
    }
    let uses = |s: &SocketRef| {
        same_kind()
            .filter(|o| o.a == *s || o.b == *s || o.via.contains(s))
            .count()
    };
    let full = match link.kind {
        LinkKind::Rope => [link.a, link.b]
            .iter()
            .chain(&link.via)
            .any(|s| uses(s) >= 1),
        LinkKind::Belt => {
            uses(&link.a) >= MAX_BELTS_PER_SHAFT || uses(&link.b) >= MAX_BELTS_PER_SHAFT
        }
        LinkKind::Wire => uses(&link.b) >= 1,
    };
    if full {
        return Err(LinkProblem::SocketInUse);
    }
    let length = link_length(machine, link).ok_or(LinkProblem::Missing)?;
    let max = if link.kind == LinkKind::Belt {
        MAX_BELT_LENGTH
    } else {
        MAX_LINE_LENGTH
    };
    // Written so that a non-finite length is rejected too.
    if length <= max {
        Ok(())
    } else {
        Err(LinkProblem::TooLong { length, max })
    }
}

/// Length of a tight link, along the pulleys for ropes.
pub fn link_length(machine: &Machine, link: &Link) -> Option<f32> {
    let (a, b) = (rest_socket(machine, link.a)?, rest_socket(machine, link.b)?);
    if link.kind != LinkKind::Rope {
        return Some(a.distance(b));
    }
    let centers = link
        .via
        .iter()
        .map(|s| rest_socket(machine, *s))
        .collect::<Option<Vec<Vec2>>>()?;
    Some(Route::new(a, &guides(a, &centers, b), b).length)
}

/// The kind of link that joins two sockets, and whether they must be swapped
/// so that wires run from `PowerOut` to `PowerIn`.
pub fn link_between(a: SocketKind, b: SocketKind) -> Option<(LinkKind, bool)> {
    use SocketKind::*;
    match (a, b) {
        (Rope, Rope | RopeGuide) | (RopeGuide, Rope) => Some((LinkKind::Rope, false)),
        (Shaft, Shaft) => Some((LinkKind::Belt, false)),
        (PowerOut, PowerIn) => Some((LinkKind::Wire, false)),
        (PowerIn, PowerOut) => Some((LinkKind::Wire, true)),
        _ => None,
    }
}

/// World position of a socket before the machine runs. Unlike
/// [`Placed::socket_pos`] this accounts for the tilted plank of the seesaw.
pub fn rest_socket(machine: &Machine, socket: SocketRef) -> Option<Vec2> {
    rest_socket_pos(machine.part(socket.part)?, socket.socket)
}

pub(crate) fn rest_socket_pos(placed: &Placed, socket: u8) -> Option<Vec2> {
    if placed.kind != PartKind::Seesaw {
        return placed.socket_pos(socket);
    }
    let local = placed.kind.def().sockets.get(socket as usize)?.pos;
    let pivot = shape::SEESAW_PIVOT;
    Some(placed.to_world(pivot + rotate(unit(shape::SEESAW_TILT), local - pivot)))
}

/// The closest socket to `point` within `radius` that `accept`s.
pub fn socket_at(
    machine: &Machine,
    point: Vec2,
    radius: f32,
    accept: impl Fn(SocketRef, SocketKind) -> bool,
) -> Option<SocketRef> {
    let mut best: Option<(f32, SocketRef)> = None;
    for placed in &machine.parts {
        for (index, socket) in placed.kind.def().sockets.iter().enumerate() {
            let found = SocketRef {
                part: placed.id,
                socket: index as u8,
            };
            let Some(pos) = rest_socket_pos(placed, found.socket) else {
                continue;
            };
            let distance = pos.distance(point);
            if distance <= radius
                && best.is_none_or(|(d, _)| distance < d)
                && accept(found, socket.kind)
            {
                best = Some((distance, found));
            }
        }
    }
    best.map(|(_, socket)| socket)
}

/// Nearest point of the placement grid.
pub fn snap_to_grid(pos: Vec2) -> Vec2 {
    // Halves round up, so that dragging feels the same in all directions.
    (pos / GRID + 0.5).floor() * GRID
}

/// Centre distance at which two gears mesh, `None` if one is not a gear.
pub fn mesh_distance(a: PartKind, b: PartKind) -> Option<f32> {
    Some(gear_radius(a)? + gear_radius(b)?)
}

/// Whether two placed gears turn each other.
pub fn are_meshed(a: &Placed, b: &Placed) -> bool {
    mesh_distance(a.kind, b.kind)
        .is_some_and(|d| (a.pos.distance(b.pos) - d).abs() <= MESH_TOLERANCE)
}

/// Position for a gear dropped near other gears so that it meshes with the
/// nearest one, or with the two nearest ones if that is possible.
pub fn snap_gear(machine: &Machine, placed: &Placed) -> Option<Vec2> {
    const REACH: f32 = 0.35;
    gear_radius(placed.kind)?;
    let mut near: Vec<(f32, Vec2, f32)> = machine
        .parts
        .iter()
        .filter(|other| other.id != placed.id)
        .filter_map(|other| {
            let mesh = mesh_distance(placed.kind, other.kind)?;
            let off = (placed.pos.distance(other.pos) - mesh).abs();
            (off <= REACH).then_some((off, other.pos, mesh))
        })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let &(_, center, mesh) = near.first()?;
    if let Some(&(_, second, mesh2)) = near.get(1) {
        // Intersection of the two mesh circles that is closer to the drop.
        let delta = second - center;
        let d = delta.length();
        if d > 1e-3 {
            let along = (d * d + mesh * mesh - mesh2 * mesh2) / (2.0 * d);
            let height2 = mesh * mesh - along * along;
            if height2 >= 0.0 {
                let axis = delta / d;
                let base = center + axis * along;
                let side = crate::math::left(axis) * height2.sqrt();
                let best =
                    if (base + side).distance(placed.pos) < (base - side).distance(placed.pos) {
                        base + side
                    } else {
                        base - side
                    };
                if best.distance(placed.pos) <= 2.0 * REACH {
                    return Some(best);
                }
            }
        }
    }
    let dir = (placed.pos - center).normalize_or(Vec2::X);
    Some(center + dir * mesh)
}

/// Openings of pipes and elbows: position and outward direction.
fn openings(placed: &Placed) -> Vec<(Vec2, Vec2)> {
    let half = placed.size() * 0.5;
    let local = match placed.kind {
        PartKind::Pipe => {
            vec![
                (Vec2::new(-half.x, 0.0), Vec2::NEG_X),
                (Vec2::new(half.x, 0.0), Vec2::X),
            ]
        }
        // The centre line of the elbow has a radius of 1 m.
        PartKind::PipeElbow => vec![
            (Vec2::new(-half.x, 1.0 - half.y), Vec2::NEG_X),
            (Vec2::new(1.0 - half.x, -half.y), Vec2::NEG_Y),
        ],
        _ => Vec::new(),
    };
    let rot = unit_deg(placed.angle);
    local
        .into_iter()
        .map(|(p, dir)| (placed.to_world(p), rotate(rot, dir)))
        .collect()
}

/// Position for a pipe dropped near the matching opening of another pipe.
/// The reach is generous: openings that face each other are meant to join.
pub fn snap_pipe(machine: &Machine, placed: &Placed) -> Option<Vec2> {
    const REACH: f32 = 0.45;
    let own = openings(placed);
    let mut best: Option<(f32, Vec2)> = None;
    for other in machine.parts.iter().filter(|other| other.id != placed.id) {
        for (theirs, their_dir) in openings(other) {
            for (ours, our_dir) in &own {
                let offset = theirs - *ours;
                let distance = offset.length();
                if our_dir.dot(their_dir) < -0.999
                    && distance <= REACH
                    && best.is_none_or(|(d, _)| distance < d)
                {
                    best = Some((distance, placed.pos + offset));
                }
            }
        }
    }
    best.map(|(_, pos)| pos)
}

/// Where a dragged part should go: joined to a nearby gear or pipe, else on
/// the grid. Parts whose size is not a multiple of the grid are aligned so
/// that they can rest exactly on the floor and on grid lines.
pub fn snap(machine: &Machine, placed: &Placed) -> Vec2 {
    if let Some(pos) = snap_gear(machine, placed).or_else(|| snap_pipe(machine, placed)) {
        return pos;
    }
    let mut pos = snap_to_grid(placed.pos);
    if placed.kind == PartKind::Mirror {
        // The beam of a flashlight on the grid meets the middle.
        return pos;
    }
    // Put the lower edge, not the centre, on the vertical grid.
    let bottom = placed.pos.y - bounds(placed).0.y;
    if bottom.is_finite() {
        pos.y = snap_to_grid(placed.pos - Vec2::new(0.0, bottom)).y + bottom;
    }
    pos
}

/// How far a part may be from the hand that holds it when it does not fit
/// there, and for a finger, which hides what is below it.
pub const MAGNET: f32 = 0.4;
pub const MAGNET_TOUCH: f32 = 0.5;
/// The same for whoever makes a level: less than a step of the grid, so that a
/// part can hang that much above another one.
pub const MAGNET_AUTHOR: f32 = 0.24;

/// Position of a part that sticks out of the room a little pushed back into
/// it, so that parts can be put against walls and on the floor without aiming.
pub fn keep_in_room(placed: &Placed, room: &Room) -> Vec2 {
    const HELP: f32 = 1.5;
    let (lo, hi) = bounds(placed);
    let size = Vec2::new(room.width, room.height);
    let shift = (-lo).max(Vec2::ZERO) - (hi - size).max(Vec2::ZERO);
    if shift.is_finite() && shift.abs().max_element() <= HELP {
        placed.pos + shift
    } else {
        placed.pos
    }
}

/// Finds the place for a part that is held at `placed.pos`, at most `reach`
/// metres away: joined to a gear or pipe, in line with the end of a plank, or
/// else on the grid. Parts that hover just above a surface are put on it, and
/// narrow gaps between a plank and the wall or plank beside it are closed.
/// `None` if nothing fits nearby, or if `accept` does not like what does.
///
/// `held` is where the part went last. It wins against places that are hardly
/// closer, so that a trembling hand does not make the part jump. Apart from
/// that the result depends on nothing but where the part is held.
pub fn settle(
    machine: &Machine,
    room: &Room,
    placed: &Placed,
    held: Option<Vec2>,
    reach: f32,
    accept: impl Fn(&Placed) -> bool,
) -> Option<Vec2> {
    let wanted = keep_in_room(placed, room);
    if !wanted.is_finite() {
        return None;
    }
    let placed = Placed {
        pos: wanted,
        ..*placed
    };
    let at = |pos| Placed { pos, ..placed };
    let joined = snap_gear(machine, &placed).or_else(|| snap_pipe(machine, &placed));
    if let Some(pos) = joined
        && can_place(machine, &at(pos), room).is_ok()
        && accept(&at(pos))
    {
        return Some(pos);
    }

    let around = Surroundings::new(machine, room, &placed, reach);
    let mut best = Best {
        score: f32::INFINITY,
        pos: None,
    };
    let mut offer = |pos: Vec2, effort: f32| {
        let stays = held.is_some_and(|held| held.distance(pos) < 1e-3);
        let score = effort - if stays { STICKINESS } else { 0.0 };
        if pos.distance(wanted) <= reach && score < best.score && accept(&at(pos)) {
            best = Best {
                score,
                pos: Some(pos),
            };
        }
        best.score
    };
    for pos in around.ends_in_line() {
        offer(pos, pos.distance(wanted) - END_BONUS);
    }
    let first = snap(&Machine::default(), &placed);
    let steps = (reach / GRID).ceil() as i32 + 1;
    let mut grid: Vec<Vec2> = (-steps..=steps)
        .flat_map(|x| (-steps..=steps).map(move |y| first + Vec2::new(x as f32, y as f32) * GRID))
        .map(|pos| {
            // Steps of the grid may lead into a wall of the room.
            let inside = keep_in_room(&at(pos), room);
            if inside.distance(pos) < GRID {
                inside
            } else {
                pos
            }
        })
        .filter(|pos| pos.distance(wanted) <= reach + 0.5 * GRID)
        .collect();
    grid.sort_by(|a, b| a.distance(wanted).total_cmp(&b.distance(wanted)));
    let mut score = f32::INFINITY;
    for pos in grid {
        let distance = pos.distance(wanted);
        if distance - STICKINESS > score {
            break;
        }
        if around.is_free(pos) {
            // The way down to where it rests is no reason to choose another
            // place, unless it is too long.
            let closed = around.close_gaps(pos);
            let near = closed.distance(wanted) <= reach;
            score = offer(if near { closed } else { pos }, distance);
        }
    }
    if best.pos.is_some() {
        return best.pos;
    }
    // Between the lines of the grid there may be a place that fits exactly.
    let mut nearest: Option<(f32, Vec2)> = None;
    for from in [first, wanted] {
        if nearest.is_some() {
            break;
        }
        for direction in [Vec2::Y, Vec2::X, Vec2::NEG_X, Vec2::NEG_Y] {
            let Some(pos) = around.push_out(from, direction, reach + GRID) else {
                continue;
            };
            let distance = pos.distance(wanted);
            if distance <= reach && nearest.is_none_or(|(d, _)| distance < d) && accept(&at(pos)) {
                nearest = Some((distance, pos));
            }
        }
    }
    nearest.map(|(_, pos)| pos)
}

/// How much closer another place has to be than the one where the part is.
const STICKINESS: f32 = 0.04;
/// How much further away the end of a plank may be than the grid.
const END_BONUS: f32 = 0.15;

struct Best {
    score: f32,
    pos: Option<Vec2>,
}

struct Neighbour {
    placed: Placed,
    shapes: Vec<Shape>,
    bounds: (Vec2, Vec2),
}

/// What is close to a part that is being moved.
struct Surroundings<'a> {
    room: &'a Room,
    part: Placed,
    /// The part where it is held.
    shapes: Vec<Shape>,
    bounds: (Vec2, Vec2),
    neighbours: Vec<Neighbour>,
    /// Whether it hangs on a rope.
    hangs: bool,
    /// How far it may be moved.
    reach: f32,
}

impl<'a> Surroundings<'a> {
    fn new(machine: &Machine, room: &'a Room, part: &Placed, reach: f32) -> Self {
        let margin = Vec2::splat(reach + 2.0 * GRID);
        let (lo, hi) = bounds(part);
        let neighbours = machine
            .parts
            .iter()
            .filter(|other| other.id != part.id)
            .filter(|other| {
                let (a, b) = bounds(other);
                a.cmple(hi + margin).all() && b.cmpge(lo - margin).all()
            })
            .map(|other| Neighbour {
                placed: *other,
                shapes: outline(other),
                bounds: bounds(other),
            })
            .collect();
        Self {
            room,
            part: *part,
            shapes: outline(part),
            bounds: (lo, hi),
            neighbours,
            hangs: machine
                .links
                .iter()
                .any(|link| link.kind == LinkKind::Rope && link.touches(part.id)),
            reach,
        }
    }

    /// The first neighbour that is deeper than `tolerance` in the part.
    fn hit(&self, pos: Vec2, tolerance: f32) -> Option<&Neighbour> {
        let offset = pos - self.part.pos;
        let (lo, hi) = (self.bounds.0 + offset, self.bounds.1 + offset);
        let mut close = self
            .neighbours
            .iter()
            .filter(|other| {
                let (a, b) = other.bounds;
                a.cmplt(hi).all() && b.cmpgt(lo).all()
            })
            .peekable();
        close.peek()?;
        let moved: Vec<Shape> = self
            .shapes
            .iter()
            .map(|s| s.map(false, |p| p + offset))
            .collect();
        close.find(|other| {
            let mut theirs = other.shapes.iter();
            theirs.any(|t| moved.iter().any(|s| s.penetration(t) > tolerance))
        })
    }

    fn is_free(&self, pos: Vec2) -> bool {
        fits_room(&Placed { pos, ..self.part }, self.room)
            // A little stricter than `can_place`, which rounds differently.
            && self.hit(pos, TOUCH_TOLERANCE - CONTACT).is_none()
    }

    /// How far the part can slide before it touches something, if that is no
    /// more than `reach`, and what it touches then.
    fn slide(&self, pos: Vec2, direction: Vec2, reach: f32) -> Option<(f32, &Neighbour)> {
        let mut free = 0.0;
        let steps = (reach / PROBE).ceil() as i32;
        for step in 1..=steps {
            let distance = reach * step as f32 / steps as f32;
            if self.hit(pos + direction * distance, CONTACT).is_none() {
                free = distance;
                continue;
            }
            let mut blocked = distance;
            for _ in 0..7 {
                let middle = 0.5 * (free + blocked);
                if self.hit(pos + direction * middle, CONTACT).is_none() {
                    free = middle;
                } else {
                    blocked = middle;
                }
            }
            let hit = self.hit(pos + direction * blocked, CONTACT)?;
            return Some((free, hit));
        }
        None
    }

    /// Height of the part above the closest thing on which it can stand.
    fn height_above_support(&self, pos: Vec2) -> Option<f32> {
        let plank = is_plank(self.part.kind);
        if plank && !is_level(&self.part) || !plank && (!stands(self.part.kind) || self.hangs) {
            return None;
        }
        let floor = bounds(&Placed { pos, ..self.part }).0.y;
        // Things beyond the floor hold nothing.
        if let Some((gap, below)) = self.slide(pos, Vec2::NEG_Y, self.reach.min(floor)) {
            let holds = if plank {
                // Planks a step above each other are stairs.
                is_plank(below.placed.kind) && is_level(&below.placed) && gap < GRID - NARROW
            } else {
                !rolls(below.placed.kind)
            };
            return holds.then_some(gap);
        }
        (!plank && floor <= self.reach).then_some(floor)
    }

    /// How far to move a plank sideways so that it ends at the plank or wall
    /// next to it.
    fn way_to_side(&self, pos: Vec2) -> Option<f32> {
        if !is_plank(self.part.kind) {
            return None;
        }
        let (lo, hi) = bounds(&Placed { pos, ..self.part });
        let ways = [-1.0, 1.0].map(|side| {
            let (gap, beside) = self.slide(pos, Vec2::X * side, GRID - NARROW)?;
            let (a, b) = bounds(&beside.placed);
            let shared = hi.y.min(b.y) - lo.y.max(a.y);
            // They have to face each other, not just touch with a corner.
            let faces = shared > 0.6 * (hi.y - lo.y).min(b.y - a.y);
            (faces && is_plank(beside.placed.kind)).then_some(side * gap)
        });
        let ways = ways.into_iter().flatten();
        ways.min_by(|a, b| a.abs().total_cmp(&b.abs()))
    }

    /// Closes narrow gaps: parts that stand rest on what is just below, and
    /// planks end at the wall or plank beside them.
    fn close_gaps(&self, mut pos: Vec2) -> Vec2 {
        if let Some(height) = self.height_above_support(pos)
            && height > NARROW
        {
            pos.y -= height;
        }
        if let Some(way) = self.way_to_side(pos)
            && way.abs() > NARROW
        {
            pos.x += way;
        }
        pos
    }

    /// Moves a part that overlaps something just as far as necessary.
    fn push_out(&self, from: Vec2, direction: Vec2, reach: f32) -> Option<Vec2> {
        let free = |distance: f32| {
            let pos = from + direction * distance;
            fits_room(&Placed { pos, ..self.part }, self.room) && self.hit(pos, CONTACT).is_none()
        };
        let steps = (reach / PROBE).ceil() as i32;
        let step = |n: i32| reach * n as f32 / steps as f32;
        let first = (0..=steps).find(|n| free(step(*n)))?;
        let (mut blocked, mut clear) = (step((first - 1).max(0)), step(first));
        for _ in 0..7 {
            let middle = 0.5 * (blocked + clear);
            if free(middle) {
                clear = middle;
            } else {
                blocked = middle;
            }
        }
        Some(from + direction * clear)
    }

    /// Places at which an end of the plank continues the upper side of
    /// another plank, whatever their angles are.
    fn ends_in_line(&self) -> Vec<Vec2> {
        let mut found = Vec::new();
        let Some([left, right]) = upper_ends(&self.part) else {
            return found;
        };
        for other in &self.neighbours {
            let Some([their_left, their_right]) = upper_ends(&other.placed) else {
                continue;
            };
            for (ours, theirs, away) in [
                (left, their_right, Vec2::X),
                (right, their_left, Vec2::NEG_X),
            ] {
                let pos = self.part.pos + theirs - ours;
                // Lower corners meet first where the planks form a valley.
                if let Some(pos) = self.push_out(pos, away, 0.5 * GRID) {
                    found.push(pos);
                }
            }
        }
        found
    }
}

/// Steps in which something is moved to find out where it touches. They must not
/// leap over thin parts.
const PROBE: f32 = 0.0625;
/// Gaps that nobody sees.
const NARROW: f32 = 0.03;
/// Depth at which parts touch.
const CONTACT: f32 = 0.001;

/// Straight parts that others lie on and that are put end to end.
fn is_plank(kind: PartKind) -> bool {
    use PartKind::*;
    matches!(kind, WoodPlank | BrickWall | SteelBeam | Conveyor)
}

/// Parts that stand on something instead of being fixed to the wall.
fn stands(kind: PartKind) -> bool {
    use PartKind::*;
    !is_plank(kind)
        && !matches!(
            kind,
            Pipe | PipeElbow
                | Balloon
                | SmallGear
                | LargeGear
                | Windmill
                | Outlet
                | Hook
                | Pulley
                | Scissors
                | Mirror
                | Electromagnet
        )
}

fn rolls(kind: PartKind) -> bool {
    use PartKind::*;
    matches!(
        kind,
        BowlingBall | Basketball | TennisBall | SteelBall | Balloon
    )
}

fn is_level(placed: &Placed) -> bool {
    placed.angle.rem_euclid(90.0) < 0.01
}

/// The left and right end of the upper side of a plank that is not steep.
fn upper_ends(placed: &Placed) -> Option<[Vec2; 2]> {
    if !is_plank(placed.kind) {
        return None;
    }
    let up = rotate(unit_deg(placed.angle), Vec2::Y);
    if up.y.abs() < 0.5 {
        return None;
    }
    let half = placed.size() * 0.5;
    let y = half.y * up.y.signum();
    let mut ends = [-half.x, half.x].map(|x| placed.to_world(Vec2::new(x, y)));
    ends.sort_by(|a, b| a.x.total_cmp(&b.x));
    Some(ends)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(id: u32, kind: PartKind, x: f32, y: f32) -> Placed {
        Placed::new(id, kind, x, y)
    }

    fn machine(parts: Vec<Placed>) -> Machine {
        Machine {
            parts,
            links: Vec::new(),
        }
    }

    fn rope(a: (u32, u8), b: (u32, u8)) -> Link {
        Link {
            kind: LinkKind::Rope,
            a: SocketRef::new(a.0, a.1),
            b: SocketRef::new(b.0, b.1),
            via: Vec::new(),
        }
    }

    #[test]
    fn touching_parts_do_not_overlap() {
        let plank = part(1, PartKind::WoodPlank, 5.0, 2.0);
        let ball = part(2, PartKind::BowlingBall, 5.0, 2.0 + 0.125 + 0.42);
        assert!(!overlaps(&plank, &ball));
        assert!(overlaps(&plank, &part(2, PartKind::BowlingBall, 5.0, 2.4)));
        let (small, large) = (
            part(1, PartKind::SmallGear, 1.0, 1.0),
            part(2, PartKind::LargeGear, 2.35, 1.0),
        );
        assert!(!overlaps(&small, &large) && are_meshed(&small, &large));
    }

    #[test]
    fn real_shapes_are_used() {
        // A ball fits above the low side of a ramp but not of a flipped one.
        let ramp = part(1, PartKind::Ramp, 5.0, 0.5);
        let ball = part(2, PartKind::TennisBall, 4.2, 0.75);
        assert!(!overlaps(&ramp, &ball));
        assert!(overlaps(&ramp.flipped(), &ball));
        // Inside a pipe and a basket.
        let pipe = part(1, PartKind::Pipe, 5.0, 5.0).angled(30.0);
        assert!(!overlaps(&pipe, &part(2, PartKind::BowlingBall, 5.0, 5.0)));
        assert!(hit_test(&pipe, Vec2::new(5.0, 5.0), 0.0));
        let basket = part(1, PartKind::Basket, 5.0, 5.0);
        assert!(!overlaps(
            &basket,
            &part(2, PartKind::BowlingBall, 5.0, 5.0)
        ));
        // A longer plank reaches further.
        let far = part(2, PartKind::Crate, 7.5, 5.0);
        assert!(!overlaps(&part(1, PartKind::WoodPlank, 5.0, 5.0), &far));
        assert!(overlaps(
            &part(1, PartKind::WoodPlank, 5.0, 5.0).with_length(6.0),
            &far
        ));
    }

    #[test]
    fn placement() {
        let room = Room::default();
        let m = machine(vec![part(1, PartKind::Crate, 5.0, 0.4)]);
        assert_eq!(
            can_place(&m, &part(2, PartKind::Crate, 5.8, 0.4), &room),
            Ok(())
        );
        assert_eq!(
            can_place(&m, &part(2, PartKind::Crate, 5.5, 0.4), &room),
            Err(PlacementProblem::Overlaps(PartId(1)))
        );
        // Moving a part does not collide with itself.
        assert_eq!(
            can_place(&m, &part(1, PartKind::Crate, 5.1, 0.4), &room),
            Ok(())
        );
        assert_eq!(
            can_place(&m, &part(2, PartKind::Crate, 0.2, 0.4), &room),
            Err(PlacementProblem::OutsideRoom)
        );
        assert_eq!(
            can_place(&m, &part(2, PartKind::Crate, f32::NAN, 0.4), &room),
            Err(PlacementProblem::OutsideRoom)
        );
    }

    #[test]
    fn picking_prefers_the_ball_in_the_basket() {
        let m = machine(vec![
            part(1, PartKind::TennisBall, 5.0, 5.0),
            part(2, PartKind::Basket, 5.0, 5.0),
        ]);
        assert_eq!(part_at(&m, Vec2::new(5.0, 5.0), 0.1), Some(PartId(1)));
        assert_eq!(part_at(&m, Vec2::new(5.4, 5.2), 0.1), Some(PartId(2)));
        assert_eq!(part_at(&m, Vec2::new(9.0, 5.0), 0.1), None);
    }

    #[test]
    fn linking_rules() {
        let mut m = machine(vec![
            part(1, PartKind::Hook, 2.0, 8.0),
            part(2, PartKind::Weight, 2.0, 5.0),
            part(3, PartKind::Pulley, 4.0, 8.0),
            part(4, PartKind::Outlet, 6.0, 5.0),
            part(5, PartKind::Lamp, 8.0, 5.0),
            part(6, PartKind::Motor, 10.0, 5.0),
            part(7, PartKind::SmallGear, 12.0, 5.0),
            part(8, PartKind::SmallGear, 18.0, 5.0),
            part(9, PartKind::Fan, 19.5, 5.0),
        ]);
        let link = rope((1, 0), (2, 0));
        assert_eq!(can_link(&m, &link), Ok(()));
        let mut around = link.clone();
        around.via = vec![SocketRef::new(3, 0)];
        assert_eq!(can_link(&m, &around), Ok(()));
        around.via.push(SocketRef::new(3, 0));
        assert_eq!(can_link(&m, &around), Err(LinkProblem::Duplicate));
        assert_eq!(
            can_link(&m, &rope((1, 0), (3, 0))),
            Err(LinkProblem::WrongSocket)
        );
        assert_eq!(
            can_link(&m, &rope((1, 0), (99, 0))),
            Err(LinkProblem::Missing)
        );
        assert_eq!(
            can_link(&m, &rope((1, 7), (2, 0))),
            Err(LinkProblem::Missing)
        );
        assert_eq!(
            can_link(&m, &rope((1, 0), (1, 0))),
            Err(LinkProblem::SamePart)
        );
        m.links.push(link.clone());
        assert_eq!(can_link(&m, &link), Err(LinkProblem::Duplicate));

        let wire = |a, b| Link {
            kind: LinkKind::Wire,
            ..rope(a, b)
        };
        assert_eq!(can_link(&m, &wire((4, 0), (5, 0))), Ok(()));
        assert_eq!(
            can_link(&m, &wire((5, 0), (4, 0))),
            Err(LinkProblem::WrongSocket)
        );
        m.links.push(wire((4, 0), (5, 0)));
        assert_eq!(can_link(&m, &wire((4, 0), (6, 1))), Ok(()));
        assert!(matches!(
            can_link(&m, &wire((4, 0), (9, 0))),
            Err(LinkProblem::TooLong { .. })
        ));

        let belt = |a, b| Link {
            kind: LinkKind::Belt,
            ..rope((a, 0), (b, 0))
        };
        assert_eq!(can_link(&m, &belt(6, 7)), Ok(()));
        assert!(matches!(
            can_link(&m, &belt(6, 8)),
            Err(LinkProblem::TooLong { .. })
        ));
    }

    #[test]
    fn shaft_and_input_capacity() {
        let mut m = machine(
            (1..=4)
                .map(|i| part(i, PartKind::SmallGear, i as f32, 5.0))
                .collect(),
        );
        let belt = |a, b| Link {
            kind: LinkKind::Belt,
            ..rope((a, 0), (b, 0))
        };
        m.links = vec![belt(1, 2), belt(1, 3)];
        assert_eq!(can_link(&m, &belt(1, 4)), Err(LinkProblem::SocketInUse));
        assert_eq!(can_link(&m, &belt(2, 1)), Err(LinkProblem::Duplicate));
        assert_eq!(can_link(&m, &belt(2, 4)), Ok(()));
        let mut m = machine(vec![
            part(1, PartKind::Outlet, 1.0, 1.0),
            part(2, PartKind::Outlet, 2.0, 1.0),
            part(3, PartKind::Lamp, 3.0, 1.0),
        ]);
        let wire = |a, b| Link {
            kind: LinkKind::Wire,
            ..rope((a, 0), (b, 0))
        };
        m.links.push(wire(1, 3));
        assert_eq!(can_link(&m, &wire(2, 3)), Err(LinkProblem::SocketInUse));
    }

    #[test]
    fn snapping() {
        assert_eq!(snap_to_grid(Vec2::new(1.13, 0.99)), Vec2::new(1.25, 1.0));
        let m = machine(vec![part(1, PartKind::LargeGear, 5.0, 5.0)]);
        let mut gear = part(2, PartKind::SmallGear, 6.2, 5.3);
        gear.pos = snap(&m, &gear);
        assert!((gear.pos.distance(Vec2::new(5.0, 5.0)) - 1.35).abs() < 1e-4);
        assert!(are_meshed(&gear, &m.parts[0]));
        // Between two gears it meshes with both.
        let m = machine(vec![
            part(1, PartKind::LargeGear, 5.0, 5.0),
            part(2, PartKind::LargeGear, 7.4, 5.0),
        ]);
        let mut gear = part(3, PartKind::SmallGear, 6.2, 5.5);
        gear.pos = snap(&m, &gear);
        assert!(
            m.parts.iter().all(|other| are_meshed(&gear, other)),
            "{:?}",
            gear.pos
        );
        // A crate lands exactly on the floor.
        let krate = part(1, PartKind::Crate, 3.05, 0.45);
        assert!(snap(&machine(vec![]), &krate).distance(Vec2::new(3.0, 0.4)) < 1e-5);
        // Pipes join.
        let m = machine(vec![part(1, PartKind::Pipe, 5.0, 5.0)]);
        let elbow = part(2, PartKind::PipeElbow, 6.9, 4.7);
        assert!(snap(&m, &elbow).distance(Vec2::new(6.8, 4.8)) < 1e-4);
    }

    /// Where a part held at a place goes in an empty room with these parts.
    fn settled(m: &Machine, held: &Placed) -> Option<Vec2> {
        let pos = settle(m, &Room::default(), held, None, MAGNET, |_| true)?;
        assert!(pos.distance(held.pos) <= MAGNET + 1e-3, "{held:?} to {pos}");
        let there = Placed { pos, ..*held };
        assert_eq!(can_place(m, &there, &Room::default()), Ok(()));
        Some(pos)
    }

    #[track_caller]
    fn assert_near(at: Option<Vec2>, x: f32, y: f32) {
        let at = at.expect("there is a place");
        assert!(at.distance(Vec2::new(x, y)) < 5e-3, "{at}");
    }

    #[test]
    fn overlapping_parts_move_aside() {
        let m = machine(vec![part(1, PartKind::Crate, 5.0, 0.4)]);
        // Next to a crate, with no gap although the grid leaves one, and on it.
        let next = settled(&m, &part(2, PartKind::Crate, 5.6, 0.4)).unwrap();
        assert!((5.75..=6.0).contains(&next.x), "{next}");
        assert_near(settled(&m, &part(2, PartKind::Crate, 5.0, 0.95)), 5.0, 1.2);
        // Right into it there is no telling where it should go.
        assert_eq!(settled(&m, &part(2, PartKind::Crate, 5.1, 0.5)), None);
        // Nothing goes where it is not accepted.
        let crate_ = part(2, PartKind::Crate, 9.0, 4.0);
        let nowhere = settle(&m, &Room::default(), &crate_, None, MAGNET, |_| false);
        assert_eq!(nowhere, None);
    }

    #[test]
    fn a_plank_finds_a_gap_that_only_just_fits() {
        // The gap is off the grid.
        let wall = |id, x| part(id, PartKind::BrickWall, x, 5.0).with_length(2.0);
        let m = machine(vec![wall(1, 4.1), wall(2, 9.1)]);
        for (x, y) in [(6.4, 4.95), (6.6, 5.0), (6.8, 5.25), (6.45, 5.0)] {
            let at = settled(&m, &part(3, PartKind::WoodPlank, x, y)).unwrap();
            assert!((at.x - 6.6).abs() < 0.025, "{at}");
        }
    }

    #[test]
    fn parts_rest_on_what_is_below() {
        let m = machine(vec![
            part(1, PartKind::Crate, 5.0, 0.4),
            part(2, PartKind::BowlingBall, 9.0, 5.0),
        ]);
        assert_near(settled(&m, &part(3, PartKind::Candle, 5.0, 1.5)), 5.0, 1.25);
        assert_near(settled(&m, &part(3, PartKind::Candle, 2.0, 0.6)), 2.0, 0.45);
        // Not on balls, and not from far above.
        let above = settled(&m, &part(3, PartKind::Crate, 9.0, 6.0)).unwrap();
        assert!(above.y > 5.85, "{above}");
        let above = settled(&m, &part(3, PartKind::Candle, 5.0, 1.9)).unwrap();
        assert!(above.y > 1.7, "{above}");
        // What hangs on the wall stays there, and so does what has a rope.
        let above = settled(&m, &part(3, PartKind::Hook, 5.0, 1.2)).unwrap();
        assert!(above.y > 1.05, "{above}");
        let mut m = machine(vec![
            part(1, PartKind::Hook, 5.0, 3.0),
            part(2, PartKind::Weight, 5.0, 0.65),
        ]);
        m.links.push(rope((1, 0), (2, 0)));
        assert_near(settled(&m, &m.parts[1]), 5.0, 0.65);
    }

    #[test]
    fn planks_join_end_to_end() {
        for angle in [-30.0, -15.0, 15.0, 30.0] {
            let slope = part(1, PartKind::WoodPlank, 5.0, 5.0).angled(angle);
            let m = machine(vec![slope]);
            let end = slope.to_world(Vec2::new(1.5, 0.125));
            let wanted = end + Vec2::new(1.5, -0.125);
            let held = Placed {
                pos: wanted + Vec2::new(0.1, -0.07),
                ..part(2, PartKind::WoodPlank, 0.0, 0.0)
            };
            let at = settled(&m, &held).unwrap();
            // The upper sides meet, but for the corner where they form a valley.
            assert!((at.y - wanted.y).abs() < 0.01, "{at} for {wanted}");
            assert!((0.0..0.14).contains(&(at.x - wanted.x + 0.01)), "{at}");
        }
    }

    #[test]
    fn a_free_place_on_the_grid_is_kept() {
        let m = machine(vec![part(1, PartKind::BrickWall, 5.0, 5.0)]);
        for (x, y) in [(5.0, 6.0), (8.0, 5.0), (2.0, 7.25), (6.25, 4.0)] {
            let plank = part(2, PartKind::WoodPlank, x, y + 0.125);
            assert_near(settled(&m, &plank), x, y + 0.125);
        }
    }

    #[test]
    fn a_trembling_hand_does_not_move_the_part() {
        let m = machine(vec![part(1, PartKind::Crate, 5.0, 0.4)]);
        let room = Room::default();
        let mut held = None;
        let mut places = Vec::new();
        for i in 0..40 {
            // Halfway between two steps of the grid.
            let x = 8.125 + if i % 2 == 0 { 0.015 } else { -0.015 };
            let ball = part(2, PartKind::TennisBall, x, 3.0);
            held = settle(&m, &room, &ball, held, MAGNET, |_| true);
            places.push(held.unwrap());
        }
        assert!(places.windows(2).all(|p| p[0] == p[1]));
    }

    /// Dragging a part past others neither throws it about nor depends on how
    /// often the pointer is looked at.
    #[test]
    fn dragging_is_steady_at_any_frame_rate() {
        let m = machine(vec![
            part(1, PartKind::Crate, 5.0, 0.4),
            part(2, PartKind::WoodPlank, 8.0, 1.0).angled(-15.0),
            part(3, PartKind::BrickWall, 11.0, 1.0).angled(90.0),
        ]);
        let room = Room::default();
        let path = |t: f32| Vec2::new(2.0 + 11.0 * t, 1.4 + (t * 20.0).sin() * 0.8);
        let mut ends = Vec::new();
        for frames in [30, 60, 144, 1000] {
            let mut held = None;
            for i in 0..=frames {
                let pos = path(i as f32 / frames as f32);
                let candle = Placed {
                    pos,
                    ..part(4, PartKind::Candle, 0.0, 0.0)
                };
                held = settle(&m, &room, &candle, held, MAGNET, |_| true);
                if let Some(at) = held {
                    let kept = keep_in_room(&candle, &room);
                    assert!(at.distance(kept) <= MAGNET + 1e-3, "{pos} to {at}");
                }
            }
            ends.push(held);
        }
        assert!(ends.iter().all(|end| *end == ends[0]), "{ends:?}");
    }

    #[test]
    fn nonsense_does_not_settle() {
        let m = machine(vec![part(1, PartKind::Crate, 5.0, 0.4)]);
        for (x, y) in [(f32::NAN, 1.0), (f32::INFINITY, 1.0), (1e30, -1e30)] {
            let plank = part(2, PartKind::WoodPlank, x, y);
            let at = settle(&m, &Room::default(), &plank, None, MAGNET, |_| true);
            assert_eq!(at, None);
        }
    }
}
