//! "Marimba Mischief": a cheeky swing tune in C over rhythm-section harmony.

use crate::music::MusicTheme;
use crate::music::arrange::{Part, guide_line, voice_lead};
use crate::music::drums::{Drum, DrumScore, LIGHT, Piece, RUN};
use crate::music::notation::{chords, melody};
use crate::music::score::{
    BEATS_PER_BAR, Layer, Score, arpeggio, comp, pizzicato, reed, two_feel, vibes, walk_fill,
    woodblock,
};
use anyhow::Result;
use tono_core::catalog::{Bass, Brass, Mallets, Organ};

const BARS: u32 = 32;
/// Off-beat position; slightly tighter than a triplet at this tempo.
const SWING: f32 = 0.64;

const CHORDS: &str = "C6 | A7 | Dm7 | G7 | C6 | Ebdim7 | Dm7 | G7 |
    C6 | A7 | Dm7 | G7 | C6 C7 | F6 F#dim7 | C6/G G7 | C6 |
    E7 | E7 | Am7 | Am7 | D7 | D7 | Dm7 | G7 |
    C6 | A7 | Dm7 | G7 | C6 C7 | F6 F#dim7 | C6/G G7 | C6 G7";

const LEAD: &str = "e:E5 e:G5 e:- e:A5 q:G5 q:E5 | e:- e:C#5 e:E5 e:G5 q:A5 q:- |
    e:F5 e:A5 e:- e:G5 q:F5 q:D5 | e:- e:B4 e:D5 e:F5 q:E5 q:D5 |
    e:E5 e:G5 e:- e:A5 q:C6 q:A5 | e:- e:A5 e:F#5 e:Eb5 q:C5 q:- |
    e:D5 e:F5 q:A5 e:F5 e:E5 e:D5 e:C5 | e:B4 e:D5 e:- e:G5 q:F5 q:- |
    e:E5 e:G5 e:- e:A5 q:G5 q:E5 | e:- e:C#5 e:E5 e:G5 q:A5 q:- |
    e:F5 e:A5 e:- e:G5 q:F5 q:D5 | e:- e:B4 e:D5 e:F5 q:E5 q:D5 |
    e:G5 e:A5 q:C6 e:- e:A5 q:Bb5 | q:A5 e:F5 e:D5 e:C5 e:Eb5 q:F#5 |
    q:G5 e:E5 e:C5 e:D5 e:F5 e:- e:B4 | q:C5 e:- e:G4 q:C5 q:- |
    q:G#5 e:- e:E5 q:B5 q:G#5 | e:- e:D6 e:- e:B5 h:G#5 |
    q:A5 e:- e:E5 q:C6 q:A5 | e:- e:B5 e:- e:G5 h:E5 |
    q:F#5 e:- e:D5 q:A5 q:F#5 | e:- e:C6 e:- e:A5 h:F#5 |
    q:F5 e:- e:D5 q:A5 q:F5 | e:D5 e:F5 e:A5 e:B5 q:D6 q:B5 |
    e:E5 e:G5 e:- e:A5 q:G5 q:E5 | e:- e:C#5 e:E5 e:G5 q:A5 q:- |
    e:F5 e:A5 e:- e:G5 q:F5 q:D5 | e:- e:B4 e:D5 e:F5 q:E5 q:D5 |
    e:G5 e:A5 q:C6 e:- e:A5 q:Bb5 | q:A5 e:F5 e:D5 e:C5 e:Eb5 q:F#5 |
    q:G5 e:E5 e:C5 e:D5 e:F5 e:- e:B4 | q:C5 e:- e:E5 q:G5 q:- |";

