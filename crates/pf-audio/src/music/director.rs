//! Plays a rendered theme and arranges it live to follow the game.
//!
//! tono's [`AdaptiveMusic`] owns the layers, their thresholds and the quantised
//! cross-fades. The director decides how much of the arrangement the moment
//! deserves, varies the building phase, and times the cues.

use super::drummer::Drummer;
use super::drums::{FULL, LIGHT};
use super::pack::Cursor;
use super::render::ThemeAudio;
use super::score::BEATS_PER_BAR;
use super::{MUSIC_RATE, MusicPhase, MusicState, MusicTheme, Stinger};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tono_core::adaptive::{AdaptiveMusic, Quantize};
use tono_core::runtime::AudioSource;

/// Largest span rendered at once, which also bounds the gain ramp steps.
const SPAN: usize = 256;
/// Bars after the fanfare that keep the triumphant layer.
const CELEBRATION_BARS: u32 = 16;
/// The building phase changes its colours every so many bars.
const BUILD_BLOCK_BARS: u32 = 8;

/// A gain shared with a stem that already lives inside the mixer.
#[derive(Clone)]
struct Trim(Arc<AtomicU32>);

impl Trim {
    fn new(value: f32) -> Self {
        Self(Arc::new(AtomicU32::new(value.to_bits())))
    }

    fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// Loops one stem out of the shared theme.
struct StemSource {
    audio: Arc<ThemeAudio>,
    index: usize,
    position: usize,
    trim: Trim,
    level: f32,
    cursor: Cursor,
}

/// Below this level a stem is not heard.
const INAUDIBLE: f32 = 1e-5;

impl AudioSource for StemSource {
    fn fill(&mut self, out: &mut [f32]) -> usize {
        let stem = &self.audio.stems[self.index];
        let target = self.trim.get();
        if target <= 0.0 && self.level < INAUDIBLE {
            out.fill(0.0);
            self.position = (self.position + out.len() / 2) % self.audio.frames.max(1);
            return out.len() / 2;
        }
        // Entries are prompt, exits linger.
        let seconds = if target > self.level { 0.25 } else { 0.6 };
        let ease = 1.0 / (seconds * MUSIC_RATE as f32);
        for frame in out.as_chunks_mut::<2>().0 {
            self.level += (target - self.level) * ease;
            let (left, right) = stem.frame(&mut self.cursor, self.position);
            frame[0] = left * self.level;
            frame[1] = right * self.level;
            self.position += 1;
            if self.position == self.audio.frames {
                self.position = 0;
            }
        }
        out.len() / 2
    }

