//! Renders scores to seamless, phase-locked stems with tono.
//!
//! Each layer becomes one 16-bit loop. The tail that rings past the loop end
//! (reverb, releases) is folded back onto the start, which makes the seam
//! inaudible by construction instead of hiding it under a crossfade.

use super::arrange::{Part, chord_at, voice_lead};
use super::drums::Kit;
use super::layers::{TONE_DARK, tone_split};
use super::loudness::{self, Weighting};
use super::notation::{Chord, Event};
use super::pack::{Cursor, Packed};
use super::room::add_room;
use super::score::{BEATS_PER_BAR, Layer, Score};
use super::{MUSIC_RATE, MusicTheme, SOLVED_ENTER, themes};
use anyhow::{Result, anyhow};
use std::sync::atomic::{AtomicUsize, Ordering};
use tono_core::adaptive::Stinger;
use tono_core::catalog::{Brass, Mallets, Strings};
use tono_core::dsl::{SeqNote, SeqWave, Value};
use tono_core::song::{CompileOptions, Song};

/// Seconds that may ring past the loop end.
const TAIL_SECS: f32 = 2.5;
/// Keeps tono's peak protection from ever rescaling a layer, which would
/// change the balance between layers. Undone by the stem gain.
const HEADROOM: f32 = 0.2;
/// Plucked strings are tuned to a whole number of samples, so they are
/// rendered at a multiple of the rate and decimated to stay in tune.
const PLUCK_OVERSAMPLING: u32 = 3;
/// Peak level of the chimes, which play on top of the loop.
const CUE_PEAK: f32 = 0.36;
/// Loudest moment of the fanfare in LUFS, a little above a machine that runs.
const FANFARE_LUFS: f32 = -14.8;
const PLUCK_DRIVE: f32 = 7.0;
/// Loudness of a full arrangement without the drums and the solved layer.
const TARGET_RMS_DB: f32 = -18.5;

/// One layer as a loop.
pub struct Stem {
    pub name: &'static str,
    pub enter: f32,
    pub data: Packed,
    /// Linear gain that restores the mix level.
    pub gain: f32,
    /// Loudness around each beat as mean weighted power, first with the tone of
    /// the building phase, then with the full one.
    power: Vec<[f32; 2]>,
}

impl Stem {
    /// Loudness around a beat as mean weighted power. `bright` goes from the
    /// tone of the building phase to the full one.
    pub fn power_at(&self, beat: f64, bright: f32) -> f32 {
        let count = self.power.len().max(1);
        let at = |beat: usize| {
            let [dark, full] = self.power.get(beat % count).copied().unwrap_or_default();
            dark + (full - dark) * bright
        };
        let (here, part) = (beat.max(0.0) as usize, beat.max(0.0).fract() as f32);
        at(here) + (at(here + 1) - at(here)) * part
    }

    /// One stereo frame at mix level. `cursor` belongs to this stem.
    pub fn frame(&self, cursor: &mut Cursor, index: usize) -> (f32, f32) {
        let [left, right] = cursor.frame(&self.data, index);
        (f32::from(left) * self.gain, f32::from(right) * self.gain)
    }
}

/// A rendered theme, shared between the cache and the player.
pub struct ThemeAudio {
    pub theme: MusicTheme,
    pub bpm: f32,
    pub frames: usize,
    pub beats: u32,
    /// Beats at which the melody may come in, see [`entries`].
    pub entries: Vec<f32>,
    pub stems: Vec<Stem>,
    pub kit: Kit,
    pub cues: Cues,
}

/// Pre-rendered one-shots in the key of the theme.
pub struct Cues {
    /// One goal chime per beat of harmony: `goal[goal_by_beat[beat]]`.
    pub goal: Vec<Stinger>,
    /// A single soft note, for placing a part. Indexed like `goal`.
    pub placed: Vec<Stinger>,
    pub goal_by_beat: Vec<u8>,
    pub solved: Stinger,
    /// Length of the solved fanfare before the loop restarts.
    pub solved_beats: u32,
}

impl ThemeAudio {
    pub fn bytes(&self) -> usize {
        let stems: usize = self.stems.iter().map(|s| s.data.bytes()).sum();
        let cues: usize = self
            .cues
            .goal
            .iter()
            .chain(&self.cues.placed)
            .chain([&self.cues.solved])
            .map(|s| s.frames() * 8)
            .sum();
        stems + cues + self.kit.bytes()
    }
}

