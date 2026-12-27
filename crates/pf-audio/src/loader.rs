//! The background thread that decodes sounds and renders themes.

use crate::engine::{Shared, lock};
use crate::music::director::Deck;
use crate::music::render::{ThemeAudio, render_theme};
use crate::music::{MusicPhase, MusicState, MusicTheme};
use crate::sfx::bank::{Bank, Files};
use std::sync::{Arc, Condvar, Mutex};

/// Rendered themes kept in memory, at 30 to 40 MB each.
const CACHED_THEMES: usize = 2;

#[derive(Default)]
struct Wishes {
    theme: Option<MusicTheme>,
    /// Rendered in this order once the wanted theme is playing, as long as
    /// that pushes nothing out of memory.
    preload: Vec<MusicTheme>,
    /// Rendered once from the menu, also in place of one that was played.
    next: Option<MusicTheme>,
    /// Memory is short: only what plays stays.
    trim: bool,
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
        let mut wishes = lock(&self.wishes);
        if !wishes.preload.contains(&theme) {
            wishes.preload.push(theme);
        }
        drop(wishes);
        self.changed.notify_one();
    }

    pub fn expect(&self, theme: MusicTheme) {
        lock(&self.wishes).next = Some(theme);
        self.changed.notify_one();
    }

    /// Frees what is not playing. Nothing is prepared ahead from then on, or it
    /// would be back at once.
    pub fn trim(&self) {
        let mut wishes = lock(&self.wishes);
        wishes.trim = true;
        wishes.preload.clear();
        wishes.next = None;
        drop(wishes);
        self.changed.notify_one();
    }

    pub fn quit(&self) {
        lock(&self.wishes).quit = true;
        self.changed.notify_one();
    }
}

#[derive(Debug, PartialEq)]
enum Job {
    /// Hand this theme to the engine.
    Deliver(MusicTheme),
    Preload(MusicTheme),
    /// Forget all themes but the one that plays.
    Trim,
}

/// Rendered themes, the most recently used one last.
struct Cache<T> {
    themes: Vec<(MusicTheme, T)>,
}

impl<T> Cache<T> {
    fn has(&self, theme: MusicTheme) -> bool {
        self.themes.iter().any(|(t, _)| *t == theme)
    }

    fn is_full(&self) -> bool {
        self.themes.len() >= CACHED_THEMES
    }

    fn take(&mut self, theme: MusicTheme) -> Option<T> {
        let position = self.themes.iter().position(|(t, _)| *t == theme)?;
        Some(self.themes.remove(position).1)
    }

    /// Drops the oldest theme if there is no room for another one, but never
    /// the one that is playing.
    fn make_room(&mut self, playing: Option<MusicTheme>) {
        while self.is_full() {
            let oldest = self.themes.iter().position(|(t, _)| Some(*t) != playing);
            self.themes.remove(oldest.unwrap_or(0));
        }
    }

    fn trim(&mut self, playing: Option<MusicTheme>) {
        self.themes.retain(|(theme, _)| Some(*theme) == playing);
    }

    fn put(&mut self, theme: MusicTheme, audio: T) {
        self.themes.push((theme, audio));
    }
}

