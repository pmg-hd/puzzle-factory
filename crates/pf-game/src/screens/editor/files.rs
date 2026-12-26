//! The menu of the editor: saving, sharing, and what to do about changes that
//! are not saved.

use super::{Editor, check, settings, texts};
use crate::game::{Context, Core, Go};
use crate::i18n::{t, tf};
use crate::save::own_id;
use crate::screens::dialog_size;
use crate::screens::my_levels::{MyLevels, title_of};
use crate::screens::tips::short;
use crate::screens::workshop::{Source, Workshop};
use crate::share;
use glam::vec2;
use pf_core::level::TextField as Field;
use pf_ui::{Button, Icon, Modal, Rect, TextField, TextStyle, ToastKind};

/// What was asked for before the question about unsaved changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    Leave,
    New,
    /// Shows the list of levels.
    Open,
}

pub enum Dialog {
    Menu,
    /// Asks for a name. `copy` keeps the file there is and makes another one.
    Name {
        title: String,
        copy: bool,
        after: Option<After>,
    },
    Unsaved(After),
    Texts {
        tab: usize,
    },
    Check,
}

impl Editor {
    fn write(&mut self, core: &mut Core, title: Option<&str>, copy: bool) -> std::io::Result<()> {
        if let Some(title) = title {
            let title = super::draft::cut(title, Field::Title);
            let before = title_of(&self.draft.level);
            if title != before {
                self.draft.level.rename(title.clone());
                // This is no change of its own that could be undone, so the
                // steps before it must not bring the old name back.
                self.settled.level.rename(title.clone());
                for step in self.history.steps_mut() {
                    if title_of(&step.level) == before {
                        step.level.rename(title.clone());
                    }
                }
            }
        }
        let level = self.draft.finished();
        let name = match &self.file {
            Some(name) if !copy => name.clone(),
            _ => core.store.new_level_name(&level.title),
        };
        core.store.save_level(&name, &level)?;
        core.store.forget_unsaved();
        core.pictures.forget(&own_id(&name));
        // Stars were earned with another level.
        let id = own_id(&name);
        if core.progress.levels.contains_key(&id) {
            core.change_progress(|p| {
                p.levels.remove(&id);
            });
        }
        if !level.author.trim().is_empty() {
            core.settings.author.clone_from(&level.author);
        }
        self.file = Some(name);
        self.saved = Some(self.draft.clone());
        self.kept_draft = None;
        Ok(())
    }

    fn write_and(
        &mut self,
        cx: &mut Context,
        title: Option<&str>,
        copy: bool,
        after: Option<After>,
    ) -> Go {
        match self.write(cx.core, title, copy) {
            Ok(()) => {
                cx.ui.toast(ToastKind::Success, t("editor.saved"));
                after.map_or(Go::Stay, |after| self.go(cx.core, after))
            }
            Err(error) => {
                log::error!("the level was not saved: {error}");
                let text = tf("editor.not_saved", &[("error", &error.to_string())]);
                cx.ui.toast(ToastKind::Error, text);
                Go::Stay
            }
        }
    }

    /// Saves, after asking for a name the first time.
    pub(super) fn save_or_ask(&mut self, cx: &mut Context, after: Option<After>) -> Go {
        // A title that was chosen in the form of the texts is good enough.
        let title = self.draft.level.title.trim();
        let named = !title.is_empty() && title != t("editor.untitled");
        if self.file.is_some() || named {
            return self.write_and(cx, None, false, after);
        }
        self.ask_name(cx, false, after);
        Go::Stay
    }

    fn ask_name(&mut self, cx: &mut Context, copy: bool, after: Option<After>) {
        let title = title_of(&self.draft.level);
        let title = if copy {
            tf("my_levels.copy_of", &[("title", &title)])
        } else {
            title
        };
        self.dialog = Some(Dialog::Name { title, copy, after });
        // The field gets the focus once the dialog is there.
        cx.ui.clear_focus();
    }

    /// Does something that ends the work on this level, unless there are
    /// changes to save.
    pub(super) fn leave(&mut self, cx: &mut Context, after: After) -> Go {
        if self.is_changed() {
            self.dialog = Some(Dialog::Unsaved(after));
            return Go::Stay;
        }
        self.go(cx.core, after)
    }