/// What one thread rendered: numbered stems, and perhaps the cues and the kit.
#[derive(Default)]
struct Share {
    stems: Vec<(usize, Stem)>,
    cues: Option<Cues>,
    kit: Option<Kit>,
}

/// Renders a theme on two threads. `cancelled` is polled between layers so that
/// a newer request does not wait for a theme nobody wants anymore.
pub fn render_theme(
    theme: MusicTheme,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Option<ThemeAudio>> {
    let score = themes::score(theme)?;
    let layers = &score.layers;
    let next = AtomicUsize::new(0);
    // Each thread takes the next job until none is left; the jobs after the last
    // layer render the cues and the kit.
    let work = || -> Result<Share> {
        let mut share = Share::default();
        while !cancelled() {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if let Some(layer) = layers.get(index) {
                let (left, right) = render_layer(&score, layer, index as u64)?;
                let power = beat_powers(&left, &right, score.beats() as usize);
                share
                    .stems
                    .push((index, quantise(layer, &left, &right, power)));
            } else if index == layers.len() {
                share.cues = Some(render_cues(&score)?);
            } else if index == layers.len() + 1 {
                share.kit = Some(Kit::render(score.drums.clone())?);
            } else {
                break;
            }
        }
        Ok(share)
    };
    let (ours, theirs) = std::thread::scope(|scope| {
        let helper = scope.spawn(work);
        (
            work(),
            helper
                .join()
                .unwrap_or_else(|_| Err(anyhow!("a render thread panicked"))),
        )
    });
    let (ours, theirs) = (ours?, theirs?);
    let mut stems = ours.stems;
    stems.extend(theirs.stems);
    let (Some(cues), Some(kit)) = (ours.cues.or(theirs.cues), ours.kit.or(theirs.kit)) else {
        return Ok(None);
    };
    if stems.len() < layers.len() {
        return Ok(None);
    }
    stems.sort_by_key(|(index, _)| *index);
    let mut stems: Vec<Stem> = stems.into_iter().map(|(_, stem)| stem).collect();
    let level = 10f32.powf(TARGET_RMS_DB / 20.0) / level(&stems).max(1e-6);
    for stem in &mut stems {
        stem.gain *= level;
        for power in stem.power.iter_mut().flatten() {
            *power *= level * level;
        }
    }
    let frames = loop_frames(&score);
    Ok(Some(ThemeAudio {
        theme,
        bpm: score.bpm,
        frames,
        beats: score.beats() as u32,
        entries: entries(&score.lead),
        stems,
        kit,
        cues,
    }))
}

/// RMS of all layers but the solved one playing together.
fn level(stems: &[Stem]) -> f32 {
    let stems: Vec<&Stem> = stems.iter().filter(|s| s.enter < SOLVED_ENTER).collect();
    let frames = stems.first().map_or(0, |s| s.data.frames());
    let mut cursors: Vec<Cursor> = stems.iter().map(|_| Cursor::default()).collect();
    let mut energy = 0.0f64;
    for frame in 0..frames {
        let (mut left, mut right) = (0.0f32, 0.0f32);
        for (stem, cursor) in stems.iter().zip(&mut cursors) {
            let (l, r) = stem.frame(cursor, frame);
            left += l;
            right += r;
        }
        energy += f64::from(left * left + right * right);
    }
    (0.5 * energy / frames.max(1) as f64).sqrt() as f32
}

/// Half the time over which the loudness is averaged, in beats. The whole is a
/// little more than the three seconds of the short-term loudness.
pub const AROUND: usize = 3;

/// Weight of something so many beats away.
pub fn nearness(beats: usize) -> f32 {
    1.0 - beats as f32 / (AROUND + 1) as f32
}

/// Weighted power around each beat of a loop, with the tone of the building
/// phase and with the full one.
fn beat_powers(left: &[f32], right: &[f32], beats: usize) -> Vec<[f32; 2]> {
    let (mut dark, mut full) = (Weighting::new(), Weighting::new());
    let (split, mut low) = (tone_split(), [0.0f32; 2]);
    let mut sums = vec![[0.0f64; 2]; beats.max(1)];
    for (i, (l, r)) in left.iter().zip(right).enumerate() {
        let frame = [*l, *r];
        let muffled = [0, 1].map(|side| {
            low[side] += split * (frame[side] - low[side]);
            low[side] + (frame[side] - low[side]) * TONE_DARK
        });
        let sum = &mut sums[i * beats / left.len()];
        sum[0] += dark.power(muffled);
        sum[1] += full.power(frame);
    }
    let count = sums.len();
    let share = count as f64 / left.len().max(1) as f64;
    (0..count)
        .map(|beat| {
            let (mut around, mut weights) = ([0.0f64; 2], 0.0);
            for offset in 0..=2 * AROUND {
                let weight = f64::from(nearness(offset.abs_diff(AROUND)));
                let sum = sums[(beat + offset + AROUND * count - AROUND) % count];
                around[0] += weight * sum[0] * share;
                around[1] += weight * sum[1] * share;
                weights += weight;
            }
            around.map(|power| (power / weights) as f32)
        })
        .collect()
}

/// Beats at which a melody can come in without falling into the house: the
/// first note of a bar after a rest or a held note, or of any phrase of two bars.
pub fn entries(lead: &[Event]) -> Vec<f32> {
    let bar = |beat: f32| (beat / BEATS_PER_BAR as f32) as u32;
    let mut entries = Vec::new();
    let mut last: Option<&Event> = None;
    for note in lead {
        let begins = last.is_none_or(|l| bar(l.beat) != bar(note.beat));
        let breath = last.is_none_or(|l| {
            l.beats >= 1.0 || note.beat - l.beat - l.beats >= 0.4 || bar(note.beat) % 2 == 0
        });
        if begins && breath {
            entries.push(note.beat);
        }
        last = Some(note);
    }
    entries
}

fn loop_frames(score: &Score) -> usize {
    (f64::from(score.beats()) * 60.0 / f64::from(score.bpm) * f64::from(MUSIC_RATE)).round()
        as usize
}

/// Renders one layer as a stereo loop at [`MUSIC_RATE`].
pub fn render_layer(score: &Score, layer: &Layer, seed: u64) -> Result<(Vec<f32>, Vec<f32>)> {
    let frames = loop_frames(score);
    let (mut left, mut right) = render_parts(
        &layer.parts,
        score.bpm,
        frames + tail_frames(),
        frames,
        seed,
    )?;
    for channel in [&mut left, &mut right] {
        for i in frames..channel.len() {
            channel[i % frames] += channel[i];
        }
        channel.truncate(frames);
        channel.shrink_to_fit();
    }
    Ok((left, right))
}

fn tail_frames() -> usize {
    (TAIL_SECS * MUSIC_RATE as f32) as usize
}

/// Plays the parts from the first beat and mixes them in a shared room. The
/// level of a part is its mean over `reference_frames`.
fn render_parts(
    parts: &[Part],
    bpm: f32,
    frames: usize,
    reference_frames: usize,
    seed: u64,
) -> Result<(Vec<f32>, Vec<f32>)> {
    let (mut left, mut right, mut send) = (
        vec![0.0f32; frames],
        vec![0.0f32; frames],
        vec![0.0f32; frames],
    );
    let frames_per_beat = 60.0 / bpm * MUSIC_RATE as f32;
    for (index, part) in parts.iter().enumerate() {
        let sheet = Sheet::render(part, bpm, seed.wrapping_mul(31).wrapping_add(index as u64))?;
        let energy: f64 = part
            .hits
            .iter()
            .zip(&sheet.cells)
            .map(|(hit, cell)| {
                let notes = &sheet.samples[cell.start..cell.start + cell.frames];
                let sum: f64 = notes.iter().map(|&x| f64::from(x * x)).sum();
                sum * f64::from(hit.velocity / cell.level).powi(2)
            })
            .sum();
        let fader = 10f32.powf(part.level / 20.0)
            / (energy / reference_frames as f64).sqrt().max(1e-6) as f32;
        for (hit, cell) in part.hits.iter().zip(&sheet.cells) {
            let gain = fader * hit.velocity / cell.level;
            // Equal-power panning, unity in the centre.
            let angle = (part.pan_of(hit.midi) + 1.0) * std::f32::consts::FRAC_PI_4;
            let (pan_l, pan_r) = (
                angle.cos() * std::f32::consts::SQRT_2,
                angle.sin() * std::f32::consts::SQRT_2,
            );
            let start = (hit.beat * frames_per_beat).round().max(0.0) as usize;
            let notes = &sheet.samples[cell.start..cell.start + cell.frames];
            for (i, x) in (start..frames).zip(notes) {
                left[i] += x * gain * pan_l;
                right[i] += x * gain * pan_r;
                send[i] += x * gain * part.room;
            }
        }
    }
    if parts.iter().any(|p| p.room > 0.0) {
        add_room(&send, &mut left, &mut right);
    }
    Ok((left, right))
}

/// Every distinct note of a part, rendered once.
///
/// Accompaniments repeat the same few notes for a minute. Synthesising each of
/// them a single time and placing copies cuts the render time to a fraction.
pub(super) struct Sheet {
    samples: Vec<f32>,
    /// One entry per hit of the part.
    cells: Vec<Cell>,
}

#[derive(Clone, Copy)]
struct Cell {
    start: usize,
    frames: usize,
    /// Velocity the note was synthesised with. Timbre follows velocity in
    /// steps; the loudness in between is a plain gain.
    level: f32,
}

/// Length of one step on the sheet.
const SHEET_STEP_SECS: f32 = 0.01;
const LEVELS: [f32; 3] = [0.5, 0.75, 1.0];
/// Noise-based drums get several takes so that repeats do not sound cloned.
const DRUM_TAKES: usize = 3;

impl Sheet {
    pub(super) fn into_samples(self) -> Vec<f32> {
        self.samples
    }

    pub(super) fn render(part: &Part, bpm: f32, seed: u64) -> Result<Self> {
        let oversampling = if part.voice.wave == SeqWave::Pluck {
            PLUCK_OVERSAMPLING
        } else {
            1
        };
        let rate = MUSIC_RATE * oversampling;
        let step_frames = (SHEET_STEP_SECS * MUSIC_RATE as f32) as usize;
        let is_kit = part.voice.wave == SeqWave::Kit;

        let mut keys: Vec<(u8, u32, usize, usize)> = Vec::new();
        let mut steps: Vec<u32> = vec![0];
        let mut cells = Vec::with_capacity(part.hits.len());
        for (index, hit) in part.hits.iter().enumerate() {
            // tono fits the release inside the note. Lengthen the note so that
            // the release begins where the player lets go.
            let secs = hit.beats * 60.0 / bpm + part.voice.env.r;
            let length = (secs / SHEET_STEP_SECS).ceil().max(2.0) as u32;
            let level = LEVELS
                .iter()
                .position(|&l| hit.velocity <= l)
                .unwrap_or(LEVELS.len() - 1);
            let key = (
                hit.midi,
                length,
                level,
                if is_kit { index % DRUM_TAKES } else { 0 },
            );
            let slot = keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                keys.push(key);
                let end = steps[steps.len() - 1] + length;
                steps.push(end);
                keys.len() - 1
            });
            cells.push(Cell {
                start: steps[slot] as usize * step_frames,
                frames: length as usize * step_frames,
                level: LEVELS[level],
            });
        }

        // 100 beats per minute with 60 steps per beat gives 10 ms steps.
        let mut song = Song::new("sheet", 100.0).with_seed(seed);
        song.steps_per_beat = 60;
        song.add_voice("voice", &part.voice);
        for track in &mut song.tracks {
            track.gain = HEADROOM;
            track.pan = 0.0;
            track.humanize = None;
            track.notes = keys
                .iter()
                .zip(&steps)
                .map(|(&(midi, len, level, _), &step)| SeqNote {
                    step,
                    len,
                    pitch: match part.voice.wave {
                        SeqWave::Pluck => Value::Const(pluck_pitch(
                            midi,
                            rate,
                            part.voice.voice.pluck_tone.unwrap_or(0.0),
                        )),
                        _ => Value::Note(format!("midi:{midi}")),
                    },
                    gain: LEVELS[level],
                })
                .collect();
        }
        let options = CompileOptions {
            sample_rate: Some(rate),
            ..CompileOptions::default()
        };
        let mut program = song
            .compile(&options)
            .map_err(|e| anyhow!("{}: {e:?}", part.voice.name))?;
        program.doc.duration = steps[steps.len() - 1] as f32 * SHEET_STEP_SECS;
        let mut samples = program.render_mono();
        if oversampling > 1 {
            samples = decimate(&samples, oversampling as usize);
        }
        samples.iter_mut().for_each(|x| *x /= HEADROOM);
        soften(&mut samples, part.tone);
        if part.voice.wave == SeqWave::Pluck {
            // The string model starts with a burst far louder than the note
            // that follows. Saturate it to a soft pick stroke.
            samples
                .iter_mut()
                .for_each(|x| *x = (*x * PLUCK_DRIVE).tanh() / PLUCK_DRIVE);
        }
        samples.resize(steps[steps.len() - 1] as usize * step_frames, 0.0);
        Ok(Self { samples, cells })
    }
}

