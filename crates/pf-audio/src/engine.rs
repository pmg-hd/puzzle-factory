//! The engine on the audio thread and its remote control.

use crate::density::Density;
use crate::limiter::Limiter;
use crate::loader::{self, Orders};
use crate::mixer::{LOOPS, Mixer};
use crate::music::director::{Deck, MusicPlayer};
use crate::music::resample::Resampler;
use crate::music::{MusicState, MusicTheme, Stinger};
use crate::sfx::bank::{Bank, Files};
use crate::sfx::{Impact, Play, Sfx};
use anyhow::{Context, Result, ensure};
use pf_scene::AssetSource;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// Frames mixed at once.
const BLOCK: usize = 256;
/// Requests kept while the audio thread is not running.
const MAX_PLAYS: usize = 128;
const MAX_STINGERS: usize = 8;
/// Decks waiting to be freed. More than two cannot pile up between two wishes
/// of the game; if they do, the audio thread frees the rest itself.
const MAX_RETIRED: usize = 8;
const VOLUME_SECS: f32 = 0.03;
/// Fade when the app is sent to the background and back.
const PAUSE_SECS: f32 = 0.04;
/// Level of the music under the sound effects.
const MUSIC_LEVEL: f32 = 0.8;

/// Slider positions, 0..1. They follow the ear: half way sounds half as loud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            master: 1.0,
            music: 0.8,
            sfx: 1.0,
        }
    }
}

/// Everything that crosses between threads. Both sides hold the lock only to
/// copy small values.
pub struct Inbox {
    plays: Vec<(Sfx, Play)>,
    loops: Vec<(u64, Sfx, Play)>,
    loops_changed: bool,
    stingers: Vec<Stinger>,
    pub music: Option<MusicState>,
    volumes: Volumes,
    paused: bool,
    /// Finished work of the loader.
    pub bank: Option<Arc<Bank>>,
    pub deck: Option<Box<Deck>>,
    /// Decks to be freed by the loader. Boxed, because moving a box on the audio
    /// thread is cheaper than moving a deck.
    pub retired: Vec<Box<Deck>>,
}

pub struct Shared {
    pub inbox: Mutex<Inbox>,
}

/// The data stays valid at every step, so a panic elsewhere does not spoil it.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Produces the sound. Owned by the audio callback.
pub struct AudioEngine {
    shared: Arc<Shared>,
    orders: Arc<Orders>,
    rate: u32,
    bank: Option<Arc<Bank>>,
    mixer: Mixer,
    player: MusicPlayer,
    resampler: Resampler,
    limiter: Limiter,
    density: Density,
    volumes: Volumes,
    gains: [f32; 2],
    /// How far music and effects step back in a crowd of effects.
    room: [f32; 2],
    paused: bool,
    gate: f32,
    /// Private copies of the lists in the inbox.
    plays: Vec<(Sfx, Play)>,
    loops: Vec<(u64, Sfx, Play)>,
    stingers: Vec<Stinger>,
    music: [f32; BLOCK * 2],
    effects: [f32; BLOCK * 2],
}

