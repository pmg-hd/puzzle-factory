//! Turns what happens in the game into sound and music.

use crate::board::BoardEvent;
use crate::save::Settings;
use pf_audio::{AudioEngine, AudioHandle, Material, MusicState, MusicTheme, Play, Sfx, Stinger};
use pf_core::part::PartKind;
use pf_core::sim::{CatMood, MaterialClass, TIMER_POWERS, TIMER_TIME};
use pf_core::{Machine, PartId, PartView, SimEvent};
use pf_ui::SoundCue;
use sdl3::audio::{AudioCallback, AudioFormat, AudioSpec, AudioStream, AudioStreamWithCallback};

const SAMPLE_RATE: i32 = 48_000;
/// Loudest collisions that are played per frame.
const IMPACTS: usize = 6;

struct Feeder {
    engine: AudioEngine,
    buffer: Vec<f32>,
}

impl AudioCallback<f32> for Feeder {
    fn callback(&mut self, stream: &mut AudioStream, requested: i32) {
        self.buffer.resize(requested.max(0) as usize, 0.0);
        self.engine.fill(&mut self.buffer);
        // The device may just have been unplugged; SDL reports that itself.
        let _ = stream.put_data_f32(&self.buffer);
    }
}

/// The open audio device. Dropping it ends playback.
pub struct Output {
    stream: AudioStreamWithCallback<Feeder>,
    handle: AudioHandle,
}

impl Output {
    pub fn open(audio: &sdl3::AudioSubsystem) -> anyhow::Result<Self> {
        // Spares the work of loading everything for nothing.
        let devices = audio.audio_playback_device_ids()?;
        anyhow::ensure!(!devices.is_empty(), "there is no audio device");
        let (engine, handle) = AudioEngine::new(SAMPLE_RATE as u32, &crate::assets::GameAssets)?;
        let spec = AudioSpec {
            freq: Some(SAMPLE_RATE),
            channels: Some(2),
            format: Some(AudioFormat::f32_sys()),
        };
        let feeder = Feeder {
            engine,
            buffer: Vec::new(),
        };
        let stream = audio
            .open_playback_stream(&spec, feeder)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        stream.resume()?;
        Ok(Self { stream, handle })
    }

    pub fn handle(&self) -> AudioHandle {
        self.handle.clone()
    }

    /// Silences everything while the app is in the background.
    pub fn suspend(&self, on: bool) {
        let done = if on {
            self.stream.pause()
        } else {
            self.stream.resume()
        };
        if let Err(error) = done {
            log::warn!("audio: {error}");
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SDL may still be in the callback while the stream is being freed.
        // SAFETY: the stream is alive, and removing its callback waits for a
        // running one to return.
        unsafe {
            sdl3::sys::audio::SDL_SetAudioStreamGetCallback(
                self.stream.raw(),
                None,
                std::ptr::null_mut(),
            );
        }
    }
}

/// Sounds that last while a kind of part is running.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hum {
    Motor,
    Fan,
    Conveyor,
    Hamster,
    Gears,
    Mouse,
    Rocket,
    Fuse,
    Magnet,
    Lift,
    Cat,
    Purr,
}

const HUMS: [(Hum, Sfx); 12] = [
    (Hum::Motor, Sfx::Motor),
    (Hum::Fan, Sfx::Fan),
    (Hum::Conveyor, Sfx::Conveyor),
    (Hum::Hamster, Sfx::HamsterWheel),
    (Hum::Gears, Sfx::Gears),
    (Hum::Mouse, Sfx::Mouse),
    (Hum::Rocket, Sfx::Rocket),
    (Hum::Fuse, Sfx::Fuse),
    (Hum::Magnet, Sfx::MagnetHum),
    (Hum::Lift, Sfx::Lift),
    (Hum::Cat, Sfx::CatRun),
    (Hum::Purr, Sfx::CatPurr),
];