pub fn run(files: Files, shared: &Shared, orders: &Orders) {
    let bank = Arc::new(Bank::build(files));
    lock(&shared.inbox).bank = Some(bank);

    let mut cache: Cache<Arc<ThemeAudio>> = Cache { themes: Vec::new() };
    let mut delivered = None;
    while let Some(job) = next_job(orders, delivered, &cache) {
        let (theme, deliver) = match job {
            Job::Deliver(theme) => (theme, true),
            Job::Preload(theme) => (theme, false),
            Job::Trim => {
                cache.trim(delivered);
                drop_retired(shared);
                continue;
            }
        };
        let audio = if let Some(audio) = cache.take(theme) {
            audio
        } else {
            // Before rendering, which needs memory as well.
            cache.make_room(delivered);
            drop_retired(shared);
            let outdated = || {
                let wishes = lock(&orders.wishes);
                let wanted = wishes.theme;
                wishes.quit
                    || (!deliver && wishes.trim)
                    || (wanted != Some(theme) && (deliver || wanted != delivered))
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
                        let mut wishes = lock(&orders.wishes);
                        wishes.preload.retain(|t| *t != theme);
                        wishes.prepared(theme);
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
        } else {
            lock(&orders.wishes).prepared(theme);
        }
        cache.put(theme, audio);
        drop_retired(shared);
    }
}

/// Frees decks the audio thread has finished with.
fn drop_retired(shared: &Shared) {
    let retired = std::mem::take(&mut lock(&shared.inbox).retired);
    drop(retired);
}

/// Waits for something to do; `None` means the engine is gone.
fn next_job<T>(orders: &Orders, delivered: Option<MusicTheme>, cache: &Cache<T>) -> Option<Job> {
    let mut wishes = lock(&orders.wishes);
    loop {
        if wishes.quit {
            return None;
        }
        if std::mem::take(&mut wishes.trim) {
            return Some(Job::Trim);
        }
        if let Some(job) = wishes.job(delivered, cache) {
            return Some(job);
        }
        wishes = orders
            .changed
            .wait(wishes)
            .unwrap_or_else(|e| e.into_inner());
    }
}

impl Wishes {
    fn job<T>(&self, delivered: Option<MusicTheme>, cache: &Cache<T>) -> Option<Job> {
        let wanted = self.theme?;
        if Some(wanted) != delivered {
            return Some(Job::Deliver(wanted));
        }
        // Playing the same old level again and again must not render it again
        // and again, so this happens only once.
        let next = self.next.filter(|_| wanted == MusicTheme::Menu);
        if let Some(next) = next.filter(|t| !cache.has(*t)) {
            return Some(Job::Preload(next));
        }
        // Preparing a theme at the cost of one that was played would make
        // every way back to the menu render both again.
        let next = self.preload.iter().find(|t| !cache.has(**t))?;
        (!cache.is_full()).then_some(Job::Preload(*next))
    }

    fn prepared(&mut self, theme: MusicTheme) {
        self.next.take_if(|next| *next == theme);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays the themes one after the other and returns what was rendered.
    fn rendered(preload: &[MusicTheme], played: &[MusicTheme]) -> Vec<MusicTheme> {
        rendered_with(preload, None, played)
    }

    /// The same with a theme that is expected next.
    fn rendered_with(
        preload: &[MusicTheme],
        next: Option<MusicTheme>,
        played: &[MusicTheme],
    ) -> Vec<MusicTheme> {
        let orders = Orders::default();
        if let Some(next) = next {
            orders.expect(next);
        }
        for theme in preload {
            orders.preload(*theme);
        }
        let mut cache = Cache { themes: Vec::new() };
        let (mut delivered, mut rendered) = (None, Vec::new());
        for theme in played {
            orders.want(*theme);
            loop {
                let job = lock(&orders.wishes).job(delivered, &cache);
                let Some(job) = job else { break };
                let (Job::Deliver(theme) | Job::Preload(theme)) = job else {
                    unreachable!("only asked for by trim");
                };
                if cache.take(theme).is_none() {
                    cache.make_room(delivered);
                    rendered.push(theme);
                }
                if job == Job::Deliver(theme) {
                    delivered = Some(theme);
                } else {
                    lock(&orders.wishes).prepared(theme);
                }
                cache.put(theme, ());
                assert!(cache.themes.len() <= CACHED_THEMES);
                assert!(rendered.len() < 100, "never comes to rest");
            }
        }
        rendered
    }

    #[test]
    fn going_back_and_forth_renders_nothing_again() {
        use MusicTheme::{Bossa, Marimba, Menu};
        let gameplay = MusicTheme::GAMEPLAY;
        let rounds = [Menu, Marimba, Menu, Marimba, Menu];
        assert_eq!(rendered(&gameplay, &rounds), [Menu, Marimba]);
        // Not the prepared one: that one goes, the two in use stay.
        let rounds = [Menu, Bossa, Menu, Bossa, Menu];
        assert_eq!(rendered(&gameplay, &rounds), [Menu, Marimba, Bossa]);
    }

    #[test]
    fn the_next_theme_is_ready_first_and_only_once() {
        use MusicTheme::{Bossa, Clockwork, Marimba, Menu};
        let gameplay = MusicTheme::GAMEPLAY;
        let rounds = [Menu, Clockwork, Menu];
        let ready = rendered_with(&gameplay, Some(Clockwork), &rounds);
        assert_eq!(ready, [Menu, Clockwork]);
        // Another level is played instead: its music stays from then on.
        let rounds = [Menu, Bossa, Menu, Bossa, Menu];
        let ready = rendered_with(&gameplay, Some(Clockwork), &rounds);
        assert_eq!(ready, [Menu, Clockwork, Bossa]);
        // Straight into a level: the menu keeps its music.
        let rounds = [Marimba, Menu];
        let ready = rendered_with(&[], Some(Clockwork), &rounds);
        assert_eq!(ready, [Marimba, Menu, Clockwork]);
    }

    #[test]
    fn short_memory_leaves_only_what_plays() {
        use MusicTheme::{Bossa, Marimba, Menu};
        let orders = Orders::default();
        orders.want(Menu);
        orders.expect(Bossa);
        orders.preload(Marimba);
        orders.trim();
        let mut cache = Cache {
            themes: vec![(Marimba, ()), (Menu, ())],
        };
        assert_eq!(next_job(&orders, Some(Menu), &cache), Some(Job::Trim));
        cache.trim(Some(Menu));
        assert!(cache.has(Menu) && !cache.has(Marimba));
        // Nothing comes back by itself, but a level still gets its music.
        assert_eq!(lock(&orders.wishes).job(Some(Menu), &cache), None);
        orders.want(Marimba);
        let next = next_job(&orders, Some(Menu), &cache);
        assert_eq!(next, Some(Job::Deliver(Marimba)));
    }

    #[test]
    fn preloading_waits_for_the_wanted_theme() {
        let orders = Orders::default();
        orders.preload(MusicTheme::Bossa);
        let cache = Cache::<()> { themes: Vec::new() };
        let job = |delivered| lock(&orders.wishes).job(delivered, &cache);
        assert_eq!(job(None), None);
        orders.want(MusicTheme::Menu);
        assert_eq!(job(None), Some(Job::Deliver(MusicTheme::Menu)));
        let next = job(Some(MusicTheme::Menu));
        assert_eq!(next, Some(Job::Preload(MusicTheme::Bossa)));
    }
}
