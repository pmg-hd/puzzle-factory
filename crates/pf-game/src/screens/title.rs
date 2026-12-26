//! The first screen: a machine at work behind the menu.

use super::{bar_height, credits, editor, levels, my_levels, settings, workshop};
use crate::assets;
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{t, tf};
use crate::input::Key;
use crate::stage::Stage;
use glam::{Vec2, Vec3, vec2, vec3};
use pf_audio::{MusicPhase, MusicState, MusicTheme};
use pf_core::Level;
use pf_models::Models;
use pf_scene::{Camera, Color, Scene};
use pf_ui::{Button, Icon, IconButton, Rect, TextStyle, Ui};

/// Seconds after which the machine starts over.
const ROUND: f32 = 26.0;
const FADE: f32 = 0.7;

pub struct Title {
    stage: Stage,
    level: Level,
    /// Time since the machine started.
    age: f32,
    clock: f32,
}

impl Title {
    pub fn new() -> Self {
        let level = assets::text("levels/title.json")
            .map_err(|e| e.to_string())
            .and_then(|text| Level::from_json(&text).map_err(|e| e.to_string()))
            .unwrap_or_else(|error| {
                log::error!("levels/title.json: {error}");
                Level::empty("", "")
            });
        let mut stage = Stage::new(level.room.clone(), level.machine.clone());
        stage.start(&[]);
        Self {
            stage,
            level,
            age: 0.0,
            clock: 0.0,
        }
    }

    fn tick(&mut self, dt: f32, core: &mut Core) {
        self.clock += dt;
        self.age += dt;
        // Only a murmur, so that it does not wear out in the menu.
        let events = self.stage.update(dt, &mut core.sound, 0.0);
        drop(events);
        if self.age > ROUND {
            self.age = 0.0;
            self.stage.stop();
            self.stage.start(&[]);
        }
    }

    /// How much the machine is hidden while it starts over.
    fn curtain(&self) -> f32 {
        let end = 1.0 - ((ROUND - self.age) / FADE).clamp(0.0, 1.0);
        let start = 1.0 - (self.age / FADE).clamp(0.0, 1.0);
        end.max(if self.clock > ROUND { start } else { 0.0 })
    }

    fn logo(ui: &mut Ui, area: Rect, clock: f32) {
        let size = area.h * 0.47;
        let first = t("title.logo_1");
        let second = t("title.logo_2");
        let theme = &ui.theme;
        let (light, accent, dark) = (theme.accent_light, theme.accent, theme.accent_dark);
        // A pair of gears behind the first word.
        let gear = size * 1.25;
        let at = vec2(area.right() - gear * 0.15, area.y + size * 0.62);
        for (offset, scale, turn) in [
            (Vec2::ZERO, 1.0, clock * 0.35),
            (vec2(gear * 0.62, gear * 0.52), 0.72, -clock * 0.49 + 0.35),
        ] {
            let rect = Rect::from_center(at + offset, Vec2::splat(gear * scale));
            let shade = rect.translate(Vec2::splat(3.0));
            let icon = Icon::Settings;
            ui.paint
                .icon_rotated(icon, shade, gear * scale, turn, Color::BLACK.alpha(0.45));
            ui.paint
                .icon_rotated(icon, rect, gear * scale, turn, dark.alpha(0.95));
        }
        let mut rows = area;
        for (text, top, bottom) in [
            (first, Color::WHITE, Color::hex(0xd9d2c4)),
            (second, light, accent),
        ] {
            let row = rows.cut_top(size);
            let style = TextStyle::new(size).display().tracking(0.02);
            for (offset, alpha) in [(size * 0.09, 0.25), (size * 0.045, 0.6)] {
                let shadow = style.color(Color::BLACK.alpha(alpha));
                ui.label(row.translate(vec2(offset * 0.5, offset)), text, shadow);
            }
            ui.label(row, text, style.gradient(top, bottom));
        }
    }
}