    fn reset(&mut self) {
        self.position = 0;
    }
}

/// A gain that moves in straight lines, for fades between whole signals.
#[derive(Clone, Copy)]
pub(super) struct Ramp {
    pub(super) value: f32,
    pub(super) target: f32,
    step: f32,
}

impl Ramp {
    pub(super) fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
            step: 0.0,
        }
    }

    pub(super) fn to(&mut self, target: f32, seconds: f32) {
        self.target = target;
        self.step = 1.0 / (seconds * MUSIC_RATE as f32);
    }

    pub(super) fn next(&mut self) -> f32 {
        self.value += (self.target - self.value).clamp(-self.step, self.step);
        self.value
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fanfare {
    Idle,
    /// Waits for a beat; frames are on the clock of the deck.
    Queued {
        at: u64,
    },
    Playing {
        until: u64,
    },
    /// The full arrangement plays until the celebration is over.
    Over,
}

/// One theme ready to play. Built off the audio thread.
pub struct Deck {
    audio: Arc<ThemeAudio>,
    bed: AdaptiveMusic,
    bed_gain: Ramp,
    trims: Vec<Trim>,
    drummer: Drummer,
    /// Plays the one-shots; the bed restarts after a fanfare while they ring.
    cues: AdaptiveMusic,
    cue_gain: Ramp,
    /// Frames played, and the value of that clock at the last bed restart.
    clock: u64,
    origin: u64,
    state: MusicState,
    drive: f32,
    energy: f32,
    last_beat: Option<u32>,
    fanfare: Fanfare,
    /// Next goal chime and placed note.
    goal_at: Option<u64>,
    placed_at: Option<u64>,
    last_goal: Option<u64>,
    scratch: [f32; SPAN * 2],
    drums: [f32; SPAN * 2],
}

impl Deck {
    pub fn new(audio: Arc<ThemeAudio>, state: MusicState) -> Self {
        let mut bed = AdaptiveMusic::new(MUSIC_RATE);
        bed.set_tempo(audio.bpm, BEATS_PER_BAR);
        let drive = drive(state.phase, 0.0, 0.0);
        bed.set_intensity(drive);
        let trims: Vec<Trim> = audio
            .stems
            .iter()
            .map(|s| Trim::new(trim(s.name, state.phase, 0)))
            .collect();
        for (index, stem) in audio.stems.iter().enumerate() {
            let trim = trims[index].clone();
            let level = trim.get();
            bed.add_layer(
                StemSource {
                    audio: Arc::clone(&audio),
                    index,
                    position: 0,
                    trim,
                    level,
                    cursor: Cursor::default(),
                },
                stem.enter,
            );
        }
        let mut cues = AdaptiveMusic::new(MUSIC_RATE);
        // Lists inside the mixers grow on first use. Do that here, not on the
        // audio thread.
        let silence = tono_core::adaptive::Stinger::from_stereo(&[], &[]);
        for _ in 0..16 {
            cues.play_stinger(&silence);
        }
        cues.reset();
        let drummer = Drummer::new(Arc::clone(&audio), heat(state.phase, drive));
        Self {
            audio,
            bed,
            bed_gain: Ramp::new(1.0),
            trims,
            drummer,
            cues,
            cue_gain: Ramp::new(1.0),
            clock: 0,
            origin: 0,
            state,
            drive,
            energy: 0.0,
            last_beat: None,
            fanfare: Fanfare::Idle,
            goal_at: None,
            placed_at: None,
            last_goal: None,
            scratch: [0.0; SPAN * 2],
            drums: [0.0; SPAN * 2],
        }
    }

    pub fn theme(&self) -> MusicTheme {
        self.audio.theme
    }

    /// Follows the game. A change of phase acts at the next beat.
    pub fn set_state(&mut self, state: MusicState) {
        let before = std::mem::replace(&mut self.state, state);
        if state.phase != before.phase {
            if state.phase == MusicPhase::Solved {
                self.start_fanfare();
            } else if before.phase == MusicPhase::Solved {
                self.leave_fanfare();
            }
            self.direct();
        }
    }

    pub fn stinger(&mut self, stinger: Stinger) {
        match stinger {
            Stinger::Solved => self.start_fanfare(),
            Stinger::GoalMet => {
                // Goals met together share a chime, close ones follow each other.
                if self.goal_at.is_none() {
                    let earliest = self.last_goal.map_or(0, |last| last + self.beats(0.9));
                    self.goal_at = Some(self.next_grid(earliest.max(self.clock)));
                }
            }
            Stinger::Placed => self.placed_at = Some(self.next_grid(self.clock)),
        }
    }

    fn beats(&self, count: f64) -> u64 {
        (count * 60.0 / f64::from(self.audio.bpm) * f64::from(MUSIC_RATE)).round() as u64
    }

    fn beat_at(&self, clock: u64) -> f64 {
        clock.saturating_sub(self.origin) as f64 * f64::from(self.audio.bpm)
            / 60.0
            / f64::from(MUSIC_RATE)
    }

    /// The first half beat at or after `clock`.
    fn next_grid(&self, clock: u64) -> u64 {
        self.origin + self.beats((self.beat_at(clock) * 2.0 - 1e-3).ceil().max(0.0) / 2.0)
    }

    fn start_fanfare(&mut self) {
        if matches!(
            self.fanfare,
            Fanfare::Queued { .. } | Fanfare::Playing { .. }
        ) {
            return;
        }
        let beat = (self.beat_at(self.clock) - 1e-3).ceil().max(0.0);
        self.fanfare = Fanfare::Queued {
            at: self.origin + self.beats(beat),
        };
    }

    fn leave_fanfare(&mut self) {
        if matches!(self.fanfare, Fanfare::Playing { .. }) {
            self.cue_gain.to(0.0, 0.3);
            self.bed_gain.to(1.0, 0.4);
        }
        self.fanfare = Fanfare::Idle;
    }

    /// Picks the arrangement for the current state. Runs once per beat and when
    /// the phase changes.
    fn direct(&mut self) {
        // Activity comes in bursts; let it ebb over a few beats.
        self.energy = self.state.intensity.clamp(0.0, 1.0).max(self.energy * 0.86);
        let bar = self.beat_at(self.clock) as u32 / BEATS_PER_BAR;
        let phase = match self.fanfare {
            Fanfare::Over if bar >= CELEBRATION_BARS => MusicPhase::Menu,
            Fanfare::Playing { .. } | Fanfare::Over => MusicPhase::Solved,
            // Until the fanfare begins, the music carries on as it was.
            Fanfare::Queued { .. } | Fanfare::Idle if self.state.phase == MusicPhase::Solved => {
                MusicPhase::Run
            }
            _ => self.state.phase,
        };
        for (stem, target) in self.audio.stems.iter().zip(&self.trims) {
            target.set(trim(stem.name, phase, bar / BUILD_BLOCK_BARS));
        }
        let wanted = drive(phase, self.energy, self.state.progress.clamp(0.0, 1.0));
        // Small dips must not make a layer flicker around its threshold.
        if wanted > self.drive + 0.01 || wanted < self.drive - 0.07 {
            let quantize = if wanted > self.drive {
                Quantize::Beat
            } else {
                Quantize::Bar
            };
            self.drive = wanted;
            self.bed.set_intensity_at(wanted, quantize);
        }
        // The fanfare has drums of its own.
        if !matches!(self.fanfare, Fanfare::Playing { .. }) {
            self.drummer.follow(heat(phase, self.drive), self.clock);
        }
    }

    fn apply_due(&mut self) {
        let now = self.clock;
        match self.fanfare {
            Fanfare::Queued { at } if at <= now => {
                self.cue_gain = Ramp::new(1.0);
                self.cues.reset();
                self.cues.play_stinger(&self.audio.cues.solved);
                self.bed_gain.to(0.0, 0.05);
                self.drummer.cut(now);
                self.goal_at = None;
                self.fanfare = Fanfare::Playing {
                    until: now + self.beats(f64::from(self.audio.cues.solved_beats)),
                };
                self.direct();
            }
            Fanfare::Playing { until } if until <= now => {
                self.bed.reset();
                self.origin = now;
                self.last_beat = None;
                self.bed_gain.to(1.0, 0.004);
                self.fanfare = Fanfare::Over;
                // The reset dropped whatever was scheduled.
                self.drive = drive(MusicPhase::Solved, 0.0, 0.0);
                self.bed.set_intensity(self.drive);
                self.drummer.restart(now, FULL);
            }
            _ => {}
        }
        if self.cue_gain.value <= 0.0 {
            self.cues.reset();
            self.cue_gain = Ramp::new(1.0);
        }
        let playing = matches!(self.fanfare, Fanfare::Playing { .. });
        let chord = {
            let beats = &self.audio.cues.goal_by_beat;
            let beat = (self.beat_at(now) + 1e-3) as usize;
            beats
                .get(beat % beats.len().max(1))
                .map_or(0, |&chord| usize::from(chord))
        };
        if self.goal_at.is_some_and(|at| at <= now) {
            self.goal_at = None;
            self.last_goal = Some(now);
            if !playing && let Some(cue) = self.audio.cues.goal.get(chord) {
                self.cues.play_stinger(cue);
                self.bed.duck(0.3, Duration::from_millis(450));
                self.drummer.cheer();
            }
        }
        if self.placed_at.is_some_and(|at| at <= now) {
            self.placed_at = None;
            if !playing && let Some(cue) = self.audio.cues.placed.get(chord) {
                self.cues.play_stinger(cue);
            }
        }
        let beat = self.beat_at(now) as u32;
        if self.last_beat != Some(beat) {
            self.last_beat = Some(beat);
            self.direct();
        }
    }

    /// Frames until the next thing that must happen on an exact frame.
    fn span(&self) -> usize {
        let fanfare = match self.fanfare {
            Fanfare::Queued { at } => Some(at),
            Fanfare::Playing { until } => Some(until),
            _ => None,
        };
        [fanfare, self.goal_at, self.placed_at]
            .into_iter()
            .flatten()
            .map(|at| at.saturating_sub(self.clock).max(1) as usize)
            .fold(SPAN, usize::min)
    }

    /// Adds the music to `out`, interleaved stereo at [`MUSIC_RATE`].
    fn mix_into(&mut self, out: &mut [f32], fade: &mut Ramp) {
        let mut rest = out;
        while !rest.is_empty() {
            self.apply_due();
            let frames = self.span().min(rest.len() / 2);
            let (now, later) = rest.split_at_mut(frames * 2);
            rest = later;

            self.bed.fill(now);
            let scratch = &mut self.scratch[..frames * 2];
            self.cues.fill(scratch);
            let drums = &mut self.drums[..frames * 2];
            self.drummer.fill(drums, self.clock);
            for ((out, cue), drum) in now
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(scratch.as_chunks::<2>().0.iter())
                .zip(drums.as_chunks::<2>().0.iter())
            {
                let (bed, cues, fade) = (self.bed_gain.next(), self.cue_gain.next(), fade.next());
                out[0] = (out[0] * bed + cue[0] * cues + drum[0]) * fade;
                out[1] = (out[1] * bed + cue[1] * cues + drum[1]) * fade;
            }
            self.clock += frames as u64;
        }
    }
}

/// How much of the arrangement to play. Layers enter at the thresholds of the
/// score: 0.3 rhythm, 0.35 lead, 0.55 counter-lines, 0.75 extras, 0.95 triumph.
fn drive(phase: MusicPhase, energy: f32, progress: f32) -> f32 {
    match phase {
        MusicPhase::Menu => 0.6,
        // The rhythm is trimmed out, see `trim`.
        MusicPhase::Build => 0.6,
        MusicPhase::Run => (0.4 + 0.26 * energy + 0.24 * progress).min(0.9),
        MusicPhase::Solved => 1.0,
    }
}

/// How much the drummer plays: nothing while the machine is being built.
fn heat(phase: MusicPhase, drive: f32) -> f32 {
    match phase {
        MusicPhase::Menu => LIGHT,
        MusicPhase::Build => 0.0,
        MusicPhase::Run => drive,
        MusicPhase::Solved => FULL,
    }
}

/// Extra gain per layer. While building, the bed plays alone, then with the
/// counter-lines, then with a distant melody, so that a long session does not
/// wear out one loop.
fn trim(layer: &str, phase: MusicPhase, block: u32) -> f32 {
    match phase {
        MusicPhase::Menu => return 1.0,
        // Makes room for the drums, so that they add drive more than loudness.
        MusicPhase::Run => {
            return match layer {
                "lead" => 0.86,
                // Its plucked chords would fight with the snare.
                "rhythm" => 0.6,
                _ => 0.7,
            };
        }
        MusicPhase::Solved => return 0.9,
        MusicPhase::Build => {}
    }
    match (layer, block % 4) {
        ("bed", _) => 1.0,
        ("counter", 1) => 0.8,
        ("counter", 3) => 0.6,
        ("lead", 2) => 0.4,
        _ => 0.0,
    }
}

/// Owns the sounding deck and fades from one theme to the next.
pub struct MusicPlayer {
    current: Option<Box<Deck>>,
    next: Option<Box<Deck>>,
    fade: Ramp,
    state: Option<MusicState>,
}

impl MusicPlayer {
    pub fn new() -> Self {
        Self {
            current: None,
            next: None,
            fade: Ramp::new(0.0),
            state: None,
        }
    }

    /// Whether cues can be heard right now.
    pub fn is_playing(&self) -> bool {
        self.current.is_some() && self.fade.target > 0.0
    }

    /// The theme that sounds or is about to.
    pub fn theme(&self) -> Option<MusicTheme> {
        self.next
            .as_ref()
            .or(self.current.as_ref())
            .map(|d| d.theme())
    }

    /// Takes a new deck and returns one that is not needed anymore. The caller
    /// frees it, away from the audio thread.
    pub fn insert(&mut self, deck: Box<Deck>) -> Option<Box<Deck>> {
        if self.next.is_none()
            && self
                .current
                .as_ref()
                .is_some_and(|d| d.theme() == deck.theme())
        {
            self.fade.to(1.0, 0.5);
            return Some(deck);
        }
        self.fade.to(0.0, 0.7);
        self.next.replace(deck)
    }

    /// Swaps decks at the bottom of a fade and returns the old one.
    pub fn retire(&mut self) -> Option<Box<Deck>> {
        if self.next.is_none() || (self.current.is_some() && self.fade.value > 0.0) {
            return None;
        }
        let mut next = self.next.take();
        if let (Some(deck), Some(state)) = (&mut next, self.state) {
            deck.set_state(state);
        }
        self.fade = Ramp::new(0.0);
        self.fade.to(1.0, 0.8);
        std::mem::replace(&mut self.current, next)
    }

    pub fn set_state(&mut self, state: MusicState) {
        self.state = Some(state);
        if let Some(deck) = &mut self.current {
            deck.set_state(state);
        }
    }

    pub fn stinger(&mut self, stinger: Stinger) {
        if let Some(deck) = &mut self.current {
            deck.stinger(stinger);
        }
    }

    /// Overwrites `out` with music at [`MUSIC_RATE`].
    pub fn fill(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        if let Some(deck) = &mut self.current {
            deck.mix_into(out, &mut self.fade);
        }
    }
}

impl Default for MusicPlayer {
    fn default() -> Self {
        Self::new()
    }
}