/// Two gentle one-pole low-passes.
fn soften(samples: &mut [f32], cutoff: f32) {
    if !cutoff.is_finite() {
        return;
    }
    let k = 1.0 - (-std::f32::consts::TAU * cutoff / MUSIC_RATE as f32).exp();
    let (mut first, mut second) = (0.0f32, 0.0f32);
    for x in samples {
        first += k * (*x - first);
        second += k * (first - second);
        *x = second;
    }
}

fn hertz(midi: u8) -> f32 {
    440.0 * 2f32.powf((f32::from(midi) - 69.0) / 12.0)
}

/// The string model is a delay line of `rate / pitch` whole samples followed
/// by a damping filter with a small delay of its own. Ask for the pitch whose
/// line plus filter comes closest to the wanted period.
fn pluck_pitch(midi: u8, rate: u32, tone: f32) -> f32 {
    let bright = tone.max(0.0);
    let damp = (-tone).max(0.0);
    let filter_delay = (0.5 - 0.5 * bright) + (1.0 - damp) * f32::from(damp > 0.0);
    let period = (rate as f32 / hertz(midi) - filter_delay).round().max(2.0);
    rate as f32 / period
}

/// Low-pass filters and keeps every `factor`-th sample.
fn decimate(input: &[f32], factor: usize) -> Vec<f32> {
    let half = 12 * factor;
    let cutoff = 0.92 / factor as f32;
    let mut kernel: Vec<f32> = (0..=2 * half)
        .map(|i| {
            let x = i as f32 - half as f32;
            let sinc = if x == 0.0 {
                cutoff
            } else {
                (std::f32::consts::PI * cutoff * x).sin() / (std::f32::consts::PI * x)
            };
            let window = 0.5 + 0.5 * (std::f32::consts::PI * x / (half as f32 + 1.0)).cos();
            sinc * window
        })
        .collect();
    let sum: f32 = kernel.iter().sum();
    kernel.iter_mut().for_each(|k| *k /= sum);
    (0..input.len() / factor)
        .map(|n| {
            let centre = n * factor;
            let first = centre.saturating_sub(half);
            let last = (centre + half).min(input.len() - 1);
            input[first..=last]
                .iter()
                .zip(&kernel[first + half - centre..])
                .map(|(x, k)| x * k)
                .sum()
        })
        .collect()
}

