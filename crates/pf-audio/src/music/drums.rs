//! The drum kits: how the pieces sound and what they play.
//!
//! Drums do not come as stems. Every piece of a kit is rendered once in a few
//! takes, and the [`Drummer`](super::drummer::Drummer) strikes them live. That
//! takes a fraction of the memory of a loop as long as the tune, and lets the
//! drums enter, fill and stop the moment the machine does.

use super::MUSIC_RATE;
use super::arrange::Part;
use super::loudness::Weighting;
use super::notation;
use super::render::Sheet;
use super::room::add_room;
use crate::sfx::synth::{chain, gain, highpass, hit, lowpass, mix, modes, noise};
use anyhow::{Context, Result, ensure};
use std::ops::Range;
use tono_core::catalog::{Drums, Voice};
use tono_core::dsl::{Node, NoiseColor, SoundDoc};

/// Steps of the drum grid.
pub const STEPS_PER_BEAT: u32 = 4;
pub const STEPS_PER_BAR: u32 = 16;

/// The pieces of the kits. A theme uses some of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drum {
    Kick,
    Snare,
    /// A snare barely touched, or stirred with brushes.
    Ghost,
    Rim,
    Clap,
    Hat,
    /// Rings until the closed hat ends it.
    OpenHat,
    /// Closed with the foot.
    Pedal,
    Ride,
    Crash,
    Shaker,
    LowTom,
    MidTom,
    HighTom,
    /// Conga, struck to ring, and slapped.
    Conga,
    Slap,
    Anvil,
}

/// The kit comes in and goes away in three groups, one after the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// What rustles and ticks: first in, last out.
    Air,
    /// The pulse.
    Low,
    /// All that hits.
    Body,
}

impl Drum {
    pub fn group(self) -> Group {
        match self {
            Self::Hat | Self::OpenHat | Self::Pedal | Self::Ride | Self::Shaker => Group::Air,
            Self::Kick => Group::Low,
            _ => Group::Body,
        }
    }
}

/// Where the sound of a piece comes from.
#[derive(Clone, Debug)]
pub enum Source {
    /// A drum of one of tono's kits, by its General MIDI note.
    Kit(fn() -> Voice, u8),
    Shaker,
    BrushTap,
    BrushSweep,
    /// A hand drum with its pitch in Hz.
    Skin(f32),
    SkinSlap(f32),
    Anvil,
}

/// One instrument of a kit.
#[derive(Clone, Debug)]
pub struct Piece {
    pub drum: Drum,
    pub source: Source,
    /// Peak of the loudest stroke in dBFS.
    pub level: f32,
    pub pan: f32,
    pub room: f32,
    /// Plays faster and higher, or slower and lower.
    pub tune: f32,
    /// Cut-off of a gentle low-pass in Hz.
    pub tone: f32,
    /// Damps the ring to 1/e in this many seconds.
    pub ring: f32,
    /// Saturation. It adds the harmonics by which a small speaker, which plays
    /// nothing below 300 Hz or so, still tells a low drum.
    pub drive: f32,
    /// Different recordings, so that repeated strokes do not sound copied.
    pub takes: usize,
}

impl Piece {
    pub fn new(drum: Drum, source: Source, level: f32) -> Self {
        Self {
            drum,
            source,
            level,
            pan: 0.0,
            room: 0.12,
            tune: 1.0,
            tone: f32::INFINITY,
            ring: f32::INFINITY,
            drive: 0.0,
            takes: 1,
        }
    }

    /// A drum of the acoustic kit.
    pub fn acoustic(drum: Drum, note: u8, level: f32) -> Self {
        Self::new(drum, Source::Kit(Drums::acoustic, note), level)
    }

    pub fn pan(self, pan: f32) -> Self {
        Self { pan, ..self }
    }

    pub fn room(self, room: f32) -> Self {
        Self { room, ..self }
    }

