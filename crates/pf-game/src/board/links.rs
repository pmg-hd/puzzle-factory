//! Drawing ropes, belts and wires from socket to socket.

use pf_core::edit::{self, LinkProblem, MAX_BELTS_PER_SHAFT};
use pf_core::{Link, LinkKind, Machine, SocketKind, SocketRef};

pub fn socket_kind(machine: &Machine, socket: SocketRef) -> Option<SocketKind> {
    let part = machine.part(socket.part)?;
    Some(part.kind.def().sockets.get(socket.socket as usize)?.kind)
}

/// Whether links of `kind` attach to such sockets.
pub fn fits(kind: LinkKind, socket: SocketKind) -> bool {
    use SocketKind::*;
    match kind {
        LinkKind::Rope => matches!(socket, Rope | RopeGuide),
        LinkKind::Belt => socket == Shaft,
        LinkKind::Wire => matches!(socket, PowerOut | PowerIn),
    }
}

/// Whether the socket has room for one more link of `kind`.
pub fn is_free(machine: &Machine, kind: LinkKind, socket: SocketRef) -> bool {
    let used = machine
        .links
        .iter()
        .filter(|l| l.kind == kind && (l.a == socket || l.b == socket || l.via.contains(&socket)))
        .count();
    match kind {
        LinkKind::Rope => used == 0,
        LinkKind::Belt => used < MAX_BELTS_PER_SHAFT,
        LinkKind::Wire => used == 0 || socket_kind(machine, socket) == Some(SocketKind::PowerOut),
    }
}

/// A link that is being drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub kind: LinkKind,
    pub from: SocketRef,
    /// Pulleys that the rope already runs over.
    pub via: Vec<SocketRef>,
}

/// What reaching a socket means for a draft.
#[derive(Clone, Debug, PartialEq)]
pub enum Reached {
    /// The rope runs over this pulley and goes on.
    Through,
    /// The link is complete.
    End(Link),
}

impl Draft {
    /// Starts at a socket.
    pub fn start(machine: &Machine, kind: LinkKind, from: SocketRef) -> Result<Self, LinkProblem> {
        match socket_kind(machine, from) {
            None => Err(LinkProblem::Missing),
            // Ropes begin and end at something that holds them.
            Some(SocketKind::RopeGuide) => Err(LinkProblem::WrongSocket),
            Some(socket) if !fits(kind, socket) => Err(LinkProblem::WrongSocket),
            Some(_) if !is_free(machine, kind, from) => Err(LinkProblem::SocketInUse),
            Some(_) => Ok(Self {
                kind,
                from,
                via: Vec::new(),
            }),
        }
    }

    /// The link from the start to `to`, wires always from supply to consumer.
    pub fn link_to(&self, machine: &Machine, to: SocketRef) -> Link {
        let swapped = self.kind == LinkKind::Wire
            && socket_kind(machine, self.from) == Some(SocketKind::PowerIn);
        let (a, b) = if swapped {
            (to, self.from)
        } else {
            (self.from, to)
        };
        Link {
            kind: self.kind,
            a,
            b,
            via: self.via.clone(),
        }
    }

    /// Whether the draft may go to `to`, and what happens then.
    pub fn reach(&self, machine: &Machine, to: SocketRef) -> Result<Reached, LinkProblem> {
        let socket = socket_kind(machine, to).ok_or(LinkProblem::Missing)?;
        if self.kind == LinkKind::Rope && socket == SocketKind::RopeGuide {
            if self.via.contains(&to) {
                return Err(LinkProblem::Duplicate);
            }
            if !is_free(machine, LinkKind::Rope, to) {
                return Err(LinkProblem::SocketInUse);
            }
            return Ok(Reached::Through);
        }
        let link = self.link_to(machine, to);
        edit::can_link(machine, &link)?;
        Ok(Reached::End(link))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{PartKind, Placed};

    fn machine() -> Machine {
        let part = |id, kind, x, y| Placed::new(id, kind, x, y);
        Machine {
            parts: vec![
                part(1, PartKind::Hook, 2.0, 8.0),
                part(2, PartKind::Pulley, 5.0, 9.0),
                part(3, PartKind::Bucket, 8.0, 5.0),
                part(4, PartKind::Outlet, 1.0, 2.0),
                part(5, PartKind::Motor, 4.0, 2.0),
                part(6, PartKind::SmallGear, 7.0, 2.0),
                part(7, PartKind::Fan, 9.0, 2.0),
            ],
            links: Vec::new(),
        }
    }

    #[test]
    fn a_rope_runs_over_a_pulley() {
        let mut m = machine();
        let mut draft = Draft::start(&m, LinkKind::Rope, SocketRef::new(1, 0)).unwrap();
        let pulley = SocketRef::new(2, 0);
        assert_eq!(draft.reach(&m, pulley), Ok(Reached::Through));
        draft.via.push(pulley);
        assert_eq!(draft.reach(&m, pulley), Err(LinkProblem::Duplicate));
        let Ok(Reached::End(link)) = draft.reach(&m, SocketRef::new(3, 0)) else {
            panic!("the bucket takes a rope");
        };
        assert_eq!(link.via, [pulley]);
        m.links.push(link);
        // Everything is taken now.
        assert!(!is_free(&m, LinkKind::Rope, pulley));
        assert_eq!(
            Draft::start(&m, LinkKind::Rope, SocketRef::new(3, 0)),
            Err(LinkProblem::SocketInUse)
        );
    }

    #[test]
    fn ropes_do_not_begin_at_pulleys_nor_fit_shafts() {
        let m = machine();
        for (part, kind) in [
            (2, LinkKind::Rope),
            (5, LinkKind::Rope),
            (4, LinkKind::Belt),
        ] {
            let started = Draft::start(&m, kind, SocketRef::new(part, 0));
            assert_eq!(started, Err(LinkProblem::WrongSocket));
        }
    }

    #[test]
    fn wires_may_be_drawn_backwards() {
        let mut m = machine();
        let (outlet, motor) = (SocketRef::new(4, 0), SocketRef::new(5, 1));
        let draft = Draft::start(&m, LinkKind::Wire, motor).unwrap();
        let Ok(Reached::End(link)) = draft.reach(&m, outlet) else {
            panic!("the outlet has power");
        };
        assert_eq!((link.a, link.b), (outlet, motor));
        m.links.push(link);
        // An outlet feeds many consumers, a motor has one plug.
        assert!(is_free(&m, LinkKind::Wire, outlet) && !is_free(&m, LinkKind::Wire, motor));
        let fan = Draft::start(&m, LinkKind::Wire, SocketRef::new(7, 0)).unwrap();
        assert_eq!(fan.reach(&m, motor), Err(LinkProblem::WrongSocket));
    }

    #[test]
    fn belts_need_two_shafts_in_reach() {
        let mut m = machine();
        let draft = Draft::start(&m, LinkKind::Belt, SocketRef::new(5, 0)).unwrap();
        let gear = SocketRef::new(6, 0);
        assert!(matches!(draft.reach(&m, gear), Ok(Reached::End(_))));
        assert_eq!(
            draft.reach(&m, SocketRef::new(5, 0)),
            Err(LinkProblem::SamePart)
        );
        m.parts[5].pos.x = 15.0;
        assert!(matches!(
            draft.reach(&m, gear),
            Err(LinkProblem::TooLong { .. })
        ));
    }
}
