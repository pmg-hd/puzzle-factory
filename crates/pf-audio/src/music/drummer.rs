//! Plays a kit live, in time with the stems.
//!
//! The drummer walks the grid of the tune a few milliseconds ahead of the music
//! and strikes the pieces on exact frames. How much of the kit is there is one
//! number, its presence, which rises after a start and falls after a stop, and
//! may turn around anywhere. First comes what rustles, softly, then the pulse,
//! then everything else. Once the kit is complete the heat decides which lanes
//! play, and fills close the phrases.

use super::MUSIC_RATE;
use super::drums::{
    Drum, DrumScore, FULL, Group, Kit, LIGHT, RUN, STEPS_PER_BAR, STEPS_PER_BEAT, openness,
};
use super::glide::{Ramp, equal_power};
use super::render::{AROUND, ThemeAudio, nearness};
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
/// Different strokes on one step.
const AT_ONCE: usize = 12;
/// Ends of an open hat under a closed one, and of everything under a fanfare.
const CHOKE_SECS: f32 = 0.02;
const CUT_SECS: f32 = 0.05;
const BEATS_PER_BAR: u64 = (STEPS_PER_BAR / STEPS_PER_BEAT) as u64;
/// The kit needs this many beats to come in and to go.
const RISE_BEATS: f32 = 8.0;
const FALL_BEATS: f32 = 7.0;
/// Once it is complete it plays on for so many beats before the first fill, which
/// would sound like the arrival that a smooth entrance must not have.
const PLAIN_BEATS: f64 = 8.0;

/// How much of the kit is there, from 0 to 1, as a line over time.
#[derive(Clone, Copy)]
struct Presence {
    value: f32,
    /// Frame at which `value` is right.
    at: u64,
    rising: bool,
    /// Change per frame.
    slope: f32,
}

/// Parts of the kit with a gain of their own: the three groups and the lead-in.
const SHARES: usize = 4;
const LEAD_IN: usize = 3;

impl Presence {
    fn still(value: f32) -> Self {
        Self {
            value,
            at: 0,
            rising: value > 0.0,
            slope: 0.0,
        }
    }

    fn at(&self, frame: u64) -> f32 {
        let elapsed = frame.saturating_sub(self.at) as f32;
        let change = self.slope * elapsed;
        (self.value + if self.rising { change } else { -change }).clamp(0.0, 1.0)
    }

    fn turn(&mut self, rising: bool, now: u64, frames_per_beat: f64) {
        self.value = self.at(now);
        self.at = now;
        self.rising = rising;
        let beats = if rising { RISE_BEATS } else { FALL_BEATS };
        self.slope = 1.0 / (beats * frames_per_beat as f32);
    }

    /// The frame from which on all of the kit is there, if it stays.
    fn complete_from(&self) -> Option<u64> {
        if !self.rising {
            None
        } else if self.value >= 1.0 {
            Some(self.at)
        } else {
            Some(self.at + ((1.0 - self.value) / self.slope) as u64)
        }
    }

