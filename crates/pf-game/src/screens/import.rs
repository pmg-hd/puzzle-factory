//! A level that came from outside: as text, as a dropped file or on the
//! command line.

use super::editor::{Editor, cut};
use super::my_levels::title_of;
use super::tips::short;
use super::workshop::{Source, Workshop};
use super::{dialog_size, scrim};
use crate::game::{Context, Go, Screen};
use crate::i18n::{self, t, tf};
use crate::words;
use glam::vec2;
use pf_core::level::TextField;
use pf_core::{Level, LevelProblem};
use pf_scene::Color;
use pf_ui::{Button, Icon, Modal, Rect, Spinner, TextStyle, ToastKind};

const PICTURE: &str = "received";

pub struct Import {
    level: Box<Level>,
    problems: Vec<LevelProblem>,
    /// The words to show, which are of a length that can be shown.
    title: String,
    objective: String,
    fresh: bool,
}

impl Import {
    pub fn new(level: Level) -> Self {
        let objective = level.text(i18n::current().code()).objective;
        Self {
            problems: level.validate(),
            title: title_of(&level),
            objective: cut(&objective, TextField::Objective),
            level: Box::new(level),
            fresh: true,
        }
    }
}

/// Whether a level can be opened at all. Tells the user if it cannot.
pub fn is_usable(cx: &mut Context, level: &Level) -> bool {
    match level.validate().iter().find(|p| p.is_damage()) {
        None => true,
        Some(problem) => {
            let why = words::problem(problem);
            let text = tf("share.unusable", &[("why", &why)]);
            cx.ui.toast(ToastKind::Error, text);
            false
        }
    }
}

impl Screen for Import {
    fn show(&mut self, cx: &mut Context) -> Go {
        if std::mem::take(&mut self.fresh) {
            cx.core.pictures.forget(PICTURE);
        }
        scrim(cx.ui, 0.55);
        let level = &self.level;
        let compact = cx.ui.is_compact();
        // What is wrong with a damaged level matters more than what it lacks.
        let damage = self.problems.iter().find(|p| p.is_damage());
        let usable = damage.is_none();
        let picture = if usable {
            let subject = || (level.room.clone(), level.machine.clone());
            cx.core.pictures.get(PICTURE, subject)
        } else {
            // It may have any number of parts.
            None
        };
        let playable = self.problems.is_empty();
        let size = dialog_size(cx.ui, vec2(720.0, if compact { 330.0 } else { 400.0 }));
        let mut marks: Vec<(&str, Rect)> = Vec::new();
        let mut chosen = None;
        let answer =
            Modal::new("import", size)
                .title(t("import.title"))
                .show(cx.ui, |ui, mut area| {
                    let row = area.cut_bottom(48.0);
                    area.cut_bottom(if compact { 10.0 } else { 18.0 });
                    let width = (area.w * 0.45).min(area.h * 16.0 / 9.0);
                    let left = area.cut_left(width);
                    area.cut_left(18.0);
                    let image = left.center_fit(vec2(width, width * 9.0 / 16.0));
                    ui.well(image, 8.0);
                    match picture {
                        Some(index) => ui.paint.picture(image.inset(2.0), 7.0, index, Color::WHITE),
                        None if !usable => {
                            let color = ui.theme.text_faint;
                            ui.paint.icon(Icon::Warning, image, 40.0, color);
                        }
                        None => Spinner.show(ui, image.center_fit(vec2(34.0, 34.0))),
                    }
                    let title = TextStyle::new(if compact { 18.0 } else { 22.0 }).bold();
                    ui.label(area.cut_top(30.0), &self.title, title);
                    if !level.author.trim().is_empty() {
                        let by = tf("import.author", &[("author", &short(&level.author))]);
                        let style = TextStyle::new(14.0).color(ui.theme.text_dim);
                        ui.label(area.cut_top(22.0), &by, style);
                    }
                    area.cut_top(8.0);
                    let body = TextStyle::new(if compact { 14.0 } else { 15.0 })
                        .wrap()
                        .top()
                        .within(area.h);
                    match damage.or(self.problems.first()) {
                        None => {
                            ui.label(area, &self.objective, body);
                        }
                        Some(problem) => {
                            let key = if usable {
                                "import.unfinished"
                            } else {
                                "share.unusable"
                            };
                            let text = tf(key, &[("why", &words::problem(problem))]);
                            ui.label(area, &text, body.color(ui.theme.warning));
                        }
                    }
                    let buttons = [
                        ("edit", Icon::Edit, "my_levels.edit", usable),
                        ("keep", Icon::Save, "import.keep", usable),
                        ("play", Icon::Play, "my_levels.play", playable),
                    ];
                    for (rect, (name, icon, key, enabled)) in row.columns(3, 10.0).zip(buttons) {
                        let button = if name == "play" {
                            Button::primary(t(key))
                        } else {
                            Button::secondary(t(key))
                        };
                        marks.push((name, rect));
                        let button = button.icon(icon).enabled(enabled);
                        if button.show(ui, rect).clicked {
                            chosen = Some(name);
                        }
                    }
                });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        match chosen {
            Some("play") => {
                let source = Source::Own(String::new(), self.level.clone());
                match Workshop::new(cx.core, source) {
                    Some(play) => Go::Replace(Box::new(play)),
                    None => Go::Back,
                }
            }
            Some("keep") => {
                let name = cx.core.store.new_level_name(&self.level.title);
                match cx.core.store.save_level(&name, &self.level) {
                    Ok(()) => {
                        cx.ui.toast(ToastKind::Success, t("editor.saved"));
                        Go::Back
                    }
                    Err(error) => {
                        let text = tf("editor.not_saved", &[("error", &error.to_string())]);
                        cx.ui.toast(ToastKind::Error, text);
                        Go::Stay
                    }
                }
            }
            Some(_) => {
                let level = Some((*self.level).clone());
                Go::Replace(Box::new(Editor::new(cx.core, None, level, false)))
            }
            None if answer.dismissed || cx.back_pressed() => Go::Back,
            None => Go::Stay,
        }
    }
}
