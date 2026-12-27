//! Properties of the rendered soundtrack.

use pf_audio::music::director::{Deck, MusicPlayer};
use pf_audio::music::pack::Cursor;
use pf_audio::music::render::{ThemeAudio, render_theme};
use pf_audio::music::{MUSIC_RATE, SOLVED_ENTER};
use pf_audio::{MusicPhase, MusicState, MusicTheme};
use std::sync::Arc;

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
    let megabytes = |bytes: usize| bytes as f32 / 1e6;
    let (all, kit) = (megabytes(audio.bytes()), megabytes(audio.kit.bytes()));
    println!("{theme:?}: {all:.1} MB, the drums {kit:.1} MB");
    assert!(all < 36.0 && kit < 2.6, "{all} MB, the drums {kit} MB");
    assert_eq!(audio.cues.goal_by_beat.len(), audio.beats as usize);
    assert!(audio.stems.iter().all(|s| s.data.frames() == audio.frames));

    let full = mix(&audio, SOLVED_ENTER - 0.01);
    let level = decibels(rms(&full));
    assert!((level + 18.5).abs() < 0.2, "the full mix has {level:.1} dB");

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
    attempt(audio);
}

/// Building, a run and building again, as the game asks for them.
fn attempt(audio: ThemeAudio) {
    let theme = audio.theme;
    let state = |phase, intensity| MusicState {
        theme,
        phase,
        intensity,
        progress: 0.0,
    };
    let mut player = MusicPlayer::new();
    let deck = Deck::new(Arc::new(audio), state(MusicPhase::Build, 0.3));
    assert!(player.insert(Box::new(deck)).is_none());
    assert!(player.retire().is_none());
    let mut play = |phase, intensity, seconds: u32| {
        player.set_state(state(phase, intensity));
        let mut out = vec![0.0f32; (seconds * MUSIC_RATE * 2) as usize];
        out.chunks_mut(640).for_each(|block| player.fill(block));
        assert!(out.iter().all(|x| x.abs() < 1.6), "{theme:?} is too loud");
        out.as_chunks::<2>().0.to_vec()
    };
    let second = MUSIC_RATE as usize;
    let before = decibels(rms(&play(MusicPhase::Build, 0.3, 12)[second..]));
    let calm = decibels(rms(&play(MusicPhase::Run, 0.1, 10)[second..]));
    let busy = decibels(rms(&play(MusicPhase::Run, 1.0, 10)[second..]));
    let after = decibels(rms(&play(MusicPhase::Build, 0.3, 12)[4 * second..]));
    println!("{theme:?}: {before:.1} dB, running {calm:.1} and {busy:.1}, then {after:.1}");
    for running in [calm, busy] {
        assert!((0.0..1.6).contains(&(running - before)), "{running} dB");
    }
    // Later blocks of the building phase add a quiet second layer, which makes
    // it no louder.
    assert!((after - before).abs() < 0.8, "{after} dB after {before} dB");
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
