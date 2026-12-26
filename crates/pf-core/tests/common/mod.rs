//! Small builders for machines used by the scenario tests.
#![allow(dead_code)]

use glam::Vec2;
use pf_core::sim::GoalProgress;
use pf_core::{
    Goal, Link, LinkKind, LinkView, Machine, PartId, PartKind, PartView, Placed, Sim, SimEvent,
    SocketRef, level::Room,
};

/// Collects parts and links; ids are handed out in order starting with 1.
#[derive(Default)]
pub struct Builder {
    pub machine: Machine,
    pub goals: Vec<Goal>,
    pub room: Room,
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, kind: PartKind, x: f32, y: f32) -> u32 {
        self.place(Placed::new(0, kind, x, y))
    }

    /// Adds a part prepared by the caller, whose id is replaced.
    pub fn place(&mut self, placed: Placed) -> u32 {
        let id = self.machine.next_id();
        self.machine.parts.push(Placed { id, ..placed });
        id.0
    }

    pub fn flipped(&mut self, kind: PartKind, x: f32, y: f32) -> u32 {
        self.place(Placed::new(0, kind, x, y).flipped())
    }

    pub fn angled(&mut self, kind: PartKind, x: f32, y: f32, angle: f32) -> u32 {
        self.place(Placed::new(0, kind, x, y).angled(angle))
    }

    pub fn long(&mut self, kind: PartKind, x: f32, y: f32, length: f32) -> u32 {
        self.place(Placed::new(0, kind, x, y).with_length(length))
    }

    /// Links socket `a.1` of part `a.0` to socket `b.1` of part `b.0` and
    /// returns the index of the link. The link must be a legal one.
    pub fn link(&mut self, kind: LinkKind, a: (u32, u8), b: (u32, u8), via: &[u32]) -> usize {
        let link = Link {
            kind,
            a: SocketRef::new(a.0, a.1),
            b: SocketRef::new(b.0, b.1),
            via: via.iter().map(|id| SocketRef::new(*id, 0)).collect(),
        };
        pf_core::edit::can_link(&self.machine, &link).expect("the test uses a legal link");
        self.machine.links.push(link);
        self.machine.links.len() - 1
    }

    pub fn rope(&mut self, a: u32, b: u32, via: &[u32]) -> usize {
        self.link(LinkKind::Rope, (a, 0), (b, 0), via)
    }

    pub fn belt(&mut self, a: u32, b: u32) -> usize {
        self.link(LinkKind::Belt, (a, 0), (b, 0), &[])
    }

    /// Wire between the first matching sockets.
    pub fn wire(&mut self, from: u32, to: u32) -> usize {
        use pf_core::SocketKind::{PowerIn, PowerOut};
        let socket = |id: u32, kind| {
            let part = self.machine.part(PartId(id)).expect("part exists");
            let sockets = part.kind.def().sockets;
            sockets.iter().position(|s| s.kind == kind).expect("socket") as u8
        };
        let (out, input) = (socket(from, PowerOut), socket(to, PowerIn));
        self.link(LinkKind::Wire, (from, out), (to, input), &[])
    }

    pub fn goal(&mut self, goal: Goal) {
        self.goals.push(goal);
    }

    pub fn activate(&mut self, part: u32) {
        self.goal(Goal::Activate { part: PartId(part) });
    }

    pub fn run(self) -> Run {
        Run {
            sim: Sim::new(&self.room, &self.machine, &self.goals),
            events: Vec::new(),
        }
    }
}

/// A running machine together with everything it reported.
pub struct Run {
    pub sim: Sim,
    pub events: Vec<SimEvent>,
}

impl Run {
    pub fn step(&mut self) {
        self.sim.step();
        self.events.extend(self.sim.drain_events());
    }

    pub fn seconds(&mut self, seconds: f32) -> &mut Self {
        self.each(seconds, |_| {});
        self
    }

    /// Runs for a while and calls `check` after every step.
    pub fn each(&mut self, seconds: f32, mut check: impl FnMut(&Run)) {
        for _ in 0..(seconds * 120.0).round() as u32 {
            self.step();
            check(self);
        }
    }

    pub fn until(&mut self, seconds: f32, mut condition: impl FnMut(&Run) -> bool) -> bool {
        for _ in 0..(seconds * 120.0).round() as u32 {
            self.step();
            if condition(self) {
                return true;
            }
        }
        false
    }

    pub fn find(&self, id: u32) -> Option<PartView> {
        self.sim.parts().find(|p| p.id == PartId(id))
    }

    #[track_caller]
    pub fn part(&self, id: u32) -> PartView {
        self.find(id).expect("the part still exists")
    }

    #[track_caller]
    pub fn pos(&self, id: u32) -> Vec2 {
        self.part(id).pos
    }

    pub fn link(&self, index: usize) -> Option<LinkView> {
        self.sim.links().find(|l| l.0 == index).map(|l| l.1)
    }

    pub fn count(&self, matches: impl Fn(&SimEvent) -> bool) -> usize {
        self.events.iter().filter(|e| matches(e)).count()
    }

    pub fn saw(&self, matches: impl Fn(&SimEvent) -> bool) -> bool {
        self.count(matches) > 0
    }

    pub fn goal(&self, index: usize) -> GoalProgress {
        self.sim.goals()[index]
    }
}

/// Length of a polyline.
pub fn length(points: &[Vec2]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}
