//! "Blueprint Bossa": relaxed, slightly wistful bossa nova in G.

use crate::music::MusicTheme;
use crate::music::arrange::{Part, fifth, guide_line, harmonise, in_octave, voice_lead};
use crate::music::notation::{chords, melody};
use crate::music::score::{
    BEATS_PER_BAR, Layer, Score, arpeggio, comp, kit, nylon, reed, vibes, woodblock,
};
use anyhow::Result;
use tono_core::catalog::{Bass, Brass, ElectricPiano, Flute, Mallets, Strings};

const BARS: u32 = 32;

const CHORDS: &str = "Gmaj9 | Gmaj9 | Em9 | Em9 | Am9 | D13 | Bm7 | E7 |
    Am9 | Cm6 | Bm7 | E7 | Am9 | D13 | G69 | D7 |
    Cmaj7 | Cm6 | Bm7 | Bbdim7 | Am7 | D7 | Gmaj7 | G7 |
    Cmaj7 | F7 | Bm7 | E7 | Am7 | D13 | G69 | D7sus D7";

const LEAD: &str = "q:- e:B4 e:D5 q.:F#5 e:E5 | q.:D5 e:B4 h:D5 | q:- e:B4 e:E5 q.:G5 e:F#5 | q.:E5 e:D5 h:B4 |
    q:- e:C5 e:E5 q.:G5 e:A5 | q.:B5 e:A5 q.:F#5 e:E5 | q.:D5 e:F#5 h:A5 | q:G#5 q:B5 h:- |
    q:- e:C5 e:E5 q.:G5 e:B5 | q.:A5 e:G5 q.:Eb5 e:C5 | q:- e:D5 e:F#5 q.:A5 e:B5 | q.:G#5 e:E5 h:D5 |
    q.:C5 e:E5 q.:G5 e:E5 | q.:F#5 e:A5 h:C6 | q.:B5 e:A5 h:G5 | h:- e:A4 e:C5 q:D5 |
    h.:E5 e:G5 e:B5 | h.:A5 e:G5 e:Eb5 | h.:D5 e:F#5 e:A5 | h.:G5 e:E5 e:C#5 |
    q.:C5 e:E5 q.:A5 e:G5 | q.:F#5 e:D5 h:A5 | q:- e:B4 e:D5 e:F#5 e:G5 q:B5 | q.:D6 e:B5 h:F5 |
    h.:E5 e:G5 e:C6 | h.:A5 e:C6 e:Eb6 | h.:D6 e:B5 e:A5 | h.:G#5 e:F#5 e:E5 |
    q.:C5 e:E5 q.:A5 e:C6 | q.:B5 e:A5 q.:F#5 e:E5 | q.:G5 e:D5 h:B4 | w:- |";

