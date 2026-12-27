//! Kitchen timers.

use super::event::SimEvent;
use super::{DT, Sim};

/// Seconds that a timer ticks before it gives power, and in total.
pub const TIMER_DELAY: f32 = 4.0;
pub const TIMER_TIME: f32 = 12.0;
/// Share of the dial that is left when a timer starts to give power.
pub const TIMER_POWERS: f32 = 1.0 - TIMER_DELAY / TIMER_TIME;
/// Seconds that the hand needs to swing to the start of the dial.
const WIND_TIME: f32 = 0.25;

impl Sim {
    /// Starts a timer that is at rest.
    pub(super) fn start_timer(&mut self, index: usize) {
        let part = &mut self.parts[index];
        part.timer = TIMER_TIME;
        self.events.push(SimEvent::TimerStarted {
            part: part.placed.id,
            pos: part.pos,
        });
    }

    pub(super) fn run_timer(&mut self, index: usize) {
        let part = &mut self.parts[index];
        let before = part.timer;
        part.timer = (before - DT).max(0.0);
        let gone = TIMER_TIME - part.timer;
        part.pose = (part.timer / TIMER_TIME).min(gone / WIND_TIME);
        let on = part.timer > 0.0 && gone >= TIMER_DELAY;
        part.power = crate::math::approach(part.power, f32::from(on), 8.0 * DT);
        part.activated |= on;
        let (id, pos) = (part.placed.id, part.pos);
        let left = part.timer.ceil();
        if left < before.ceil() {
            self.events.push(SimEvent::TimerTicked {
                part: id,
                pos,
                left: left as u32,
            });
        }
        let part = &mut self.parts[index];
        if part.on != on {
            part.on = on;
            self.events
                .push(SimEvent::PowerChanged { part: id, pos, on });
        }
    }
}
