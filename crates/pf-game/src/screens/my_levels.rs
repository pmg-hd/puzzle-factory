//! Levels that the player made or got from others.

use super::editor::Editor;
use super::editor::files::{name_dialog, share_level};
use super::import::{Import, is_usable};
use super::levels::{Preview, picture_tile};
use super::tips::{placeholder, short};
use super::workshop::{Source, Workshop};
use super::{dialog_size, header, scrim};
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{self, t, tf};
use crate::input::Key;
use crate::save::own_id;
use crate::share;
use crate::window::ANDROID;
use crate::words;
use glam::{Vec2, vec2};
use pf_core::{Level, LevelProblem};
use pf_scene::Color;
use pf_ui::{Button, Icon, IconButton, Modal, Rect, ScrollArea, TextStyle, ToastKind};

/// Frames to wait for the clipboard.
const PATIENCE: u32 = 20;

struct Item {
    /// Name of the file.
    name: String,
    level: Level,
    /// Why it cannot be played as it is.
    problem: Option<LevelProblem>,
}

enum Dialog {
    More(usize),
    Rename(usize, String),
    Delete(usize),
}

pub struct MyLevels {
    items: Vec<Item>,
    dialog: Option<Dialog>,
    /// Frames since the clipboard was asked for.
    pasting: Option<u32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Play,
    Edit,
    More,
}

impl MyLevels {
    pub fn new(core: &Core) -> Self {
        Self {
            items: read(core),
            dialog: None,
            pasting: None,
        }
    }

    fn toolbar(&mut self, cx: &mut Context, bar: Rect) -> Go {
        let ui = &mut *cx.ui;
        let mut go = Go::Stay;
        let mut row = bar.row(10.0);
        let mut buttons = vec![
            ("new", Button::primary(t("my_levels.new")).icon(Icon::Plus)),
            (
                "paste",
                Button::secondary(t("my_levels.paste")).icon(Icon::Paste),
            ),
        ];
        if !ANDROID && cx.core.store.levels_folder().is_some() {
            let open = Button::secondary(t("my_levels.folder")).icon(Icon::OpenFolder);
            buttons.push(("folder", open));
        }
        let mut chosen = None;
        for (name, button) in buttons {
            let width = button.width(ui, bar.h);
            let rect = row.next(width);
            cx.core.mark(name, rect);
            if button.show(ui, rect).clicked {
                chosen = Some(name);
            }
        }
        match chosen {
            Some("new") => {
                go = Go::Open(Box::new(Editor::new(cx.core, None, None, true)));
            }
            Some("paste") => {
                ui.request_paste();
                self.pasting = Some(0);
            }
            Some("folder") => open_folder(cx),
            _ => {}
        }
        // The shortcut everybody tries first.
        let pasted = |k: &&crate::input::KeyPress| k.ctrl && k.key == Key::Char('v');
        if self.dialog.is_none() && cx.frame.keys.iter().find(pasted).is_some() {
            cx.ui.request_paste();
            self.pasting = Some(0);
        }
        go
    }

    /// Waits for the text from the clipboard.
    fn paste(&mut self, cx: &mut Context) -> Go {
        let Some(waited) = &mut self.pasting else {
            return Go::Stay;
        };
        *waited += 1;
        let text = match &cx.frame.ui.paste {
            Some(text) => text.as_str(),
            None if *waited > PATIENCE => "",
            None => return Go::Stay,
        };
        self.pasting = None;
        match share::decode(text) {
            Ok(level) => Go::Open(Box::new(Import::new(level))),
            Err(error) => {
                cx.ui.toast(ToastKind::Error, words::share_error(&error));
                Go::Stay
            }
        }
    }

