//! Building without limits, and keeping the result as a level.

use super::bin::{Bin, everything};
use super::workshop::Layout;
use super::{info_card, react, settings};
use crate::board::Free;
use crate::campaign::theme_id;
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{t, tf};
use crate::input::Key;
use crate::pictures;
use crate::stage::Stage;
use glam::{Vec2, vec2};
use pf_audio::{MusicPhase, MusicState, MusicTheme, Sfx};
use pf_core::Level;
use pf_core::level::Theme;
use pf_models::Models;
use pf_scene::Scene;
use pf_ui::{Button, Icon, IconButton, TextField, TextStyle, ToastKind};

pub struct Editor {
    level: Level,
    /// Name of the file, once there is one.
    file: Option<String>,
    stage: Stage,
    bin: Bin,
    /// The machine as it was last saved.
    saved: Level,
}

impl Editor {
    pub fn new(core: &Core, file: Option<String>, level: Option<Level>) -> Self {
        let level = level
            .unwrap_or_else(|| Level::empty(t("editor.untitled"), core.settings.author.as_str()));
        Self {
            stage: Stage::new(level.room.clone(), level.machine.clone()),
            saved: level.clone(),
            level,
            file,
            bin: Bin::default(),
        }
    }

    pub fn start(&mut self, core: &mut Core) {
        self.stage.start(&self.level.goals);
        core.sound.play(Sfx::MachineStart);
    }

    fn stop(&mut self, core: &mut Core) {
        self.stage.stop();
        core.sound.hush();
        core.sound.play(Sfx::MachineStop);
    }

    /// The level as it is on the board.
    fn current(&self) -> Level {
        let mut level = self.level.clone();
        level.machine = self.stage.board.machine.clone();
        level.room = self.stage.board.room.clone();
        level
    }

    fn write(&mut self, core: &mut Core) -> std::io::Result<()> {
        let level = self.current();
        let name = match &self.file {
            Some(name) => name.clone(),
            None => core.store.new_level_name(&level.title),
        };
        core.store.save_level(&name, &level)?;
        core.pictures.forget(&format!("own/{name}"));
        self.file = Some(name);
        self.saved = level;
        Ok(())
    }

    fn top_bar(&mut self, cx: &mut Context, layout: &Layout) -> Go {
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        layout.draw_bar(ui);
        let margin = vec2(
            if compact { 6.0 } else { 10.0 },
            if compact { 4.0 } else { 7.0 },
        );
        let mut row = layout.bar.inset_xy(margin.x, margin.y);
        let size = row.h;
        let mut go = Go::Stay;
        let button = row.cut_left(size);
        if IconButton::new(Icon::Back, t("workshop.leave"))
            .show(ui, button)
            .clicked
        {
            go = Go::Back;
        }
        cx.core.mark("back", button);
        row.cut_left(12.0);

        let running = self.stage.run.is_some();
        let mut buttons = vec![("settings", Icon::Settings, "title.settings", true)];
        if !running {
            let board = &self.stage.board;
            buttons.push(("save", Icon::Save, "editor.save", true));
            buttons.push(("theme", Icon::Home, "editor.theme", true));
            buttons.push(("redo", Icon::Redo, "workshop.redo", board.can_redo()));
            buttons.push(("undo", Icon::Undo, "workshop.undo", board.can_undo()));
        }
        let zoomed = !self.stage.board.camera.is_fitted();
        buttons.push(("fit", Icon::ZoomOut, "workshop.fit", zoomed));
        let mut chosen = None;
        for (name, icon, tip, enabled) in buttons {
            let rect = row.cut_right(size);
            row.cut_right(6.0);
            let button = IconButton::new(icon, t(tip)).enabled(enabled);
            if button.show(ui, rect).clicked {
                chosen = Some(name);
            }
            cx.core.mark(name, rect);
        }
        row.cut_right(8.0);
        if running {
            let title = TextStyle::new(17.0).bold();
            ui.label(row, &self.level.title, title);
        } else {
            row.w = row.w.min(340.0);
            TextField::new("title", &mut self.level.title)
                .placeholder(t("editor.title"))
                .max_chars(60)
                .show(ui, row);
        }
        match chosen {
            Some("settings") => go = Go::Open(Box::new(settings::SettingsScreen::new())),
            Some("undo") => {
                self.stage.board.undo();
            }
            Some("redo") => {
                self.stage.board.redo();
            }
            Some("fit") => self.stage.board.camera.fit(),
            Some("theme") => {
                let theme = &mut self.stage.board.room.theme;
                let now = Theme::ALL.iter().position(|t| t == theme).unwrap_or(0);
                *theme = Theme::ALL[(now + 1) % Theme::ALL.len()];
                let name = t(&format!("theme.{}", theme_id(*theme))).to_owned();
                ui.toast(ToastKind::Info, name);
            }
            Some("save") => match self.write(cx.core) {
                Ok(()) => cx.ui.toast(ToastKind::Success, t("editor.saved")),
                Err(error) => {
                    log::error!("the level was not saved: {error}");
                    let text = tf("editor.not_saved", &[("error", &error.to_string())]);
                    cx.ui.toast(ToastKind::Error, text);
                }
            },
            _ => {}
        }
        go
    }

