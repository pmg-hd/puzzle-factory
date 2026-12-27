//! Gains that move without steps.

use super::MUSIC_RATE;

/// Moves in straight lines, for fades between whole signals.
#[derive(Clone, Copy)]
pub struct Ramp {
    pub value: f32,
    pub target: f32,
    step: f32,
}

impl Ramp {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
            step: 0.0,
        }
    }

    pub fn to(&mut self, target: f32, seconds: f32) {
        self.target = target;
        self.step = 1.0 / (seconds * MUSIC_RATE as f32);
    }

    pub fn next(&mut self) -> f32 {
        self.value += (self.target - self.value).clamp(-self.step, self.step);
        self.value
    }
}

/// Approaches its target ever more slowly, for balances nobody should notice.
#[derive(Clone, Copy)]
pub struct Slide {
    pub value: f32,
    pub target: f32,
}

impl Slide {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
        }
    }

    /// Two thirds of the way take `seconds`.
    pub fn advance(&mut self, frames: usize, seconds: f32) -> f32 {
        let part = 1.0 - (-(frames as f32) / (seconds * MUSIC_RATE as f32)).exp();
        self.value += (self.target - self.value) * part;
        self.value
    }
}

/// A fade with equal power: two of them that cross keep the loudness. Its
/// position runs at a steady pace and may turn around anywhere.
#[derive(Clone, Copy)]
pub struct Fade {
    /// From 0, silent, to 1.
    pub position: f32,
}

impl Fade {
    pub fn advance(&mut self, up: bool, frames: usize, seconds: f32) {
        let step = frames as f32 / (seconds * MUSIC_RATE as f32);
        // The way out slows down, so that the end of it is not heard.
        let change = if up {
            step
        } else {
            -step * (0.4 + self.position)
        };
        self.position = (self.position + change).clamp(0.0, 1.0);
    }

    pub fn gain(self) -> f32 {
        equal_power(self.position)
    }
}

/// Gain at a position from 0 to 1 of a fade.
pub fn equal_power(position: f32) -> f32 {
    (position.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin()
}
