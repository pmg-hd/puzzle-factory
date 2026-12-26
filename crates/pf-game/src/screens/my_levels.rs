//! Levels that the player made.

use super::editor::Editor;
use super::levels::picture_tile;
use super::workshop::{Source, Workshop};
use super::{dialog_size, header, scrim};
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{t, tf};
use glam::vec2;
use pf_core::Level;
use pf_ui::{Button, ButtonKind, Icon, IconButton, Modal, ScrollArea, TextStyle};

pub struct MyLevels {
    levels: Vec<(String, Level)>,
    /// Position of the level that is about to be deleted.
    doomed: Option<usize>,
}

impl MyLevels {
    pub fn new(core: &Core) -> Self {
        Self {
            levels: core.store.own_levels(),
            doomed: None,
        }
    }
}

impl Screen for MyLevels {
    fn show(&mut self, cx: &mut Context) -> Go {
        scrim(cx.ui, 0.80);
        let (back, mut area) = header(cx, t("my_levels.title"));
        let compact = cx.ui.is_compact();
        let ui = &mut *cx.ui;
        let mut go = Go::Stay;

        let gap = if compact { 12.0 } else { 18.0 };
        let new = Button::primary(t("my_levels.new")).icon(Icon::Plus);
        let bar = area.cut_top(if compact { 42.0 } else { 48.0 });
        let width = new.width(ui, bar.h);
        let rect = bar.place(pf_ui::Anchor::Left, vec2(width, bar.h));
        cx.core.mark("new", rect);
        if new.show(ui, rect).clicked {
            go = Go::Open(Box::new(Editor::new(cx.core, None, None)));
        }
        area.cut_top(gap);

        if self.levels.is_empty() {
            let style = TextStyle::new(17.0).color(ui.theme.text_dim).centered();
            let middle = area.center_fit(vec2(460.0f32.min(area.w), 120.0));
            let mut middle = middle;
            let icon = middle.cut_top(56.0);
            let faint = ui.theme.text_faint;
            ui.paint.icon(Icon::Wrench, icon, 44.0, faint);
            ui.label(middle, t("my_levels.empty"), style.wrap());
        }

        let cell = if compact { 210.0 } else { 270.0 };
        let columns = ((area.w + gap) / (cell + gap)).floor().max(1.0) as usize;
        let width = (area.w - gap * (columns - 1) as f32) / columns as f32;
        let caption_height = if compact { 84.0 } else { 94.0 };
        let height = (width - 12.0) * 9.0 / 16.0 + caption_height;
        let content = area.grid(columns, height, gap).height(self.levels.len()) + 12.0;
        let core = &mut *cx.core;
        let (levels, doomed) = (&self.levels, &mut self.doomed);
        let mut play = None;
        let mut edit = None;
        ScrollArea::vertical("my levels", content).show(ui, area, |ui, content| {
            let grid = content.grid(columns, height, gap);
            for (index, (name, level)) in levels.iter().enumerate() {
                let rect = grid.cell(index).translate(vec2(0.0, 4.0));
                if !rect.intersects(ui.paint.clip()) {
                    continue;
                }
                let picture = core.pictures.get(&format!("own/{name}"), || {
                    (level.room.clone(), level.machine.clone())
                });
                let (clicked, _, mut caption) =
                    picture_tile(ui, ("own level", index), rect, picture, true);
                if clicked {
                    play = Some(index);
                }
                let mut buttons = caption
                    .cut_bottom(if compact { 40.0 } else { 44.0 })
                    .inset_xy(0.0, 2.0)
                    .row(6.0);
                let size = buttons.rest().h;
                let title = TextStyle::new(15.0).bold();
                ui.label(caption.inset_xy(4.0, 0.0), &level.title, title);
                ui.scope(index, |ui| {
                    let label = t("my_levels.play");
                    let wide = buttons.rest().w - 2.0 * (size + 6.0);
                    let button = Button::secondary(label).icon(Icon::Play);
                    if button.show(ui, buttons.next(wide)).clicked {
                        play = Some(index);
                    }
                    let button = IconButton::new(Icon::Edit, t("my_levels.edit"));
                    if button.show(ui, buttons.next(size)).clicked {
                        edit = Some(index);
                    }
                    let button = IconButton::new(Icon::Trash, t("my_levels.delete"));
                    let button = button.kind(ButtonKind::Danger);
                    if button.show(ui, buttons.next(size)).clicked {
                        *doomed = Some(index);
                    }
                });
            }
        });
        if let Some((name, level)) = play.and_then(|i| self.levels.get(i)) {
            let source = Source::Own(name.clone(), Box::new(level.clone()));
            if let Some(play) = Workshop::new(cx.core, source) {
                go = Go::Open(Box::new(play));
            }
        }
        if let Some((name, level)) = edit.and_then(|i| self.levels.get(i)) {
            let editor = Editor::new(cx.core, Some(name.clone()), Some(level.clone()));
            go = Go::Open(Box::new(editor));
        }

        if let Some(index) = self.doomed {
            let title = self.levels.get(index).map_or("", |l| l.1.title.as_str());
            let text = tf("my_levels.delete_text", &[("title", title)]);
            let size = dialog_size(cx.ui, vec2(420.0, 210.0));
            let answer = Modal::new("delete", size)
                .title(t("my_levels.delete_title"))
                .dismissable(true)
                .show(cx.ui, |ui, mut area| {
                    let mut row = area.cut_bottom(46.0).columns(2, 12.0);
                    ui.label(area, &text, TextStyle::new(16.0).wrap().centered());
                    let mut answer = None;
                    if let Some(rect) = row.next()
                        && Button::secondary(t("common.cancel")).show(ui, rect).clicked
                    {
                        answer = Some(false);
                    }
                    if let Some(rect) = row.next()
                        && Button::danger(t("my_levels.delete")).show(ui, rect).clicked
                    {
                        answer = Some(true);
                    }
                    answer
                });
            if answer.inner == Some(true) && index < self.levels.len() {
                let (name, _) = self.levels.remove(index);
                cx.core.store.delete_level(&name);
                cx.core.pictures.forget(&format!("own/{name}"));
            }
            if answer.inner.is_some() || answer.dismissed || cx.back_pressed() {
                self.doomed = None;
            }
            return Go::Stay;
        }
        if back { Go::Back } else { go }
    }

    fn resume(&mut self, core: &mut Core) {
        self.levels = core.store.own_levels();
    }
}