    /// Gains of the groups and of the lead-in.
    fn shares(&self, frame: u64) -> [f32; SHARES] {
        let at = self.at(frame);
        if at <= 0.0 && !self.rising {
            return [0.0; SHARES];
        }
        // The first stroke answers the button and must be heard.
        let first = if self.rising { 0.13 } else { 0.0 };
        [
            equal_power((at + first) / 0.7),
            equal_power((at - 0.2) / 0.55),
            equal_power((at - 0.42) / 0.55),
            // Swells and makes way again.
            equal_power((at + first) / 0.35) * equal_power((1.0 - at) / 0.6),
        ]
    }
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
    presence: Presence,
    heat: f32,
    wanted: f32,
    /// The next half bar gets the strokes of a landing.
    accent: bool,
    /// Expected loudness of the shares at full gain, as mean weighted power.
    power: [f32; SHARES],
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
            presence: Presence::still(0.0),
            heat: 0.0,
            wanted: 0.0,
            accent: false,
            power: [0.0; SHARES],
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
        self.presence = Presence::still(f32::from(heat > 0.0));
        self.measure(now);
    }

    /// Sets how much to play. The first heat brings the kit in, none at all sends
    /// it away.
    pub fn follow(&mut self, heat: f32, now: u64) {
        self.wanted = heat;
        let rising = heat > 0.0;
        if rising != self.presence.rising {
            self.presence.turn(rising, now, self.frames_per_beat());
        }
        if self.presence.at(now) < 1.0 {
            // Until the kit is complete, and when it goes, the plain groove is
            // enough.
            let plain = if rising { self.wanted } else { self.heat };
            self.heat = plain.min(RUN);
        }
        self.accent &= rising;
        self.measure(now);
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
        self.presence = Presence::still(0.0);
        self.wanted = 0.0;
    }

    /// Celebrates a goal at the next half bar and leaves room for its chime.
    pub fn cheer(&mut self, now: u64) {
        self.accent = self.presence.rising && self.presence.at(now) >= 1.0;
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

    /// Loudness to expect at `now`, as mean weighted power.
    pub fn power(&self, now: u64) -> f32 {
        let shares = self.presence.shares(now);
        let loudness = loudness(&self.audio.kit.score, self.heat);
        let power = shares.iter().zip(self.power).map(|(g, p)| g * g * p);
        power.sum::<f32>() * loudness * loudness
    }

    /// Whether the kit has left, or never came.
    pub fn is_silent(&self, now: u64) -> bool {
        self.presence.at(now) <= 0.0
    }

    /// Gain of the pulse, which stands for the kit.
    pub fn gain(&self, now: u64) -> f32 {
        self.presence.shares(now)[Group::Low as usize]
    }

    /// Adds up what the bars around `now` contain.
    fn measure(&mut self, now: u64) {
        let audio = Arc::clone(&self.audio);
        let kit = &audio.kit;
        let beat = self.beat_at(now) as u64;
        let form = u64::from(kit.score.bars.max(1)) * BEATS_PER_BAR;
        let (mut power, mut weights) = ([0.0f32; SHARES], 0.0);
        for offset in 0..=2 * AROUND {
            let weight = nearness(offset.abs_diff(AROUND));
            weights += weight;
            let beat = (beat + form + offset as u64 - AROUND as u64) % form;
            for step in beat * u64::from(STEPS_PER_BEAT)..(beat + 1) * u64::from(STEPS_PER_BEAT) {
                self.strokes(kit, step, now, |share, drum, velocity| {
                    let piece = kit.score.piece(drum);
                    let energy = piece.map_or(0.0, |piece| kit.energy(piece, velocity));
                    power[share] += weight * energy;
                });
            }
        }
        let seconds = self.frames_per_beat() as f32 / MUSIC_RATE as f32;
        self.power = power.map(|p| p / (weights * seconds));
    }

    /// Everything written for a step but the accents, with its share, as it is
    /// played at a frame.
    fn strokes(&self, kit: &Kit, step: u64, at: u64, mut stroke: impl FnMut(usize, Drum, f32)) {
        let score = &kit.score;
        let column = (step % u64::from(STEPS_PER_BAR)) as u32;
        let bar = (step / u64::from(STEPS_PER_BAR)) as u32 % score.bars.max(1);
        let mut strike = |share, drum, velocity| {
            if velocity > 0.0 {
                stroke(share, drum, velocity);
            }
        };
        let plain = (PLAIN_BEATS * self.frames_per_beat()) as u64;
        let settled = self
            .presence
            .complete_from()
            .is_some_and(|from| from + plain <= at);
        let fill = score
            .fill_of(bar)
            .filter(|_| settled && self.heat >= RUN)
            .filter(|fill| column >= STEPS_PER_BAR - fill.beats * STEPS_PER_BEAT);
        if let Some(fill) = fill {
            for (drum, row) in &fill.rows {
                strike(drum.group() as usize, *drum, row[column as usize]);
            }
            return;
        }
        for lane in &score.lanes {
            if lane.heat.contains(&self.heat) && lane.during.contains(&bar) {
                let row = &lane.bars[bar as usize % lane.bars.len()];
                strike(lane.drum.group() as usize, lane.drum, row[column as usize]);
            }
        }
        if self.presence.at(at) < 1.0 {
            for (drum, row) in &score.lead_in {
                strike(LEAD_IN, *drum, row[column as usize]);
            }
        }
    }

    /// Strikes what one step asks for.
    fn read(&mut self, step: u64, now: u64) {
        let at = self.frame(step);
        let shares = self.presence.shares(at);
        if shares == [0.0; SHARES] {
            return;
        }
        let complete = self.presence.at(at) >= 1.0;
        let audio = Arc::clone(&self.audio);
        let kit = &audio.kit;
        let column = (step % u64::from(STEPS_PER_BAR)) as u32;
        // More comes in at any half bar, less only with a new bar.
        let new_bar = column == 0 || (column == STEPS_PER_BAR / 2 && self.wanted > self.heat);
        if new_bar && complete && self.wanted > 0.0 {
            self.heat = self.wanted;
        }
        let mut accented = false;
        if column.is_multiple_of(STEPS_PER_BAR / 2) && std::mem::take(&mut self.accent) {
            accented = true;
            for (drum, velocity) in &kit.score.landing {
                self.strike(kit, *drum, *velocity, 1.0, step, now);
            }
        }
        let mut struck = [(Drum::Kick, 0.0, 0.0); AT_ONCE];
        let mut count = 0;
        self.strokes(kit, step, at, |share, drum, velocity| {
            let landed = accented && kit.score.landing.iter().any(|(d, _)| *d == drum);
            if let Some(slot) = struck.get_mut(count).filter(|_| !landed) {
                *slot = (drum, velocity, shares[share]);
                count += 1;
            }
        });
        for (drum, velocity, share) in struck.into_iter().take(count) {
            self.strike(kit, drum, velocity, share, step, now);
        }
    }

    fn strike(&mut self, kit: &Kit, drum: Drum, velocity: f32, share: f32, step: u64, now: u64) {
        let Some(piece) = kit.score.piece(drum).filter(|_| share > 0.0) else {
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
            gain: velocity * share * loudness(&kit.score, self.heat) * kit.takes[piece][take].gain,
            // One played softly on its way in is duller as well.
            open: openness(velocity * share.sqrt()),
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
    }

    /// Overwrites `out`, whose first frame is at `now`, with the drums.
    pub fn fill(&mut self, out: &mut [f32], now: u64) {
        out.fill(0.0);
        let end = now + (out.len() / 2) as u64;
        while self.frame(self.cursor) <= end + AHEAD {
            let step = self.cursor;
            self.cursor += 1;
            self.read(step, now);
            if step.is_multiple_of(u64::from(STEPS_PER_BEAT)) {
                self.measure(now);
            }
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
    0.75 + 0.2 * ((heat - RUN) / (FULL - RUN)).clamp(0.0, 1.0)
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
    use crate::music::{MusicTheme, loudness, themes};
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
            entries: Vec::new(),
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

    /// Power of each beat after a frame.
    fn beats(audio: &ThemeAudio, out: &[[f32; 2]], from: u64, count: usize) -> Vec<f32> {
        let beat = (60.0 / audio.bpm * RATE as f32) as usize;
        let beats = out[from as usize..].chunks(beat).take(count);
        beats.map(power).collect()
    }

    #[test]
    fn drums_answer_the_start_at_once_but_softly() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            for start in (0..24).map(|i| 40_000 + i * 2_711) {
                let out = play(&audio, &[(start, RUN)], start + 6 * RATE);
                let from = start as usize;
                assert_eq!(peak(&out[..from]), 0.0, "{theme:?} drums while building");
                let first = peak(&out[from..from + RATE as usize * 3 / 10]);
                assert!(first > 0.006, "{theme:?} from {start} is late: {first}");
                let later = peak(&out[from + 3 * RATE as usize..]);
                assert!(first < 0.45 * later, "{theme:?} from {start} begins loudly");
                // It takes more than a bar until all of it is there.
                let beats = beats(&audio, &out, start, 12);
                let full = beats[8..].iter().sum::<f32>() / 4.0;
                assert!(beats[0] < 0.25 * full, "{theme:?}: {beats:?}");
                assert!(beats[0] + beats[1] < 0.9 * full, "{theme:?}: {beats:?}");
                assert!(beats[6] + beats[7] > 0.8 * full, "{theme:?}: {beats:?}");
            }
        }
    }

    /// Two bars to come in and two plain ones, wherever the form stands.
    #[test]
    fn the_first_fill_waits_until_the_kit_has_settled() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            let score = &audio.kit.score;
            let grid = Drummer::new(Arc::clone(&audio), 0.0);
            // What the lanes ask for on a step, whatever fill there is.
            let written = |step: u64, drum: Drum, velocity: f32| {
                let column = (step % u64::from(STEPS_PER_BAR)) as usize;
                let bar = (step / u64::from(STEPS_PER_BAR)) as usize % score.bars as usize;
                let lanes = score.lanes.iter();
                let lanes = lanes.map(|l| (l.drum, l.bars[bar % l.bars.len()][column]));
                let lead_in = score.lead_in.iter().map(|(d, row)| (*d, row[column]));
                lanes.chain(lead_in).any(|s| s == (drum, velocity))
            };
            for bar in 0..8 {
                let start = grid.frame(bar * u64::from(STEPS_PER_BAR) + 3);
                let mut drummer = Drummer::new(Arc::clone(&audio), 0.0);
                drummer.follow(RUN, start);
                let beats = f64::from(RISE_BEATS) + PLAIN_BEATS;
                let settled = start + (beats * grid.frames_per_beat()) as u64;
                let first = bar * u64::from(STEPS_PER_BAR) + 4;
                let steps = (first..).map(|step| (step, grid.frame(step)));
                for (step, at) in steps.take_while(|(_, at)| *at + 10 < settled) {
                    drummer.strokes(&audio.kit, step, at, |_, drum, velocity| {
                        assert!(written(step, drum, velocity), "{theme:?}: {drum:?}, {step}");
                    });
                }
            }
        }
    }

    #[test]
    fn a_stop_thins_out_without_a_final_stroke() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            for stop in (0..12).map(|i| 200_000 + i * 5_417) {
                let out = play(&audio, &[(0, 0.7), (stop, 0.0)], stop + 7 * RATE);
                let beats = beats(&audio, &out, stop, 12);
                let before = power(&out[stop as usize - 3 * RATE as usize..stop as usize]);
                // Nothing sticks out on the way, and it does not fall into a hole.
                let loudest = beats.iter().fold(0.0f32, |a, b| a.max(*b));
                assert!(
                    loudest < 3.5 * before,
                    "{theme:?}: {beats:?}, {before} before"
                );
                assert!(beats[0] + beats[1] > 0.3 * before, "{theme:?}: {beats:?}");
                assert!(beats[4] + beats[5] < 0.7 * before, "{theme:?}: {beats:?}");
                assert!(beats[7] < 0.05 * before, "{theme:?}: {beats:?}");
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
    fn the_way_in_and_out_can_turn_around_anywhere() {
        let audio = drums_of(MusicTheme::Clockwork);
        let mut drummer = Drummer::new(audio, 0.0);
        let (mut now, mut last) = (0, 0.0f32);
        for (wait, heat) in [(0.7, 0.6), (0.4, 0.0), (0.2, 0.6), (3.5, 0.0), (1.1, 0.6)] {
            drummer.follow(heat, now);
            assert!((drummer.presence.at(now) - last).abs() < 1e-5);
            let until = now + (wait * RATE as f32) as u64;
            last = drummer.presence.at(until);
            assert_eq!(last > drummer.presence.at(now), heat > 0.0);
            now = until;
        }
        assert!(last > 0.0 && last < 1.0);
    }

    /// The balance of the director relies on it.
    #[test]
    fn the_expected_loudness_is_right() {
        for theme in MusicTheme::ALL {
            let audio = drums_of(theme);
            for heat in [LIGHT, RUN, 0.6, 0.9] {
                let mut drummer = Drummer::new(Arc::clone(&audio), heat);
                let (mut out, mut expected, mut blocks) = (Vec::new(), 0.0, 0.0);
                for now in (0..RATE * 30).step_by(256) {
                    let mut buffer = [0.0; 512];
                    drummer.fill(&mut buffer, now);
                    out.extend_from_slice(buffer.as_chunks::<2>().0);
                    expected += drummer.power(now);
                    blocks += 1.0;
                }
                let measured = loudness::track(&out, out.len(), 1)[0];
                let off = loudness::lufs(expected / blocks) - measured;
                assert!(off.abs() < 1.0, "{theme:?} at {heat} is off by {off} LU");
            }
        }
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
