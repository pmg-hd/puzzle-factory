//! Tracking of the level's goals.

use super::event::SimEvent;
use super::{DT, Sim};
use crate::level::Goal;
use crate::math::unrotate;
use crate::part::{PartId, PartKind};
use crate::shape;
use std::collections::BTreeMap;

/// How long something must stay in a container.
const SETTLE_TIME: f32 = 0.5;

pub(super) struct GoalState {
    goal: Goal,
    /// Seconds each part has been inside the container without a break.
    inside: BTreeMap<usize, f32>,
}

impl GoalState {
    pub fn new(goal: &Goal) -> Self {
        Self {
            goal: goal.clone(),
            inside: BTreeMap::new(),
        }
    }
}

impl Sim {
    pub(super) fn check_goals(&mut self) {
        let mut goals = std::mem::take(&mut self.goals);
        for (index, state) in goals.iter_mut().enumerate() {
            let (met, count) = self.check_goal(state);
            let progress = &mut self.progress[index];
            progress.count = count;
            if met && !progress.met {
                progress.met = true;
                self.events.push(SimEvent::GoalMet { index });
            }
        }
        self.goals = goals;
        if !self.solved && !self.progress.is_empty() && self.progress.iter().all(|g| g.met) {
            self.solved = true;
            self.events.push(SimEvent::Solved);
        }
    }

    fn check_goal(&self, state: &mut GoalState) -> (bool, u32) {
        let part = |id: PartId| self.part_index(id).map(|i| &self.parts[i]);
        match state.goal {
            Goal::Inside { part, container } => {
                let count = self.settled(state, container, |index| {
                    self.parts[index].placed.id == part
                });
                (count > 0, 0)
            }
            Goal::Collect {
                kind,
                count: wanted,
                container,
            } => {
                let count =
                    self.settled(state, container, |index| self.parts[index].kind() == kind);
                (count >= wanted.max(1), count)
            }
            Goal::Activate { part: id } => (part(id).is_some_and(|p| p.activated), 0),
            Goal::Destroy { part: id } => (part(id).is_some_and(|p| !p.alive), 0),
            Goal::Reach { part: id, min, max } => {
                let there = part(id)
                    .is_some_and(|p| p.alive && p.pos.cmpge(min).all() && p.pos.cmple(max).all());
                (there, 0)
            }
        }
    }

    /// Number of accepted parts that have settled in the container.
    fn settled(
        &self,
        state: &mut GoalState,
        container: PartId,
        accept: impl Fn(usize) -> bool,
    ) -> u32 {
        let Some(container) = self.part_index(container).filter(|i| self.parts[*i].alive) else {
            return 0;
        };
        let [lo, hi] = match self.parts[container].kind() {
            PartKind::Basket => shape::BASKET_INSIDE,
            PartKind::Bucket => shape::BUCKET_INSIDE,
            _ => return 0,
        };
        let (origin, rot) = (self.parts[container].pos, self.parts[container].rot);
        let mut count = 0;
        for (index, part) in self.parts.iter().enumerate() {
            if index == container || !accept(index) {
                continue;
            }
            let local = unrotate(rot, part.pos - origin);
            if part.alive && local.cmpge(lo).all() && local.cmple(hi).all() {
                let time = state.inside.entry(index).or_insert(0.0);
                *time += DT;
                if *time >= SETTLE_TIME {
                    count += 1;
                }
            } else {
                state.inside.remove(&index);
            }
        }
        count
    }
}
