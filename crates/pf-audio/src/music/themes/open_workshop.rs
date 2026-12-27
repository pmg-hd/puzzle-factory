//! "Open Workshop": a warm, unhurried welcome in F major for the menus.

use crate::music::MusicTheme;
use crate::music::arrange::{Part, guide_line, harmonise, voice_lead};
use crate::music::drums::{Drum, DrumScore, LIGHT, Piece, RUN, Source};
use crate::music::notation::{chords, melody};
use crate::music::score::{
    BEATS_PER_BAR, Layer, Score, arpeggio, comp, nylon, reed, two_feel, vibes,
};
use anyhow::Result;
use tono_core::catalog::{Bass, Brass, ElectricPiano, Flute, Mallets, Strings};

const BARS: u32 = 24;

const CHORDS: &str = "Fmaj7 | Dm7 | Bbmaj7 | C7sus C7 | Am7 | Dm7 | Gm7 | C9 |
    Fmaj7 | Dm7 | Bbmaj7 | C7sus C7 | Am7 | D7 | Gm7 C7 | F6 |
    Bbmaj7 | C7 | Am7 | Dm7 | Gm7 | Am7 | Bbmaj7 | C7sus C7";

const LEAD: &str = "e:C5 e:F5 q.:A5 e:G5 q:F5 | q.:A5 e:F5 h:D5 | e:D5 e:F5 q.:A5 e:C6 q:Bb5 | q.:G5 e:F5 h:E5 |
    e:C5 e:E5 q.:G5 e:A5 q:E5 | q.:F5 e:E5 h:D5 | e:Bb4 e:D5 q.:F5 e:G5 q:D5 | h:E5 q:D5 q:C5 |
    e:C5 e:F5 q.:A5 e:G5 q:F5 | q.:A5 e:C6 h:A5 | e:D5 e:F5 q.:A5 e:C6 q:D6 | q.:C6 e:Bb5 q:G5 q:E5 |
    q:G5 q:E5 q:C5 q:E5 | q.:F#5 e:E5 q:D5 q:C5 | e:Bb4 e:D5 q:G5 q:E5 q:D5 | h.:F5 q:- |
    h:D6 e:C6 e:Bb5 q:A5 | h:Bb5 e:A5 e:G5 q:E5 | h.:G5 q:E5 | h.:F5 q:- |
    e:G5 e:A5 q:Bb5 q:D6 q:Bb5 | e:A5 e:Bb5 q:C6 q:E6 q:C6 | q.:D6 e:F6 h:D6 | q.:C6 e:Bb5 h:G5 |";

pub fn score() -> Result<Score> {
    let chords = chords(CHORDS, BEATS_PER_BAR)?;
    let lead = melody(LEAD, BEATS_PER_BAR)?;
    let pad = voice_lead(&chords, 55, 72);
    let guitar = voice_lead(&chords, 52, 69);

    let mut strings = Part::new(Strings::warm(), -31.0, 0.45)
        .spread(0.7)
        .tone(2600.0);
    for (chord, notes) in chords.iter().zip(&pad) {
        for &note in notes {
            strings.push(chord.start, chord.beats, note, 0.6);
        }
    }
    let picking: [&[i8]; 2] = [&[0, 1, 2, 3, 2, 1, 2, 1], &[0, 2, 1, 3, 2, 4, 2, 1]];
    let mut picked = Part::new(nylon().pan(-0.3), -28.5, 0.35)
        .spread(0.3)
        .tone(3400.0);
    for bar in 0..BARS {
        let order = picking[(bar / 8 % 2) as usize];
        picked = arpeggio(picked, &chords, &guitar, bar..bar + 1, order, 1.6, 0.62);
    }
    let bass = two_feel(Part::new(Bass::finger(), -25.0, 0.0), &chords, 38, 1.8, 0.6);

    let flute = Part::new(Flute::concert().pan(0.08), -26.0, 0.4).melody(&lead, 0.8, 0.96, 0);
    let shadow = Part::new(vibes().pan(-0.15), -33.0, 0.4).melody(&lead, 0.6, 1.0, -12);

    let breath = Part::new(reed().pan(0.12), -34.0, 0.4)
        .tone(2600.0)
        .melody(&lead, 0.7, 0.96, 0);

    let guide = guide_line(&chords, 65);
    let inner = Part::new(reed().pan(0.5), -34.0, 0.3)
        .tone(1500.0)
        .melody(&guide, 0.7, 0.95, 0);
    let bells = arpeggio(
        Part::new(Mallets::glockenspiel().pan(0.4), -38.5, 0.5),
        &chords,
        &pad,
        0..BARS,
        &[-1, -1, 2, -1, -1, 4, -1, -1],
        0.9,
        0.5,
    );

    let keys = comp(
        Part::new(ElectricPiano::rhodes().pan(-0.3), -33.0, 0.3).spread(0.4),
        &chords,
        &pad,
        0..BARS,
        &[
            &[(0.0, 1.3, 0.6), (1.5, 0.5, 0.45), (2.5, 1.2, 0.55)],
            &[(0.5, 1.0, 0.5), (2.0, 1.4, 0.6), (3.5, 0.5, 0.45)],
        ],
    );
    let horns = harmonise(&lead, &chords, 0.9);
    let brass = Part::new(Brass::section().pan(-0.35), -30.5, 0.4).melody(&horns, 0.55, 0.92, -12);
    let sparkle =
        Part::new(Mallets::glockenspiel().pan(0.2), -36.0, 0.4).melody(&lead, 0.6, 1.0, 12);

    let layers = vec![
        Layer {
            name: "bed",
            enter: 0.0,
            parts: vec![strings, picked, bass],
        },
        Layer {
            name: "lead",
            enter: 0.35,
            parts: vec![flute, shadow, breath],
        },
        Layer {
            name: "counter",
            enter: 0.55,
            parts: vec![inner, bells],
        },
        Layer {
            name: "extra",
            enter: 0.75,
            parts: vec![keys],
        },
        Layer {
            name: "triumph",
            enter: 0.95,
            parts: vec![brass, sparkle],
        },
    ];
    Ok(Score {
        theme: MusicTheme::Menu,
        bpm: 96.0,
        bars: BARS,
        chords,
        lead,
        tonic: 5,
        minor: false,
        drums: drums()?,
        layers,
    })
}