impl AudioEngine {
    /// Reads the sound files and starts the loader thread.
    pub fn new(sample_rate: u32, assets: &dyn AssetSource) -> Result<(Self, AudioHandle)> {
        ensure!(
            (8_000..=384_000).contains(&sample_rate),
            "unsupported sample rate {sample_rate}"
        );
        let files = Files::read(assets)?;
        let shared = Arc::new(Shared {
            inbox: Mutex::new(Inbox {
                plays: Vec::with_capacity(MAX_PLAYS),
                loops: Vec::with_capacity(LOOPS),
                loops_changed: false,
                stingers: Vec::with_capacity(MAX_STINGERS),
                music: None,
                volumes: Volumes::default(),
                paused: false,
                bank: None,
                deck: None,
                retired: Vec::with_capacity(MAX_RETIRED),
            }),
        });
        let orders = Arc::new(Orders::default());
        let (thread_shared, thread_orders) = (Arc::clone(&shared), Arc::clone(&orders));
        std::thread::Builder::new()
            .name("audio-loader".into())
            .spawn(move || loader::run(files, &thread_shared, &thread_orders))
            .context("cannot start the audio loader")?;
        let handle = AudioHandle {
            shared: Arc::clone(&shared),
            orders: Arc::clone(&orders),
        };
        let volumes = Volumes::default();
        let engine = Self {
            shared,
            orders,
            rate: sample_rate,
            bank: None,
            mixer: Mixer::new(sample_rate),
            player: MusicPlayer::new(),
            resampler: Resampler::new(sample_rate),
            limiter: Limiter::new(sample_rate),
            density: Density::new(sample_rate),
            volumes,
            gains: gains(volumes),
            room: [1.0; 2],
            paused: false,
            gate: 1.0,
            plays: Vec::with_capacity(MAX_PLAYS),
            loops: Vec::with_capacity(LOOPS),
            stingers: Vec::with_capacity(MAX_STINGERS),
            music: [0.0; BLOCK * 2],
            effects: [0.0; BLOCK * 2],
        };
        Ok((engine, handle))
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Overwrites `out` with the next interleaved stereo frames. Does not
    /// allocate, and never waits for the game.
    pub fn fill(&mut self, out: &mut [f32]) {
        self.receive();
        let (blocks, odd) = out.split_at_mut(out.len() / 2 * 2);
        odd.fill(0.0);
        for block in blocks.chunks_mut(BLOCK * 2) {
            if self.paused && self.gate <= 0.0 {
                block.fill(0.0);
            } else {
                self.mix(block);
            }
        }
    }

    /// Blocks until the sounds are decoded and the wanted theme is waiting to be
    /// played, or the time is up. For tools and tests that render offline.
    pub fn wait_until_ready(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        loop {
            {
                let inbox = lock(&self.shared.inbox);
                let theme = inbox.music.map(|m| m.theme);
                let bank = self.bank.is_some() || inbox.bank.is_some();
                let deck = theme.is_none()
                    || inbox.deck.as_ref().map(|d| d.theme()) == theme
                    || (inbox.deck.is_none() && self.player.theme() == theme);
                if bank && deck {
                    return true;
                }
            }
            if start.elapsed() > timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Takes over what the game sent since the last call.
    fn receive(&mut self) {
        let mut inbox = match self.shared.inbox.try_lock() {
            Ok(inbox) => inbox,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            // Somebody is writing; the news can wait for the next callback.
            Err(TryLockError::WouldBlock) => return,
        };
        self.volumes = inbox.volumes;
        self.paused = inbox.paused;
        if self.bank.is_none() {
            self.bank = inbox.bank.take();
            // Loops may have been asked for before their samples were there.
            inbox.loops_changed = true;
        }
        std::mem::swap(&mut self.plays, &mut inbox.plays);
        std::mem::swap(&mut self.stingers, &mut inbox.stingers);
        let loops_changed = std::mem::take(&mut inbox.loops_changed);
        if loops_changed {
            self.loops.clear();
            self.loops.extend_from_slice(&inbox.loops);
        }
        let retired = [
            inbox.deck.take().and_then(|deck| self.player.insert(deck)),
            self.player.retire(),
        ];
        for deck in retired.into_iter().flatten() {
            if inbox.retired.len() < MAX_RETIRED {
                inbox.retired.push(deck);
            }
        }
        let music = inbox.music;
        drop(inbox);

        if let Some(state) = music {
            self.player.set_state(state);
        }
        let audible = self.player.is_playing() && self.volumes.music * self.volumes.master > 0.01;
        for stinger in self.stingers.drain(..) {
            match stinger {
                Stinger::GoalMet if !audible => self.plays.push((Sfx::GoalMet, Play::default())),
                Stinger::Solved if !audible => self.plays.push((Sfx::Solved, Play::default())),
                _ => self.player.stinger(stinger),
            }
        }
        if let Some(bank) = &self.bank {
            // While paused nothing starts, or it would all go off on return.
            for (sfx, play) in self.plays.drain(..).filter(|_| !self.paused) {
                self.mixer.play(bank, sfx, play);
            }
            if loops_changed {
                self.mixer.sync_loops(bank, &self.loops);
            }
        }
        self.plays.clear();
    }

    /// Mixes at most [`BLOCK`] frames.
    fn mix(&mut self, out: &mut [f32]) {
        let frames = (out.len() / 2) as f32;
        let music = &mut self.music[..out.len()];
        let effects = &mut self.effects[..out.len()];
        let player = &mut self.player;
        self.resampler.fill(music, |input| player.fill(input));
        effects.fill(0.0);
        if let Some(bank) = &self.bank {
            self.mixer.mix_into(bank, effects);
        }

        let targets = gains(self.volumes);
        let glide = (frames / (VOLUME_SECS * self.rate as f32)).min(1.0);
        let slopes = [0, 1].map(|i| (targets[i] - self.gains[i]) * glide / frames);
        let room = self.density.follow(effects, self.gains[1]);
        let steps = [0, 1].map(|i| (room[i] - self.room[i]) / frames);
        let gate_step = if self.paused { -1.0 } else { 1.0 } / (PAUSE_SECS * self.rate as f32);
        for ((out, music), effect) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(music.as_chunks::<2>().0.iter())
            .zip(effects.as_chunks::<2>().0.iter())
        {
            self.gains[0] += slopes[0];
            self.gains[1] += slopes[1];
            self.room[0] += steps[0];
            self.room[1] += steps[1];
            let (music_gain, effect_gain) =
                (self.gains[0] * self.room[0], self.gains[1] * self.room[1]);
            self.gate = (self.gate + gate_step).clamp(0.0, 1.0);
            out[0] = (music[0] * music_gain + effect[0] * effect_gain) * self.gate;
            out[1] = (music[1] * music_gain + effect[1] * effect_gain) * self.gate;
        }
        self.limiter.process(out);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.orders.quit();
    }
}

/// Bus gains for music and effects.
fn gains(volumes: Volumes) -> [f32; 2] {
    let curve = |x: f32| {
        if x.is_finite() {
            x.clamp(0.0, 1.0).powi(2)
        } else {
            0.0
        }
    };
    // The default music slider position gives exactly the intended balance.
    let music = curve(volumes.music) / curve(Volumes::default().music) * MUSIC_LEVEL;
    [
        curve(volumes.master) * music,
        curve(volumes.master) * curve(volumes.sfx),
    ]
}

/// Remote control of the engine. Clones control the same engine.
#[derive(Clone)]
pub struct AudioHandle {
    shared: Arc<Shared>,
    orders: Arc<Orders>,
}

impl AudioHandle {
    /// Plays a one-shot.
    pub fn play(&self, sfx: Sfx, play: Play) {
        let mut inbox = lock(&self.shared.inbox);
        if inbox.plays.len() < MAX_PLAYS - 2 * MAX_STINGERS {
            inbox.plays.push((sfx, play));
        }
    }

    /// Plays all layers of a collision at a stereo position.
    pub fn play_impact(&self, impact: Impact, pan: f32) {
        for (sfx, play) in impact.layers.into_iter().flatten() {
            self.play(sfx, play.panned(pan));
        }
    }

    /// Starts the loop `key` or changes its parameters, which glide. May be
    /// called every frame.
    pub fn set_loop(&self, key: u64, sfx: Sfx, play: Play) {
        let mut inbox = lock(&self.shared.inbox);
        inbox.loops_changed = true;
        if let Some(entry) = inbox.loops.iter_mut().find(|l| l.0 == key) {
            *entry = (key, sfx, play);
        } else if inbox.loops.len() < LOOPS {
            inbox.loops.push((key, sfx, play));
        } else {
            log::debug!("too many loops, {sfx:?} stays silent");
        }
    }

    /// Fades the loop `key` out.
    pub fn stop_loop(&self, key: u64) {
        let mut inbox = lock(&self.shared.inbox);
        inbox.loops.retain(|l| l.0 != key);
        inbox.loops_changed = true;
    }

    /// Fades all loops out.
    pub fn stop_all_loops(&self) {
        let mut inbox = lock(&self.shared.inbox);
        inbox.loops.clear();
        inbox.loops_changed = true;
    }

    /// Tells the soundtrack what is going on. May be called every frame. A theme
    /// that is not in memory takes a moment; the old one plays until then.
    pub fn set_music(&self, state: MusicState) {
        let before = lock(&self.shared.inbox).music.replace(state);
        if before.map(|b| b.theme) != Some(state.theme) {
            self.orders.want(state.theme);
        }
    }

    /// Prepares a theme that will be needed soon, once the current one plays.
    /// With several, the first ones asked for are prepared, as far as there is
    /// room in memory; themes that have been played are kept in preference.
    pub fn preload(&self, theme: MusicTheme) {
        self.orders.preload(theme);
    }

    /// Prepares the theme that comes after the menu, while that one plays. It
    /// goes before those of [`Self::preload`] and may take the place of a
    /// theme that was played.
    pub fn expect(&self, theme: MusicTheme) {
        self.orders.expect(theme);
    }

    /// Frees the music that is not playing, because the system is short of
    /// memory. Themes take a moment again when they are needed.
    pub fn free_memory(&self) {
        self.orders.trim();
    }

    /// Plays a musical cue on the next beat, or a plain sound if there is no
    /// music at the moment.
    pub fn stinger(&self, stinger: Stinger) {
        let mut inbox = lock(&self.shared.inbox);
        if inbox.stingers.len() < MAX_STINGERS {
            inbox.stingers.push(stinger);
        }
    }

    pub fn set_volumes(&self, volumes: Volumes) {
        lock(&self.shared.inbox).volumes = volumes;
    }

    /// Silences and freezes everything while the app is in the background.
    pub fn set_paused(&self, paused: bool) {
        lock(&self.shared.inbox).paused = paused;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_volumes_give_the_intended_balance() {
        let [music, sfx] = gains(Volumes::default());
        assert!((music - MUSIC_LEVEL).abs() < 1e-6 && sfx == 1.0);
        let silent = gains(Volumes {
            master: f32::NAN,
            music: 1.0,
            sfx: 1.0,
        });
        assert_eq!(silent, [0.0, 0.0]);
    }

    #[test]
    fn handles_can_travel_between_threads() {
        fn check<T: Send + Clone>() {}
        fn movable<T: Send>() {}
        check::<AudioHandle>();
        movable::<AudioEngine>();
    }
}
