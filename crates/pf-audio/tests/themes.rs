//! Properties of the rendered soundtrack.

use pf_audio::MusicTheme;
use pf_audio::music::pack::Cursor;
use pf_audio::music::render::{ThemeAudio, render_theme};
use pf_audio::music::{MUSIC_RATE, SOLVED_ENTER};

fn decibels(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Left and right of all stems up to a drive.
fn mix(audio: &ThemeAudio, drive: f32) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0f32; 2]; audio.frames];
    for stem in audio.stems.iter().filter(|s| s.enter <= drive) {
        let mut cursor = Cursor::default();
        for (i, frame) in out.iter_mut().enumerate() {
            let (left, right) = stem.frame(&mut cursor, i);
            frame[0] += left;
            frame[1] += right;
        }
    }
    out
}

fn rms(frames: &[[f32; 2]]) -> f32 {
    (frames
        .iter()
        .map(|f| f[0] * f[0] + f[1] * f[1])
        .sum::<f32>()
        / (2 * frames.len()) as f32)
        .sqrt()
}

fn check(theme: MusicTheme) {
    let audio = render_theme(theme, &|| false).unwrap().unwrap();
    println!("{theme:?}: {:.1} MB", audio.bytes() as f32 / 1e6);
    assert!(audio.bytes() < 45_000_000, "{} bytes", audio.bytes());
    assert_eq!(audio.cues.goal_by_beat.len(), audio.beats as usize);
    assert!(audio.stems.iter().all(|s| s.data.frames() == audio.frames));

    let full = mix(&audio, SOLVED_ENTER - 0.01);
    let level = decibels(rms(&full));
    assert!((level + 18.0).abs() < 0.2, "the full mix has {level:.1} dB");

    let bed = mix(&audio, 0.0);
    // Nothing drops out: every second of the bed can be heard.
    for (second, part) in bed.chunks(MUSIC_RATE as usize).enumerate() {
        let level = decibels(rms(part));
        assert!(
            level > -40.0 || part.len() < 8_000,
            "second {second}: {level:.1} dB"
        );
    }
    for (name, mix) in [("bed", &bed), ("full", &full)] {
        for side in 0..2 {
            let mean = mix.iter().map(|f| f64::from(f[side])).sum::<f64>() / mix.len() as f64;
            assert!(mean.abs() < 0.003, "{name} has an offset of {mean}");
            // The step over the seam is no larger than those around it.
            let step = |i: usize| (mix[(i + 1) % mix.len()][side] - mix[i % mix.len()][side]).abs();
            let seam = step(mix.len() - 1);
            let usual = (0..2_000)
                .map(|i| step(mix.len() - 2_001 + i))
                .fold(0.0, f32::max);
            assert!(
                seam <= usual.max(0.02),
                "{name}: {seam} at the seam, {usual} before"
            );
        }
    }
}

#[test]
fn open_workshop() {
    check(MusicTheme::Menu);
}

#[test]
fn marimba_mischief() {
    check(MusicTheme::Marimba);
}

#[test]
fn blueprint_bossa() {
    check(MusicTheme::Bossa);
}

#[test]
fn escapement() {
    check(MusicTheme::Clockwork);
}

#[test]
fn rendering_can_be_cancelled() {
    assert!(render_theme(MusicTheme::Menu, &|| true).unwrap().is_none());
}