    fn go(&mut self, core: &mut Core, after: After) -> Go {
        // Whatever is not saved by now is not wanted.
        self.saved = Some(self.draft.clone());
        core.store.forget_unsaved();
        core.sound.hush();
        match after {
            After::Leave => Go::Back,
            After::Open if self.from_list => Go::Back,
            After::Open => Go::Replace(Box::new(MyLevels::new(core))),
            After::New => Go::Replace(Box::new(Editor::new(core, None, None, self.from_list))),
        }
    }

    pub(super) fn show_dialog(&mut self, cx: &mut Context) -> Go {
        let Some(mut dialog) = self.dialog.take() else {
            return Go::Stay;
        };
        let (stay, go) = match &mut dialog {
            Dialog::Menu => self.menu(cx),
            Dialog::Name { title, copy, after } => {
                match name_dialog(
                    cx,
                    t(if *copy {
                        "editor.save_as"
                    } else {
                        "editor.name"
                    }),
                    title,
                ) {
                    None => (true, Go::Stay),
                    Some(false) => (false, Go::Stay),
                    Some(true) => {
                        let (title, copy, after) = (title.clone(), *copy, *after);
                        (false, self.write_and(cx, Some(&title), copy, after))
                    }
                }
            }
            Dialog::Unsaved(after) => self.unsaved(cx, *after),
            Dialog::Texts { tab } => (!texts::dialog(cx, &mut self.draft, tab), Go::Stay),
            Dialog::Check => {
                let check: &mut check::Check = &mut self.check;
                (!check.dialog(cx, &self.draft, &self.problems), Go::Stay)
            }
        };
        // An answer may have led to the next question.
        if stay && self.dialog.is_none() {
            self.dialog = Some(dialog);
        } else {
            cx.ui.clear_focus();
        }
        go
    }

    fn menu(&mut self, cx: &mut Context) -> (bool, Go) {
        let compact = cx.ui.is_compact();
        let entries = [
            ("menu:save", Icon::Save, "editor.save"),
            ("menu:save-as", Icon::Copy, "editor.save_as"),
            ("menu:new", Icon::Plus, "my_levels.new"),
            ("menu:open", Icon::OpenFolder, "editor.open"),
            ("menu:try", Icon::Play, "editor.try"),
            ("menu:share", Icon::Share, "editor.share"),
            ("menu:texts", Icon::Text, "room.texts"),
            ("menu:settings", Icon::Settings, "title.settings"),
        ];
        let line = if compact { 48.0 } else { 54.0 };
        let height = 4.0 * (line + 10.0) + if compact { 80.0 } else { 110.0 };
        let size = dialog_size(cx.ui, vec2(560.0, height));
        let mut chosen = None;
        let mut marks = Vec::new();
        let answer = Modal::new("menu", size)
            .title(t("editor.menu"))
            .show(cx.ui, |ui, area| {
                let grid = area.grid(2, line, 10.0);
                for (index, (name, icon, key)) in entries.iter().enumerate() {
                    let rect = grid.cell(index);
                    marks.push((*name, rect));
                    let button = Button::secondary(t(key)).icon(*icon);
                    if button.show(ui, rect).clicked {
                        chosen = Some(*name);
                    }
                }
            });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        let go = match chosen {
            None => return (!(answer.dismissed || cx.back_pressed()), Go::Stay),
            Some("menu:save") => self.save_or_ask(cx, None),
            Some("menu:save-as") => {
                self.ask_name(cx, true, None);
                Go::Stay
            }
            Some("menu:new") => self.leave(cx, After::New),
            Some("menu:open") => self.leave(cx, After::Open),
            Some("menu:try") => self.try_out(cx),
            Some("menu:share") => {
                share_level(cx, &self.draft.finished());
                Go::Stay
            }
            Some("menu:texts") => {
                self.dialog = Some(Dialog::Texts { tab: 0 });
                Go::Stay
            }
            Some(_) => Go::Open(Box::new(settings::SettingsScreen::new())),
        };
        (false, go)
    }

