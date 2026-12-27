//! Plays a rendered theme and arranges it live to follow the game.
//!
//! The director decides how much of the arrangement the moment deserves and when
//! each layer may come in, keeps the whole at the loudness of the phase, varies
//! the building phase, and times the cues.

use super::drummer::Drummer;
use super::drums::{FULL, LIGHT};
use super::glide::{Ramp, Slide};
use super::layers::Layers;
use super::loudness::{lufs, power_of};
use super::render::ThemeAudio;
use super::score::BEATS_PER_BAR;
use super::{MUSIC_RATE, MusicPhase, MusicState, MusicTheme, Stinger};
use std::sync::Arc;
use tono_core::adaptive::AdaptiveMusic;
use tono_core::runtime::AudioSource;

/// Largest span rendered at once, which also bounds the gain ramp steps.
const SPAN: usize = 256;
/// Bars after the fanfare that keep the triumphant layer.
const CELEBRATION_BARS: u32 = 16;
/// The building phase changes its colours every so many bars.
const BUILD_BLOCK_BARS: u32 = 8;

/// Loudness of the phases in LUFS. Energy comes from the rhythm, the density and
/// the brightness; the level hardly moves.
const BUILD_LUFS: f32 = -19.6;
const RUN_LUFS: f32 = -18.8;
/// Added at the highest drive.
const BUSY_LU: f32 = 0.3;
const SOLVED_LUFS: f32 = -16.4;
/// After the celebration, while the result is still on the screen.
const SETTLED_LUFS: f32 = -18.3;
/// The balance follows the arrangement this slowly.
const BALANCE_SECS: f32 = 0.35;
/// The level goes from one phase to the next this slowly, after the layers.
const LEVEL_SECS: f32 = 4.0;

/// Beats between the entries of two layers.
const APART: f64 = 1.0;
/// A layer that sounded while building stays at least so many bars.
const THREAD_BARS: f64 = 8.0;

/// How a layer comes and goes while the machine runs: the first beat after the
/// start at which it may begin, and the seconds it takes for either way.
struct Manner {
    wait: f64,
    rise: f32,
    fall: f32,
}

fn manner(layer: &str) -> Manner {
    let (wait, rise, fall) = match layer {
        "rhythm" => (2.0, 1.6, 2.4),
        "lead" => (3.0, 1.3, 2.8),
        "counter" => (4.0, 2.2, 3.2),
        _ => (6.0, 2.0, 2.0),
    };
    Manner { wait, rise, fall }
}

/// Fades within the building phase take their time.
const BUILD_FADE_SECS: f32 = 3.5;
/// The melody begins to rise this long before its first note.
const BREATH_SECS: f64 = 0.35;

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

/// What the arrangement is made for. Like [`MusicPhase`], but as it sounds now.
#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Menu,
    Build,
    Run,
    Solved,
    /// The celebration has died down.
    Settled,
}

