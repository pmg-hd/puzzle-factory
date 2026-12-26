//! The background thread that decodes sounds and renders themes.

use crate::engine::{Shared, lock};
use crate::music::director::Deck;
use crate::music::render::{ThemeAudio, render_theme};
use crate::music::{MusicPhase, MusicState, MusicTheme};
use crate::sfx::bank::{Bank, Files};
use std::sync::{Arc, Condvar, Mutex};

/// Rendered themes kept in memory, at 40 to 60 MB each.
const CACHED_THEMES: usize = 2;

#[derive(Default)]
struct Wishes {
    theme: Option<MusicTheme>,
    /// Rendered once the wanted theme is playing.
    preload: Option<MusicTheme>,
    quit: bool,
}

/// What the game wants, shared with the loader thread.
#[derive(Default)]
pub struct Orders {
    wishes: Mutex<Wishes>,
    changed: Condvar,
}

impl Orders {
    pub fn want(&self, theme: MusicTheme) {
        lock(&self.wishes).theme = Some(theme);
        self.changed.notify_one();
    }

    pub fn preload(&self, theme: MusicTheme) {
        lock(&self.wishes).preload = Some(theme);
        self.changed.notify_one();
    }

    pub fn quit(&self) {
        lock(&self.wishes).quit = true;
        self.changed.notify_one();
    }
}

enum Job {
    /// Hand this theme to the engine.
    Deliver(MusicTheme),
    Preload(MusicTheme),
}

pub fn run(files: Files, shared: &Shared, orders: &Orders) {
    let bank = Arc::new(Bank::build(files));
    lock(&shared.inbox).bank = Some(bank);

    let mut cache: Vec<Arc<ThemeAudio>> = Vec::new();
    let mut delivered = None;
    while let Some(job) = next_job(orders, delivered, &cache) {
        let (theme, deliver) = match job {
            Job::Deliver(theme) => (theme, true),
            Job::Preload(theme) => (theme, false),
        };
        let position = cache.iter().position(|a| a.theme == theme);
        let audio = if let Some(position) = position {
            // Most recently used themes stay at the end.
            cache.remove(position)
        } else {
            // Make room first. The oldest theme goes, but never the one playing.
            while cache.len() >= CACHED_THEMES {
                let oldest = cache
                    .iter()
                    .position(|a| Some(a.theme) != delivered)
                    .unwrap_or(0);
                cache.remove(oldest);
            }
            drop_retired(shared);
            let outdated = || {
                let wishes = lock(&orders.wishes);
                let wanted = wishes.theme;
                wishes.quit || (wanted != Some(theme) && (deliver || wanted != delivered))
            };
            match render_theme(theme, &outdated) {
                Ok(Some(audio)) => {
                    log::debug!("rendered {theme:?}: {:.1} MB", audio.bytes() as f32 / 1e6);
                    Arc::new(audio)
                }
                Ok(None) => continue,
                Err(error) => {
                    log::error!("cannot render the music {theme:?}: {error:#}");
                    // Pretend it is there, so that the game goes on in silence
                    // instead of trying forever.
                    if deliver {
                        delivered = Some(theme);
                    } else {
                        lock(&orders.wishes).preload = None;
                    }
                    continue;
                }
            }
        };
        if deliver {
            let state = lock(&shared.inbox).music;
            let calm = MusicState {
                theme,
                phase: MusicPhase::Menu,
                intensity: 0.0,
                progress: 0.0,
            };
            let deck = Box::new(Deck::new(Arc::clone(&audio), state.unwrap_or(calm)));
            let unused = lock(&shared.inbox).deck.replace(deck);
            drop(unused);
            delivered = Some(theme);
        }
        cache.push(audio);
        drop_retired(shared);
    }
}

/// Frees decks the audio thread has finished with.
fn drop_retired(shared: &Shared) {
    let retired = std::mem::take(&mut lock(&shared.inbox).retired);
    drop(retired);
}

/// Waits for something to do; `None` means the engine is gone.
fn next_job(
    orders: &Orders,
    delivered: Option<MusicTheme>,
    cache: &[Arc<ThemeAudio>],
) -> Option<Job> {
    let mut wishes = lock(&orders.wishes);
    loop {
        if wishes.quit {
            return None;
        }
        if let Some(theme) = wishes.theme.filter(|t| Some(*t) != delivered) {
            return Some(Job::Deliver(theme));
        }
        if let Some(theme) = wishes
            .preload
            .filter(|t| cache.iter().all(|a| a.theme != *t))
        {
            return Some(Job::Preload(theme));
        }
        wishes = orders
            .changed
            .wait(wishes)
            .unwrap_or_else(|e| e.into_inner());
    }
}
