//! "Escapement": a sneaky clockwork march in A minor, all ticks and springs.

use crate::music::MusicTheme;
use crate::music::arrange::{Part, chord_at, guide_line, harmonise, in_octave, voice_lead};
use crate::music::notation::{chords, melody};
use crate::music::score::{
    BEATS_PER_BAR, Layer, Score, arpeggio, comp, kit, pizzicato, reed, two_feel, woodblock,
};
use anyhow::Result;
use tono_core::catalog::{Bass, Brass, Mallets, Strings};

const BARS: u32 = 24;

const CHORDS: &str = "Am | E7/G# | Am | F7 E7 | Am | Dm6 | Am/E | E7 |
    Am | E7/G# | Am | F7 E7 | Dm6 | Am/C | F7 E7 | Am |
    C | G7/B | C | A7/C# | Dm | G#dim7 | Am F7 | E7";

const LEAD: &str = "e:A4 e:C5 e:E5 e:C5 q:A5 e:- e:E5 | e:G#4 e:B4 e:E5 e:B4 q:G#5 q:- |
    e:A4 e:C5 e:E5 e:A5 e:C6 e:B5 q:A5 | e:A5 e:F5 q:Eb5 e:D5 e:B4 q:E5 |
    e:A4 e:C5 e:E5 e:C5 q:A5 e:- e:E5 | e:D5 e:F5 e:A5 e:F5 q:B5 q:- |
    e:C6 e:A5 e:E5 e:A5 e:C5 e:D5 q:E5 | q:G#5 e:- e:B4 q:E5 q:- |
    e:A4 e:C5 e:E5 e:C5 q:A5 e:- e:E5 | e:G#4 e:B4 e:E5 e:B4 q:G#5 q:- |
    e:A4 e:C5 e:E5 e:A5 e:C6 e:B5 q:A5 | e:A5 e:F5 q:Eb5 e:D5 e:B4 q:E5 |
    e:D5 e:F5 e:A5 e:F5 e:B5 e:A5 q:F5 | e:C5 e:E5 e:A5 e:E5 q:C6 q:- |
    e:A5 e:C6 q:Eb5 e:E5 e:G#5 q:B5 | q:A5 e:- e:E5 q:A4 q:- |
    q.:G5 e:E5 q:C5 q:G5 | q.:F5 e:D5 h:B4 | q.:G5 e:A5 q:G5 q:E5 | q.:C#5 e:E5 h:G5 |
    q.:A5 e:F5 q:D5 q:A5 | q.:G#5 e:F5 h:D5 | q:C5 q:E5 q:Eb5 q:A5 | e:G#5 e:B5 e:G#5 e:E5 q:D5 q:B4 |";

