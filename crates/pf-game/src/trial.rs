//! Runs a level in the background to see whether it gets solved.

use pf_core::sim::DT;
use pf_core::{Goal, Machine, Sim, level::Room};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Longest time a machine may take, in seconds of its own time.
pub const LIMIT: f32 = 60.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// After this many seconds.
    Solved(f32),
    /// Which goals were met nevertheless.
    Unsolved(Vec<bool>),
    /// The simulation could not be carried out.
    Failed,
}

/// Lets a machine run until its goals are met. `None` when it was called off.
pub fn simulate(
    room: &Room,
    machine: &Machine,
    goals: &[Goal],
    mut going_on: impl FnMut(f32) -> bool,
) -> Option<Outcome> {
    let mut sim = Sim::new(room, machine, goals);
    let steps = (LIMIT / DT) as u32;
    for step in 0..steps {
        if step % 30 == 0 && !going_on(step as f32 / steps as f32) {
            return None;
        }
        sim.step();
        if sim.solved() {
            return Some(Outcome::Solved(sim.time()));
        }
        // Nobody looks at what happened.
        sim.drain_events().for_each(drop);
    }
    Some(Outcome::Unsolved(
        sim.goals().iter().map(|g| g.met).collect(),
    ))
}

/// A simulation on another thread. Ends early when it is dropped.
pub struct Trial {
    receiver: Receiver<Outcome>,
    cancelled: Arc<AtomicBool>,
    /// In thousandths.
    progress: Arc<AtomicU32>,
    outcome: Option<Outcome>,
}

impl Trial {
    pub fn start(room: Room, machine: Machine, goals: Vec<Goal>) -> Self {
        let (sender, receiver) = channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0));
        let (stop, report) = (cancelled.clone(), progress.clone());
        let run = move || {
            let outcome = simulate(&room, &machine, &goals, |done| {
                report.store((done * 1000.0) as u32, Relaxed);
                !stop.load(Relaxed)
            });
            if let Some(outcome) = outcome {
                // The other end may be gone by now.
                let _ = sender.send(outcome);
            }
        };
        let started = std::thread::Builder::new()
            .name("trial".into())
            .stack_size(8 << 20)
            .spawn(run);
        if let Err(error) = started {
            log::error!("the level cannot be tried: {error}");
        }
        Self {
            receiver,
            cancelled,
            progress,
            outcome: None,
        }
    }

    /// The result, once there is one.
    pub fn outcome(&mut self) -> Option<&Outcome> {
        if self.outcome.is_none() {
            self.outcome = match self.receiver.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Outcome::Failed),
            };
        }
        self.outcome.as_ref()
    }

    pub fn progress(&self) -> f32 {
        self.progress.load(Relaxed) as f32 / 1000.0
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        self.cancelled.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::Campaign;
    use std::time::{Duration, Instant};

    fn wait(trial: &mut Trial) -> Outcome {
        let start = Instant::now();
        loop {
            if let Some(outcome) = trial.outcome() {
                return outcome.clone();
            }
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_level_is_tried_with_and_without_its_solution() {
        let campaign = Campaign::load();
        let level = &campaign.entries[0].level;
        let start = |machine| Trial::start(level.room.clone(), machine, level.goals.clone());
        let mut solved = start(level.solved_machine());
        assert!(matches!(wait(&mut solved), Outcome::Solved(t) if t > 0.0));
        let mut alone = start(level.machine.clone());
        assert_eq!(wait(&mut alone), Outcome::Unsolved(vec![false]));
        assert!(alone.progress() > 0.9);
    }

    #[test]
    fn a_trial_can_be_called_off() {
        let machine = Machine::default();
        assert_eq!(simulate(&Room::default(), &machine, &[], |_| false), None);
    }
}