    /// Plays the level the way others will.
    fn try_out(&mut self, cx: &mut Context) -> Go {
        if !self.problems.is_empty() {
            cx.ui.toast(ToastKind::Warning, t("editor.not_ready"));
            self.dialog = Some(Dialog::Check);
            return Go::Stay;
        }
        let level = Box::new(self.draft.finished());
        match Workshop::new(cx.core, Source::Own(String::new(), level)) {
            Some(play) => Go::Open(Box::new(play)),
            None => Go::Stay,
        }
    }

    fn unsaved(&mut self, cx: &mut Context, after: After) -> (bool, Go) {
        let compact = cx.ui.is_compact();
        let size = dialog_size(cx.ui, vec2(520.0, if compact { 210.0 } else { 240.0 }));
        let text = tf(
            "editor.unsaved_text",
            &[("title", &short(&title_of(&self.draft.level)))],
        );
        let mut marks = Vec::new();
        let answer =
            Modal::new("unsaved", size)
                .title(t("editor.unsaved"))
                .show(cx.ui, |ui, mut area| {
                    let row = area.cut_bottom(48.0);
                    area.cut_bottom(8.0);
                    let style = TextStyle::new(if compact { 15.0 } else { 16.0 });
                    ui.label(area, &text, style.wrap().centered());
                    let mut answer = None;
                    let cells = row.columns(3, 10.0);
                    let buttons = [
                        (0, "cancel", Button::secondary(t("common.cancel"))),
                        (1, "discard", Button::danger(t("editor.discard"))),
                        (2, "confirm", Button::primary(t("editor.save"))),
                    ];
                    for (rect, (index, name, button)) in cells.zip(buttons) {
                        marks.push((name, rect));
                        if button.show(ui, rect).clicked {
                            answer = Some(index);
                        }
                    }
                    answer
                });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        match answer.inner {
            Some(1) => (false, self.go(cx.core, after)),
            Some(2) => (false, self.save_or_ask(cx, Some(after))),
            Some(_) => (false, Go::Stay),
            None => (!(answer.dismissed || cx.back_pressed()), Go::Stay),
        }
    }
}

/// Puts a level into the clipboard as text.
pub fn share_level(cx: &mut Context, level: &pf_core::Level) {
    cx.ui.copy(share::encode(level));
    cx.ui.toast(ToastKind::Success, t("share.copied"));
}

/// Asks for the title of a level. `Some(true)` accepts it.
pub fn name_dialog(cx: &mut Context, heading: &str, title: &mut String) -> Option<bool> {
    let compact = cx.ui.is_compact();
    let size = dialog_size(cx.ui, vec2(480.0, if compact { 200.0 } else { 230.0 }));
    let mut marks: Vec<(&str, Rect)> = Vec::new();
    let answer = Modal::new("name", size)
        .title(heading)
        .show(cx.ui, |ui, mut area| {
            let row = area.cut_bottom(48.0);
            area.cut_bottom(8.0);
            let field = area.center_fit(vec2(area.w, 46.0));
            marks.push(("name", field));
            let response = TextField::new("title", title)
                .placeholder(t("editor.title"))
                .max_chars(Field::Title.max_chars())
                .clearable()
                .show(ui, field);
            let id = ui.id("name shown");
            if ui.animate_from(id, 0, 0.0, 1.0, 60.0) < 0.9 {
                ui.focus_field("title");
            }
            let ready = !title.trim().is_empty();
            let mut answer = (response.submitted && ready).then_some(true);
            let mut cells = row.columns(2, 12.0);
            if let Some(rect) = cells.next()
                && Button::secondary(t("common.cancel")).show(ui, rect).clicked
            {
                answer = Some(false);
            }
            if let Some(rect) = cells.next() {
                marks.push(("confirm", rect));
                let save = Button::primary(t("editor.save")).enabled(ready);
                if save.show(ui, rect).clicked {
                    answer = Some(true);
                }
            }
            answer
        });
    for (name, rect) in marks {
        cx.core.mark(name, rect);
    }
    if answer.inner.is_none() && (answer.dismissed || cx.back_pressed()) {
        return Some(false);
    }
    answer.inner
}