/// Brushes on a warm kit. The menu hears a soft kick, a cross-stick and a hat.
fn drums() -> Result<DrumScore> {
    use Drum::{Crash, Ghost, Hat, HighTom, Kick, LowTom, Ride, Rim, Shaker, Snare};
    let kit = vec![
        Piece::acoustic(Kick, 36, -11.5)
            .pan(0.05)
            .ring(0.16)
            .drive(2.4),
        Piece::acoustic(Rim, 37, -12.0).pan(0.05).takes(3),
        Piece::acoustic(Hat, 42, -16.0).pan(0.35).takes(3),
        Piece::new(Snare, Source::BrushTap, -6.5)
            .room(0.18)
            .takes(3),
        Piece::new(Ghost, Source::BrushSweep, -12.5)
            .pan(-0.15)
            .takes(3),
        Piece::new(Shaker, Source::Shaker, -12.5).pan(-0.3).takes(3),
        Piece::acoustic(Ride, 51, -14.0)
            .pan(-0.35)
            .ring(0.35)
            .takes(2),
        Piece::acoustic(LowTom, 41, -11.0)
            .pan(0.3)
            .ring(0.25)
            .drive(2.6)
            .tone(5000.0),
        Piece::acoustic(HighTom, 47, -11.0)
            .pan(-0.2)
            .ring(0.2)
            .drive(2.2)
            .tone(5000.0),
        Piece::acoustic(Crash, 49, -13.0)
            .pan(-0.2)
            .ring(0.7)
            .tone(7000.0)
            .room(0.2),
    ];
    DrumScore::new(BARS, 0.5, 0.85, kit)
        .lane_in(
            Kick,
            LIGHT..RUN,
            0..BARS,
            &["X... .... x... ....", "X... ...- x.-. ...."],
        )?
        .lane_in(Rim, LIGHT..RUN, 0..BARS, &["....o... ....o..."])?
        .lane(Hat, LIGHT, &["o.x. o.x. o.x. o.x-"])?
        // The brushes stir on every beat and tap on two and four.
        .lane(Kick, RUN, &["X... ..x. x... ....", "X... ...o x.o. ...."])?
        .lane(Snare, RUN, &["....X..- .-..X...", "....X..- .-..X.-o"])?
        .lane(Ghost, RUN, &["x.x.x.x."])?
        .lane(Shaker, 0.55, &["-oxo -oxo -oxo -oxo"])?
        .lane(Ride, 0.7, &["x.xxx.xx"])?
        .small_fill(
            2,
            &[
                (Snare, "........ x.oxo.x."),
                (LowTom, "........ ....x..x"),
                (Kick, "........ x......."),
            ],
        )?
        .big_fill(
            2,
            &[
                (HighTom, "........ x.xx...."),
                (LowTom, "........ ....x.xx"),
                (Kick, "........ x...x..."),
            ],
        )?
        .entry(
            &[(Snare, "o.oxo.xx"), (LowTom, "....x.x.")],
            &[(Kick, 1.0), (Crash, 0.8)],
        )?
        .ending(&[(Snare, "x.oxx"), (Kick, "....X"), (LowTom, "..x.x")])
}
