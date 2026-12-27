//! Plays a kit live, in time with the stems.
//!
//! The drummer walks the grid of the tune a few milliseconds ahead of the music
//! and strikes the pieces on exact frames. When the machine starts, a pick-up
//! runs up to the next half bar and the groove lands there; when it stops, a
//! short figure ends on a half bar. In between the heat decides which lanes
//! play, and fills close the phrases.

use super::MUSIC_RATE;
use super::director::Ramp;
use super::drums::{
    Drum, DrumScore, ENDING_STEPS, FULL, Kit, LIGHT, PICKUP_STEPS, RUN, STEPS_PER_BAR,
    STEPS_PER_BEAT,
};
use super::render::ThemeAudio;
use std::sync::Arc;
use tono_core::dsp::Rng;

/// Strokes that sound at once, with those that are about to.
const VOICES: usize = 40;
/// How far ahead of the music the grid is read, in frames. Some strokes begin
/// before their beat.
const AHEAD: u64 = 640;
/// The seeds of a shaker need this long until they are heard.
const SHAKER_LEAD: u64 = 300;
/// Players are off by up to this many frames.
const LOOSE: f32 = 70.0;
/// Ends of an open hat under a closed one, and of everything under a fanfare.
const CHOKE_SECS: f32 = 0.02;
const CUT_SECS: f32 = 0.05;
/// The groove lands at least this many beats after the start.
const MIN_PICKUP: f64 = 0.45;
/// The final stroke falls on the first half bar at least this many beats after
/// the stop, a little slower than the groove came.
const MIN_ENDING: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Silent,
    /// Plays the pick-up until this step.
    Entering {
        land: u64,
    },
    Groove,
    /// Plays the ending, which finishes on this step. After a mere pick-up only
    /// the final stroke resolves it, softly.
    Ending {
        last: u64,
        soft: bool,
    },
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    drum: Drum,
    piece: usize,
    take: usize,
    start: u64,
    at: usize,
    gain: f32,
    /// One-pole low-pass: soft strokes are duller.
    open: f32,
    low: [f32; 2],
    /// From this frame on the stroke is damped.
    stop: u64,
    fade: f32,
    fade_step: f32,
}

const IDLE: Voice = Voice {
    active: false,
    drum: Drum::Kick,
    piece: 0,
    take: 0,
    start: 0,
    at: 0,
    gain: 0.0,
    open: 1.0,
    low: [0.0; 2],
    stop: u64::MAX,
    fade: 1.0,
    fade_step: 0.0,
};

pub struct Drummer {
    audio: Arc<ThemeAudio>,
    /// Frame of the first step, on the clock of the deck.
    origin: u64,
    /// Next step to be read.
    cursor: u64,
    stage: Stage,
    /// Whether anything was struck since the start.
    struck: bool,
    heat: f32,
    wanted: f32,
    /// The next half bar gets the strokes of a landing.
    accent: bool,
    voices: [Voice; VOICES],
    /// Last take of each piece.
    takes: [usize; 32],
    duck: Ramp,
    rng: Rng,
}

impl Drummer {
    /// Begins with the groove if there is any heat.
    pub fn new(audio: Arc<ThemeAudio>, heat: f32) -> Self {
        let mut drummer = Self {
            audio,
            origin: 0,
            cursor: 0,
            stage: Stage::Silent,
            struck: false,
            heat: 0.0,
            wanted: 0.0,
            accent: false,
            voices: [IDLE; VOICES],
            takes: [0; 32],
            duck: Ramp::new(1.0),
            rng: Rng::new(77),
        };
        drummer.restart(0, heat);
        drummer.accent = false;
        drummer
    }

    /// The tune begins at `now`, and the groove with it.
    pub fn restart(&mut self, now: u64, heat: f32) {
        self.origin = now;
        self.cursor = 0;
        self.heat = heat;
        self.wanted = heat;
        self.accent = true;
        self.stage = if heat > 0.0 {
            Stage::Groove
        } else {
            Stage::Silent
        };
    }

