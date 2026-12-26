//! Turns chords and melodies into played parts.

use super::notation::{self, Chord, Event};
use tono_core::catalog::Voice;
use tono_core::dsp::Rng;

/// A note as performed: timing in beats, pitch and velocity 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub beat: f32,
    pub beats: f32,
    pub midi: u8,
    pub velocity: f32,
}

/// One instrument and everything it plays over the loop.
#[derive(Clone, Debug)]
pub struct Part {
    pub voice: Voice,
    pub hits: Vec<Hit>,
    /// Loudness in the mix: RMS over the whole loop, in dB.
    pub level: f32,
    /// Amount sent to the layer's room reverb.
    pub room: f32,
    /// Spreads the pitches across the stereo image, 0..1.
    pub spread: f32,
    /// Cut-off of a gentle low-pass in Hz; infinite leaves the voice as it is.
    pub tone: f32,
}

impl Part {
    pub fn new(voice: Voice, level: f32, room: f32) -> Self {
        Self {
            voice,
            hits: Vec::new(),
            level,
            room,
            spread: 0.0,
            tone: f32::INFINITY,
        }
    }

    pub fn spread(mut self, amount: f32) -> Self {
        self.spread = amount;
        self
    }

    /// Stereo position of a note, -1..1.
    pub fn pan_of(&self, midi: u8) -> f32 {
        // The golden angle scatters neighbouring pitches evenly.
        (self.voice.pan + self.spread * (f32::from(midi) * 2.399_963).sin()).clamp(-1.0, 1.0)
    }

    pub fn tone(mut self, cutoff: f32) -> Self {
        self.tone = cutoff;
        self
    }

    pub fn push(&mut self, beat: f32, beats: f32, midi: u8, velocity: f32) {
        self.hits.push(Hit {
            beat,
            beats,
            midi,
            velocity,
        });
    }

    /// Delays the off-beat eighths: 0.5 is straight, 0.667 a triplet shuffle.
    pub fn swung(mut self, ratio: f32) -> Self {
        let warp = |t: f32| {
            let (whole, x) = (t.floor(), t.fract());
            let bent = if x < 0.5 {
                x * 2.0 * ratio
            } else {
                ratio + (x - 0.5) * 2.0 * (1.0 - ratio)
            };
            whole + bent
        };
        for hit in &mut self.hits {
            let end = warp(hit.beat + hit.beats);
            hit.beat = warp(hit.beat);
            hit.beats = end - hit.beat;
        }
        self
    }

    /// Nudges timing (up to `timing` beats) and velocity so that repeated bars
    /// do not sound copied. The loop start keeps its place.
    pub fn humanised(mut self, timing: f32, velocity: f32, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        for hit in &mut self.hits {
            hit.beat = (hit.beat + timing * rng.bi()).max(0.0);
            hit.velocity = (hit.velocity * (1.0 + velocity * rng.bi())).clamp(0.05, 1.0);
        }
        self
    }

    /// Plays a melody with natural phrasing: strong beats and high notes speak
    /// louder. `gate` shortens notes, `transpose` is in semitones.
    pub fn melody(mut self, line: &[Event], velocity: f32, gate: f32, transpose: i8) -> Self {
        let mean = line.iter().map(|e| f32::from(e.midi)).sum::<f32>() / line.len().max(1) as f32;
        for e in line {
            let accent = match e.beat.rem_euclid(4.0) {
                b if b < 0.01 => 0.06,
                b if (b - 2.0).abs() < 0.01 => 0.03,
                b if b.fract() > 0.01 => -0.06,
                _ => 0.0,
            };
            let contour = (f32::from(e.midi) - mean) * 0.012;
            let level = (velocity + accent + contour).clamp(0.1, 1.0);
            self.push(
                e.beat,
                e.beats * gate,
                e.midi.saturating_add_signed(transpose),
                level,
            );
        }
        self
    }