fn quantise(layer: &Layer, left: &[f32], right: &[f32], power: Vec<[f32; 2]>) -> Stem {
    let peak = peak(left, right);
    let mono = left
        .iter()
        .zip(right)
        .all(|(l, r)| (l - r).abs() < peak * 1e-4);
    let scale = f32::from(i16::MAX) / peak;
    let convert = |x: f32| (x * scale).round() as i16;
    let data: Vec<i16> = if mono {
        left.iter().map(|&x| convert(x)).collect()
    } else {
        left.iter()
            .zip(right)
            .flat_map(|(&l, &r)| [convert(l), convert(r)])
            .collect()
    };
    Stem {
        name: layer.name,
        enter: layer.enter,
        data: Packed::new(&data, if mono { 1 } else { 2 }),
        gain: peak / 32768.0,
        power,
    }
}

fn render_cues(score: &Score) -> Result<Cues> {
    let mut kinds: Vec<&Chord> = Vec::new();
    let mut goal_by_beat = Vec::new();
    for beat in 0..score.beats() as u32 {
        let chord = chord_at(&score.chords, beat as f32);
        let same = |k: &&Chord| k.root == chord.root && k.quality == chord.quality;
        let index = kinds.iter().position(same).unwrap_or_else(|| {
            kinds.push(chord);
            kinds.len() - 1
        });
        goal_by_beat.push(index as u8);
    }
    let goal = goal_chimes(&kinds)?;
    let placed = placed_notes(&kinds)?;
    let (parts, solved_beats) = fanfare(score);
    let secs = solved_beats as f32 * 60.0 / score.bpm + 1.6;
    let solved = cue(&parts, score.bpm, secs)?;
    Ok(Cues {
        goal,
        placed,
        goal_by_beat,
        solved,
        solved_beats,
    })
}