    /// Sets how much to play. The first heat starts the pick-up, none at all the
    /// ending.
    pub fn follow(&mut self, heat: f32, now: u64) {
        self.wanted = heat;
        let playing = matches!(self.stage, Stage::Groove | Stage::Entering { .. });
        if heat > 0.0 && !playing {
            self.start(now);
        } else if heat <= 0.0 && playing {
            self.stop(now);
        }
    }

    fn start(&mut self, now: u64) {
        if let Stage::Ending { soft: false, .. } = self.stage {
            // The groove is still there and only has to go on.
            self.stage = Stage::Groove;
            self.accent = true;
            return;
        }
        self.stage = Stage::Entering {
            land: self.half_bar_after(now, MIN_PICKUP),
        };
        self.cursor = (self.beat_at(now) * f64::from(STEPS_PER_BEAT)) as u64;
        // The swing moves steps, so the estimate may be one off.
        self.cursor = self.cursor.saturating_sub(1);
        while self.frame(self.cursor) < now {
            self.cursor += 1;
        }
        self.heat = self.wanted;
        self.struck = false;
        // The last stroke of a soft ending makes way for the new pick-up.
        for voice in &mut self.voices {
            voice.active &= voice.start <= now;
        }
    }

    fn stop(&mut self, now: u64) {
        let soft = self.stage != Stage::Groove;
        self.stage = if soft && !self.struck {
            Stage::Silent
        } else {
            Stage::Ending {
                last: self.half_bar_after(now, MIN_ENDING),
                soft,
            }
        };
        // Only the plain groove goes on until then.
        self.heat = self.heat.min(RUN);
        self.accent = false;
    }

    /// The step of the first half bar at least so many beats after `now`.
    fn half_bar_after(&self, now: u64, beats: f64) -> u64 {
        let half = f64::from(STEPS_PER_BAR / 2);
        let step = (self.beat_at(now) + beats) * f64::from(STEPS_PER_BEAT);
        ((step / half).ceil() * half) as u64
    }

    /// Stops at once, for a fanfare with drums of its own.
    pub fn cut(&mut self, now: u64) {
        for voice in &mut self.voices {
            if voice.start > now {
                voice.active = false;
            } else {
                voice.damp(now, CUT_SECS);
            }
        }
        self.stage = Stage::Silent;
        self.wanted = 0.0;
    }

    /// Celebrates a goal at the next half bar and leaves room for its chime.
    pub fn cheer(&mut self) {
        self.accent = self.stage == Stage::Groove;
        self.duck.to(0.7, 0.02);
    }

    fn frames_per_beat(&self) -> f64 {
        60.0 / f64::from(self.audio.bpm) * f64::from(MUSIC_RATE)
    }

    fn beat_at(&self, clock: u64) -> f64 {
        clock.saturating_sub(self.origin) as f64 / self.frames_per_beat()
    }

    /// When a step sounds, on the clock of the deck.
    fn frame(&self, step: u64) -> u64 {
        let per_beat = u64::from(STEPS_PER_BEAT);
        let x = (step % per_beat) as f64 / per_beat as f64;
        let swing = f64::from(self.audio.kit.score.swing);
        let bent = if x < 0.5 {
            x * 2.0 * swing
        } else {
            swing + (x - 0.5) * 2.0 * (1.0 - swing)
        };
        let beat = (step / per_beat) as f64 + bent;
        self.origin + (beat * self.frames_per_beat()).round() as u64
    }