pub fn score() -> Result<Score> {
    let chords = chords(CHORDS, BEATS_PER_BAR)?;
    let lead = melody(LEAD, BEATS_PER_BAR)?;
    let mid = voice_lead(&chords, 55, 72);
    let high = voice_lead(&chords, 67, 84);

    let mut tick = Part::new(woodblock().pan(-0.6), -39.0, 0.25).tone(6000.0);
    let mut tock = Part::new(woodblock().pan(0.6), -40.0, 0.25).tone(6000.0);
    for bar in 0..BARS {
        tick.drum(bar, 93, "x.-.x.-.");
        tock.drum(bar, 86, "..x...x.");
    }
    // The music box winds up slowly: every fourth bar it rests a little.
    let mut music_box = Part::new(Mallets::glockenspiel().pan(0.15), -32.0, 0.5).spread(0.6);
    for bar in 0..BARS {
        let order: &[i8] = if bar % 4 == 3 {
            &[0, -1, 1, -1, 2, -1, -1, -1]
        } else {
            &[0, 1, 2, 1, -1, 2, 1, -1]
        };
        music_box = arpeggio(music_box, &chords, &high, bar..bar + 1, order, 0.7, 0.5);
    }
    let bass = two_feel(
        Part::new(Bass::finger(), -26.0, 0.1),
        &chords,
        36,
        0.55,
        0.7,
    );
    let mut hush = Part::new(Strings::warm(), -32.5, 0.45)
        .spread(0.7)
        .tone(2600.0);
    for (chord, notes) in chords.iter().zip(&mid) {
        for &note in notes {
            hush.push(chord.start, chord.beats, note, 0.55);
        }
    }

    let chops = comp(
        Part::new(pizzicato().pan(-0.35), -29.0, 0.3)
            .spread(0.3)
            .tone(3400.0),
        &chords,
        &mid,
        0..BARS,
        &[
            &[(1.0, 0.4, 0.66), (3.0, 0.4, 0.7)],
            &[(1.0, 0.4, 0.66), (3.0, 0.4, 0.7), (3.5, 0.4, 0.5)],
        ],
    );
    let mut drums = Part::new(kit(), -28.0, 0.12);
    let mut hats = Part::new(kit().pan(0.3), -43.0, 0.1);
    for bar in 0..BARS {
        drums.drum(
            bar,
            36,
            if bar % 4 == 3 {
                "X... ..o. x..o ...."
            } else {
                "X... .... x... ...."
            },
        );
        drums.drum(
            bar,
            38,
            if bar % 8 == 7 {
                ".... o... ..-- o-oo"
            } else {
                ".... o... ...- o..."
            },
        );
        hats.drum(bar, 42, "o-x- o-x- o-x- o-xo");
    }

    let plink = Part::new(pizzicato().pan(-0.1), -28.0, 0.3)
        .tone(3400.0)
        .melody(&lead, 0.85, 0.85, 0);
    let chime = Part::new(Mallets::marimba().pan(0.1), -26.0, 0.3).melody(&lead, 0.75, 0.8, 0);

    // A grumbling reed answers in the gaps on the off-beats.
    let mut grumble = Part::new(reed().pan(0.45), -31.0, 0.2).tone(1500.0);
    for bar in 0..BARS {
        for (beat, beats) in [(1.5, 0.35), (2.5, 0.35), (3.0, 0.35), (3.5, 0.4)] {
            let at = (bar * BEATS_PER_BAR) as f32 + beat;
            let chord = chord_at(&chords, at);
            let tones = chord.quality.tones;
            let tone = tones[(beat * 2.0) as usize % tones.len().min(3)];
            grumble.push(at, beats, in_octave((chord.root + tone) % 12, 48), 0.6);
        }
    }
    let guide = guide_line(&chords, 72);
    let strings = Part::new(Strings::ensemble().pan(-0.35), -33.0, 0.35)
        .tone(2600.0)
        .melody(&guide, 0.6, 0.95, 0);

    let mut ratchet = Part::new(woodblock().pan(0.5), -41.0, 0.15).tone(6000.0);
    let mut anvil = Part::new(kit().pan(-0.4), -41.0, 0.35);
    for bar in 0..BARS {
        ratchet.drum(
            bar,
            98,
            if bar % 2 == 0 {
                "xoox ooxo oxoo xoxo"
            } else {
                "xoxo xoox .... oooo"
            },
        );
        anvil.drum(bar, 56, if bar % 4 == 3 { "....x.x." } else { "......x." });
    }
    let doubles = Part::new(pizzicato().pan(0.3), -32.0, 0.2)
        .tone(3400.0)
        .melody(&harmonise(&lead, &chords, 0.4), 0.6, 0.8, 0);

    let horns = comp(
        Part::new(Brass::section().pan(0.15), -30.0, 0.35).spread(0.4),
        &chords,
        &mid,
        0..BARS,
        &[
            &[(0.0, 0.7, 0.9), (1.5, 0.3, 0.7), (2.0, 0.7, 0.85)],
            &[
                (0.0, 0.7, 0.9),
                (2.0, 0.3, 0.7),
                (2.5, 0.3, 0.75),
                (3.0, 0.7, 0.9),
            ],
        ],
    );
    let sparkle =
        Part::new(Mallets::glockenspiel().pan(-0.15), -35.0, 0.35).melody(&lead, 0.65, 0.9, 12);

    let layers = vec![
        Layer {
            name: "bed",
            enter: 0.0,
            parts: vec![tick, tock, music_box, bass, hush],
        },
        Layer {
            name: "rhythm",
            enter: 0.3,
            parts: vec![chops, drums, hats],
        },
        Layer {
            name: "lead",
            enter: 0.35,
            parts: vec![plink, chime],
        },
        Layer {
            name: "counter",
            enter: 0.55,
            parts: vec![grumble, strings],
        },
        Layer {
            name: "extra",
            enter: 0.75,
            parts: vec![ratchet, anvil, doubles],
        },
        Layer {
            name: "triumph",
            enter: 0.95,
            parts: vec![horns, sparkle],
        },
    ];
    Ok(Score {
        theme: MusicTheme::Clockwork,
        bpm: 116.0,
        bars: BARS,
        chords,
        lead,
        tonic: 9,
        minor: true,
        layers,
    })
}