    pub fn tune(self, tune: f32) -> Self {
        Self { tune, ..self }
    }

    pub fn tone(self, tone: f32) -> Self {
        Self { tone, ..self }
    }

    pub fn ring(self, ring: f32) -> Self {
        Self { ring, ..self }
    }

    pub fn drive(self, drive: f32) -> Self {
        Self { drive, ..self }
    }

    pub fn takes(self, takes: usize) -> Self {
        Self { takes, ..self }
    }
}

/// What one piece plays, one bar after the other, while the heat is in a range.
#[derive(Clone, Debug)]
pub struct Lane {
    pub drum: Drum,
    pub heat: Range<f32>,
    /// Bars of the form in which it plays.
    pub during: Range<u32>,
    pub bars: Vec<[f32; STEPS_PER_BAR as usize]>,
}

/// Replaces the end of a bar.
#[derive(Clone, Debug)]
pub struct Fill {
    /// Length in beats.
    pub beats: u32,
    pub rows: Vec<(Drum, [f32; STEPS_PER_BAR as usize])>,
}

/// Heat of the menu, of a machine that runs, and of a solved level. Lanes that
/// begin at `LIGHT` also accompany the menu.
pub const LIGHT: f32 = 0.3;
pub const RUN: f32 = 0.4;
pub const FULL: f32 = 1.0;
const ALWAYS: f32 = 2.0;

/// Everything a drummer needs to know about a tune.
#[derive(Clone, Debug, Default)]
pub struct DrumScore {
    /// Position of the off-beat eighths: 0.5 is straight.
    pub swing: f32,
    /// Bars of the tune.
    pub bars: u32,
    /// Gain at the heat `LIGHT`.
    pub light_gain: f32,
    pub pieces: Vec<Piece>,
    pub lanes: Vec<Lane>,
    /// In turn at the end of the fourth bar of every eight.
    pub small_fills: Vec<Fill>,
    /// In turn at the end of every eighth bar.
    pub big_fills: Vec<Fill>,
    /// A bar that stirs softly while the rest of the kit is on its way in or out.
    pub lead_in: Vec<(Drum, [f32; STEPS_PER_BAR as usize])>,
    /// Strokes that greet a goal or a new section.
    pub landing: Vec<(Drum, f32)>,
}

/// Reads a pattern of accents, see [`notation::hit`]. Eighths fill every other
/// step of a bar.
fn grid<const N: usize>(pattern: &str) -> Result<[f32; N]> {
    let symbols: Vec<char> = pattern.chars().filter(|c| !c.is_whitespace()).collect();
    ensure!(
        symbols.len() == N || symbols.len() * 2 == N,
        "drum pattern {pattern:?} does not have {N} steps"
    );
    ensure!(
        symbols.iter().all(|c| ".-oxX".contains(*c)),
        "drum pattern {pattern:?} has an unknown accent"
    );
    let stride = N / symbols.len();
    let mut out = [0.0; N];
    for (i, &symbol) in symbols.iter().enumerate() {
        out[i * stride] = notation::hit(symbol);
    }
    Ok(out)
}

impl DrumScore {
    pub fn new(bars: u32, swing: f32, light_gain: f32, pieces: Vec<Piece>) -> Self {
        Self {
            swing,
            bars,
            light_gain,
            pieces,
            ..Self::default()
        }
    }

    /// A lane from a heat on.
    pub fn lane(self, drum: Drum, from: f32, bars: &[&str]) -> Result<Self> {
        self.lane_in(drum, from..ALWAYS, 0..u32::MAX, bars)
    }

    pub fn lane_in(
        mut self,
        drum: Drum,
        heat: Range<f32>,
        during: Range<u32>,
        bars: &[&str],
    ) -> Result<Self> {
        ensure!(!bars.is_empty(), "a lane of {drum:?} has no bars");
        self.lanes.push(Lane {
            drum,
            heat,
            during,
            bars: bars.iter().map(|b| grid(b)).collect::<Result<_>>()?,
        });
        Ok(self)
    }

