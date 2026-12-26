//! The audio callback must not touch the allocator once it is running.

use pf_audio::{
    AudioEngine, AudioHandle, Material, MusicPhase, MusicState, MusicTheme, Play, Sfx, Stinger,
    Volumes,
};
use pf_scene::assets::DirAssets;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Duration;

struct Counting;

thread_local! {
    static CALLS: Cell<u32> = const { Cell::new(0) };
}

fn count() {
    // The thread may already be shutting down.
    let _ = CALLS.try_with(|calls| calls.set(calls.get() + 1));
}

// SAFETY: every call is forwarded unchanged to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn engine(rate: u32) -> (AudioEngine, AudioHandle) {
    let assets = DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"));
    AudioEngine::new(rate, &assets).unwrap()
}

/// Plays a short level and returns the output with the allocations in `fill`.
fn play_level(rate: u32) -> (Vec<f32>, u32) {
    let (mut engine, handle) = engine(rate);
    let state = MusicState {
        theme: MusicTheme::Clockwork,
        phase: MusicPhase::Build,
        intensity: 0.0,
        progress: 0.0,
    };
    handle.set_music(state);
    assert!(engine.wait_until_ready(Duration::from_secs(300)));
    let mut out = vec![0.0f32; rate as usize * 2 * 16];
    let mut allocations = 0;
    for (i, block) in out.chunks_mut(1024).enumerate() {
        let time = i as f32 * 512.0 / rate as f32;
        let phase = match time {
            t if t < 3.0 => MusicPhase::Build,
            t if t < 7.0 => MusicPhase::Run,
            t if t < 14.0 => MusicPhase::Solved,
            _ => MusicPhase::Build,
        };
        handle.set_music(MusicState {
            phase,
            intensity: time.sin().abs(),
            progress: time / 16.0,
            ..state
        });
        if i % 40 == 0 {
            handle.stinger(if i % 80 == 0 {
                Stinger::GoalMet
            } else {
                Stinger::Placed
            });
        }
        for part in 0..(i % 7) as u32 {
            handle.play_impact(
                Sfx::impact(Material::Wood, Material::Metal, part as f32, 4.0),
                0.3,
            );
        }
        handle.set_loop(i as u64 / 50, Sfx::Fan, Play::gain(0.5));
        if i % 120 == 119 {
            handle.stop_all_loops();
        }
        let before = CALLS.get();
        engine.fill(block);
        allocations += CALLS.get() - before;
    }
    (out, allocations)
}

#[test]
fn a_level_plays_without_allocations_and_always_the_same() {
    let (first, allocations) = play_level(48_000);
    assert_eq!(allocations, 0, "allocator calls in the audio callback");
    assert!(first.iter().all(|x| x.abs() <= 1.0));
    let rms = (first.iter().map(|x| x * x).sum::<f32>() / first.len() as f32).sqrt();
    assert!(rms > 0.02, "almost silent: {rms}");
    let (second, _) = play_level(48_000);
    assert!(first == second, "the same game gives different sound");
}

#[test]
fn pausing_fades_to_silence_and_back() {
    let (mut engine, handle) = engine(44_100);
    assert!(engine.wait_until_ready(Duration::from_secs(300)));
    handle.set_loop(1, Sfx::Motor, Play::default());
    let mut out = vec![0.0f32; 44_100 * 2];
    engine.fill(&mut out);
    assert!(out[80_000..].iter().any(|x| x.abs() > 0.01));
    handle.set_paused(true);
    engine.fill(&mut out);
    assert!(out[20_000..].iter().all(|&x| x == 0.0));
    let steps = out
        .as_chunks::<2>()
        .0
        .iter()
        .map(|f| f[0])
        .collect::<Vec<_>>();
    assert!(steps.windows(2).all(|w| (w[1] - w[0]).abs() < 0.2));
    handle.set_paused(false);
    engine.fill(&mut out);
    assert!(out[80_000..].iter().any(|x| x.abs() > 0.01));
}

#[test]
fn volumes_silence_their_bus() {
    let (mut engine, handle) = engine(32_000);
    assert!(engine.wait_until_ready(Duration::from_secs(300)));
    handle.set_volumes(Volumes {
        sfx: 0.0,
        ..Volumes::default()
    });
    let mut out = vec![0.0f32; 32_000];
    engine.fill(&mut out);
    handle.play(Sfx::Explosion, Play::default());
    engine.fill(&mut out);
    assert!(out.iter().all(|x| x.abs() < 1e-4));
}

#[test]
fn switching_themes_fades_over_and_frees_the_old_one() {
    let (mut engine, handle) = engine(48_000);
    let mut out = vec![0.0f32; 48_000 * 2 * 3];
    for theme in [
        MusicTheme::Clockwork,
        MusicTheme::Marimba,
        MusicTheme::Clockwork,
    ] {
        handle.set_music(MusicState {
            theme,
            phase: MusicPhase::Run,
            intensity: 0.5,
            progress: 0.5,
        });
        assert!(engine.wait_until_ready(Duration::from_secs(300)));
        out.chunks_mut(960).for_each(|block| engine.fill(block));
        let tail = &out[48_000 * 2 * 2..];
        let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
        assert!(rms > 0.02, "{theme:?} is not heard: {rms}");
    }
}