    /// Decides what is struck on one step.
    fn read(&mut self, step: u64, now: u64) {
        let audio = Arc::clone(&self.audio);
        let kit = &audio.kit;
        match self.stage {
            Stage::Silent => {}
            Stage::Entering { land } if step < land => {
                if let Some(column) = (step + PICKUP_STEPS as u64).checked_sub(land) {
                    for (drum, row) in &kit.score.pickup {
                        self.strike(kit, *drum, row[column as usize], step, now);
                    }
                }
            }
            Stage::Entering { .. } => {
                self.stage = Stage::Groove;
                self.accent = true;
                self.groove(kit, step, now);
            }
            Stage::Groove => self.groove(kit, step, now),
            Stage::Ending { last, soft } => {
                let begin = last + 1 - ENDING_STEPS as u64;
                if step < begin && !soft {
                    self.groove(kit, step, now);
                } else if step == last || (step >= begin && !soft) {
                    let level = if soft { 0.6 } else { 1.0 };
                    for (drum, row) in &kit.score.ending {
                        let velocity = row[(step - begin) as usize] * level;
                        self.strike(kit, *drum, velocity, step, now);
                    }
                }
                if step >= last {
                    self.stage = Stage::Silent;
                }
            }
        }
    }

    fn groove(&mut self, kit: &Kit, step: u64, now: u64) {
        let score = &kit.score;
        let column = (step % u64::from(STEPS_PER_BAR)) as u32;
        let bar = (step / u64::from(STEPS_PER_BAR)) as u32 % score.bars.max(1);
        // More comes in at any half bar, less only with a new bar.
        let new_bar = column == 0 || (column == STEPS_PER_BAR / 2 && self.wanted > self.heat);
        if new_bar && self.wanted > 0.0 {
            self.heat = self.wanted;
        }
        let mut accented = false;
        if column.is_multiple_of(STEPS_PER_BAR / 2) && std::mem::take(&mut self.accent) {
            accented = true;
            for (drum, velocity) in &score.landing {
                self.strike(kit, *drum, *velocity, step, now);
            }
        }
        let taken =
            |drum: Drum| accented && score.landing.iter().any(|(landed, _)| *landed == drum);
        let fill = score
            .fill_of(bar)
            .filter(|_| self.heat >= RUN)
            .filter(|fill| column >= STEPS_PER_BAR - fill.beats * STEPS_PER_BEAT);
        if let Some(fill) = fill {
            for (drum, row) in &fill.rows {
                self.strike(kit, *drum, row[column as usize], step, now);
            }
            return;
        }
        for lane in &score.lanes {
            if lane.heat.contains(&self.heat) && lane.during.contains(&bar) && !taken(lane.drum) {
                let row = &lane.bars[bar as usize % lane.bars.len()];
                self.strike(kit, lane.drum, row[column as usize], step, now);
            }
        }
    }

    fn strike(&mut self, kit: &Kit, drum: Drum, velocity: f32, step: u64, now: u64) {
        let Some(piece) = kit.score.piece(drum).filter(|_| velocity > 0.0) else {
            return;
        };
        let lead = if drum == Drum::Shaker { SHAKER_LEAD } else { 0 };
        let beat = self.frame(step).saturating_sub(lead);
        let start = beat.saturating_add_signed((LOOSE * self.rng.bi()) as i64);
        let start = start.max(now);
        if matches!(drum, Drum::Hat | Drum::Pedal) {
            for voice in &mut self.voices {
                if voice.active && voice.drum == Drum::OpenHat {
                    voice.damp(start, CHOKE_SECS);
                }
            }
        }
        let count = kit.takes[piece].len();
        let take = &mut self.takes[piece % 32];
        // Never the same one twice.
        *take = (*take + 1 + (self.rng.unit() * (count.max(2) - 1) as f32) as usize) % count;
        let take = *take;
        let velocity = (velocity * (1.0 + 0.08 * self.rng.bi())).clamp(0.02, 1.0);
        let voice = Voice {
            active: true,
            drum,
            piece,
            take,
            start,
            gain: velocity * loudness(&kit.score, self.heat) * kit.takes[piece][take].gain,
            open: (0.15 + velocity).min(1.0),
            ..IDLE
        };
        // If all are busy, the one that has rung the longest goes.
        let slot = self
            .voices
            .iter_mut()
            .min_by_key(|v| (v.active, u64::MAX - v.at as u64));
        if let Some(slot) = slot {
            *slot = voice;
        }
        self.struck = true;
    }

