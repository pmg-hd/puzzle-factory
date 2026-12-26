//! The original compositions.

mod blueprint_bossa;
mod escapement;
mod marimba_mischief;
mod open_workshop;

use super::MusicTheme;
use super::score::Score;
use anyhow::Result;

pub fn score(theme: MusicTheme) -> Result<Score> {
    let mut score = match theme {
        MusicTheme::Menu => open_workshop::score(),
        MusicTheme::Marimba => marimba_mischief::score(),
        MusicTheme::Bossa => blueprint_bossa::score(),
        MusicTheme::Clockwork => escapement::score(),
    }?;
    let mut seed = 1;
    for layer in &mut score.layers {
        for part in &mut layer.parts {
            seed += 1;
            // A tick of a machine is exact; players are off by a few milliseconds.
            let (timing, velocity) = if part.voice.name == "woodblock" {
                (0.0, 0.05)
            } else {
                (0.01, 0.08)
            };
            *part = part.clone().humanised(timing, velocity, seed);
        }
    }
    Ok(score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::SOLVED_ENTER;
    use crate::music::arrange::{chord_at, harmonise};

    fn scores() -> Vec<Score> {
        MusicTheme::ALL
            .into_iter()
            .map(|t| score(t).unwrap())
            .collect()
    }

    #[test]
    fn harmony_and_melody_span_the_whole_form() {
        for s in scores() {
            assert!(s.bars >= 16, "{:?}", s.theme);
            assert_eq!(s.chords.last().unwrap().end(), s.beats(), "{:?}", s.theme);
            let last = s.lead.last().unwrap();
            assert!(last.beat + last.beats <= s.beats());
            // No hole of more than two bars in the melody.
            for pair in s.lead.windows(2) {
                assert!(
                    pair[1].beat - pair[0].beat <= 8.0,
                    "{:?} rests at {}",
                    s.theme,
                    pair[0].beat
                );
            }
            // A real form: the second half is not a copy of the first.
            let half = s.beats() / 2.0;
            let line = |from: f32| -> Vec<(u32, u8)> {
                s.lead
                    .iter()
                    .filter(|e| (from..from + half).contains(&e.beat))
                    .map(|e| (((e.beat - from) * 12.0) as u32, e.midi))
                    .collect()
            };
            assert_ne!(line(0.0), line(half), "{:?}", s.theme);
        }
    }

    /// Accented and held notes belong to the chord. Others may be passing or
    /// neighbour notes, which move on by step.
    #[test]
    fn melody_notes_fit_their_chords() {
        for s in scores() {
            for (i, note) in s.lead.iter().enumerate() {
                let end = note.beat + note.beats;
                let chords = s
                    .chords
                    .iter()
                    .filter(|c| c.start < end - 0.26 && c.end() > note.beat + 1e-3);
                for chord in chords {
                    if chord.supports(note.midi) {
                        continue;
                    }
                    let next = s.lead.get(i + 1).map_or(12, |n| n.midi.abs_diff(note.midi));
                    let passing = note.beats <= 1.0 && note.beat.fract() > 0.0 && next <= 2;
                    let what = format!("{:?}: note {} at beat {}", s.theme, note.midi, note.beat);
                    assert!(passing, "{what} clashes with its chord");
                }
            }
        }
    }

    #[test]
    fn second_voices_never_rub_against_the_melody() {
        for s in scores() {
            for low in harmonise(&s.lead, &s.chords, 0.4) {
                assert!(
                    chord_at(&s.chords, low.beat).has_tone(low.midi),
                    "{:?} at {}",
                    s.theme,
                    low.beat
                );
            }
        }
    }

    #[test]
    fn parts_are_playable() {
        for s in scores() {
            assert!(s.layers[0].enter == 0.0 && s.layers.last().unwrap().enter >= SOLVED_ENTER);
            assert!(s.layers.windows(2).all(|w| w[0].enter < w[1].enter));
            for part in s.layers.iter().flat_map(|l| &l.parts) {
                let name = &part.voice.name;
                assert!(!part.hits.is_empty(), "{:?}: {name} is silent", s.theme);
                for hit in &part.hits {
                    assert!(
                        (24..=108).contains(&hit.midi),
                        "{:?}: {name} plays {}",
                        s.theme,
                        hit.midi
                    );
                    assert!(hit.beat >= 0.0 && hit.beat < s.beats() + 0.1 && hit.beats > 0.0);
                    assert!(hit.velocity > 0.0 && hit.velocity <= 1.0);
                }
                let first = part.hits[0].velocity;
                assert!(
                    part.hits.iter().any(|h| (h.velocity - first).abs() > 0.01),
                    "{name} is mechanical"
                );
            }
        }
    }
}