    fn fill(beats: u32, rows: &[(Drum, &str)]) -> Result<Fill> {
        let rows = rows
            .iter()
            .map(|(drum, pattern)| Ok((*drum, grid(pattern)?)))
            .collect::<Result<_>>()?;
        Ok(Fill { beats, rows })
    }

    pub fn small_fill(mut self, beats: u32, rows: &[(Drum, &str)]) -> Result<Self> {
        self.small_fills.push(Self::fill(beats, rows)?);
        Ok(self)
    }

    pub fn big_fill(mut self, beats: u32, rows: &[(Drum, &str)]) -> Result<Self> {
        self.big_fills.push(Self::fill(beats, rows)?);
        Ok(self)
    }

    /// The soft bar under the coming and going of the kit. It must have a stroke
    /// at least every quarter of a second, since it is the first answer to Start.
    pub fn lead_in(mut self, rows: &[(Drum, &str)]) -> Result<Self> {
        for (drum, pattern) in rows {
            self.lead_in.push((*drum, grid(pattern)?));
        }
        Ok(self)
    }

    pub fn landing(mut self, strokes: &[(Drum, f32)]) -> Self {
        self.landing = strokes.to_vec();
        self
    }

    /// Every drum that some pattern asks for.
    fn used(&self) -> Vec<Drum> {
        let fills = self.small_fills.iter().chain(&self.big_fills);
        self.lanes
            .iter()
            .map(|l| l.drum)
            .chain(fills.flat_map(|f| f.rows.iter().map(|r| r.0)))
            .chain(self.lead_in.iter().map(|r| r.0))
            .chain(self.landing.iter().map(|r| r.0))
            .collect()
    }

    pub fn piece(&self, drum: Drum) -> Option<usize> {
        self.pieces.iter().position(|p| p.drum == drum)
    }

    /// Fill at the end of a bar, if there is one.
    pub fn fill_of(&self, bar: u32) -> Option<&Fill> {
        let fills = match bar % 8 {
            3 => &self.small_fills,
            7 => &self.big_fills,
            _ => return None,
        };
        fills.get((bar / 8) as usize % fills.len().max(1))
    }
}

/// One rendered stroke in stereo with its share of the room.
pub struct Take {
    pub frames: Vec<[i16; 2]>,
    /// Linear gain that restores the mix level.
    pub gain: f32,
}

/// Velocities at which the loudness of a stroke is measured.
const MEASURED: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

/// Low-pass coefficient of a stroke: soft ones are duller.
pub fn openness(velocity: f32) -> f32 {
    (0.15 + velocity).min(1.0)
}

/// A kit ready to be played.
pub struct Kit {
    pub score: DrumScore,
    /// The takes of each piece of the score.
    pub takes: Vec<Vec<Take>>,
    /// Weighted energy of a stroke of each piece, see [`MEASURED`].
    energy: Vec<[f32; MEASURED.len()]>,
}

impl Kit {
    pub fn render(score: DrumScore) -> Result<Self> {
        for drum in score.used() {
            score
                .piece(drum)
                .with_context(|| format!("the kit has no {drum:?}"))?;
        }
        let takes: Vec<Vec<Take>> = score
            .pieces
            .iter()
            .map(render_piece)
            .collect::<Result<_>>()?;
        // The takes are alike, so one stands for all.
        let energy = takes.iter().map(|t| MEASURED.map(|v| energy(&t[0], v)));
        let energy = energy.collect();
        Ok(Self {
            score,
            takes,
            energy,
        })
    }

    /// Weighted energy of a stroke in seconds of full power.
    pub fn energy(&self, piece: usize, velocity: f32) -> f32 {
        let of = &self.energy[piece];
        let at = (velocity * MEASURED.len() as f32 - 1.0).max(0.0);
        let here = (at as usize).min(MEASURED.len() - 1);
        let next = (here + 1).min(MEASURED.len() - 1);
        // Per unit of velocity, since the filter moves much less than the level.
        let share = |i: usize| of[i] / MEASURED[i].powi(2);
        (share(here) + (share(next) - share(here)) * at.fract()) * velocity.powi(2)
    }

