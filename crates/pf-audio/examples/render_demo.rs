//! Renders the soundtrack and all sound effects to WAV files.
//!
//! ```text
//! cargo run --release -p pf-audio --example render_demo -- OUTPUT_DIR [ASSETS_DIR]
//! ```
//!
//! Every theme goes through the phases of a level: building, running with more
//! and more action, goals, the fanfare and back. A text file next to each WAV
//! lists what happens when. `THEME_start_stop.wav` is one short attempt: building,
//! Start, running with a goal on the way, Stop, building.

use anyhow::{Context, Result, ensure};
use pf_audio::{
    AudioEngine, AudioHandle, Material, MusicPhase, MusicState, MusicTheme, Play, Sfx, Size,
    Stinger, Volumes,
};
use pf_scene::assets::DirAssets;
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;

struct Recorder {
    engine: AudioEngine,
    samples: Vec<f32>,
    log: String,
    busy: Duration,
}

impl Recorder {
    fn run(&mut self, seconds: f32) {
        let mut frames = (seconds * RATE as f32) as usize;
        // A typical device period.
        let mut block = [0.0f32; 480 * 2];
        while frames > 0 {
            let count = frames.min(480);
            let start = Instant::now();
            self.engine.fill(&mut block[..count * 2]);
            self.busy += start.elapsed();
            self.samples.extend_from_slice(&block[..count * 2]);
            frames -= count;
        }
    }

    fn note(&mut self, text: &str) {
        let at = self.samples.len() as f32 / 2.0 / RATE as f32;
        // Writing to a string cannot fail.
        let _ = writeln!(self.log, "{at:8.2} {text}");
    }

    fn save(&mut self, path: &Path) -> Result<()> {
        let seconds = self.samples.len() as f32 / 2.0 / RATE as f32;
        let load = self.busy.as_secs_f32() / seconds * 100.0;
        println!(
            "{}: {seconds:.0} s, mixing takes {load:.2} % of one core",
            path.display()
        );
        write_wav(path, &self.samples)?;
        std::fs::write(path.with_extension("txt"), &self.log)?;
        self.samples.clear();
        self.log.clear();
        self.busy = Duration::ZERO;
        Ok(())
    }
}

fn write_wav(path: &Path, samples: &[f32]) -> Result<()> {
    let bytes = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(bytes as usize + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 4).to_le_bytes());
    out.extend_from_slice(b"\x04\0\x10\0data");
    out.extend_from_slice(&bytes.to_le_bytes());
    out.extend(
        samples
            .iter()
            .flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()),
    );
    std::fs::write(path, out).with_context(|| format!("cannot write {}", path.display()))
}

fn theme_tour(recorder: &mut Recorder, handle: &AudioHandle, theme: MusicTheme) {
    let set = |recorder: &mut Recorder, phase, intensity, progress, seconds| {
        recorder.note(&format!(
            "{phase:?} intensity {intensity} progress {progress}"
        ));
        handle.set_music(MusicState {
            theme,
            phase,
            intensity,
            progress,
        });
        recorder.run(seconds);
    };
    set(recorder, MusicPhase::Menu, 0.0, 0.0, 12.0);
    set(recorder, MusicPhase::Build, 0.0, 0.0, 35.0);
    handle.stinger(Stinger::Placed);
    set(recorder, MusicPhase::Build, 0.0, 0.0, 15.0);
    set(recorder, MusicPhase::Run, 0.1, 0.0, 12.0);
    set(recorder, MusicPhase::Run, 0.7, 0.3, 12.0);
    handle.stinger(Stinger::GoalMet);
    set(recorder, MusicPhase::Run, 1.0, 0.6, 14.0);
    handle.stinger(Stinger::GoalMet);
    set(recorder, MusicPhase::Run, 0.8, 0.9, 6.3);
    set(recorder, MusicPhase::Solved, 0.5, 1.0, 30.0);
    set(recorder, MusicPhase::Build, 0.0, 0.0, 10.0);
}