    /// Overwrites `out`, whose first frame is at `now`, with the drums.
    pub fn fill(&mut self, out: &mut [f32], now: u64) {
        out.fill(0.0);
        let end = now + (out.len() / 2) as u64;
        while self.frame(self.cursor) <= end + AHEAD {
            let step = self.cursor;
            self.cursor += 1;
            self.read(step, now);
        }
        let mut silent = true;
        for voice in self.voices.iter_mut().filter(|v| v.active) {
            voice.mix_into(&self.audio.kit, out, now);
            silent = false;
        }
        if silent {
            self.duck = Ramp::new(1.0);
            return;
        }
        if self.duck.value <= self.duck.target {
            self.duck.to(1.0, 1.5);
        }
        for frame in out.as_chunks_mut::<2>().0 {
            let duck = self.duck.next();
            frame[0] *= duck;
            frame[1] *= duck;
        }
    }
}

/// Gain of the kit at a heat.
fn loudness(score: &DrumScore, heat: f32) -> f32 {
    if heat < RUN {
        return score.light_gain * (heat / LIGHT).clamp(0.0, 1.0);
    }
    0.85 + 0.15 * ((heat - RUN) / (FULL - RUN)).clamp(0.0, 1.0)
}

impl Voice {
    fn damp(&mut self, from: u64, seconds: f32) {
        self.stop = self.stop.min(from);
        self.fade_step = 1.0 / (seconds * MUSIC_RATE as f32);
    }

