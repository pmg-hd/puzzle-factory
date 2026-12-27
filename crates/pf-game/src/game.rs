//! Everything between the window and the screens: which screen is shown, what
//! they share, and how one gives way to the next.

use crate::campaign::Campaign;
use crate::graphics::Automatic;
use crate::i18n::{self, Lang, t, tf};
use crate::input::{Frame, Key};
use crate::options::{Options, Pretend, StartScreen};
use crate::performance::{self, Meter, Place};
use crate::pictures::Pictures;
use crate::save::{Progress, Settings, Store};
use crate::screens::{
    self, credits, editor, ending, import, levels, my_levels, notices, settings, title, workshop,
};
use crate::share;
use crate::sound::Sound;
use crate::words;
use glam::{Vec2, vec2};
use pf_audio::{MusicPhase, MusicState};
use pf_core::level::MAX_JSON_BYTES;
use pf_models::Models;
use pf_scene::Scene;
use pf_ui::{Motion, Rect, ToastKind, Ui, Words, ease_out};
use std::collections::HashMap;
use std::path::Path;

/// Seconds that a screen takes to fade out and the next one to fade in.
const FADE: f32 = 0.16;
/// The same for a screen that lies over the same scene.
const LEAVE: f32 = 0.08;
const ARRIVE: f32 = 0.22;

/// Seconds between complaints that nothing can be saved.
const COMPLAIN_EVERY: f32 = 60.0;

/// What all screens share.
pub struct Core {
    pub settings: Settings,
    pub store: Store,
    pub progress: Progress,
    pub campaign: Campaign,
    pub sound: Sound,
    pub pictures: Pictures,
    /// Quality of the graphics while the player leaves it to the game.
    pub automatic: Automatic,
    /// Parts copied in the editor, to paste them into any level.
    pub copied: Option<editor::Copied>,
    /// Position in the campaign of the level that was opened last.
    pub last_level: Option<usize>,
    /// Whether a frame may wait for work in the background, so that a film is
    /// the same every time.
    pub is_patient: bool,
    /// Named places on the screen, for scripted tests.
    pub(crate) anchors: HashMap<String, Vec2>,
    /// Whether the program can be left from the menu.
    pub can_quit: bool,
}

impl Core {
    pub fn language(&self) -> Lang {
        i18n::current()
    }

    pub fn change_progress(&mut self, change: impl FnOnce(&mut Progress)) {
        let campaign = &self.campaign;
        self.store.update_progress(&mut self.progress, |progress| {
            change(progress);
            campaign.note_open(progress);
        });
    }

    /// Lets scripts find a control by name.
    pub fn mark(&mut self, name: impl Into<String>, rect: Rect) {
        self.anchors.insert(name.into(), rect.center());
    }
}

/// What a screen needs to draw itself and react.
pub struct Context<'a> {
    pub ui: &'a mut Ui,
    pub frame: &'a Frame,
    pub core: &'a mut Core,
}

impl Context<'_> {
    pub fn dt(&self) -> f32 {
        self.frame.ui.dt
    }

    /// Escape or the back button, unless a text field uses it.
    pub fn back_pressed(&self) -> bool {
        self.frame.pressed(Key::Back)
            || (self.frame.pressed(Key::Escape) && !self.ui.wants_keyboard())
    }
}

/// Where to go after a frame.
pub enum Go {
    Stay,
    Back,
    Open(Box<dyn Screen>),
    /// Takes the place of the current screen.
    Replace(Box<dyn Screen>),
    /// To the list of levels, wherever that is, and from there on to another
    /// screen.
    Levels(Option<Box<dyn Screen>>),
    Quit,
}

pub trait Screen {
    /// Draws the interface and handles input.
    fn show(&mut self, cx: &mut Context) -> Go;

    /// Lets time pass while a screen without a scene of its own is on top.
    fn behind(&mut self, _dt: f32, _core: &mut Core) {}

    fn has_scene(&self) -> bool {
        false
    }

    /// Writes the 3D view to `scene`, in place of what is there. Returns
    /// whether there is one.
    fn scene(&self, _models: &Models, _aspect: f32, _scene: &mut Scene) -> bool {
        false
    }

    /// Whether the player watches something that has to move smoothly.
    fn is_lively(&self) -> bool {
        false
    }

    /// Whether a machine runs that is only there to be looked at.
    fn is_at_work(&self) -> bool {
        false
    }

    /// What the log calls a screen on which a machine is built or runs.
    fn place(&self) -> Option<Place> {
        None
    }

    fn music(&self) -> Option<MusicState> {
        None
    }

    /// Saves what matters. Also called when the app goes to the background.
    fn save(&mut self, _core: &mut Core) {}