    pub fn bytes(&self) -> usize {
        let takes = self.takes.iter().flatten();
        takes.map(|t| t.frames.len() * size_of::<[i16; 2]>()).sum()
    }
}

fn energy(take: &Take, velocity: f32) -> f32 {
    let mut weighting = Weighting::new();
    let (open, mut low) = (openness(velocity), [0.0f32; 2]);
    let sum: f64 = take
        .frames
        .iter()
        .map(|frame| {
            weighting.power([0, 1].map(|side| {
                let x = f32::from(frame[side]) * take.gain * velocity;
                low[side] += open * (x - low[side]);
                low[side]
            }))
        })
        .sum();
    (sum / f64::from(MUSIC_RATE)) as f32
}

/// Longest stroke, and what is cut off its end, relative to its peak.
const LONGEST_SECS: f32 = 2.2;
const INAUDIBLE: f32 = 0.0012;
/// The room rings on for up to this long.
const ROOM_SECS: f32 = 0.45;

fn render_piece(piece: &Piece) -> Result<Vec<Take>> {
    (0..piece.takes.max(1))
        .map(|take| {
            let seed = 41 + take as u64;
            let mut dry = dry(&piece.source, seed)?;
            // Takes differ a little in pitch as well, like strokes off the centre.
            let tune = piece.tune * (1.0 + 0.012 * (take as f32 - 1.0) * f32::from(take > 0));
            dry = retune(&dry, tune);
            Ok(finish(piece, dry))
        })
        .collect()
}

/// The bare sound at [`MUSIC_RATE`].
fn dry(source: &Source, seed: u64) -> Result<Vec<f32>> {
    let (secs, root) = match source {
        Source::Kit(voice, note) => {
            let mut part = Part::new(voice(), 0.0, 0.0);
            // At 60 beats per minute a beat is a second.
            part.push(0.0, ring_secs(*note), *note, 1.0);
            return Ok(Sheet::render(&part, 60.0, seed)?.into_samples());
        }
        Source::Shaker => shaker(),
        Source::BrushTap => brush_tap(),
        Source::BrushSweep => brush_sweep(),
        Source::Skin(pitch) => skin(*pitch),
        Source::SkinSlap(pitch) => skin_slap(*pitch),
        Source::Anvil => anvil(),
    };
    let mut doc = SoundDoc::new("drum", root);
    doc.duration = secs;
    doc.sample_rate = MUSIC_RATE;
    doc.seed = seed;
    let (left, right) = tono_core::player::render_stereo(&doc);
    Ok(left
        .iter()
        .zip(&right)
        .map(|(l, r)| 0.5 * (l + r))
        .collect())
}

/// How long a drum of a kit is allowed to ring, in seconds.
fn ring_secs(note: u8) -> f32 {
    match note {
        37 | 42 | 44 => 0.2,
        46 | 38 | 39 => 0.5,
        49 | 51 => LONGEST_SECS,
        _ => 0.7,
    }
}

/// A gourd full of seeds: they fly first and hit then.
fn shaker() -> (f32, Node) {
    let seeds = chain([
        hit(noise(NoiseColor::White), 0.012, 0.045, 1.0),
        highpass(4200.0),
        lowpass(9500.0),
    ]);
    (0.12, seeds)
}