    /// Adds a one-bar drum pattern of 8 or 16 characters. Spaces are ignored, see
    /// [`notation::hit`] for the accents.
    pub fn drum(&mut self, bar: u32, note: u8, pattern: &str) {
        let grid: Vec<char> = pattern.chars().filter(|c| !c.is_whitespace()).collect();
        debug_assert!(matches!(grid.len(), 8 | 16), "odd drum grid {pattern:?}");
        let step = 4.0 / grid.len() as f32;
        for (i, &symbol) in grid.iter().enumerate() {
            let velocity = notation::hit(symbol);
            if velocity > 0.0 {
                self.push(
                    bar as f32 * 4.0 + i as f32 * step,
                    ring_beats(note),
                    note,
                    velocity,
                );
            }
        }
    }
}

/// How long a drum rings before it is damped, in beats at a medium tempo.
fn ring_beats(note: u8) -> f32 {
    match note {
        36 => 0.9,
        37 | 42 | 44 => 0.3,
        38 | 39 => 0.7,
        43 | 45 | 47 => 1.4,
        46 => 0.8,
        49 => 4.0,
        51 => 1.8,
        _ => 0.5,
    }
}

/// The chord sounding at `beat`; the loop wraps around.
pub fn chord_at(chords: &[Chord], beat: f32) -> &Chord {
    let length = chords.last().map_or(1.0, Chord::end);
    let beat = beat.rem_euclid(length);
    let index = chords.partition_point(|c| c.start <= beat + 1e-3);
    &chords[index.saturating_sub(1)]
}

/// Voices every chord between `low` and `high` so that the notes move as
/// little as possible from one chord to the next.
pub fn voice_lead(chords: &[Chord], low: u8, high: u8) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::with_capacity(chords.len());
    let centre = f32::from(low + high) / 2.0;
    for chord in chords {
        let classes: Vec<u8> = chord
            .quality
            .voicing
            .iter()
            .map(|t| (chord.root + t) % 12)
            .collect();
        let mut best: Option<(f32, Vec<u8>)> = None;
        for start in low..=high {
            if !classes.contains(&(start % 12)) {
                continue;
            }
            // Close position upwards from `start`.
            let mut voicing: Vec<u8> = classes
                .iter()
                .map(|c| start + (c + 12 - start % 12) % 12)
                .collect();
            voicing.sort_unstable();
            if voicing.last().is_none_or(|&top| top > high) {
                continue;
            }
            let mean = voicing.iter().map(|&n| f32::from(n)).sum::<f32>() / voicing.len() as f32;
            let mut cost = (mean - centre).abs() * 0.35;
            if let Some(previous) = out.last() {
                for &note in &voicing {
                    let nearest = previous
                        .iter()
                        .map(|&p| p.abs_diff(note))
                        .min()
                        .unwrap_or(0);
                    cost += f32::from(nearest);
                }
            }
            // Semitone clusters at the bottom of a voicing sound muddy.
            if voicing.windows(2).next().is_some_and(|w| w[1] - w[0] == 1) {
                cost += 3.0;
            }
            if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                best = Some((cost, voicing));
            }
        }
        out.push(best.map(|(_, v)| v).unwrap_or_default());
    }
    out
}

/// One slow inner line on thirds and sevenths, the notes that define a chord.
pub fn guide_line(chords: &[Chord], start: u8) -> Vec<Event> {
    let mut previous = start;
    chords
        .iter()
        .map(|chord| {
            let third = chord
                .quality
                .tones
                .iter()
                .copied()
                .find(|t| (3..=5).contains(t))
                .unwrap_or(4);
            let seventh = chord
                .quality
                .tones
                .iter()
                .copied()
                .filter(|&t| t >= 7)
                .max()
                .unwrap_or(7);
            let midi = [third, seventh]
                .iter()
                .flat_map(|t| (0..10u8).map(move |octave| octave * 12 + (chord.root + t) % 12))
                // Staying put loses to moving by step, which keeps the line alive.
                .min_by_key(|&n| (n.abs_diff(previous).max(1), n.abs_diff(start)))
                .unwrap_or(start);
            previous = midi;
            Event {
                beat: chord.start,
                beats: chord.beats,
                midi,
            }
        })
        .collect()
}