pub fn score() -> Result<Score> {
    let chords = chords(CHORDS, BEATS_PER_BAR)?;
    let lead = melody(LEAD, BEATS_PER_BAR)?;
    let keys = voice_lead(&chords, 55, 74);
    let guitar = voice_lead(&chords, 52, 70);

    // The two-bar rhythm answers itself, off the beat in the second bar.
    let batida: [&[(f32, f32, f32)]; 2] = [
        &[(0.0, 1.2, 0.62), (1.5, 0.9, 0.52), (3.0, 0.45, 0.55)],
        &[(0.5, 0.9, 0.5), (2.0, 1.1, 0.6), (3.5, 0.6, 0.5)],
    ];
    let rhodes = comp(
        Part::new(ElectricPiano::rhodes().pan(-0.25), -29.0, 0.35).spread(0.45),
        &chords,
        &keys,
        0..BARS,
        &batida,
    );
    let strum = arpeggio(
        Part::new(nylon().pan(0.45), -29.0, 0.3).tone(3400.0),
        &chords,
        &guitar,
        0..BARS,
        &[0, -1, 1, 2, -1, 1, 3, -1],
        1.1,
        0.55,
    );
    let mut bass = Part::new(Bass::finger(), -25.0, 0.0);
    for chord in &chords {
        let root = in_octave(chord.bass, 40);
        let fifth = in_octave(fifth(chord), 38);
        bass.push(chord.start, 1.4, root, 0.66);
        if chord.beats > 2.0 {
            bass.push(chord.start + 1.5, 0.45, fifth, 0.5);
            bass.push(chord.start + 2.0, 1.4, fifth, 0.62);
            bass.push(chord.start + 3.5, 0.45, root, 0.5);
        }
    }

    let mut drums = Part::new(kit(), -29.0, 0.12);
    let mut rim = Part::new(kit().pan(-0.25), -36.5, 0.25);
    let mut shaker = Part::new(kit().pan(0.35), -42.0, 0.08);
    for bar in 0..BARS {
        drums.drum(bar, 36, "x..o x..o");
        if bar % 8 == 7 {
            drums.drum(bar, 47, ".... ..o. .... x.o-");
            drums.drum(bar, 43, ".... .... ..o. ....");
        }
        rim.drum(bar, 37, if bar % 2 == 0 { "x..x..x." } else { "..x..x.." });
        shaker.drum(bar, 42, "x-o-x-o- x-o-x-oo");
    }

    let flute = Part::new(Flute::concert().pan(0.05), -26.0, 0.4).melody(&lead, 0.78, 0.97, 0);
    let shadow = Part::new(vibes().pan(0.2), -31.0, 0.4).melody(&lead, 0.62, 1.0, 0);

    let breath = Part::new(reed().pan(-0.1), -34.5, 0.4)
        .tone(2600.0)
        .melody(&lead, 0.7, 0.96, 0);

    let guide = guide_line(&chords, 66);
    let strings = Part::new(Strings::ensemble().pan(-0.5), -31.5, 0.5)
        .tone(2600.0)
        .melody(&guide, 0.65, 1.0, 0);
    let echo = arpeggio(
        Part::new(Mallets::marimba().pan(0.45), -33.0, 0.35),
        &chords,
        &keys,
        0..BARS,
        &[-1, 3, -1, 2, 1, -1, 2, -1],
        0.45,
        0.5,
    );

    let mut agogo = Part::new(woodblock().pan(-0.45), -39.0, 0.25).tone(6000.0);
    for bar in 0..BARS {
        agogo.drum(
            bar,
            79,
            if bar % 2 == 0 {
                "x..o.... x......."
            } else {
                "....x..o ........"
            },
        );
        agogo.drum(
            bar,
            84,
            if bar % 2 == 0 {
                "......x. ......o."
            } else {
                "x....... ..o....."
            },
        );
    }
    let mut cabasa = Part::new(kit().pan(-0.35), -46.0, 0.1);
    for bar in 0..BARS {
        cabasa.drum(bar, 42, "-xo- xo-x -xo- xo-x");
        if bar % 2 == 1 {
            cabasa.drum(bar, 46, ".......o");
        }
    }
    let answers = arpeggio(
        Part::new(vibes().pan(-0.1), -34.0, 0.35),
        &chords,
        &keys,
        0..BARS,
        &[-1, -1, -1, -1, -1, 1, 2, 3],
        0.8,
        0.55,
    );

    let horns = harmonise(&lead, &chords, 0.9);
    let brass = Part::new(Brass::section().pan(-0.35), -30.5, 0.4).melody(&horns, 0.55, 0.95, -12);
    let sparkle =
        Part::new(Mallets::glockenspiel().pan(0.25), -36.0, 0.45).melody(&lead, 0.6, 1.0, 12);

    let layers = vec![
        Layer {
            name: "bed",
            enter: 0.0,
            parts: vec![rhodes, strum, bass],
        },
        Layer {
            name: "rhythm",
            enter: 0.3,
            parts: vec![drums, rim, shaker],
        },
        Layer {
            name: "lead",
            enter: 0.35,
            parts: vec![flute, shadow, breath],
        },
        Layer {
            name: "counter",
            enter: 0.55,
            parts: vec![strings, echo],
        },
        Layer {
            name: "extra",
            enter: 0.75,
            parts: vec![agogo, cabasa, answers],
        },
        Layer {
            name: "triumph",
            enter: 0.95,
            parts: vec![brass, sparkle],
        },
    ];
    Ok(Score {
        theme: MusicTheme::Bossa,
        bpm: 128.0,
        bars: BARS,
        chords,
        lead,
        tonic: 7,
        minor: false,
        layers,
    })
}