/// A brush falling on a snare drum.
fn brush_tap() -> (f32, Node) {
    let wires = chain([
        hit(noise(NoiseColor::White), 0.002, 0.075, 1.0),
        highpass(900.0),
        lowpass(6500.0),
    ]);
    let buzz = chain([
        hit(noise(NoiseColor::Pink), 0.004, 0.16, 0.5),
        highpass(1500.0),
        lowpass(5000.0),
    ]);
    let head = chain([
        Node::Impact {
            hardness: 0.4,
            velocity: 1.0,
        },
        modes(205.0, &[(1.0, 0.09, 1.0), (1.72, 0.06, 0.6)]),
        gain(1.6),
    ]);
    (0.4, mix([wires, buzz, head]))
}

/// A brush drawn over a snare drum.
fn brush_sweep() -> (f32, Node) {
    let stroke = chain([
        hit(noise(NoiseColor::White), 0.09, 0.16, 1.0),
        highpass(1400.0),
        lowpass(5200.0),
    ]);
    (0.4, stroke)
}

fn skin(pitch: f32) -> (f32, Node) {
    let head = chain([
        Node::Impact {
            hardness: 0.45,
            velocity: 1.0,
        },
        modes(
            pitch,
            &[
                (1.0, 0.24, 1.0),
                (1.59, 0.12, 0.55),
                (2.14, 0.08, 0.4),
                (2.92, 0.05, 0.22),
            ],
        ),
        gain(3.0),
    ]);
    let palm = chain([
        hit(noise(NoiseColor::Pink), 0.0005, 0.014, 0.7),
        lowpass(3800.0),
    ]);
    (0.55, mix([head, palm]))
}

fn skin_slap(pitch: f32) -> (f32, Node) {
    let head = chain([
        Node::Impact {
            hardness: 0.8,
            velocity: 1.0,
        },
        modes(
            pitch,
            &[(1.6, 0.05, 0.6), (3.4, 0.035, 0.8), (5.1, 0.025, 0.6)],
        ),
        gain(2.4),
    ]);
    let crack = chain([
        hit(noise(NoiseColor::White), 0.0004, 0.022, 0.8),
        highpass(1100.0),
        lowpass(6000.0),
    ]);
    (0.2, mix([head, crack]))
}

/// A hammer on iron, out of tune with itself.
fn anvil() -> (f32, Node) {
    let iron = chain([
        Node::Impact {
            hardness: 0.95,
            velocity: 1.0,
        },
        modes(
            1130.0,
            &[
                (1.0, 0.30, 0.8),
                (1.47, 0.24, 0.7),
                (2.09, 0.2, 0.6),
                (2.56, 0.14, 0.45),
                (3.73, 0.09, 0.3),
            ],
        ),
        gain(2.0),
    ]);
    let clank = chain([
        hit(noise(NoiseColor::White), 0.0003, 0.01, 0.5),
        highpass(2500.0),
    ]);
    (0.7, mix([iron, clank]))
}

/// Plays samples at another speed.
fn retune(input: &[f32], ratio: f32) -> Vec<f32> {
    if (ratio - 1.0).abs() < 1e-4 {
        return input.to_vec();
    }
    (0..(input.len() as f32 / ratio) as usize)
        .map(|i| {
            let at = i as f32 * ratio;
            let (index, part) = (at as usize, at.fract());
            let next = input.get(index + 1).copied().unwrap_or(0.0);
            input[index] + (next - input[index]) * part
        })
        .collect()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(1e-6f32, |peak, x| peak.max(x.abs()))
}