/// A second voice below the melody made of chord tones, for the longer notes.
pub fn harmonise(line: &[Event], chords: &[Chord], min_beats: f32) -> Vec<Event> {
    line.iter()
        .filter(|e| e.beats >= min_beats)
        .filter_map(|e| {
            let chord = chord_at(chords, e.beat);
            let midi = (e.midi.saturating_sub(9)..=e.midi.saturating_sub(3))
                .rev()
                .find(|&n| chord.has_tone(n))?;
            Some(Event { midi, ..*e })
        })
        .collect()
}

/// Places `class` in the octave that starts at `low`.
pub fn in_octave(class: u8, low: u8) -> u8 {
    low + (class % 12 + 12 - low % 12) % 12
}

/// The fifth of the chord, or the flattened one of a diminished chord.
pub fn fifth(chord: &Chord) -> u8 {
    let interval = if chord.quality.tones.contains(&7) {
        7
    } else {
        6
    };
    (chord.root + interval) % 12
}

#[cfg(test)]
mod tests {
    use super::*;
    use tono_core::catalog::Mallets;

    fn progression() -> Vec<Chord> {
        notation::chords("Dm7 | G7 | Cmaj7 | Am7", 4).unwrap()
    }

    #[test]
    fn swing_moves_only_off_beats() {
        let mut part = Part::new(Mallets::marimba(), 0.0, 0.0);
        part.push(1.0, 0.5, 60, 1.0);
        part.push(1.5, 0.5, 60, 1.0);
        let part = part.swung(2.0 / 3.0);
        assert!((part.hits[0].beat - 1.0).abs() < 1e-5);
        assert!((part.hits[1].beat - 5.0 / 3.0).abs() < 1e-5);
        assert!((part.hits[0].beats - 2.0 / 3.0).abs() < 1e-5);
        assert!((part.hits[1].beats - 1.0 / 3.0).abs() < 1e-5);
    }

    #[test]
    fn voicings_use_chord_tones_and_move_little() {
        let chords = progression();
        let voicings = voice_lead(&chords, 55, 74);
        for (chord, notes) in chords.iter().zip(&voicings) {
            assert_eq!(notes.len(), chord.quality.voicing.len());
            assert!(
                notes
                    .iter()
                    .all(|&n| chord.has_tone(n) && (55..=74).contains(&n))
            );
        }
        for pair in voicings.windows(2) {
            let top = pair[0].last().unwrap().abs_diff(*pair[1].last().unwrap());
            assert!(top <= 5, "the top voice leaps {top} semitones");
        }
    }

    #[test]
    fn guide_line_moves_by_small_steps() {
        let line = guide_line(&progression(), 65);
        for pair in line.windows(2) {
            assert!(pair[0].midi.abs_diff(pair[1].midi) <= 4);
        }
    }

    #[test]
    fn harmony_stays_below_the_melody() {
        let chords = progression();
        let line = notation::melody("h:A5 h:F5 | h:D5 h:B4 |", 4).unwrap();
        for (top, low) in line.iter().zip(harmonise(&line, &chords, 0.5)) {
            assert!(low.midi + 3 <= top.midi && chord_at(&chords, low.beat).has_tone(low.midi));
        }
    }

    #[test]
    fn chord_lookup_wraps() {
        let chords = progression();
        assert_eq!(chord_at(&chords, 0.0).root, 2);
        assert_eq!(chord_at(&chords, 7.99).root, 7);
        assert_eq!(chord_at(&chords, 16.0).root, 2);
        assert_eq!(chord_at(&chords, -0.5).root, 9);
    }
}