pub fn score() -> Result<Score> {
    let chords = chords(CHORDS, BEATS_PER_BAR)?;
    let lead = melody(LEAD, BEATS_PER_BAR)?;
    let high = voice_lead(&chords, 59, 76);
    let low = voice_lead(&chords, 52, 69);

    let mut chimes = Part::new(vibes().pan(0.2), -31.5, 0.45).spread(0.6);
    for (chord, notes) in chords.iter().zip(&high) {
        for (i, &note) in notes.iter().enumerate() {
            // Rolled from the bottom, like four mallets.
            chimes.push(chord.start + i as f32 * 0.06, chord.beats * 0.9, note, 0.5);
        }
    }
    let chops = comp(
        Part::new(pizzicato().pan(-0.35), -29.0, 0.3)
            .spread(0.3)
            .tone(3400.0),
        &chords,
        &low,
        0..BARS,
        &[
            &[(1.0, 0.45, 0.62), (3.0, 0.45, 0.68)],
            &[(1.0, 0.45, 0.62), (2.5, 0.4, 0.45), (3.0, 0.45, 0.66)],
        ],
    );
    let bass = two_feel(
        Part::new(Bass::finger(), -25.5, 0.0),
        &chords,
        36,
        0.95,
        0.68,
    );

    let fill = walk_fill(Part::new(Bass::finger(), -26.5, 0.0), &chords, 36, 0.62);
    let mallet = Part::new(Mallets::marimba().pan(-0.05), -24.0, 0.3)
        .spread(0.15)
        .melody(&lead, 0.84, 0.9, 0);
    let under = Part::new(pizzicato().pan(0.15), -32.0, 0.15)
        .tone(3400.0)
        .melody(&lead, 0.6, 0.8, -12);

    let guide = guide_line(&chords, 64);
    let inner = Part::new(reed().pan(0.55), -33.0, 0.25)
        .tone(1500.0)
        .melody(&guide, 0.7, 0.9, 0);
    let ripple = arpeggio(
        Part::new(Mallets::marimba().pan(-0.55), -31.5, 0.3),
        &chords,
        &high,
        0..BARS,
        &[-1, 0, 1, 2, -1, 1, 2, 3],
        0.4,
        0.55,
    );

    let stabs = comp(
        Part::new(Organ::rock().pan(-0.3), -36.0, 0.2).tone(3000.0),
        &chords,
        &high,
        0..BARS,
        &[
            &[(0.5, 0.35, 0.8), (2.5, 0.5, 0.75)],
            &[(1.5, 0.3, 0.8), (3.5, 0.5, 0.7)],
        ],
    );
    let mut blocks = Part::new(woodblock().pan(0.45), -40.0, 0.2).tone(6000.0);
    for bar in 0..BARS {
        blocks.drum(bar, if bar % 2 == 0 { 88 } else { 84 }, "x..o.x..");
    }
    let horns = comp(
        Part::new(Brass::section().pan(0.2), -30.0, 0.35).spread(0.4),
        &chords,
        &high,
        0..BARS,
        &[
            &[(0.0, 1.2, 0.75), (1.5, 0.4, 0.9)],
            &[(0.0, 0.4, 0.8), (1.5, 0.4, 0.7), (2.5, 1.0, 0.9)],
        ],
    );
    let sparkle =
        Part::new(Mallets::glockenspiel().pan(0.15), -35.0, 0.35).melody(&lead, 0.65, 0.9, 12);

    let layers = vec![
        Layer {
            name: "bed",
            enter: 0.0,
            parts: vec![chimes, chops, bass],
        },
        Layer {
            name: "rhythm",
            enter: 0.3,
            parts: vec![fill],
        },
        Layer {
            name: "lead",
            enter: 0.35,
            parts: vec![mallet, under],
        },
        Layer {
            name: "counter",
            enter: 0.55,
            parts: vec![inner, ripple],
        },
        Layer {
            name: "extra",
            enter: 0.75,
            parts: vec![stabs, blocks],
        },
        Layer {
            name: "triumph",
            enter: 0.95,
            parts: vec![horns, sparkle],
        },
    ]
    .into_iter()
    .map(|layer| Layer {
        parts: layer.parts.into_iter().map(|p| p.swung(SWING)).collect(),
        ..layer
    })
    .collect();
    Ok(Score {
        theme: MusicTheme::Marimba,
        bpm: 132.0,
        bars: BARS,
        chords,
        lead,
        tonic: 0,
        minor: false,
        drums: drums()?,
        layers,
    })
}