/// Damps, saturates, colours and places a stroke.
fn finish(piece: &Piece, mut dry: Vec<f32>) -> Take {
    let level = peak(&dry);
    let k = 1.0 - (-std::f32::consts::TAU * piece.tone / MUSIC_RATE as f32).exp();
    let (mut first, mut second) = (0.0f32, 0.0f32);
    for (i, x) in dry.iter_mut().enumerate() {
        *x *= (-(i as f32) / (piece.ring * MUSIC_RATE as f32)).exp() / level;
        if piece.drive > 0.0 {
            *x = (*x * piece.drive).tanh() / piece.drive.tanh();
        }
        first += k * (*x - first);
        second += k * (first - second);
        *x = second;
    }
    let level = 1.0 / peak(&dry);
    let tail = if piece.room > 0.0 {
        (ROOM_SECS * MUSIC_RATE as f32) as usize
    } else {
        0
    };
    let frames = dry.len() + tail;
    let angle = (piece.pan + 1.0) * std::f32::consts::FRAC_PI_4;
    let placed = |pan: f32| -> Vec<f32> {
        let mut channel: Vec<f32> = dry
            .iter()
            .map(|x| x * level * pan * std::f32::consts::SQRT_2)
            .collect();
        channel.resize(frames, 0.0);
        channel
    };
    let (mut left, mut right) = (placed(angle.cos()), placed(angle.sin()));
    let mut send: Vec<f32> = dry.iter().map(|x| x * level * piece.room).collect();
    send.resize(frames, 0.0);
    add_room(&send, &mut left, &mut right);

    let loudest = peak(&left).max(peak(&right));
    let end = (0..frames)
        .rev()
        .find(|&i| left[i].abs().max(right[i].abs()) > loudest * INAUDIBLE)
        .map_or(1, |i| i + 1);
    let fade = (MUSIC_RATE as usize / 50).min(end);
    let scale = f32::from(i16::MAX) / loudest;
    let taken = |x: f32, i: usize| {
        let out = (end - i) as f32 / fade as f32;
        (x * scale * out.min(1.0)).round() as i16
    };
    Take {
        frames: (0..end)
            .map(|i| [taken(left[i], i), taken(right[i], i)])
            .collect(),
        gain: 10f32.powf(piece.level / 20.0) * loudest / f32::from(i16::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_fill_the_grid_or_every_other_step() {
        let eighths: [f32; 16] = grid("x..o x..o").unwrap();
        assert_eq!((eighths[0], eighths[6], eighths[7]), (0.78, 0.55, 0.0));
        let full: [f32; 16] = grid("X... ..-. .... ...x").unwrap();
        assert_eq!((full[0], full[6], full[15]), (1.0, 0.3, 0.78));
        assert!(grid::<16>("x..").is_err());
        assert!(grid::<16>("x..o x..z").is_err());
    }

    #[test]
    fn a_kit_must_have_what_its_patterns_ask_for() {
        let score = DrumScore::new(8, 0.5, 1.0, vec![]);
        let score = score.lane(Drum::Kick, RUN, &["x...x..."]).unwrap();
        assert!(Kit::render(score).is_err());
    }

    #[test]
    fn strokes_start_at_once_and_end_in_silence() {
        for (drum, source) in [
            (Drum::Kick, Source::Kit(Drums::acoustic, 36)),
            (Drum::Shaker, Source::Shaker),
            (Drum::Snare, Source::BrushTap),
            (Drum::Ghost, Source::BrushSweep),
            (Drum::Conga, Source::Skin(220.0)),
            (Drum::Slap, Source::SkinSlap(220.0)),
            (Drum::Anvil, Source::Anvil),
        ] {
            let piece = Piece::new(drum, source, -6.0).takes(2);
            let takes = render_piece(&piece).unwrap();
            assert!(takes[0].frames != takes[1].frames, "{drum:?} has one take");
            for take in &takes {
                let size = |f: &[i16; 2]| f[0].unsigned_abs().max(f[1].unsigned_abs());
                let loudest = take.frames.iter().map(size).max().unwrap();
                let first = take.frames.iter().position(|f| size(f) > loudest / 4);
                let late = if drum == Drum::Ghost { 3_000 } else { 480 };
                assert!(first.unwrap() < late, "{drum:?} starts at {first:?}");
                assert!(size(take.frames.last().unwrap()) < 60, "{drum:?} is cut");
                let level = 20.0 * (f32::from(loudest) * take.gain).log10();
                assert!((level + 6.0).abs() < 1.5, "{drum:?} has {level} dB");
            }
        }
    }
}