/// What a part contributes to the running noises, from 0 to 1.
fn hum_of(view: &PartView, spin_speed: f32) -> Option<(Hum, f32)> {
    let turning = (spin_speed.abs() / 6.0).min(1.0);
    Some(match view.kind {
        PartKind::Motor => (Hum::Motor, view.power.max(turning)),
        PartKind::Fan => (Hum::Fan, view.power),
        PartKind::Conveyor => (Hum::Conveyor, turning),
        PartKind::Lift => (Hum::Lift, view.power),
        PartKind::Electromagnet => (Hum::Magnet, view.power),
        PartKind::HamsterWheel => (Hum::Hamster, view.power),
        PartKind::SmallGear | PartKind::LargeGear => (Hum::Gears, turning * 0.7),
        PartKind::ToyMouse => (Hum::Mouse, view.power),
        PartKind::RobotCat if view.mood() == Some(CatMood::Pleased) => (Hum::Purr, 1.0),
        // Half awake it sits.
        PartKind::RobotCat => (Hum::Cat, (2.0 * view.power - 1.0).max(0.0)),
        PartKind::Rocket if view.burning && view.pose >= 1.0 => (Hum::Rocket, 1.0),
        PartKind::Rocket | PartKind::Dynamite | PartKind::Cannon if view.burning => {
            (Hum::Fuse, 0.8)
        }
        _ => return None,
    })
}

/// Beats of the clockwork of a timer until it rings, given the share of the dial
/// that is left. The last seconds are in more of a hurry.
fn beats(left: f32) -> f32 {
    const HURRY: f32 = 3.0;
    let left = left * TIMER_TIME;
    left * 2.0 + left.min(HURRY) * 2.0
}

fn material(class: MaterialClass) -> Material {
    match class {
        MaterialClass::Wood => Material::Wood,
        MaterialClass::Metal => Material::Metal,
        MaterialClass::Stone => Material::Stone,
        MaterialClass::Glass => Material::Glass,
        MaterialClass::Rubber => Material::Rubber,
        MaterialClass::Soft => Material::Soft,
        MaterialClass::Plastic => Material::Plastic,
    }
}

/// Commands for the audio engine. Without a device every call does nothing.
#[derive(Default)]
pub struct Sound {
    handle: Option<AudioHandle>,
    music: Option<MusicState>,
    /// Theme of the level that is probably played next.
    next: Option<MusicTheme>,
    humming: [bool; HUMS.len()],
    /// Mirrors that have met light since the start.
    glinted: Vec<PartId>,
}

impl Sound {
    pub fn connect(&mut self, handle: AudioHandle, settings: &Settings) {
        handle.set_volumes(settings.volumes());
        if let Some(theme) = self.next {
            handle.expect(theme);
        }
        for theme in MusicTheme::GAMEPLAY {
            handle.preload(theme);
        }
        if let Some(music) = self.music {
            handle.set_music(music);
        }
        self.handle = Some(handle);
    }

    pub fn set_volumes(&self, settings: &Settings) {
        if let Some(handle) = &self.handle {
            handle.set_volumes(settings.volumes());
        }
    }

    pub fn play(&self, sfx: Sfx) {
        self.play_with(sfx, Play::default());
    }

    pub fn play_with(&self, sfx: Sfx, play: Play) {
        if let Some(handle) = &self.handle {
            handle.play(sfx, play);
        }
    }

    pub fn stinger(&self, stinger: Stinger) {
        if let Some(handle) = &self.handle {
            handle.stinger(stinger);
        }
    }

    pub fn music(&mut self, state: MusicState) {
        if self.music == Some(state) {
            return;
        }
        self.music = Some(state);
        if let Some(handle) = &self.handle {
            handle.set_music(state);
        }
    }

    /// Has the music of the next level ready before it begins.
    pub fn expect(&mut self, theme: MusicTheme) {
        if self.next != Some(theme) {
            self.next = Some(theme);
            if let Some(handle) = &self.handle {
                handle.expect(theme);
            }
        }
    }