/// Renders parts to a one-shot with a faded tail and a set loudness.
fn cue(parts: &[Part], bpm: f32, secs: f32) -> Result<Stinger> {
    let frames = (secs * MUSIC_RATE as f32) as usize;
    let (mut left, mut right) = render_parts(parts, bpm, frames, frames, 7)?;
    let frames: Vec<[f32; 2]> = left.iter().zip(&right).map(|(l, r)| [*l, *r]).collect();
    let rate = MUSIC_RATE as usize;
    let loudest = loudness::track(&frames, rate * 2 / 5, rate / 20)
        .into_iter()
        .fold(f32::NEG_INFINITY, f32::max);
    let peak = peak(&left, &right);
    let level = peak * 10f32.powf((FANFARE_LUFS - loudest) / 20.0);
    Ok(finish_cue(&mut left, &mut right, level.min(0.8)))
}

fn peak(left: &[f32], right: &[f32]) -> f32 {
    left.iter()
        .chain(right)
        .fold(1e-6f32, |peak, x| peak.max(x.abs()))
}

fn finish_cue(left: &mut [f32], right: &mut [f32], level: f32) -> Stinger {
    let peak = peak(left, right);
    let fade = (MUSIC_RATE as usize / 3).min(left.len());
    let start = left.len() - fade;
    for channel in [&mut *left, &mut *right] {
        for (i, sample) in channel.iter_mut().enumerate() {
            let tail = i.saturating_sub(start) as f32 / fade as f32;
            *sample *= level / peak * (1.0 - tail);
        }
    }
    Stinger::from_stereo(left, right)
}