    /// Whether this is the list of levels, see [`Go::Levels`].
    fn is_level_list(&self) -> bool {
        false
    }

    /// The screen above was closed.
    fn resume(&mut self, _core: &mut Core) {}

    /// Logical screen position of a point of the machine.
    fn to_screen(&self, _world: Vec2) -> Option<Vec2> {
        None
    }
}

pub struct Game {
    pub ui: Ui,
    pub core: Core,
    models: Models,
    stack: Vec<Box<dyn Screen>>,
    pending: Option<Go>,
    /// How black the screen is.
    cover: f32,
    /// Where to go while the scene remains, and for how long the current
    /// screen has been fading out.
    leaving: Option<(Go, f32)>,
    /// How far the current screen is there, and the side it comes from.
    arrived: f32,
    side: f32,
    /// Whether everything is shown where it ends up, for pictures.
    still: bool,
    quit: bool,
    /// Seconds until the player may hear again that nothing can be saved.
    patience: f32,
    /// How well the game runs.
    pub meter: Meter,
}

impl Game {
    pub fn new(ui: Ui, models: Models, settings: Settings, store: Store) -> Self {
        let progress = store.progress();
        Self {
            ui,
            core: Core {
                settings,
                store,
                progress,
                campaign: Campaign::load(),
                sound: Sound::default(),
                pictures: Pictures::default(),
                automatic: Automatic::default(),
                copied: None,
                last_level: None,
                is_patient: false,
                anchors: HashMap::new(),
                can_quit: !crate::window::ANDROID,
            },
            models,
            stack: vec![Box::new(title::Title::new())],
            pending: None,
            cover: 1.0,
            leaving: None,
            arrived: 1.0,
            side: 1.0,
            still: false,
            quit: false,
            patience: 0.0,
            meter: Meter::default(),
        }
    }

    pub fn models(&self) -> &Models {
        &self.models
    }

    /// Goes straight to where the command line wants to be.
    pub fn open(&mut self, options: &Options) -> Result<(), String> {
        self.still = options.is_still();
        self.core.is_patient = options.shot.is_some() || options.script.is_some();
        let level = options.level.as_ref().and_then(|l| l.parse::<usize>().ok());
        let level = level.map(|number| number.saturating_sub(1));
        let ending = options.screen == Some(StartScreen::Ending);
        let finished = self.core.campaign.is_finished(&self.core.progress);
        let pretend = (ending && !finished).then_some(Pretend::Solved);
        if let Some(pretend) = options.progress.or(pretend) {
            self.core.progress = self.core.campaign.pretend(pretend, level);
        }
        let mut push = |screen: Box<dyn Screen>| self.stack.push(screen);
        match options.screen.unwrap_or(StartScreen::Title) {
            StartScreen::Title => return Ok(()),
            StartScreen::Levels => push(Box::new(levels::Levels::new(&self.core))),
            StartScreen::MyLevels => push(Box::new(my_levels::MyLevels::new(&self.core))),
            StartScreen::Settings => push(Box::new(settings::SettingsScreen::new())),
            StartScreen::Credits => push(Box::new(credits::Credits::new())),
            StartScreen::Ending => push(Box::new(ending::Ending::new(&mut self.core))),
            StartScreen::Notices => push(Box::<notices::Notices>::default()),
            screen => {
                let source = match &options.level {
                    None => workshop::Source::Campaign(0),
                    Some(level) => match level.parse::<usize>() {
                        Ok(number) => workshop::Source::Campaign(number.saturating_sub(1)),
                        Err(_) => {
                            let level = screens::read_level(Path::new(level))?;
                            workshop::Source::Own(String::new(), Box::new(level))
                        }
                    },
                };
                if screen == StartScreen::Editor {
                    let level = match (source, &options.level) {
                        (_, None) => None,
                        (workshop::Source::Own(_, level), _) => Some(*level),
                        (workshop::Source::Campaign(n), _) => {
                            self.core.campaign.entries.get(n).map(|e| e.level.clone())
                        }
                    };
                    let mut editor = editor::Editor::new(&self.core, None, level, false);
                    if options.run {
                        editor.start(&mut self.core);
                    }
                    push(Box::new(editor));
                } else {
                    let mut play = workshop::Workshop::new(&mut self.core, source)
                        .ok_or("there is no such level")?;
                    if options.solution {
                        play.solve();
                    }
                    if options.run {
                        play.start(&mut self.core);
                    }
                    push(Box::new(play));
                }
            }
        }
        Ok(())
    }