/// A small swing kit that has seen a few circus tents: a bouncing kick, a loose
/// snare with chatter, a ride cymbal, and toms for the middle part.
fn drums() -> Result<DrumScore> {
    use Drum::{Clap, Crash, Ghost, HighTom, Kick, LowTom, MidTom, OpenHat, Pedal, Ride, Snare};
    let kit = vec![
        Piece::acoustic(Kick, 36, -15.0)
            .ring(0.15)
            .drive(3.0)
            .room(0.06),
        Piece::acoustic(Snare, 38, -9.5)
            .tune(0.96)
            .drive(2.0)
            .room(0.16)
            .takes(3),
        Piece::acoustic(Ghost, 38, -12.5)
            .drive(1.5)
            .tune(1.05)
            .ring(0.07)
            .tone(5000.0)
            .takes(3),
        Piece::acoustic(Ride, 51, -14.0).pan(0.3).ring(0.3).takes(3),
        Piece::acoustic(Pedal, 44, -15.0).pan(-0.3).takes(3),
        Piece::acoustic(OpenHat, 46, -15.0)
            .pan(-0.3)
            .ring(0.16)
            .takes(2),
        Piece::acoustic(Crash, 49, -12.5)
            .pan(-0.25)
            .ring(0.8)
            .room(0.2),
        Piece::acoustic(Clap, 39, -11.0)
            .pan(-0.1)
            .room(0.25)
            .takes(2),
        Piece::acoustic(LowTom, 41, -15.0)
            .pan(0.3)
            .ring(0.24)
            .drive(3.0),
        Piece::acoustic(MidTom, 45, -13.0)
            .pan(0.05)
            .ring(0.2)
            .drive(2.6),
        Piece::acoustic(HighTom, 48, -12.0)
            .pan(-0.2)
            .ring(0.17)
            .drive(2.2),
    ];
    DrumScore::new(BARS, SWING, 0.6, kit)
        .lane_in(
            Kick,
            LIGHT..RUN,
            0..BARS,
            &["X.-.x.-.", "X.-.x.-.", "X.-.x.-.", "X.-.x.-x"],
        )?
        .lane_in(
            Snare,
            LIGHT..RUN,
            0..BARS,
            &["..o...o.", "..o...o.", "..o...o.", "..o...o-"],
        )?
        .lane(Pedal, LIGHT, &["..x...x."])?
        .lane(Ride, LIGHT, &["x.xox.xo"])?
        // The bounce.
        .lane(Kick, RUN, &["X..xx...", "X..xx..o", "X..xx...", "X.ox...x"])?
        .lane(
            Snare,
            RUN,
            &["..X...X.", "..X...X.", "..X...X.", "..X...Xo"],
        )?
        .lane_in(Ghost, RUN..2.0, 0..16, &["-..o-..-", "-..-.o.-"])?
        // Toms growl under the middle part.
        .lane_in(LowTom, RUN..2.0, 16..24, &["o.-.o.-.", "o.-.o.oo"])?
        .lane_in(MidTom, 0.5..2.0, 16..24, &["...o...o", "...o...."])?
        .lane_in(Ghost, RUN..2.0, 24..BARS, &["-..o-..-", "-o.-.o.-"])?
        .lane(OpenHat, 0.6, &[".......x", "...x...x"])?
        .lane(Clap, 0.72, &["..x...x."])?
        .lane(HighTom, 0.8, &["........", ".....o.."])?
        .small_fill(
            2,
            &[
                (Snare, ".... .... X.ox o.X."),
                (Kick, ".... .... x... x..."),
            ],
        )?
        .small_fill(
            2,
            &[
                (HighTom, ".... .... x.x. ...."),
                (MidTom, ".... .... .... x..."),
                (LowTom, ".... .... .... ..X."),
                (Pedal, ".... .... ..x. ..x."),
            ],
        )?
        .big_fill(
            4,
            &[
                (Snare, "X.o. x.o. .... ...."),
                (HighTom, ".... .... X.x. ...."),
                (MidTom, ".... .... ...x x..."),
                (LowTom, ".... .... .... ..XX"),
                (Kick, "x... x... x... x..."),
            ],
        )?
        .big_fill(
            2,
            &[
                (Snare, ".... .... xoxo xxXX"),
                (LowTom, ".... .... x... x..."),
                (Kick, ".... .... x... x..."),
            ],
        )?
        .entry(
            &[
                (Snare, "o.x. ...."),
                (HighTom, "..o. x..."),
                (LowTom, ".... ..X."),
                (Ghost, "...o .o.x"),
                (Kick, "x... x..."),
            ],
            &[(Kick, 1.0), (Crash, 0.9)],
        )?
        .ending(&[
            (HighTom, "x... ."),
            (LowTom, "..X. ."),
            (Snare, ".... x"),
            (Kick, "x... X"),
            (OpenHat, ".... x"),
        ])
}
