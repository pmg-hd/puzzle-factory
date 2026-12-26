//! Compact text notation for chords, melodies and drum grids.
//!
//! The scores are data checked by unit tests, so parse errors carry enough
//! context to find the offending token.

use anyhow::{Context, Result, bail, ensure};

/// A chord quality: which notes to voice, which to hold and which to colour.
#[derive(Debug, PartialEq, Eq)]
pub struct Quality {
    pub name: &'static str,
    /// Semitones above the root that belong to the chord.
    pub tones: &'static [u8],
    /// Extensions that sound good when held over the chord.
    pub tensions: &'static [u8],
    /// The notes comping instruments play. The bass covers the root, so dense
    /// chords leave it out.
    pub voicing: &'static [u8],
}

const fn quality(
    name: &'static str,
    tones: &'static [u8],
    tensions: &'static [u8],
    voicing: &'static [u8],
) -> Quality {
    Quality {
        name,
        tones,
        tensions,
        voicing,
    }
}

static QUALITIES: &[Quality] = &[
    quality("", &[0, 4, 7], &[2, 9], &[0, 4, 7]),
    quality("6", &[0, 4, 7, 9], &[2, 11], &[4, 7, 9]),
    quality("69", &[0, 2, 4, 7, 9], &[11], &[4, 7, 9, 2]),
    quality("maj7", &[0, 4, 7, 11], &[2, 9], &[4, 7, 11]),
    quality("maj9", &[0, 2, 4, 7, 11], &[9], &[4, 7, 11, 2]),
    quality("7", &[0, 4, 7, 10], &[2, 9], &[4, 7, 10]),
    quality("9", &[0, 2, 4, 7, 10], &[9], &[4, 10, 2]),
    quality("13", &[0, 2, 4, 7, 9, 10], &[], &[4, 9, 10]),
    quality("7sus", &[0, 5, 7, 10], &[2, 9], &[5, 7, 10]),
    quality("m", &[0, 3, 7], &[2, 5], &[0, 3, 7]),
    quality("m6", &[0, 3, 7, 9], &[2, 5], &[3, 7, 9]),
    quality("m7", &[0, 3, 7, 10], &[2, 5], &[3, 7, 10]),
    quality("m9", &[0, 2, 3, 7, 10], &[5], &[3, 7, 10, 2]),
    quality("dim7", &[0, 3, 6, 9], &[], &[0, 3, 6, 9]),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chord {
    /// Pitch class of the root, 0 = C.
    pub root: u8,
    pub quality: &'static Quality,
    /// Pitch class played by the bass.
    pub bass: u8,
    /// Position and length in beats.
    pub start: f32,
    pub beats: f32,
}

impl Chord {
    fn holds(&self, set: &[u8], midi: u8) -> bool {
        set.contains(&((midi + 12 - self.root) % 12))
    }

    pub fn has_tone(&self, midi: u8) -> bool {
        self.holds(self.quality.tones, midi)
    }

    /// Whether a note may be held or accented over this chord.
    pub fn supports(&self, midi: u8) -> bool {
        self.has_tone(midi) || self.holds(self.quality.tensions, midi)
    }

    pub fn end(&self) -> f32 {
        self.start + self.beats
    }
}

/// One melody note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub beat: f32,
    pub beats: f32,
    pub midi: u8,
}

