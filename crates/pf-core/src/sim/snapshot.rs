//! Views of the running machine, and of one at rest for the editor.

use super::view::{LinkView, PartView};
use super::{Part, Sim, effects};
use crate::edit::{check_link, rest_socket_pos};
use crate::level::{Link, LinkKind, Machine, Placed};
use crate::part::PartKind;
use crate::route::{Route, guides, sagging};
use crate::shape::{self, BELT_RADIUS};
use glam::Vec2;

/// Extra length of wires, which gives them their sag.
fn wire_slack(length: f32) -> f32 {
    0.02 * length + 0.05
}

fn wire(a: Vec2, b: Vec2) -> Vec<Vec2> {
    sagging(a, b, wire_slack(a.distance(b)), 0.03)
}

fn is_fused(kind: PartKind) -> bool {
    shape::fuse(kind).is_some()
}

impl Part {
    fn view(&self) -> PartView {
        let kind = self.kind();
        let (mut pose, mut burning) = (self.pose, false);
        if is_fused(kind) {
            let burnt = self.fuse.map(|t| t / effects::fuse_time(kind));
            pose = burnt.unwrap_or(-1.0).min(1.0);
            let engine = self
                .thrust
                .is_some_and(|t| t < super::machines::ROCKET_BURN_TIME);
            burning = burnt.is_some_and(|b| b < 1.0) || engine;
        }
        if kind == PartKind::ToyMouse {
            pose = 0.0;
        }
        if kind == PartKind::RobotCat {
            pose = f32::from(self.cat.mood as u8);
        }
        PartView {
            id: self.placed.id,
            kind,
            pos: self.pos,
            angle: self.angle,
            flip: self.flip,
            length: self.placed.extent(),
            spin: self.spin,
            power: self.power,
            pose,
            burning,
        }
    }
}

impl Sim {
    /// All parts that exist right now, in a stable order.
    pub fn parts(&self) -> impl Iterator<Item = PartView> + '_ {
        self.parts.iter().filter(|p| p.alive).map(Part::view)
    }

    /// The links that still exist, with their index in the machine.
    pub fn links(&self) -> impl Iterator<Item = (usize, LinkView)> + '_ {
        self.links.iter().enumerate().filter_map(|(index, link)| {
            let link = link.as_ref().filter(|l| l.alive)?;
            let [a, b] = link.ends.map(|i| &self.parts[i]);
            let view = match link.link.kind {
                LinkKind::Belt => {
                    belt_view(&a.placed, &b.placed, &link.link, a.spin * BELT_RADIUS)?
                }
                LinkKind::Wire => LinkView {
                    kind: LinkKind::Wire,
                    points: wire(
                        a.placed.socket_pos(link.link.a.socket)?,
                        b.placed.socket_pos(link.link.b.socket)?,
                    ),
                    radii: [0.0; 2],
                    state: f32::from(link.live),
                },
                LinkKind::Rope => {
                    let rope = self.ropes.ropes.iter().position(|r| r.link == index)?;
                    let slack = self.ropes.ropes[rope].slack();
                    LinkView {
                        kind: LinkKind::Rope,
                        points: self.rope_points(rope),
                        radii: [0.0; 2],
                        state: (1.0 - (slack - 0.01).max(0.0) / 0.2).clamp(0.0, 1.0),
                    }
                }
            };
            Some((index, view))
        })
    }
}

fn belt_view(a: &Placed, b: &Placed, link: &Link, state: f32) -> Option<LinkView> {
    Some(LinkView {
        kind: LinkKind::Belt,
        points: vec![a.socket_pos(link.a.socket)?, b.socket_pos(link.b.socket)?],
        radii: [BELT_RADIUS; 2],
        state,
    })
}

/// Views of a machine that is not running, for the editor. Links that do not
/// fit their sockets are left out.
pub fn rest_views(machine: &Machine) -> (Vec<PartView>, Vec<(usize, LinkView)>) {
    let parts = machine
        .parts
        .iter()
        .map(|placed| PartView {
            id: placed.id,
            kind: placed.kind,
            pos: placed.pos,
            angle: placed.angle.to_radians(),
            flip: placed.flip,
            length: placed.extent(),
            spin: 0.0,
            power: 0.0,
            pose: match placed.kind {
                PartKind::Seesaw if placed.flip => -shape::SEESAW_TILT,
                PartKind::Seesaw => shape::SEESAW_TILT,
                kind if is_fused(kind) => -1.0,
                _ => 0.0,
            },
            burning: false,
        })
        .collect();
    let links = machine
        .links
        .iter()
        .enumerate()
        .filter_map(|(index, link)| Some((index, rest_link(machine, link)?)))
        .collect();
    (parts, links)
}

/// View of a link that is being edited, whether or not it is part of the
/// machine yet. `None` if it does not fit the sockets.
pub fn rest_link(machine: &Machine, link: &Link) -> Option<LinkView> {
    use crate::edit::LinkProblem::{Missing, WrongSocket};
    if matches!(check_link(machine, &[], link), Err(Missing | WrongSocket)) {
        return None;
    }
    let (a, b) = (machine.part(link.a.part)?, machine.part(link.b.part)?);
    if link.kind == LinkKind::Belt {
        return belt_view(a, b, link, 0.0);
    }
    let (from, to) = (
        rest_socket_pos(a, link.a.socket)?,
        rest_socket_pos(b, link.b.socket)?,
    );
    if link.kind == LinkKind::Wire {
        let points = wire(from, to);
        return Some(LinkView {
            kind: link.kind,
            points,
            radii: [0.0; 2],
            state: 0.0,
        });
    }
    let centers: Vec<Vec2> = link
        .via
        .iter()
        .filter_map(|s| rest_socket_pos(machine.part(s.part)?, s.socket))
        .collect();
    let route = Route::new(from, &guides(from, &centers, to), to);
    // Hanging a little looks better than a ruler-straight line.
    let slack = 0.004 * route.length;
    Some(LinkView {
        kind: link.kind,
        points: route.polyline(slack, 0.03),
        radii: [0.0; 2],
        state: 1.0,
    })
}
