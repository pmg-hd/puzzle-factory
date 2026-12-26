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
pub fn snap_pipe(machine: &Machine, placed: &Placed) -> Option<Vec2> {
    const REACH: f32 = 0.3;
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
    // Put the lower edge, not the centre, on the vertical grid.
    let bottom = placed.pos.y - bounds(placed).0.y;
    if bottom.is_finite() {
        pos.y = snap_to_grid(placed.pos - Vec2::new(0.0, bottom)).y + bottom;
    }
    pos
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
}