/// One theme ready to play. Built off the audio thread.
pub struct Deck {
    audio: Arc<ThemeAudio>,
    bed: Layers,
    bed_gain: Ramp,
    drummer: Drummer,
    /// Holds the loudness of stems and drums together.
    balance: Slide,
    level: Slide,
    /// Plays the one-shots; the bed restarts after a fanfare while they ring.
    cues: AdaptiveMusic,
    cue_gain: Ramp,
    /// Frames played, and the value of that clock at the last bed restart.
    clock: u64,
    origin: u64,
    state: MusicState,
    scene: Scene,
    /// When the machine was started.
    started: u64,
    /// Layers that were heard then, one bit each.
    thread: u32,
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
        let mut cues = AdaptiveMusic::new(MUSIC_RATE);
        // Lists inside the mixers grow on first use. Do that here, not on the
        // audio thread.
        let silence = tono_core::adaptive::Stinger::from_stereo(&[], &[]);
        for _ in 0..16 {
            cues.play_stinger(&silence);
        }
        cues.reset();
        let drive = drive(Scene::of(state.phase), 0.0, 0.0);
        let mut deck = Self {
            bed: Layers::new(Arc::clone(&audio)),
            bed_gain: Ramp::new(1.0),
            drummer: Drummer::new(Arc::clone(&audio), heat(Scene::of(state.phase), drive)),
            balance: Slide::new(1.0),
            level: Slide::new(BUILD_LUFS),
            audio,
            cues,
            cue_gain: Ramp::new(1.0),
            clock: 0,
            origin: 0,
            state,
            scene: Scene::of(state.phase),
            started: 0,
            thread: 0,
            drive,
            energy: 0.0,
            last_beat: None,
            fanfare: Fanfare::Idle,
            goal_at: None,
            placed_at: None,
            last_goal: None,
            scratch: [0.0; SPAN * 2],
            drums: [0.0; SPAN * 2],
        };
        deck.direct();
        deck.settle();
        deck
    }

    pub fn theme(&self) -> MusicTheme {
        self.audio.theme
    }

    /// Follows the game. A change of phase shows at once.
    pub fn set_state(&mut self, state: MusicState) {
        let before = std::mem::replace(&mut self.state, state);
        if state.phase != before.phase {
            let hidden = matches!(self.fanfare, Fanfare::Playing { .. });
            if state.phase == MusicPhase::Solved {
                self.start_fanfare();
            } else if before.phase == MusicPhase::Solved {
                self.leave_fanfare();
            }
            self.direct();
            if hidden && !matches!(self.fanfare, Fanfare::Playing { .. }) {
                // The fanfare covered the stems, so nobody hears them jump.
                self.settle();
            }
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
        let scene = match self.fanfare {
            Fanfare::Over if bar >= CELEBRATION_BARS => Scene::Settled,
            Fanfare::Playing { .. } | Fanfare::Over => Scene::Solved,
            // Until the fanfare begins, the music carries on as it was.
            Fanfare::Queued { .. } | Fanfare::Idle if self.state.phase == MusicPhase::Solved => {
                Scene::Run
            }
            _ => Scene::of(self.state.phase),
        };
        if scene == Scene::Run && self.scene != Scene::Run {
            self.started = self.clock;
            self.thread = (0..self.audio.stems.len())
                .filter(|i| self.bed.sounds(*i))
                .fold(0, |bits, i| bits | 1 << i);
        }
        self.scene = scene;
        let wanted = drive(scene, self.energy, self.state.progress.clamp(0.0, 1.0));
        // Small dips must not make a layer flicker around its threshold.
        if wanted > self.drive + 0.01 || wanted < self.drive - 0.07 {
            self.drive = wanted;
        }
        self.arrange(bar / BUILD_BLOCK_BARS);
        self.bed.open(match scene {
            Scene::Build => 0.0,
            Scene::Run => (0.55 + 0.5 * self.drive).min(1.0),
            _ => 1.0,
        });
        self.level.target = match scene {
            Scene::Menu => self.level.value,
            Scene::Build => BUILD_LUFS,
            Scene::Run => RUN_LUFS + BUSY_LU * ((self.drive - 0.4) / 0.5).clamp(0.0, 1.0),
            Scene::Solved => SOLVED_LUFS,
            Scene::Settled => SETTLED_LUFS,
        };
        // The fanfare has drums of its own.
        if !matches!(self.fanfare, Fanfare::Playing { .. }) {
            self.drummer.follow(heat(scene, self.drive), self.clock);
        }
    }

    /// Sends every layer where the scene wants it.
    fn arrange(&mut self, block: u32) {
        let since = (self.clock - self.started) as f64 / self.beats(1.0) as f64;
        let bars = since / f64::from(BEATS_PER_BAR);
        let audio = Arc::clone(&self.audio);
        for (index, stem) in audio.stems.iter().enumerate() {
            let held = bars < THREAD_BARS && self.thread & (1 << index) != 0;
            let level = match self.scene {
                Scene::Build => building(stem.name, block),
                Scene::Run if stem.enter > self.drive && !held => 0.0,
                Scene::Run => running(stem.name),
                Scene::Menu | Scene::Settled if stem.enter > self.drive => 0.0,
                Scene::Menu => 1.0,
                Scene::Solved | Scene::Settled => 0.9,
            };
            let manner = manner(stem.name);
            if level <= 0.0 {
                if self.bed.is_wanted(index) {
                    let within = self.scene == Scene::Build && self.state_is_old();
                    let seconds = if within { BUILD_FADE_SECS } else { manner.fall };
                    self.bed.leave(index, seconds);
                }
                continue;
            }
            self.bed.trim(index, level);
            if self.bed.is_wanted(index) {
                continue;
            }
            // What is still ringing only turns around.
            let at = if self.scene == Scene::Run && !self.bed.sounds(index) {
                self.entry(index, stem.name, manner.wait)
            } else {
                self.clock
            };
            let seconds = if self.scene == Scene::Build {
                BUILD_FADE_SECS
            } else {
                manner.rise
            };
            self.bed.enter(index, at, seconds);
        }
    }

    /// Whether the building phase has been going on for longer than the way out
    /// of the run takes.
    fn state_is_old(&self) -> bool {
        self.drummer.is_silent(self.clock)
    }

    /// The frame at which a layer begins: on a beat, for the melody a breath
    /// before a phrase, and apart from the other layers.
    fn entry(&self, index: usize, name: &str, wait: f64) -> u64 {
        let form = f64::from(self.audio.beats.max(1));
        let apart = self.beats(APART);
        let mut beat = self
            .beat_at(self.clock)
            .max(self.beat_at(self.started) + wait)
            .ceil();
        let mut at = self.clock;
        // Finds one within a few steps; the limit is for a theme without entries.
        for _ in 0..16 {
            if name == "lead" {
                let place = beat % form;
                let next = self
                    .audio
                    .entries
                    .iter()
                    .map(|e| (f64::from(*e) - place).rem_euclid(form))
                    .fold(form, f64::min);
                beat += if next < form { next } else { 0.0 };
                let breath = (BREATH_SECS * f64::from(MUSIC_RATE)) as u64;
                at = (self.origin + self.beats(beat)).saturating_sub(breath);
            } else {
                at = self.origin + self.beats(beat);
            }
            if self
                .bed
                .entries(index)
                .all(|other| other.abs_diff(at) >= apart)
            {
                break;
            }
            beat += 1.0;
        }
        at.max(self.clock)
    }

    /// Ends all fades at once.
    fn settle(&mut self) {
        self.bed.settle();
        self.level.value = self.level.target;
        self.balance.value = self.wanted_balance();
    }

    /// Loudness that stems and drums would have by themselves, as mean weighted
    /// power.
    fn expected(&self) -> f32 {
        let power = self.bed.power(self.beat_at(self.clock)) + self.drummer.power(self.clock);
        power.max(1e-7)
    }

    /// The gain at which stems and drums have the loudness of the scene. The menu
    /// keeps the level of its score.
    fn wanted_balance(&mut self) -> f32 {
        let expected = self.expected();
        if self.scene == Scene::Menu {
            // Whatever comes next starts from there.
            self.level.value = lufs(expected);
            return 1.0;
        }
        (power_of(self.level.value) / expected)
            .sqrt()
            .clamp(0.5, 2.0)
    }

    fn gains(&self) -> Vec<(&'static str, f32)> {
        let stems = self.audio.stems.iter().enumerate();
        stems
            .map(|(i, stem)| (stem.name, self.bed.gain(i)))
            .chain([
                ("drums", self.drummer.gain(self.clock)),
                ("balance", self.balance.value),
            ])
            .collect()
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
                self.bed.rewind();
                self.origin = now;
                self.last_beat = None;
                self.bed_gain.to(1.0, 0.004);
                self.fanfare = Fanfare::Over;
                self.drummer.restart(now, FULL);
                self.direct();
                self.settle();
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
                self.bed.duck(0.7);
                self.drummer.cheer(now);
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

            self.bed.fill(now, self.clock);
            // One gain for stems and drums, so that their balance stays.
            let from = self.balance.value;
            self.level.advance(frames, LEVEL_SECS);
            self.balance.target = self.wanted_balance();
            let step = (self.balance.advance(frames, BALANCE_SECS) - from) / frames as f32;
            let scratch = &mut self.scratch[..frames * 2];
            self.cues.fill(scratch);
            let drums = &mut self.drums[..frames * 2];
            self.drummer.fill(drums, self.clock);
            for (i, ((out, cue), drum)) in now
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(scratch.as_chunks::<2>().0.iter())
                .zip(drums.as_chunks::<2>().0.iter())
                .enumerate()
            {
                let whole = from + step * i as f32;
                let (bed, cues, fade) = (self.bed_gain.next(), self.cue_gain.next(), fade.next());
                out[0] = ((out[0] * bed + drum[0]) * whole + cue[0] * cues) * fade;
                out[1] = ((out[1] * bed + drum[1]) * whole + cue[1] * cues) * fade;
            }
            self.clock += frames as u64;
        }
    }
}