/// Four bright notes rising through each chord. All chimes are rendered in one
/// pass because they share most of their notes.
fn goal_chimes(chords: &[&Chord]) -> Result<Vec<Stinger>> {
    const SLOT_BEATS: f32 = 3.0;
    const BPM: f32 = 120.0;
    let mut bells = Part::new(Mallets::glockenspiel().pan(0.1), -20.0, 0.4);
    let mut wood = Part::new(Mallets::marimba().pan(-0.1), -20.0, 0.3);
    for (slot, chord) in chords.iter().enumerate() {
        let mut notes: Vec<u8> = (76..100)
            .filter(|&n| chord.has_tone(n) && n % 12 != chord.root)
            .take(3)
            .collect();
        let above = notes.last().map_or(84, |n| n + 1);
        notes.push(super::arrange::in_octave(chord.root, above));
        for (i, &note) in notes.iter().enumerate() {
            let at = slot as f32 * SLOT_BEATS + i as f32 / 6.0;
            bells.push(at, 1.2, note, 0.6 + 0.12 * i as f32);
            wood.push(at, 0.4, note - 12, 0.75);
        }
    }
    slots(&[bells, wood], BPM, SLOT_BEATS, chords.len(), CUE_PEAK)
}

/// The third of each chord, plucked once and out of the way of the melody.
fn placed_notes(chords: &[&Chord]) -> Result<Vec<Stinger>> {
    const BPM: f32 = 120.0;
    let mut wood = Part::new(Mallets::marimba(), -20.0, 0.3);
    let mut glow = Part::new(super::score::vibes(), -26.0, 0.4);
    for (slot, chord) in chords.iter().enumerate() {
        let third = chord
            .quality
            .tones
            .iter()
            .copied()
            .find(|t| (3..=5).contains(t))
            .unwrap_or(4);
        let note = super::arrange::in_octave(chord.root + third, 67);
        wood.push(slot as f32 * 1.5, 0.5, note, 0.7);
        glow.push(slot as f32 * 1.5, 0.7, note, 0.5);
    }
    slots(&[wood, glow], BPM, 1.5, chords.len(), 0.5 * CUE_PEAK)
}

/// Renders parts and cuts the result into equally long one-shots.
fn slots(parts: &[Part], bpm: f32, beats: f32, count: usize, level: f32) -> Result<Vec<Stinger>> {
    let slot = (beats * 60.0 / bpm * MUSIC_RATE as f32) as usize;
    let (mut left, mut right) = render_parts(parts, bpm, slot * count, slot * count, 7)?;
    Ok(left
        .chunks_mut(slot)
        .zip(right.chunks_mut(slot))
        .map(|(l, r)| finish_cue(l, r, level))
        .collect())
}