/// One attempt, with the clicks of the two buttons.
fn start_stop(recorder: &mut Recorder, handle: &AudioHandle, theme: MusicTheme) {
    let set = |phase, intensity, progress| {
        handle.set_music(MusicState {
            theme,
            phase,
            intensity,
            progress,
        });
    };
    recorder.note("building");
    set(MusicPhase::Build, 0.3, 0.0);
    recorder.run(6.3);
    recorder.note("Start");
    handle.play(Sfx::MachineStart, Play::default());
    for (seconds, intensity, progress) in [
        (3.0, 0.1, 0.0),
        (3.5, 0.5, 0.0),
        (4.0, 0.7, 0.5),
        (4.5, 1.0, 0.5),
    ] {
        if progress > 0.0 && intensity < 1.0 {
            recorder.note("a goal is met");
            handle.stinger(Stinger::GoalMet);
        }
        recorder.note(&format!("intensity {intensity} progress {progress}"));
        set(MusicPhase::Run, intensity, progress);
        recorder.run(seconds);
    }
    recorder.note("Stop");
    handle.play(Sfx::MachineStop, Play::default());
    set(MusicPhase::Build, 0.3, 0.0);
    recorder.run(6.7);
}

fn sfx_tour(recorder: &mut Recorder, handle: &AudioHandle) {
    for sfx in Sfx::all() {
        recorder.note(&sfx.name());
        if sfx.is_loop() {
            handle.set_loop(1, sfx, Play::default());
            recorder.run(2.0);
            handle.set_loop(1, sfx, Play::default().pitched(1.25));
            recorder.run(1.0);
            handle.stop_loop(1);
            recorder.run(0.5);
        } else {
            for _ in 0..3 {
                handle.play(sfx, Play::default());
                recorder.run(0.45);
            }
            recorder.run(0.6);
        }
    }
    recorder.note("collisions of all pairs");
    for (a, first) in Material::ALL.into_iter().enumerate() {
        for second in Material::ALL.into_iter().skip(a) {
            for mass in [0.1, 2.0, 10.0] {
                handle.play_impact(Sfx::impact(first, second, mass, 5.0), 0.0);
                recorder.run(0.3);
            }
        }
    }
    recorder.note("everything at once");
    for i in 0..60u16 {
        let sound = Sfx::Impact(
            Material::ALL[usize::from(i) % 7],
            Size::ALL[usize::from(i) % 3],
        );
        handle.play(sound, Play::default().panned(f32::from(i % 9) / 4.0 - 1.0));
        if i % 12 == 0 {
            handle.play(Sfx::Explosion, Play::default());
            handle.play(Sfx::Cannon, Play::default());
        }
        recorder.run(0.05);
    }
    recorder.run(2.0);
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let out = args
        .next()
        .context("usage: render_demo OUTPUT_DIR [ASSETS_DIR]")?;
    let assets = args.next().unwrap_or_else(|| "assets".into());
    std::fs::create_dir_all(&out)?;
    let out = Path::new(&out);

    let (engine, handle) = AudioEngine::new(RATE, &DirAssets::new(assets))?;
    let start = Instant::now();
    ensure!(
        engine.wait_until_ready(Duration::from_secs(60)),
        "the sounds are never ready"
    );
    println!(
        "sound effects ready after {:.2} s",
        start.elapsed().as_secs_f32()
    );
    let mut recorder = Recorder {
        engine,
        samples: Vec::new(),
        log: String::new(),
        busy: Duration::ZERO,
    };

    sfx_tour(&mut recorder, &handle);
    recorder.save(&out.join("sfx.wav"))?;

    for theme in MusicTheme::ALL {
        // Music alone, at the level of the game.
        handle.set_volumes(Volumes {
            sfx: 0.0,
            ..Volumes::default()
        });
        handle.set_music(MusicState {
            theme,
            phase: MusicPhase::Menu,
            intensity: 0.0,
            progress: 0.0,
        });
        let start = Instant::now();
        ensure!(
            recorder.engine.wait_until_ready(Duration::from_secs(120)),
            "{theme:?} is never ready"
        );
        println!(
            "{theme:?} ready after {:.2} s",
            start.elapsed().as_secs_f32()
        );
        theme_tour(&mut recorder, &handle, theme);
        recorder.save(&out.join(format!("{theme:?}.wav").to_lowercase()))?;
        // Lets the building phase settle.
        recorder.run(4.0);
        recorder.samples.clear();
        handle.set_volumes(Volumes::default());
        start_stop(&mut recorder, &handle, theme);
        recorder.save(&out.join(format!("{theme:?}_start_stop.wav").to_lowercase()))?;
    }
    Ok(())
}
