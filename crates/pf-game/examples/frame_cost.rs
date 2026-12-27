//! Measures what a frame costs the main thread, without a graphics card:
//! game logic, interface and the description of the scene.
//!
//! ```sh
//! cargo run --release --example frame_cost
//! ```

use glam::{Vec2, vec2};
use main::assets::GameAssets;
use main::game::Game;
use main::input::InputState;
use main::options::{Options, StartScreen};
use main::save::{Settings, Store};
use main::script::Action;
use pf_models::Models;
use pf_scene::{Camera, Scene};
use pf_ui::{Fonts, Ui};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

struct Counting;

static COUNT: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: hands everything on to the allocator of the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size() as u64, Relaxed);
        // SAFETY: as promised by the caller.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: as promised by the caller.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        COUNT.fetch_add(1, Relaxed);
        BYTES.fetch_add(size as u64, Relaxed);
        // SAFETY: as promised by the caller.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Size of a common phone.
const SIZE: (u32, u32) = (2400, 1080);
const FPS: f32 = 60.0;

struct Case {
    name: &'static str,
    screen: StartScreen,
    level: Option<&'static str>,
    solution: bool,
    run: bool,
    /// Control to press after a moment.
    tap: Option<&'static str>,
    /// Measures how the level is announced, and not what follows.
    opening: bool,
}

fn main() {
    let start = Instant::now();
    drop(Models::load(&GameAssets));
    println!("models built in {} ms", start.elapsed().as_millis());
    println!(
        "{:<26}{:>9}{:>9}{:>9}{:>9}{:>8}{:>9}{:>8}{:>8}",
        "microseconds a frame", "update", "p99", "scene", "p99", "allocs", "kB", "quads", "inst."
    );
    let play = |name, level, solution, run, tap| Case {
        name,
        screen: StartScreen::Play,
        level: Some(level),
        solution,
        run,
        tap,
        opening: false,
    };
    let other = |name, screen| Case {
        name,
        screen,
        level: None,
        solution: false,
        run: false,
        tap: None,
        opening: false,
    };
    let cases = [
        other("title", StartScreen::Title),
        other("levels", StartScreen::Levels),
        other("settings", StartScreen::Settings),
        Case {
            opening: true,
            ..play("level 13, opening", "13", false, false, None)
        },
        play("level 1, building", "1", false, false, None),
        play("level 22, building", "22", true, false, None),
        play("level 32, building", "32", true, false, None),
        play("level 22, 1x", "22", true, true, None),
        play("level 22, 2x", "22", true, true, Some("speed:2")),
        play("level 22, 4x", "22", true, true, Some("speed:4")),
        play("level 32, 1x", "32", true, true, None),
        play("level 32, 4x", "32", true, true, Some("speed:4")),
        other("editor", StartScreen::Editor),
    ];
    let wanted = std::env::args().nth(1).unwrap_or_default();
    for case in cases.iter().filter(|c| c.name.contains(&wanted)) {
        measure(case);
    }
}

fn measure(case: &Case) {
    let ui = Ui::new(Fonts::load(&GameAssets).expect("fonts"));
    let models = Models::load(&GameAssets);
    let mut game = Game::new(ui, models, Settings::default(), Store::new(None).claim());
    let options = Options {
        screen: Some(case.screen),
        level: case.level.map(str::to_owned),
        solution: case.solution,
        run: case.run,
        ..Options::default()
    };
    game.open(&options).expect("screen");
    let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 10.0, 0.5));
    let mut input = InputState::new(SIZE, 1.0);
    input.ui().scale = 2.6;
    input.ui().is_touch = true;

    let (mut updates, mut scenes) = (Vec::new(), Vec::new());
    let (mut count, mut bytes) = (0, 0);
    let (mut quads, mut instances) = (0, 0);
    // Levels are announced for some seconds, which a running machine ends.
    let (warm_up, frames) = match (case.opening, case.run) {
        (true, _) => (20, 280),
        (_, true) => (60, 480),
        _ => (420, 480),
    };
    for frame in 0..warm_up + frames {
        if let Some(tap) = case.tap
            && let Some(place) = game.locate(tap)
        {
            let place = place * game.ui.scale();
            match frame {
                30 => {
                    input.act(&Action::Point(vec2(place.x, place.y)), true);
                    input.act(&Action::Down, true);
                }
                32 => input.act(&Action::Up, true),
                _ => {}
            }
        }
        let before = (COUNT.load(Relaxed), BYTES.load(Relaxed));
        let start = Instant::now();
        let state = input.take(1.0 / FPS);
        game.update(&state);
        let middle = Instant::now();
        game.scene(SIZE.0 as f32 / SIZE.1 as f32, &mut scene);
        let end = Instant::now();
        if frame >= warm_up {
            updates.push((middle - start).as_secs_f32() * 1e6);
            scenes.push((end - middle).as_secs_f32() * 1e6);
            count += COUNT.load(Relaxed) - before.0;
            bytes += BYTES.load(Relaxed) - before.1;
            quads = quads.max(game.ui.output().quads.len());
            instances = instances.max(scene.instances.len());
        }
        std::hint::black_box(&scene);
    }
    let summary = |values: &mut Vec<f32>| {
        values.sort_by(f32::total_cmp);
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        (mean, values[values.len() * 99 / 100])
    };
    let (update, scene) = (summary(&mut updates), summary(&mut scenes));
    let frames = frames as u64;
    println!(
        "{:<26}{:>9.0}{:>9.0}{:>9.0}{:>9.0}{:>8}{:>9.1}{:>8}{:>8}",
        case.name,
        update.0,
        update.1,
        scene.0,
        scene.1,
        count / frames,
        bytes as f32 / 1000.0 / frames as f32,
        quads,
        instances
    );
}