    fn mix_into(&mut self, kit: &Kit, out: &mut [f32], now: u64) {
        let frames = &kit.takes[self.piece][self.take].frames;
        let wait = self.start.saturating_sub(now) as usize;
        let out = out.as_chunks_mut::<2>().0.iter_mut().enumerate();
        for (i, out) in out.skip(wait) {
            if now + i as u64 >= self.stop {
                self.fade -= self.fade_step;
            }
            let Some(frame) = frames.get(self.at).filter(|_| self.fade > 0.0) else {
                self.active = false;
                return;
            };
            self.at += 1;
            for side in 0..2 {
                let x = f32::from(frame[side]) * self.gain * self.fade;
                self.low[side] += self.open * (x - self.low[side]);
                out[side] += self.low[side];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::render::Cues;
    use crate::music::{MusicTheme, themes};
    use tono_core::adaptive::Stinger;

    const RATE: u64 = MUSIC_RATE as u64;

    /// A theme of which only the drums are rendered.
    fn drums_of(theme: MusicTheme) -> Arc<ThemeAudio> {
        let score = themes::score(theme).unwrap();
        Arc::new(ThemeAudio {
            theme,
            bpm: score.bpm,
            frames: 0,
            beats: score.beats() as u32,
            stems: Vec::new(),
            kit: Kit::render(score.drums).unwrap(),
            cues: Cues {
                goal: Vec::new(),
                placed: Vec::new(),
                goal_by_beat: Vec::new(),
                solved: Stinger::from_stereo(&[], &[]),
                solved_beats: 0,
            },
        })
    }

    /// Plays in blocks and changes the heat at given frames.
    fn play(audio: &Arc<ThemeAudio>, changes: &[(u64, f32)], frames: u64) -> Vec<[f32; 2]> {
        play_in_blocks(audio, changes, frames, 160)
    }

    fn play_in_blocks(
        audio: &Arc<ThemeAudio>,
        changes: &[(u64, f32)],
        frames: u64,
        block: u64,
    ) -> Vec<[f32; 2]> {
        let mut drummer = Drummer::new(Arc::clone(audio), 0.0);
        let mut changes = changes.iter().peekable();
        let (mut now, mut out) = (0, Vec::new());
        while now < frames {
            while let Some((_, heat)) = changes.next_if(|(at, _)| *at <= now) {
                drummer.follow(*heat, now);
            }
            let next = changes.peek().map_or(frames, |(at, _)| *at);
            let mut buffer = vec![0.0; (next.min(now + block) - now) as usize * 2];
            drummer.fill(&mut buffer, now);
            now += buffer.len() as u64 / 2;
            out.extend_from_slice(buffer.as_chunks::<2>().0);
        }
        out
    }

    fn peak(frames: &[[f32; 2]]) -> f32 {
        frames
            .iter()
            .flatten()
            .fold(0.0, |peak, x| peak.max(x.abs()))
    }

    fn power(frames: &[[f32; 2]]) -> f32 {
        frames.iter().flatten().map(|x| x * x).sum::<f32>() / frames.len().max(1) as f32
    }

    #[test]
    fn drums_answer_the_start_at_once_and_land_within_about_a_second() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            for start in (0..24).map(|i| 40_000 + i * 2_711) {
                let out = play(&audio, &[(start, RUN)], start + 3 * RATE);
                let start = start as usize;
                assert_eq!(peak(&out[..start]), 0.0, "{theme:?} drums while building");
                // The pick-up.
                let first = &out[start..start + RATE as usize * 2 / 5];
                assert!(peak(first) > 0.03, "{theme:?} from {start} is late");
                // The first stroke of the groove, on a half bar.
                let mut drummer = Drummer::new(Arc::clone(&audio), 0.0);
                drummer.follow(RUN, start as u64);
                let Stage::Entering { land } = drummer.stage else {
                    panic!("no pick-up");
                };
                assert_eq!(land % 8, 0);
                let land = drummer.frame(land) as usize;
                let wait = (land - start) as f32 / RATE as f32;
                let longest = 2.45 * 60.0 / audio.bpm;
                assert!(wait > 0.15 && wait <= longest, "{theme:?} waits {wait} s");
                assert!(peak(&out[land..land + 1_600]) > 0.2, "{theme:?}");
            }
        }
    }

    #[test]
    fn a_stop_ends_on_a_half_bar_and_leaves_silence() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            for stop in (0..12).map(|i| 200_000 + i * 5_417) {
                let out = play(&audio, &[(0, 0.7), (stop, 0.0)], stop + 6 * RATE);
                let mut drummer = Drummer::new(Arc::clone(&audio), 0.7);
                drummer.follow(0.0, stop);
                let Stage::Ending { last, soft: false } = drummer.stage else {
                    panic!("no ending");
                };
                let last = drummer.frame(last) as usize;
                let beats = drummer.beat_at(last as u64) - drummer.beat_at(stop);
                assert!((0.99..3.01).contains(&beats), "{theme:?}: {beats} beats");
                // The final stroke is heard, and nothing but its ring after it.
                assert!(peak(&out[last - 100..last + 2_000]) > 0.1, "{theme:?}");
                let after: Vec<f32> = out[last + 3_200..]
                    .chunks(3_200)
                    .map(|c| power(c).sqrt())
                    .collect();
                for pair in after.windows(2) {
                    assert!(pair[1] <= pair[0] * 1.2 + 1e-4, "{theme:?} goes on");
                }
                assert_eq!(peak(&out[out.len() - RATE as usize / 2..]), 0.0);
            }
        }
    }

    #[test]
    fn nervous_fingers_do_no_harm() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            let mut rng = Rng::new(5);
            let (mut at, mut changes) = (0u64, Vec::new());
            for i in 0..60 {
                at += (rng.range(0.03, 0.9) * RATE as f32) as u64;
                changes.push((at, if i % 2 == 0 { rng.range(0.4, 0.9) } else { 0.0 }));
            }
            let out = play(&audio, &changes, at + 6 * RATE);
            assert!(peak(&out) < 1.0, "{theme:?} clips: {}", peak(&out));
            assert_eq!(peak(&out[out.len() - RATE as usize..]), 0.0, "{theme:?}");
        }
    }

    #[test]
    fn a_start_during_the_ending_goes_on_with_the_groove() {
        let audio = drums_of(MusicTheme::Clockwork);
        let mut drummer = Drummer::new(Arc::clone(&audio), 0.6);
        drummer.follow(0.0, 100_000);
        assert!(matches!(drummer.stage, Stage::Ending { .. }));
        drummer.follow(0.6, 103_000);
        assert_eq!(drummer.stage, Stage::Groove);
        // Stopped before the first stroke, there is nothing to end.
        let mut drummer = Drummer::new(audio, 0.0);
        drummer.follow(0.6, 100);
        drummer.follow(0.0, 100);
        assert_eq!(drummer.stage, Stage::Silent);
    }

    #[test]
    fn strokes_are_on_the_grid() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            let mut drummer = Drummer::new(Arc::clone(&audio), 0.9);
            let grid: Vec<u64> = (0..200).map(|step| drummer.frame(step)).collect();
            let mut buffer = [0.0; 512];
            let mut strokes = Vec::new();
            for now in (0..15 * RATE).step_by(256) {
                drummer.fill(&mut buffer, now);
                let new = drummer.voices.iter().filter(|v| v.active && v.at <= 256);
                strokes.extend(new.map(|v| (v.drum, v.start)));
            }
            assert!(strokes.len() > 100, "{theme:?}: {} strokes", strokes.len());
            // The very first ones could not begin ahead of the music.
            for (drum, start) in strokes.into_iter().filter(|s| s.1 > 1_000) {
                let lead = if drum == Drum::Shaker { SHAKER_LEAD } else { 0 };
                let off = grid.iter().map(|g| g.abs_diff(start + lead)).min();
                assert!(off.unwrap() <= 300, "{theme:?}: {drum:?} is off by {off:?}");
            }
            // Bar lines agree with those of the stems after an hour.
            let bars = 1_800 * u64::from(STEPS_PER_BAR);
            let exact = 7_200.0 * drummer.frames_per_beat();
            assert!((drummer.frame(bars) as f64 - exact).abs() <= 1.0);
        }
    }

    #[test]
    fn the_groove_grows_with_the_heat_and_breathes() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            let bar = (4.0 * 60.0 / audio.bpm * MUSIC_RATE as f32) as usize;
            let level = |heat: f32| {
                let out = play(&audio, &[(0, heat)], bar as u64 * 18);
                // Without the entry, and with the fills of a whole form.
                power(&out[bar..bar * 17])
            };
            let (light, low, high) = (level(LIGHT), level(RUN), level(0.9));
            let growth = 10.0 * (high / low).log10();
            assert!((0.8..5.0).contains(&growth), "{theme:?}: {growth} dB");
            assert!(light < 0.6 * low, "{theme:?} is loud in the menu");
            // Neither are all bars alike nor do any two phrases end alike.
            let score = &audio.kit.score;
            assert!(score.small_fills.len() + score.big_fills.len() >= 2);
            assert!(score.fill_of(3).is_some() && score.fill_of(7).is_some());
            assert!(score.fill_of(0).is_none());
            assert_eq!(score.bars % 8, 0);
        }
    }

    #[test]
    fn the_size_of_the_blocks_changes_nothing() {
        let audio = drums_of(MusicTheme::Bossa);
        let changes = [(9_000, 0.5), (150_000, 0.0), (180_000, 0.8)];
        let small = play_in_blocks(&audio, &changes, 9 * RATE, 64);
        let large = play_in_blocks(&audio, &changes, 9 * RATE, 256);
        let difference = small
            .iter()
            .flatten()
            .zip(large.iter().flatten())
            .fold(0.0f32, |most, (a, b)| most.max((a - b).abs()));
        assert!(difference < 1e-4, "{difference}");
    }

    #[test]
    fn a_fanfare_silences_the_drums_softly() {
        let audio = drums_of(MusicTheme::Marimba);
        let mut drummer = Drummer::new(audio, 0.9);
        let mut out = vec![0.0; RATE as usize * 4];
        let (before, after) = out.split_at_mut(RATE as usize * 2);
        for (i, block) in before.chunks_mut(512).enumerate() {
            drummer.fill(block, i as u64 * 256);
        }
        drummer.cut(RATE);
        for (i, block) in after.chunks_mut(512).enumerate() {
            drummer.fill(block, RATE + i as u64 * 256);
        }
        assert!(after[4_000..].iter().all(|x| *x == 0.0));
        assert!((after[0] - before[before.len() - 2]).abs() < 0.1);
    }
}