    fn cards(&mut self, cx: &mut Context, area: Rect) -> Option<(usize, Do)> {
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        let gap = if compact { 12.0 } else { 18.0 };
        let cell = if compact { 210.0 } else { 270.0 };
        let columns = ((area.w + gap) / (cell + gap)).floor().max(1.0) as usize;
        let width = (area.w - gap * (columns - 1) as f32) / columns as f32;
        let caption_height = if compact { 93.0 } else { 101.0 };
        let height = (width - 12.0) * 9.0 / 16.0 + caption_height;
        let content = area.grid(columns, height, gap).height(self.items.len()) + 12.0;
        let core = &mut *cx.core;
        let items = &self.items;
        let mut chosen = None;
        let mut marks = Vec::new();
        ScrollArea::vertical("my levels", content).show(ui, area, |ui, content| {
            let grid = content.grid(columns, height, gap);
            for (index, item) in items.iter().enumerate() {
                let rect = grid.cell(index).translate(vec2(0.0, 4.0));
                if !rect.intersects(ui.paint.clip()) {
                    continue;
                }
                let id = own_id(&item.name);
                let picture = if item.problem.as_ref().is_some_and(LevelProblem::is_damage) {
                    // It may have any number of parts.
                    Preview::Missing
                } else {
                    let ready = core.pictures.get(&id, || {
                        // What the player adds is not given away.
                        (item.level.room.clone(), item.level.machine.clone())
                    });
                    ready.into()
                };
                let (response, image, mut caption) =
                    picture_tile(ui, ("own level", index), rect, picture, false, true);
                if response.clicked {
                    chosen = Some((
                        index,
                        match item.problem {
                            None => Do::Play,
                            Some(_) => Do::Edit,
                        },
                    ));
                }
                if core.progress.of(&id).solved {
                    let badge = image.place(pf_ui::Anchor::TopRight, Vec2::splat(34.0));
                    let fill = ui.theme.success;
                    ui.paint.circle(badge.center(), 12.5, fill);
                    ui.paint.icon(Icon::Check, badge, 16.0, Color::WHITE);
                }
                if let Some(problem) = &item.problem {
                    let style = TextStyle::new(12.0).bold().color(ui.theme.accent_light);
                    let text = t(if problem.is_damage() {
                        "my_levels.damaged"
                    } else {
                        "my_levels.unfinished"
                    });
                    let width = ui.measure(text, &style, f32::MAX).x + 16.0;
                    let badge = image
                        .inset(6.0)
                        .place(pf_ui::Anchor::TopLeft, vec2(width, 22.0));
                    ui.paint.rect(badge, 7.0, Color::BLACK.alpha(0.7));
                    ui.label(badge, text, style.centered());
                }
                let mut buttons = caption
                    .cut_bottom(if compact { 46.0 } else { 48.0 })
                    .inset_xy(0.0, 1.0)
                    .row(6.0);
                let size = buttons.rest().h;
                caption.cut_bottom(5.0);
                let mut title = caption.inset_xy(4.0, 0.0);
                let style = TextStyle::new(15.0).bold();
                if !item.level.author.trim().is_empty() {
                    let by = title.cut_bottom(title.h * 0.42);
                    let dim = TextStyle::new(11.5).color(ui.theme.text_dim);
                    let author = short(&item.level.author);
                    ui.label(by, &tf("import.author", &[("author", &author)]), dim);
                }
                ui.label(title, &title_of(&item.level), style);
                ui.scope(index, |ui| {
                    let wide = buttons.rest().w - 2.0 * (size + 6.0);
                    let place = buttons.next(wide);
                    marks.push((format!("play:{}", index + 1), place));
                    let play = Button::secondary(t("my_levels.play")).icon(Icon::Play);
                    if play.show(ui, place).clicked {
                        chosen = Some((index, Do::Play));
                    }
                    for (action, icon, tip, name) in [
                        (Do::Edit, Icon::Edit, "my_levels.edit", "edit"),
                        (Do::More, Icon::More, "my_levels.more", "more"),
                    ] {
                        let place = buttons.next(size);
                        marks.push((format!("{name}:{}", index + 1), place));
                        if IconButton::new(icon, t(tip)).show(ui, place).clicked {
                            chosen = Some((index, action));
                        }
                    }
                });
            }
        });
        for (name, rect) in marks {
            core.mark(name, rect);
        }
        chosen
    }

    fn act(&mut self, cx: &mut Context, index: usize, action: Do) -> Go {
        let Some(item) = self.items.get(index) else {
            return Go::Stay;
        };
        if action == Do::More {
            self.dialog = Some(Dialog::More(index));
            return Go::Stay;
        }
        if !is_usable(cx, &item.level) {
            return Go::Stay;
        }
        if action == Do::Edit {
            let (name, level) = (item.name.clone(), item.level.clone());
            let editor = Editor::new(cx.core, Some(name), Some(level), true);
            return Go::Open(Box::new(editor));
        }
        if let Some(problem) = &item.problem {
            let why = words::problem(problem);
            let text = tf("import.unfinished", &[("why", &why)]);
            cx.ui.toast(ToastKind::Warning, text);
            return Go::Stay;
        }
        let source = Source::Own(item.name.clone(), Box::new(item.level.clone()));
        match Workshop::new(cx.core, source) {
            Some(play) => Go::Open(Box::new(play)),
            None => Go::Stay,
        }
    }

