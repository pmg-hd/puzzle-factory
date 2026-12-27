//! The stems of a theme with their fades.
//!
//! All stems run in step, whether they are heard or not. Which of them are
//! wanted is up to the director; here they come and go with curves of equal
//! power that can turn around at any moment.

use super::MUSIC_RATE;
use super::glide::{Fade, Ramp, Slide};
use super::pack::Cursor;
use super::render::ThemeAudio;
use std::sync::Arc;

/// The trims of the layers move this slowly.
const TRIM_SECS: f32 = 0.9;
/// Frequency above which the building phase is softer, and by how much.
pub const TONE_HERTZ: f32 = 2_200.0;
pub const TONE_DARK: f32 = 0.5;

struct Layer {
    cursor: Cursor,
    wanted: bool,
    /// Frame on the clock of the deck at which it begins to rise.
    enter_at: u64,
    fade: Fade,
    rise_secs: f32,
    fall_secs: f32,
    trim: Slide,
    /// Gain at the end of the last span.
    gain: f32,
}

pub struct Layers {
    audio: Arc<ThemeAudio>,
    layers: Vec<Layer>,
    /// Frame of the loop that comes next.
    position: usize,
    duck: Ramp,
    /// Gain of the high tones, and the low ones of the last frame.
    tone: Slide,
    low: [f32; 2],
}

impl Layers {
    pub fn new(audio: Arc<ThemeAudio>) -> Self {
        let layers = audio
            .stems
            .iter()
            .map(|_| Layer {
                cursor: Cursor::default(),
                wanted: false,
                enter_at: 0,
                fade: Fade { position: 0.0 },
                rise_secs: 1.0,
                fall_secs: 1.0,
                trim: Slide::new(1.0),
                gain: 0.0,
            })
            .collect();
        Self {
            audio,
            layers,
            position: 0,
            duck: Ramp::new(1.0),
            tone: Slide::new(1.0),
            low: [0.0; 2],
        }
    }

    pub fn is_wanted(&self, index: usize) -> bool {
        self.layers[index].wanted
    }

    /// Whether anything of a layer is heard.
    pub fn sounds(&self, index: usize) -> bool {
        self.layers[index].fade.position > 0.0
    }

    /// When the last layers began or are going to begin, but this one.
    pub fn entries(&self, but: usize) -> impl Iterator<Item = u64> {
        let others = self.layers.iter().enumerate();
        others
            .filter(move |(i, layer)| *i != but && layer.wanted)
            .map(|(_, layer)| layer.enter_at)
    }

    /// Lets a layer rise from a frame on, at the pace of a full fade.
    pub fn enter(&mut self, index: usize, at: u64, seconds: f32) {
        let layer = &mut self.layers[index];
        layer.wanted = true;
        layer.enter_at = at;
        layer.rise_secs = seconds;
    }

    pub fn leave(&mut self, index: usize, seconds: f32) {
        let layer = &mut self.layers[index];
        layer.wanted = false;
        layer.fall_secs = seconds;
    }

    /// Sets the level a layer has when it is fully there.
    pub fn trim(&mut self, index: usize, level: f32) {
        let layer = &mut self.layers[index];
        layer.trim.target = level;
        if layer.fade.position <= 0.0 {
            layer.trim.value = level;
        }
    }

    /// Opens or closes the tone, 0 to 1.
    pub fn open(&mut self, amount: f32) {
        self.tone.target = TONE_DARK + (1.0 - TONE_DARK) * amount;
    }

    /// Ends all fades at once. Only while nothing is heard.
    pub fn settle(&mut self) {
        self.tone.value = self.tone.target;
        for layer in &mut self.layers {
            layer.fade.position = f32::from(layer.wanted);
            layer.trim.value = layer.trim.target;
            layer.gain = layer.fade.gain() * layer.trim.value;
        }
    }

    /// Goes back to the first bar.
    pub fn rewind(&mut self) {
        self.position = 0;
    }

    /// Makes room for a cue, for a moment.
    pub fn duck(&mut self, level: f32) {
        self.duck.to(level, 0.03);
    }

    /// Loudness to expect around a beat, as mean weighted power.
    pub fn power(&self, beat: f64) -> f32 {
        let bright = (self.tone.value - TONE_DARK) / (1.0 - TONE_DARK);
        self.layers
            .iter()
            .zip(&self.audio.stems)
            .map(|(layer, stem)| layer.gain.powi(2) * stem.power_at(beat, bright))
            .sum()
    }

    /// Gain of a layer now.
    pub fn gain(&self, index: usize) -> f32 {
        self.layers[index].gain
    }

    /// Overwrites `out`, whose first frame is at `now`.
    pub fn fill(&mut self, out: &mut [f32], now: u64) {
        out.fill(0.0);
        let frames = out.len() / 2;
        for (layer, stem) in self.layers.iter_mut().zip(&self.audio.stems) {
            let up = layer.wanted && layer.enter_at <= now;
            let seconds = if up { layer.rise_secs } else { layer.fall_secs };
            // One that waits for its entry stays where it is.
            if up || !layer.wanted {
                layer.fade.advance(up, frames, seconds);
            }
            layer.trim.advance(frames, TRIM_SECS);
            let from = layer.gain;
            layer.gain = layer.fade.gain() * layer.trim.value;
            if from <= 0.0 && layer.gain <= 0.0 {
                continue;
            }
            let step = (layer.gain - from) / frames as f32;
            let mut position = self.position;
            for (i, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let gain = from + step * i as f32;
                let (left, right) = stem.frame(&mut layer.cursor, position);
                frame[0] += left * gain;
                frame[1] += right * gain;
                position += 1;
                if position == self.audio.frames {
                    position = 0;
                }
            }
        }
        self.position = (self.position + frames) % self.audio.frames.max(1);

        if self.duck.value <= self.duck.target {
            self.duck.to(1.0, 1.4);
        }
        let from = self.tone.value;
        let step = (self.tone.advance(frames, 1.2) - from) / frames as f32;
        let split = tone_split();
        for (i, frame) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let high = from + step * i as f32;
            let duck = self.duck.next();
            for (x, low) in frame.iter_mut().zip(&mut self.low) {
                *low += split * (*x - *low);
                *x = (*low + (*x - *low) * high) * duck;
            }
        }
    }
}

/// Coefficient of the filter that parts low tones from high ones.
pub fn tone_split() -> f32 {
    1.0 - (-std::f32::consts::TAU * TONE_HERTZ / MUSIC_RATE as f32).exp()
}