    /// Feedback of the widgets.
    pub fn cue(&self, cue: SoundCue) {
        let (sfx, gain, pitch) = match cue {
            SoundCue::Hover => (Sfx::UiHover, 1.0, 1.0),
            SoundCue::Click => (Sfx::UiClick, 1.0, 1.0),
            SoundCue::Tab => (Sfx::UiTab, 1.0, 1.0),
            SoundCue::ToggleOn => (Sfx::SwitchOn, 0.6, 1.1),
            SoundCue::ToggleOff => (Sfx::SwitchOff, 0.6, 1.0),
            SoundCue::Tick => (Sfx::UiHover, 1.4, 1.3),
            SoundCue::PickUp => (Sfx::UiPick, 1.0, 1.0),
            SoundCue::Open => (Sfx::UiTab, 1.0, 0.85),
            SoundCue::Close => (Sfx::UiBack, 1.0, 1.0),
            SoundCue::Error => (Sfx::UiInvalid, 0.8, 1.0),
            SoundCue::Notify => (Sfx::UiTab, 0.8, 1.25),
            SoundCue::Type => (Sfx::UiHover, 1.2, 1.1),
        };
        self.play_with(sfx, Play::gain(gain).pitched(pitch));
    }

    pub fn board(&self, event: &BoardEvent) {
        match event {
            BoardEvent::Selected => self.play_with(Sfx::UiHover, Play::gain(1.8)),
            BoardEvent::Picked => self.play(Sfx::UiPick),
            BoardEvent::Placed(_) => self.play(Sfx::UiPlace),
            BoardEvent::Adjusted => self.play(Sfx::UiRotate),
            BoardEvent::Removed => self.play(Sfx::UiBack),
            BoardEvent::Linked(_) => {
                self.play_with(Sfx::UiPlace, Play::gain(0.8).pitched(1.3));
            }
            BoardEvent::Refused(_) => self.play(Sfx::UiInvalid),
            BoardEvent::WantsCopy | BoardEvent::WantsToggle => {}
        }
    }

