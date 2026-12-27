//! What a theme consists of, and small helpers shared by the themes.

use super::MusicTheme;
use super::arrange::{Part, chord_at, fifth, in_octave};
use super::drums::DrumScore;
use super::notation::{Chord, Event};
use tono_core::catalog::{Drums, Guitar, Mallets, Voice, VoiceParams};
use tono_core::dsl::{Adsr, SeqWave};

/// A group of parts that enters and leaves together.
#[derive(Clone, Debug)]
pub struct Layer {
    pub name: &'static str,
    /// Drive (0..1, see `director`) from which the layer is heard.
    pub enter: f32,
    pub parts: Vec<Part>,
}

/// A complete looping arrangement.
#[derive(Clone, Debug)]
pub struct Score {
    pub theme: MusicTheme,
    pub bpm: f32,
    pub bars: u32,
    pub chords: Vec<Chord>,
    pub lead: Vec<Event>,
    /// Root of the key, as a pitch class, used by the solved fanfare.
    pub tonic: u8,
    pub minor: bool,
    pub drums: DrumScore,
    pub layers: Vec<Layer>,
}

pub const BEATS_PER_BAR: u32 = 4;

impl Score {
    pub fn beats(&self) -> f32 {
        (self.bars * BEATS_PER_BAR) as f32
    }
}

pub fn kit() -> Voice {
    Drums::acoustic()
}

/// A plucked string damped with the palm: a pizzicato stand-in.
pub fn pizzicato() -> Voice {
    let mut voice = Guitar::nylon().named("pizzicato");
    voice.voice.pluck_decay = Some(0.955);
    voice.voice.pluck_body = Some(0.0);
    voice.voice.pluck_tone = Some(-0.2);
    voice.env = Adsr {
        a: 0.001,
        d: 0.22,
        s: 0.12,
        r: 0.12,
        punch: 0.0,
    };
    voice
}

pub fn nylon() -> Voice {
    let mut voice = Guitar::nylon();
    voice.voice.pluck_decay = Some(0.985);
    voice.voice.pluck_body = Some(0.0);
    voice.voice.pluck_tone = Some(-0.15);
    voice
}

/// Vibraphone with the pedal half down, so that chords do not smear.
pub fn vibes() -> Voice {
    let mut voice = Mallets::vibraphone();
    voice.env.r = 0.5;
    voice
}

/// A hollow, woody reed for inner lines.
pub fn reed() -> Voice {
    let env = Adsr {
        a: 0.03,
        d: 0.1,
        s: 0.8,
        r: 0.12,
        punch: 0.0,
    };
    let mut voice = Voice::new("reed", SeqWave::Square, env);
    voice.voice = VoiceParams {
        duty: Some(0.5),
        ..VoiceParams::default()
    };
    voice
}

/// A short knock on wood.
pub fn woodblock() -> Voice {
    let env = Adsr {
        a: 0.0005,
        d: 0.045,
        s: 0.0,
        r: 0.01,
        punch: 0.0,
    };
    Voice::new("woodblock", SeqWave::Mallet, env)
}

/// Repeats a chord rhythm, given as (beat, beats, velocity) within a bar. A
/// stab in the last half beat already plays the next chord, as comping
/// musicians do.
pub fn comp(
    mut part: Part,
    chords: &[Chord],
    voicings: &[Vec<u8>],
    bars: std::ops::Range<u32>,
    rhythm: &[&[(f32, f32, f32)]],
) -> Part {
    for bar in bars {
        for &(beat, beats, velocity) in rhythm[bar as usize % rhythm.len()] {
            let at = bar as f32 * BEATS_PER_BAR as f32 + beat;
            let anticipates = beat.fract() > 0.4 && beat + beats > BEATS_PER_BAR as f32;
            let chord = chord_at(chords, if anticipates { at + 0.6 } else { at });
            let index = chords
                .iter()
                .position(|c| c.start == chord.start)
                .unwrap_or(0);
            for (i, &note) in voicings[index].iter().enumerate() {
                // The top note leads, inner notes stay back.
                let balance = if i + 1 == voicings[index].len() {
                    1.0
                } else {
                    0.8
                };
                part.push(at, beats, note, velocity * balance);
            }
        }
    }
    part
}

/// Spreads chord notes over time. `order` indexes the voicing; values past
/// its end continue an octave higher, negative values rest.
pub fn arpeggio(
    mut part: Part,
    chords: &[Chord],
    voicings: &[Vec<u8>],
    bars: std::ops::Range<u32>,
    order: &[i8],
    beats: f32,
    velocity: f32,
) -> Part {
    let step = BEATS_PER_BAR as f32 / order.len() as f32;
    for bar in bars {
        for (i, &degree) in order.iter().enumerate() {
            let Ok(degree) = usize::try_from(degree) else {
                continue;
            };
            let at = bar as f32 * BEATS_PER_BAR as f32 + i as f32 * step;
            let chord = chord_at(chords, at);
            let index = chords
                .iter()
                .position(|c| c.start == chord.start)
                .unwrap_or(0);
            let voicing = &voicings[index];
            let note = voicing[degree % voicing.len()] + 12 * (degree / voicing.len()) as u8;
            let accent = if i % 4 == 0 { 1.0 } else { 0.82 };
            // A plucked arpeggio must not ring into the next chord.
            let ring = beats.min(chord.end() - at);
            part.push(at, ring, note, velocity * accent);
        }
    }
    part
}

/// Root on the first beat and fifth on the third; with two chords per bar,
/// both roots. `low` is the lowest note the bass may play.
pub fn two_feel(mut part: Part, chords: &[Chord], low: u8, beats: f32, velocity: f32) -> Part {
    for chord in chords {
        part.push(chord.start, beats, in_octave(chord.bass, low), velocity);
        if chord.beats > 2.0 {
            let root = in_octave(chord.bass, low);
            let fifth = in_octave(fifth(chord), low);
            let note = if fifth == root { root + 12 } else { fifth };
            part.push(chord.start + 2.0, beats, note, velocity * 0.88);
        }
    }
    part
}

/// The second and fourth beats of a walking line: with `two_feel` underneath
/// the two parts add up to a full walk that leads into every next chord.
pub fn walk_fill(mut part: Part, chords: &[Chord], low: u8, velocity: f32) -> Part {
    let length = chords.last().map_or(0.0, Chord::end);
    let mut beat = 1.0;
    while beat < length {
        let chord = chord_at(chords, beat);
        let next = chord_at(chords, beat + 1.0);
        let note = if next.start != chord.start {
            // Approach the next root chromatically from the closer side.
            let target = in_octave(next.bass, low);
            if target > low + 1 && chord.supports(target - 1) || target >= low + 7 {
                target - 1
            } else {
                target + 1
            }
        } else {
            let third = chord
                .quality
                .tones
                .iter()
                .copied()
                .find(|t| (3..=5).contains(t))
                .unwrap_or(4);
            in_octave((chord.root + third) % 12, low)
        };
        part.push(beat, 0.9, note, velocity);
        beat += 2.0;
    }
    part
}