    fn dialogs(&mut self, cx: &mut Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        self.dialog = match dialog {
            Dialog::More(index) => self.more(cx, index),
            Dialog::Rename(index, mut title) => {
                match name_dialog(cx, t("my_levels.rename"), &mut title) {
                    None => Some(Dialog::Rename(index, title)),
                    Some(accepted) => {
                        cx.ui.clear_focus();
                        if accepted {
                            self.rename(cx, index, &title);
                        }
                        None
                    }
                }
            }
            Dialog::Delete(index) => self.delete(cx, index),
        };
    }

    fn more(&mut self, cx: &mut Context, index: usize) -> Option<Dialog> {
        let item = self.items.get(index)?;
        let entries = [
            ("rename", Icon::Edit, "my_levels.rename"),
            ("duplicate", Icon::Duplicate, "my_levels.duplicate"),
            ("share", Icon::Share, "editor.share"),
            ("delete", Icon::Trash, "my_levels.delete"),
        ];
        let line = 50.0;
        let size = dialog_size(cx.ui, vec2(400.0, 4.0 * (line + 8.0) + 100.0));
        let mut chosen = None;
        let mut marks = Vec::new();
        let answer =
            Modal::new("more", size)
                .title(&title_of(&item.level))
                .show(cx.ui, |ui, area| {
                    for (rect, (name, icon, key)) in area.rows(4, 8.0).zip(entries) {
                        let rect = rect.center_fit(vec2(rect.w, line.min(rect.h)));
                        let button = if name == "delete" {
                            Button::danger(t(key))
                        } else {
                            Button::secondary(t(key))
                        };
                        marks.push((name, rect));
                        if button.icon(icon).show(ui, rect).clicked {
                            chosen = Some(name);
                        }
                    }
                });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        match chosen {
            None if answer.dismissed || cx.back_pressed() => None,
            None => Some(Dialog::More(index)),
            Some("rename") => {
                cx.ui.clear_focus();
                Some(Dialog::Rename(index, title_of(&item.level)))
            }
            Some("duplicate") => {
                let mut level = item.level.clone();
                let title = tf("my_levels.copy_of", &[("title", &title_of(&level))]);
                level.rename(super::editor::cut_title(&title));
                let name = cx.core.store.new_level_name(&level.title);
                let done = cx.core.store.save_level(&name, &level);
                report(cx, done);
                self.items = read(cx.core);
                None
            }
            Some("share") => {
                share_level(cx, &item.level);
                None
            }
            Some(_) => Some(Dialog::Delete(index)),
        }
    }

    fn rename(&mut self, cx: &mut Context, index: usize, title: &str) {
        let Some(item) = self.items.get(index) else {
            return;
        };
        let mut level = item.level.clone();
        let title = super::editor::cut_title(title);
        if title != title_of(&level) {
            level.rename(title);
        }
        let old = own_id(&item.name);
        let done = cx.core.store.rename_level(&item.name, &level);
        if let Ok(name) = &done
            && cx.core.progress.levels.contains_key(&old)
        {
            cx.core.change_progress(|p| {
                if let Some(best) = p.levels.remove(&old) {
                    p.levels.insert(own_id(name), best);
                }
            });
        }
        report(cx, done.map(drop));
        self.items = read(cx.core);
    }