    /// Sounds of the machine. `pan` maps a world position to -1..1.
    pub fn machine(&self, events: &[SimEvent], machine: &Machine, pan: impl Fn(f32) -> f32) {
        let Some(handle) = &self.handle else { return };
        let mut impacts: Vec<(f32, &SimEvent)> = Vec::new();
        for event in events {
            let play = |sfx, gain: f32, x: f32| handle.play(sfx, Play::gain(gain).panned(pan(x)));
            match event {
                SimEvent::Impact { strength, mass, .. } => {
                    impacts.push((strength * mass.max(0.05).powf(0.3), event));
                }
                SimEvent::TrampolineBounce { pos, strength, .. } => {
                    play(Sfx::Trampoline, (strength / 6.0).clamp(0.25, 1.2), pos.x);
                }
                SimEvent::BalloonPopped { pos, .. } => play(Sfx::BalloonPop, 1.0, pos.x),
                SimEvent::RopeCut { pos, .. } => play(Sfx::RopeCut, 1.0, pos.x),
                SimEvent::RopeTaut { pos, .. } => play(Sfx::RopeTaut, 1.0, pos.x),
                SimEvent::FuseLit { pos, .. } => {
                    handle.play(
                        Sfx::ButtonDown,
                        Play::gain(0.5).panned(pan(pos.x)).pitched(1.6),
                    );
                }
                SimEvent::Explosion { pos, .. } => play(Sfx::Explosion, 1.0, pos.x),
                SimEvent::PartShattered { part, pos } => {
                    let brick = machine.part(*part).map(|p| p.kind) == Some(PartKind::BrickWall);
                    let sfx = if brick {
                        Sfx::ShatterBrick
                    } else {
                        Sfx::ShatterWood
                    };
                    play(sfx, 1.0, pos.x);
                }
                SimEvent::CannonFired { pos, .. } => play(Sfx::Cannon, 1.0, pos.x),
                SimEvent::RocketLaunched { pos, .. } => play(Sfx::GlovePunch, 0.6, pos.x),
                SimEvent::SwitchToggled { pos, on, .. } => {
                    play(if *on { Sfx::SwitchOn } else { Sfx::SwitchOff }, 1.0, pos.x);
                }
                SimEvent::ButtonChanged { pos, pressed, .. } => {
                    let sfx = if *pressed {
                        Sfx::ButtonDown
                    } else {
                        Sfx::ButtonUp
                    };
                    play(sfx, 1.0, pos.x);
                }
                SimEvent::PowerChanged { part, pos, on } => {
                    let kind = machine.part(*part).map(|p| p.kind);
                    match kind {
                        Some(PartKind::Lamp | PartKind::Flashlight) => {
                            play(Sfx::LampClick, 1.0, pos.x);
                        }
                        Some(PartKind::Timer) if *on => play(Sfx::LampClick, 0.8, pos.x),
                        Some(PartKind::Electromagnet) => {
                            let sfx = if *on { Sfx::MagnetOn } else { Sfx::MagnetOff };
                            play(sfx, 1.0, pos.x);
                        }
                        _ => {}
                    }
                }
                SimEvent::MagnetCaught { pos, caught, .. } => {
                    let (gain, pitch) = match machine.part(*caught).map(|p| p.kind) {
                        Some(PartKind::Weight) => (1.0, 0.84),
                        Some(PartKind::ToyMouse) => (0.6, 1.25),
                        _ => (0.85, 1.0),
                    };
                    let catch = Play::gain(gain).panned(pan(pos.x)).pitched(pitch);
                    handle.play(Sfx::MagnetCatch, catch);
                }
                SimEvent::LiftArrived { pos, top, .. } => {
                    play(Sfx::LiftStop, if *top { 1.0 } else { 0.7 }, pos.x);
                }
                SimEvent::TimerStarted { pos, .. } => play(Sfx::TimerStart, 1.0, pos.x),
                SimEvent::TimerTicked { pos, left: 0, .. } => play(Sfx::TimerRing, 1.0, pos.x),
                SimEvent::CatMoodChanged { pos, mood, .. } => {
                    let voice = |sfx, gain: f32, pitch: f32| {
                        let play = Play::gain(gain).panned(pan(pos.x)).pitched(pitch);
                        handle.play(sfx, play);
                    };
                    match mood {
                        CatMood::Asleep => {}
                        CatMood::Alert => voice(Sfx::CatChirp, 0.9, 1.0),
                        CatMood::Chasing => voice(Sfx::CatMeow, 1.0, 1.0),
                        CatMood::Scared => {
                            voice(Sfx::CatHiss, 1.0, 1.0);
                            voice(Sfx::CatMeow, 0.6, 1.35);
                        }
                        CatMood::Pleased => voice(Sfx::CatChirp, 0.7, 0.85),
                    }
                }
                SimEvent::BellRung { pos, strength, .. } => {
                    play(Sfx::Bell, (strength / 5.0).clamp(0.4, 1.2), pos.x);
                }
                SimEvent::GlovePunched { pos, .. } => play(Sfx::GlovePunch, 1.0, pos.x),
                SimEvent::ScissorsSnapped { pos, .. } => play(Sfx::Scissors, 1.0, pos.x),
                SimEvent::GearsJammed { pos, .. } => play(Sfx::GearJam, 1.0, pos.x),
                SimEvent::GoalMet { .. } => handle.stinger(Stinger::GoalMet),
                SimEvent::Solved => handle.stinger(Stinger::Solved),
                _ => {}
            }
        }
        impacts.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, event) in impacts.into_iter().take(IMPACTS) {
            if let SimEvent::Impact {
                pos,
                a,
                b,
                strength,
                mass,
            } = event
            {
                let impact = Sfx::impact(material(*a), material(*b), *mass, *strength);
                handle.play_impact(impact, pan(pos.x));
            }
        }
    }

    /// Keeps the running noises in step with the parts. `volume` fades all, and
    /// `pan` is as for [`Sound::machine`].
    pub fn hum(
        &mut self,
        (now, before): (&[PartView], &[PartView]),
        dt: f32,
        volume: f32,
        pan: impl Fn(f32) -> f32,
    ) {
        let Some(handle) = &self.handle else { return };
        let mut sums = [0.0f32; HUMS.len()];
        for (index, view) in now.iter().enumerate() {
            let last = before.get(index).filter(|b| b.id == view.id);
            let speed = last.map_or(0.0, |b| (view.spin - b.spin) / dt.max(1e-3));
            if let Some((hum, amount)) = hum_of(view, speed)
                && let Some(slot) = HUMS.iter().position(|(h, _)| *h == hum)
            {
                sums[slot] += amount;
            }
            let Some(last) = last else { continue };
            let play = |sfx, gain: f32, pitch: f32| {
                let play = Play::gain(gain * volume).panned(pan(view.pos.x));
                handle.play(sfx, play.pitched(pitch));
            };
            match view.kind {
                // Winding it up moves the hand the other way.
                PartKind::Timer
                    if view.pose > 0.0 && beats(view.pose).ceil() < beats(last.pose).ceil() =>
                {
                    let pitch = if view.pose < TIMER_POWERS { 1.12 } else { 1.0 };
                    play(Sfx::TimerTick, 1.0, pitch);
                }
                // Once is nice, but something that keeps crossing the beam is not.
                PartKind::Mirror if view.power > 0.5 && !self.glinted.contains(&view.id) => {
                    self.glinted.push(view.id);
                    play(
                        Sfx::Glint,
                        1.0,
                        1.0 + 0.12 * (self.glinted.len() % 4) as f32,
                    );
                }
                _ => {}
            }
        }
        for (slot, (_, sfx)) in HUMS.iter().enumerate() {
            // Two motors are louder than one, but not twice as loud.
            let gain = sums[slot].sqrt().min(1.8) * volume;
            if gain > 0.03 {
                let pitch = 0.9 + 0.1 * gain.min(1.0);
                handle.set_loop(slot as u64, *sfx, Play::gain(gain).pitched(pitch));
                self.humming[slot] = true;
            } else if self.humming[slot] {
                handle.stop_loop(slot as u64);
                self.humming[slot] = false;
            }
        }
    }

    pub fn hush(&mut self) {
        self.humming = Default::default();
        self.glinted.clear();
        if let Some(handle) = &self.handle {
            handle.stop_all_loops();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::Placed;

    #[test]
    fn running_parts_make_a_noise() {
        let machine = Machine {
            parts: vec![Placed::new(1, PartKind::Rocket, 2.0, 2.0)],
            links: Vec::new(),
        };
        let view = pf_core::sim::rest_views(&machine).0[0];
        assert_eq!(hum_of(&view, 0.0), None);
        let lit = PartView {
            burning: true,
            pose: 0.4,
            ..view
        };
        assert_eq!(hum_of(&lit, 0.0).map(|h| h.0), Some(Hum::Fuse));
        let flying = PartView { pose: 1.0, ..lit };
        assert_eq!(hum_of(&flying, 0.0).map(|h| h.0), Some(Hum::Rocket));
        assert!(HUMS.iter().all(|(_, sfx)| sfx.is_loop()));
    }

    #[test]
    fn a_timer_ticks_faster_at_the_end() {
        let within = |from: f32, to: f32| beats(from / TIMER_TIME) - beats(to / TIMER_TIME);
        assert!((within(12.0, 11.0) - 2.0).abs() < 1e-3);
        assert!((within(4.0, 3.0) - 2.0).abs() < 1e-3);
        assert!((within(3.0, 2.0) - 4.0).abs() < 1e-3);
        assert_eq!(beats(0.0), 0.0);
    }

    #[test]
    fn a_cat_runs_or_purrs() {
        let machine = Machine {
            parts: vec![Placed::new(1, PartKind::RobotCat, 2.0, 0.45)],
            links: Vec::new(),
        };
        let view = pf_core::sim::rest_views(&machine).0[0];
        let hum = |mood: CatMood, power| {
            let pose = f32::from(mood as u8);
            hum_of(
                &PartView {
                    pose,
                    power,
                    ..view
                },
                0.0,
            )
        };
        assert_eq!(hum(CatMood::Asleep, 0.0), Some((Hum::Cat, 0.0)));
        assert_eq!(hum(CatMood::Alert, 0.5), Some((Hum::Cat, 0.0)));
        assert_eq!(hum(CatMood::Chasing, 1.0), Some((Hum::Cat, 1.0)));
        assert_eq!(hum(CatMood::Pleased, 0.5), Some((Hum::Purr, 1.0)));
    }

    #[test]
    fn silence_is_fine() {
        let mut sound = Sound::default();
        sound.play(Sfx::Bell);
        sound.hum((&[], &[]), 0.0, 1.0, |_| 0.0);
        sound.hush();
        sound.machine(&[SimEvent::Solved], &Machine::default(), |_| 0.0);
    }
}