    /// Offers a level that came from outside, such as a dropped file.
    pub fn receive(&mut self, path: &Path) {
        // The question comes to the front of whatever is going on, once.
        let text = std::fs::metadata(path).and_then(|info| {
            if info.len() > MAX_JSON_BYTES as u64 {
                return Ok(None);
            }
            std::fs::read(path).map(|bytes| Some(String::from_utf8_lossy(&bytes).into_owned()))
        });
        let level = match text {
            Ok(Some(text)) => share::decode(&text).map_err(|e| words::share_error(&e)),
            Ok(None) => Err(words::share_error(&share::ShareError::TooLarge)),
            Err(error) => {
                log::warn!("{}: {error}", path.display());
                Err(t("share.unreadable").to_owned())
            }
        };
        match level {
            Ok(level) if self.pending.is_none() && self.leaving.is_none() => {
                self.go(Go::Open(Box::new(import::Import::new(level))));
            }
            Ok(_) => {}
            Err(why) => self.ui.toast(ToastKind::Error, why),
        }
    }

    /// Position of a named control or of a point of the machine, in logical
    /// pixels.
    pub fn locate(&self, name: &str) -> Option<Vec2> {
        self.core.anchors.get(name).copied()
    }

    pub fn locate_world(&self, world: Vec2) -> Option<Vec2> {
        self.stack.last()?.to_screen(world)
    }

    /// Saves everything; the process may end at any time after this.
    pub fn save(&mut self) {
        for screen in &mut self.stack {
            screen.save(&mut self.core);
        }
        self.core.store.save_settings(&self.core.settings);
        // It may not have worked when the level was solved.
        self.core.change_progress(|_| {});
    }

    /// Saves before the window closes. Returns whether that worked; if not,
    /// the player is told and can still do something about it.
    pub fn save_for_closing(&mut self) -> bool {
        self.core.store.take_trouble();
        self.save();
        let Some(error) = self.core.store.take_trouble() else {
            return true;
        };
        self.patience = COMPLAIN_EVERY;
        let text = tf("save.close_again", &[("error", &error)]);
        self.ui.toast(ToastKind::Error, text);
        false
    }

    /// One frame of the game. `false` once it is to end.
    pub fn update(&mut self, frame: &Frame) -> bool {
        let dt = frame.ui.dt;
        self.patience -= dt;
        if self.patience <= 0.0
            && let Some(error) = self.core.store.take_trouble()
        {
            self.patience = COMPLAIN_EVERY;
            let text = tf("save.failed", &[("error", &error)]);
            self.ui.toast(ToastKind::Error, text);
        }
        let leaving = self.pending.is_some() || self.leaving.is_some();
        self.core.anchors.clear();
        // Nothing can be clicked twice while a screen fades out.
        let quiet;
        let frame = if leaving {
            quiet = frame.quiet();
            &quiet
        } else {
            frame
        };
        self.ui.words = Words {
            close: t("common.close").to_owned(),
            clear: t("common.clear").to_owned(),
        };
        self.ui.set_motion(match self.core.settings.reduce_motion {
            _ if self.still => Motion::Off,
            true => Motion::Reduced,
            false => Motion::Full,
        });
        self.arrived = if self.still {
            1.0
        } else {
            (self.arrived + dt / ARRIVE).min(1.0)
        };
        let (alpha, offset) = self.presence();
        self.ui.set_presence(alpha, offset);
        self.ui.hold_entrances(self.cover > 0.4);
        self.ui.begin(&frame.ui);
        let top = self.stack.len() - 1;
        if !self.stack[top].has_scene()
            && let Some(behind) = self.stack.iter_mut().rev().find(|s| s.has_scene())
        {
            behind.behind(dt, &mut self.core);
        }
        let mut cx = Context {
            ui: &mut self.ui,
            frame,
            core: &mut self.core,
        };
        let go = self.stack[top].show(&mut cx);
        if !matches!(go, Go::Stay) {
            self.ui.retire_toasts();
        }
        if !leaving {
            match go {
                Go::Stay => {}
                go if self.changes_scene(&go) => self.pending = Some(go),
                go if self.still => self.go(go),
                go => self.leaving = Some((go, 0.0)),
            }
        }
        if let Some((_, time)) = &mut self.leaving {
            *time += dt;
            if *time >= LEAVE
                && let Some((go, _)) = self.leaving.take()
            {
                self.go(go);
            }
        }
        let (target, step) = if self.pending.is_some() {
            (1.0, dt / FADE)
        } else {
            (0.0, dt / (1.6 * FADE))
        };
        // A long frame, such as the first one, does not swallow the fade.
        let step = step.min(0.34);
        self.cover += (target - self.cover).clamp(-step, step);
        if self.cover > 0.0 {
            let strength = self.cover * self.cover * (3.0 - 2.0 * self.cover);
            self.ui.curtain(strength);
        }
        if self.cover >= 1.0
            && let Some(go) = self.pending.take()
        {
            self.go(go);
        }
        performance::show(&mut self.ui, self.meter.lines());
        let music = self.stack.iter().rev().find_map(|s| s.music());
        if let Some(state) = music {
            self.core.sound.music(state);
            if state.phase == MusicPhase::Menu
                && let Some(next) = self.core.campaign.next_unsolved(&self.core.progress)
            {
                self.core.sound.expect(workshop::theme_of(next));
            }
        }
        self.ui.end();
        let cues: Vec<_> = self.ui.drain_cues().collect();
        for cue in cues {
            self.core.sound.cue(cue);
        }
        !self.quit
    }