    fn side_panel(&mut self, cx: &mut Context, layout: &Layout) {
        let compact = cx.ui.is_compact();
        layout.draw_panel(cx.ui);
        let mut area = layout.panel.inset(if compact { 8.0 } else { 12.0 });
        let button = area.cut_bottom(if compact { 52.0 } else { 64.0 });
        area.cut_bottom(if compact { 8.0 } else { 12.0 });
        cx.core.mark("play", button);
        let size = if compact { 19.0 } else { 23.0 };
        let toggled = cx.frame.pressed(Key::Space) && !cx.ui.wants_keyboard();
        if self.stage.run.is_some() {
            let stop = Button::danger(t("workshop.stop"))
                .icon(Icon::Stop)
                .text_size(size);
            if stop.show(cx.ui, button).clicked || toggled {
                self.stop(cx.core);
            }
        } else {
            let play = Button::primary(t("editor.test"))
                .icon(Icon::Play)
                .text_size(size);
            if play.show(cx.ui, button).clicked || toggled {
                self.start(cx.core);
                return;
            }
            self.bin
                .show(cx, area, &everything(), &mut self.stage.board, &Free);
        }
    }
}

impl Screen for Editor {
    fn show(&mut self, cx: &mut Context) -> Go {
        let events = self.stage.update(cx.dt(), &mut cx.core.sound, 1.0);
        let stage = &self.stage;
        cx.core
            .sound
            .machine(&events, &stage.board.machine, |x| stage.pan(x));
        let layout = Layout::new(cx.ui);
        self.stage.board.camera.layout(cx.ui.screen(), layout.view);
        cx.ui.toasts_below(layout.view.y + 6.0);
        let mut events = Vec::new();
        if self.stage.run.is_none() {
            events = self.stage.board.overlay(cx.ui, &Free);
            info_card(cx.ui, &self.stage.board);
        }
        self.side_panel(cx, &layout);
        let mut go = self.top_bar(cx, &layout);
        if self.stage.run.is_some() {
            self.stage.board.update_view(cx.ui, cx.frame);
            if cx.back_pressed() {
                self.stop(cx.core);
            }
            return go;
        }
        self.stage.board.draw_carried(cx.ui, pictures::icon);
        let board = &mut self.stage.board;
        events.extend(board.update(cx.ui, cx.frame, &Free));
        if !cx.ui.wants_keyboard() {
            for press in &cx.frame.keys {
                board.key(press, &Free, &mut events);
            }
        }
        if cx.back_pressed() && !board.back() {
            go = Go::Back;
        }
        react(cx.ui, cx.core, &events);
        go
    }

    fn has_scene(&self) -> bool {
        true
    }

    fn scene(&self, models: &Models, _aspect: f32) -> Option<Scene> {
        Some(self.stage.scene(models))
    }

    fn music(&self) -> Option<MusicState> {
        let (phase, intensity) = match &self.stage.run {
            Some(run) => (MusicPhase::Run, run.sim().activity()),
            None => (MusicPhase::Build, 0.3),
        };
        Some(MusicState {
            theme: MusicTheme::Bossa,
            phase,
            intensity: (intensity * 20.0).round() / 20.0,
            progress: 0.0,
        })
    }

    /// Nothing the player built is lost, even without pressing the button.
    fn save(&mut self, core: &mut Core) {
        if self.current() != self.saved
            && let Err(error) = self.write(core)
        {
            log::error!("the level was not saved: {error}");
        }
    }

    fn to_screen(&self, world: Vec2) -> Option<Vec2> {
        Some(self.stage.board.camera.to_screen(world))
    }
}