/// Two bars: IV - V - I with a rising flourish, ending on the tonic so that the
/// loop can restart from its first bar.
fn fanfare(score: &Score) -> (Vec<Part>, u32) {
    let names = if score.minor {
        ["m", "", "m"]
    } else {
        ["", "", "69"]
    };
    let steps = [5u8, 7, 0];
    let starts = [(0.0, 1.0), (1.0, 1.0), (2.0, 6.0)];
    let names_of = |class: u8| {
        [
            "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
        ][usize::from(class % 12)]
    };
    let chords: Vec<Chord> = steps
        .iter()
        .zip(names)
        .zip(starts)
        .filter_map(|((step, name), (start, beats))| {
            let symbol = format!("{}{name}", names_of(score.tonic + step));
            let chord = super::notation::chords(&symbol, 4).ok()?.first().copied()?;
            Some(Chord {
                start,
                beats,
                ..chord
            })
        })
        .collect();
    let voicings = voice_lead(&chords, 60, 78);
    let mut brass = Part::new(Brass::section().pan(-0.12), -22.0, 0.35);
    let mut strings = Part::new(Strings::ensemble().pan(0.15), -26.0, 0.4);
    let mut bells = Part::new(Mallets::glockenspiel().pan(0.1), -25.0, 0.5);
    let mut mallets = Part::new(Mallets::marimba().pan(-0.2), -23.0, 0.3);
    let mut bass = Part::new(tono_core::catalog::Bass::finger(), -22.0, 0.0);
    let mut drums = Part::new(super::score::kit(), -25.0, 0.25);
    for (chord, notes) in chords.iter().zip(&voicings) {
        for &note in notes {
            if chord.beats > 1.0 {
                brass.push(chord.start, 0.6, note, 0.85);
                brass.push(chord.start + 1.0, 3.6, note, 0.8);
            } else {
                brass.push(chord.start, 0.8, note, 0.8);
            }
            strings.push(chord.start, chord.beats, note + 12, 0.6);
        }
        bass.push(
            chord.start,
            chord.beats.min(5.0),
            super::arrange::in_octave(chord.root, 36),
            0.85,
        );
    }
    // The run climbs through the chords and tops out on the tonic.
    let mut at = 0.0;
    let mut floor = 67;
    for (chord, count) in chords.iter().zip([4, 4, 6]) {
        for _ in 0..count {
            let note = (floor..108).find(|&n| chord.has_tone(n)).unwrap_or(floor);
            if note > 96 {
                break;
            }
            bells.push(at, 1.4, note, 0.7);
            mallets.push(at, 0.4, note - 12, 0.75);
            floor = note + 1;
            at += 0.25;
        }
        at = chord.end().max(at);
        if chord.beats <= 1.0 {
            at = chord.end();
            floor = floor.saturating_sub(5);
        }
    }
    // The chord twinkles on while the drums lead back into the tune.
    if let Some(home) = chords.last() {
        for (i, at) in [5.0, 5.5, 6.0, 6.5, 7.0].into_iter().enumerate() {
            let tones: Vec<u8> = (76..97).filter(|&n| home.has_tone(n)).collect();
            bells.push(
                at,
                1.2,
                tones[(i * 2 + 1) % tones.len()],
                0.5 - 0.05 * i as f32,
            );
        }
    }
    let pickup = [
        (6.0, 0.3),
        (6.5, 0.35),
        (7.0, 0.5),
        (7.25, 0.4),
        (7.5, 0.6),
        (7.75, 0.7),
    ];
    for (beat, velocity) in pickup {
        drums.push(beat, 0.25, 38, velocity);
    }
    for (beat, note, velocity) in [
        (0.0, 36, 0.9),
        (1.0, 38, 0.6),
        (1.5, 38, 0.5),
        (1.75, 38, 0.65),
        (2.0, 36, 1.0),
        (2.0, 49, 0.6),
        (3.0, 38, 0.7),
        (3.0, 36, 0.7),
    ] {
        drums.push(beat, 0.25, note, velocity);
    }
    (vec![brass, strings, bells, mallets, bass, drums], 8)
}