impl Default for Title {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for Title {
    fn show(&mut self, cx: &mut Context) -> Go {
        self.tick(cx.dt(), cx.core);
        let ui = &mut *cx.ui;
        let screen = ui.screen();
        let compact = ui.is_compact();
        let curtain = self.curtain();
        if curtain > 0.0 {
            ui.paint
                .rect(screen, 0.0, Color::BLACK.alpha(curtain * curtain));
        }
        // The menu stands on a dark side that fades towards the machine.
        let menu_width = if compact { 250.0 } else { 300.0 };
        let left = if compact { 34.0 } else { 72.0 };
        let shade = menu_width + 2.2 * left;
        let ink = Color::hex(0x0d0b0a);
        for i in 0..24 {
            let t = i as f32 / 24.0;
            let x = screen.x + shade * 1.5 * t;
            let alpha = 0.80 * (1.0 - t * t * (3.0 - 2.0 * t));
            let strip = Rect::new(x, screen.y, shade * 1.5 / 24.0, screen.h);
            ui.paint.rect(strip, 0.0, ink.alpha(alpha));
        }

        let mut area = ui.safe().inset_ltrb(left, 0.0, 0.0, 0.0);
        area.w = menu_width;
        let logo_height = if compact { 104.0 } else { 150.0 };
        let button = if compact { 44.0 } else { 52.0 };
        let gap = if compact { 8.0 } else { 10.0 };
        let mut entries = vec![
            ("play", Icon::Play, t("title.play")),
            ("levels", Icon::Grid, t("title.levels")),
            ("my-levels", Icon::User, t("title.my_levels")),
            ("editor", Icon::Wrench, t("title.editor")),
        ];
        if cx.core.can_quit {
            entries.push(("quit", Icon::Exit, t("title.quit")));
        }
        let first = button * 1.2;
        let menu_height = first + (entries.len() - 1) as f32 * (button + gap);
        let total = logo_height + menu_height + if compact { 14.0 } else { 34.0 };
        area.cut_top(((area.h - total) * 0.5).max(6.0));
        Self::logo(ui, area.cut_top(logo_height), self.clock);
        area.cut_top(if compact { 14.0 } else { 34.0 });

        let next = cx.core.campaign.next_unsolved(&cx.core.progress);
        let mut chosen = None;
        let mut column = area.column(gap);
        for (index, (name, icon, text)) in entries.iter().enumerate() {
            let rect = column.next(if index == 0 { first } else { button });
            let id = ui.id(("entry", index));
            let appear = ui.animate_from(id, 0, 0.0, 1.0, 9.0 - index as f32);
            let rect = rect.translate(vec2(-40.0 * (1.0 - appear), 0.0));
            let clicked = ui.faded(appear, |ui| {
                let button = if index == 0 {
                    Button::primary(text).text_size(if compact { 20.0 } else { 23.0 })
                } else {
                    Button::secondary(text)
                };
                button.icon(*icon).show(ui, rect).clicked
            });
            cx.core.mark(*name, rect);
            if clicked {
                chosen = Some(*name);
            }
        }
        if cx.frame.pressed(Key::Enter) {
            chosen = Some("play");
        }

        // Settings and credits in the corner.
        let size = bar_height(ui) - 8.0;
        let corner = ui.safe().inset(if compact { 12.0 } else { 20.0 });
        let mut row = corner
            .place(pf_ui::Anchor::TopRight, vec2(2.0 * size + 10.0, size))
            .row(10.0);
        for (name, icon, tip) in [
            ("credits", Icon::Info, t("title.credits")),
            ("settings", Icon::Settings, t("title.settings")),
        ] {
            let rect = row.next(size);
            if IconButton::new(icon, tip).show(ui, rect).clicked {
                chosen = Some(name);
            }
            cx.core.mark(name, rect);
        }
        let version = tf("title.version", &[("version", env!("CARGO_PKG_VERSION"))]);
        let style = TextStyle::new(12.0).color(Color::WHITE.alpha(0.45)).right();
        ui.label(
            corner.place(pf_ui::Anchor::BottomRight, vec2(300.0, 18.0)),
            &version,
            style,
        );

        match chosen {
            Some("play") => {
                // Straight to where the player left off.
                let source = workshop::Source::Campaign(next.unwrap_or(0));
                match (next, workshop::Workshop::new(cx.core, source)) {
                    (Some(_), Some(play)) => Go::Open(Box::new(play)),
                    _ => Go::Open(Box::new(levels::Levels::new(cx.core))),
                }
            }
            Some("levels") => Go::Open(Box::new(levels::Levels::new(cx.core))),
            Some("my-levels") => Go::Open(Box::new(my_levels::MyLevels::new(cx.core))),
            Some("editor") => Go::Open(Box::new(editor::Editor::new(cx.core, None, None))),
            Some("settings") => Go::Open(Box::new(settings::SettingsScreen::new())),
            Some("credits") => Go::Open(Box::new(credits::Credits::new())),
            Some("quit") => Go::Quit,
            // The system expects the back button to leave the first screen.
            _ if cx.frame.pressed(Key::Back) => Go::Quit,
            _ => Go::Stay,
        }
    }

    fn behind(&mut self, dt: f32, core: &mut Core) {
        self.tick(dt, core);
    }

    fn has_scene(&self) -> bool {
        true
    }

    fn scene(&self, models: &Models, aspect: f32) -> Option<Scene> {
        let room = &self.level.room;
        let size = vec2(room.width, room.height);
        let t = self.clock * 0.11;
        let sway = vec3(1.7 * t.sin(), 0.5 * (1.3 * t).cos() + 0.6, 0.0);
        let height = size.y * 0.97;
        let mut camera = Camera::facing(size * 0.5, height, 0.62);
        let width = height * aspect;
        // The machine stands at the right wall, beside the menu.
        let middle = vec3(size.x - 0.1 - width * 0.5, size.y * 0.49, 0.0);
        camera.target = middle + vec3(0.25 * (0.7 * t).sin(), 0.0, 0.0);
        camera.eye = middle + Vec3::Z * (camera.eye.z * 1.02) + sway;
        let shadows = (size * 0.5, size + 4.0);
        Some(self.stage.scene_from(models, camera, shadows))
    }

    fn music(&self) -> Option<MusicState> {
        Some(MusicState {
            theme: MusicTheme::Menu,
            phase: MusicPhase::Menu,
            intensity: 0.4,
            progress: 0.0,
        })
    }

    fn resume(&mut self, _core: &mut Core) {
        self.age = 0.0;
        self.stage.start(&[]);
    }
}