    fn delete(&mut self, cx: &mut Context, index: usize) -> Option<Dialog> {
        let item = self.items.get(index)?;
        let title = short(&title_of(&item.level));
        let text = tf("my_levels.delete_text", &[("title", &title)]);
        let size = dialog_size(cx.ui, vec2(440.0, 220.0));
        let mut confirm = Rect::default();
        let answer = Modal::new("delete", size)
            .title(t("my_levels.delete_title"))
            .show(cx.ui, |ui, mut area| {
                let mut row = area.cut_bottom(46.0).columns(2, 12.0);
                ui.label(area, &text, TextStyle::new(16.0).wrap().centered());
                let mut answer = None;
                if let Some(rect) = row.next()
                    && Button::secondary(t("common.cancel")).show(ui, rect).clicked
                {
                    answer = Some(false);
                }
                if let Some(rect) = row.next() {
                    confirm = rect;
                    if Button::danger(t("my_levels.delete")).show(ui, rect).clicked {
                        answer = Some(true);
                    }
                }
                answer
            });
        cx.core.mark("confirm", confirm);
        match answer.inner {
            Some(true) => {
                let item = self.items.remove(index);
                let id = own_id(&item.name);
                cx.core.store.delete_level(&item.name);
                cx.core.pictures.forget(&id);
                if cx.core.progress.levels.contains_key(&id) {
                    cx.core.change_progress(|p| {
                        p.levels.remove(&id);
                    });
                }
                None
            }
            Some(false) => None,
            None if answer.dismissed || cx.back_pressed() => None,
            None => Some(Dialog::Delete(index)),
        }
    }
}

/// The title in the language of the player, no longer than a title may be.
pub fn title_of(level: &Level) -> String {
    super::editor::cut_title(&level.text(i18n::current().code()).title)
}

fn read(core: &Core) -> Vec<Item> {
    let levels = core.store.own_levels().into_iter();
    levels
        .map(|(name, level)| Item {
            name,
            // Damage matters more than what is merely missing.
            problem: {
                let mut problems = level.validate();
                problems.sort_by_key(|p| !p.is_damage());
                problems.into_iter().next()
            },
            level,
        })
        .collect()
}

fn report(cx: &mut Context, done: std::io::Result<()>) {
    match done {
        Ok(()) => cx.ui.toast(ToastKind::Success, t("editor.saved")),
        Err(error) => {
            log::error!("the level was not saved: {error}");
            let text = tf("editor.not_saved", &[("error", &error.to_string())]);
            cx.ui.toast(ToastKind::Error, text);
        }
    }
}

/// Shows the files of the levels in the file manager of the system.
fn open_folder(cx: &mut Context) {
    let Some(folder) = cx.core.store.levels_folder() else {
        return;
    };
    let opened = std::fs::create_dir_all(&folder)
        .map_err(|e| e.to_string())
        .and_then(|()| sdl3::url::open_url(&file_url(&folder)).map_err(|e| e.to_string()));
    if let Err(error) = opened {
        log::warn!("{}: {error}", folder.display());
        let place = folder.display().to_string();
        cx.ui.toast(
            ToastKind::Info,
            tf("my_levels.folder_at", &[("folder", &place)]),
        );
    }
}

fn file_url(path: &std::path::Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let mut url = String::from("file://");
    if !path.starts_with('/') {
        // A drive letter comes first on Windows.
        url.push('/');
    }
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }
    url
}

impl Screen for MyLevels {
    fn show(&mut self, cx: &mut Context) -> Go {
        scrim(cx.ui, 0.80);
        let asking = self.dialog.is_some();
        let (back, mut area) = header(cx, t("my_levels.title"));
        let compact = cx.ui.is_compact();
        let bar = area.cut_top(if compact { 44.0 } else { 48.0 });
        let mut go = self.toolbar(cx, bar);
        area.cut_top(if compact { 12.0 } else { 18.0 });
        if self.items.is_empty() {
            let place = area.center_fit(vec2(area.w.min(400.0), area.h));
            placeholder(cx.ui, place, Icon::Wrench, t("my_levels.empty"));
        } else if let Some((index, action)) = self.cards(cx, area) {
            go = self.act(cx, index, action);
        }
        if asking {
            self.dialogs(cx);
            return Go::Stay;
        }
        if matches!(go, Go::Stay) {
            go = self.paste(cx);
        }
        if back { Go::Back } else { go }
    }

    fn resume(&mut self, core: &mut Core) {
        self.items = read(core);
        self.dialog = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn folders_become_addresses() {
        assert_eq!(
            file_url(Path::new("/home/a b/ñ")),
            "file:///home/a%20b/%C3%B1"
        );
        assert_eq!(file_url(Path::new(r"C:\Users\Me")), "file:///C:/Users/Me");
    }
}