    fn changes_scene(&self, go: &Go) -> bool {
        match go {
            Go::Open(screen) | Go::Replace(screen) => screen.has_scene(),
            Go::Levels(Some(screen)) if screen.has_scene() => true,
            Go::Back | Go::Levels(_) => self.stack.last().is_some_and(|s| s.has_scene()),
            Go::Quit => true,
            Go::Stay => false,
        }
    }

    /// Opacity of the current screen, and how far it is from its place.
    fn presence(&self) -> (f32, Vec2) {
        let (shown, way) = match &self.leaving {
            Some((_, time)) => (1.0 - (time / LEAVE).min(1.0), -8.0),
            None => (ease_out(self.arrived), 26.0),
        };
        // The bars of a workshop stay at the edges.
        let fixed = self.stack.last().is_some_and(|s| s.has_scene());
        let way = match self.ui.motion() {
            Motion::Full if !fixed => way * self.side * (1.0 - shown),
            _ => 0.0,
        };
        (shown, vec2(way, 0.0))
    }

    fn go(&mut self, go: Go) {
        // A screen behind the curtain does not have to fade in as well.
        if self.cover <= 0.0 {
            self.arrived = 0.0;
        }
        self.side = if matches!(go, Go::Back | Go::Levels(None)) {
            -1.0
        } else {
            1.0
        };
        if let Some(screen) = self.stack.last_mut() {
            screen.save(&mut self.core);
        }
        match go {
            Go::Stay => {}
            Go::Open(screen) => self.stack.push(screen),
            Go::Replace(screen) => {
                self.stack.pop();
                self.stack.push(screen);
            }
            Go::Back => {
                if self.stack.len() > 1 {
                    self.stack.pop();
                    if let Some(screen) = self.stack.last_mut() {
                        screen.resume(&mut self.core);
                    }
                }
            }
            Go::Levels(next) => {
                match self.stack.iter().position(|s| s.is_level_list()) {
                    Some(at) => {
                        self.stack.truncate(at + 1);
                        self.stack[at].resume(&mut self.core);
                    }
                    None => {
                        self.stack.truncate(1);
                        let list = levels::Levels::new(&self.core);
                        self.stack.push(Box::new(list));
                    }
                }
                self.stack.extend(next);
            }
            Go::Quit => self.quit = true,
        }
        // A machine behind another screen stands still.
        self.core.sound.hush();
    }

    /// The 3D view of the current screen, or of the nearest one behind it.
    /// Replaces what is in `scene`, whose memory is used again.
    pub fn scene(&self, aspect: f32, scene: &mut Scene) {
        let mut screens = self.stack.iter().rev();
        if !screens.any(|s| s.scene(&self.models, aspect, scene)) {
            scene.clear();
        }
    }

    /// Whether anything goes on that has to be smooth without a touch.
    pub fn is_lively(&self) -> bool {
        !self.is_settled()
            || self.ui.is_moving()
            || self.stack.last().is_some_and(|s| s.is_lively())
    }

    /// Whether a machine can be seen at work that nobody waits for.
    pub fn is_at_work(&self) -> bool {
        self.stack.last().is_some_and(|s| s.is_at_work())
    }

    /// Name of the level or editor that is open, for the log.
    pub fn place(&self) -> Option<Place> {
        self.stack.iter().rev().find_map(|s| s.place())
    }

    /// Renders what the interface is still waiting for.
    pub fn render_pictures(&mut self, renderer: &mut pf_render::Renderer) -> anyhow::Result<()> {
        self.core.pictures.render_next(renderer, &self.models)
    }

    /// Whether a machine fills the screen, with nothing loading meanwhile.
    pub fn is_in_play(&self) -> bool {
        self.is_settled() && self.stack.last().is_some_and(|s| s.has_scene())
    }

    pub fn is_settled(&self) -> bool {
        !self.core.pictures.is_waiting()
            && self.cover <= 0.0
            && self.pending.is_none()
            && self.leaving.is_none()
            && self.arrived >= 1.0
    }
}