fn pitch_class(text: &str) -> Result<(u8, &str)> {
    let mut chars = text.chars();
    let base = match chars.next() {
        Some('C') => 0i8,
        Some('D') => 2,
        Some('E') => 4,
        Some('F') => 5,
        Some('G') => 7,
        Some('A') => 9,
        Some('B') => 11,
        _ => bail!("expected a note letter in {text:?}"),
    };
    let rest = chars.as_str();
    let (shift, rest) = match rest.as_bytes().first() {
        Some(b'#') => (1, &rest[1..]),
        Some(b'b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    Ok(((base + shift).rem_euclid(12) as u8, rest))
}

/// `C#5` to a MIDI number, with C4 = 60.
pub fn midi(text: &str) -> Result<u8> {
    let (class, octave) = pitch_class(text)?;
    let octave: i32 = octave
        .parse()
        .with_context(|| format!("octave of {text:?}"))?;
    let mut value = (octave + 1) * 12 + i32::from(class);
    // `Cb5` is written in octave 5 but sounds as B4, and `B#4` as C5.
    if text.starts_with("Cb") {
        value -= 12;
    } else if text.starts_with("B#") {
        value += 12;
    }
    ensure!((0..=127).contains(&value), "note {text:?} is out of range");
    Ok(value as u8)
}

/// Parses bars separated by `|`; the chords of a bar share it equally.
pub fn chords(text: &str, beats_per_bar: u32) -> Result<Vec<Chord>> {
    let bar_beats = beats_per_bar as f32;
    let mut out = Vec::new();
    for (bar, body) in text.split('|').enumerate() {
        let names: Vec<_> = body.split_whitespace().collect();
        ensure!(!names.is_empty(), "bar {} has no chord", bar + 1);
        let beats = bar_beats / names.len() as f32;
        for (i, name) in names.iter().enumerate() {
            let (symbol, bass) = match name.split_once('/') {
                Some((symbol, bass)) => (symbol, Some(pitch_class(bass)?.0)),
                None => (*name, None),
            };
            let (root, suffix) = pitch_class(symbol)?;
            let quality = QUALITIES
                .iter()
                .find(|q| q.name == suffix)
                .with_context(|| format!("unknown chord {name:?} in bar {}", bar + 1))?;
            out.push(Chord {
                root,
                quality,
                bass: bass.unwrap_or(root),
                start: bar as f32 * bar_beats + i as f32 * beats,
                beats,
            });
        }
    }
    Ok(out)
}

/// Parses `length:pitch` tokens, for example `q.:A5 e:- h:C6 |`.
///
/// Lengths are `w h q e s` (whole to sixteenth) and `t` (eighth triplet), with
/// an optional dot; `-` is a rest. Each `|` must fall exactly on a bar line.
pub fn melody(text: &str, beats_per_bar: u32) -> Result<Vec<Event>> {
    let bar_beats = beats_per_bar as f32;
    let (mut out, mut beat, mut bar) = (Vec::new(), 0.0f32, 0u32);
    for token in text.split_whitespace() {
        if token == "|" {
            bar += 1;
            let expected = bar as f32 * bar_beats;
            ensure!(
                (beat - expected).abs() < 1e-3,
                "bar {bar} ends at beat {beat}, not {expected}"
            );
            continue;
        }
        let (length, pitch) = token
            .split_once(':')
            .with_context(|| format!("token {token:?}"))?;
        let base = match length.as_bytes().first() {
            Some(b'w') => 4.0,
            Some(b'h') => 2.0,
            Some(b'q') => 1.0,
            Some(b'e') => 0.5,
            Some(b's') => 0.25,
            Some(b't') => 1.0 / 3.0,
            _ => bail!("unknown length in {token:?}"),
        };
        let beats = match &length[1..] {
            "" => base,
            "." => base * 1.5,
            _ => bail!("unknown length in {token:?}"),
        };
        if pitch != "-" {
            out.push(Event {
                beat,
                beats,
                midi: midi(pitch)?,
            });
        }
        beat += beats;
    }
    Ok(out)
}

/// Velocity of one drum grid character.
pub fn hit(symbol: char) -> f32 {
    match symbol {
        'X' => 1.0,
        'x' => 0.78,
        'o' => 0.55,
        '-' => 0.3,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names_map_to_midi() {
        for (name, value) in [
            ("C4", 60),
            ("A4", 69),
            ("Bb3", 58),
            ("F#5", 78),
            ("Cb5", 71),
            ("B#4", 72),
        ] {
            assert_eq!(midi(name).unwrap(), value, "{name}");
        }
        for bad in ["", "H4", "C", "C99", "Cx"] {
            assert!(midi(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn chords_split_their_bar() {
        let parsed = chords("Gm7 C7 | F6/C", 4).unwrap();
        assert_eq!(parsed.len(), 3);
        assert_eq!(
            (parsed[1].root, parsed[1].start, parsed[1].beats),
            (0, 2.0, 2.0)
        );
        assert_eq!((parsed[2].root, parsed[2].bass), (5, 0));
        assert!(parsed[0].has_tone(midi("Bb4").unwrap()));
        assert!(!parsed[0].supports(midi("B4").unwrap()));
        assert!(chords("Hm7", 4).is_err());
        assert!(chords("C | | G", 4).is_err());
    }

    #[test]
    fn melody_checks_bar_lines() {
        let line = melody("q.:C5 e:- h:E5 | w:G5 |", 4).unwrap();
        assert_eq!(line.len(), 3);
        assert_eq!(
            line[1],
            Event {
                beat: 2.0,
                beats: 2.0,
                midi: 76
            }
        );
        assert!(melody("q:C5 |", 4).is_err());
        assert!(melody("z:C5", 4).is_err());
        assert!(melody("C5", 4).is_err());
    }
}