impl Scene {
    fn of(phase: MusicPhase) -> Self {
        match phase {
            MusicPhase::Menu => Self::Menu,
            MusicPhase::Build => Self::Build,
            MusicPhase::Run => Self::Run,
            MusicPhase::Solved => Self::Solved,
        }
    }
}

/// How much of the arrangement to play. Layers enter at the thresholds of the
/// score: 0.3 rhythm, 0.35 lead, 0.55 counter-lines, 0.75 extras, 0.95 triumph.
fn drive(scene: Scene, energy: f32, progress: f32) -> f32 {
    match scene {
        Scene::Menu | Scene::Settled => 0.6,
        // The layers are picked one by one, see `building`.
        Scene::Build => 0.0,
        Scene::Run => (0.4 + 0.26 * energy + 0.24 * progress).min(0.9),
        Scene::Solved => 1.0,
    }
}

/// How much the drummer plays: nothing while the machine is being built.
fn heat(scene: Scene, drive: f32) -> f32 {
    match scene {
        Scene::Menu | Scene::Settled => LIGHT,
        Scene::Build => 0.0,
        Scene::Run => drive,
        Scene::Solved => FULL,
    }
}

/// Level of a layer while the machine runs. They step back for the drums, most
/// of all the plucked chords, which would fight with the snare, and least the bed:
/// what was heard while building has to remain the ground of it all.
fn running(layer: &str) -> f32 {
    match layer {
        "bed" => 0.92,
        "lead" => 0.78,
        "rhythm" => 0.6,
        _ => 0.7,
    }
}

/// Level of a layer in a block of the building phase: the bed plays alone, then
/// with the counter-lines, then with a distant melody, so that a long session
/// does not wear out one loop.
fn building(layer: &str, block: u32) -> f32 {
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

    /// The gains of the moment, for tests and tools: each stem by its name, then
    /// the drums, then what holds them all together. Allocates.
    pub fn gains(&self) -> Vec<(&'static str, f32)> {
        self.current.as_ref().map_or(Vec::new(), |d| d.gains())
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
