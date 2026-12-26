//! Title, objective and hint of a level, also in other languages.

use super::draft::Draft;
use crate::game::Context;
use crate::i18n::{self, Lang, t, tf};
use crate::screens::dialog_size;
use crate::words;
use glam::vec2;
use pf_core::LevelText;
use pf_core::level::TextField as Field;
use pf_ui::{Button, Icon, Modal, Rect, ScrollArea, Tabs, TextArea, TextField, TextStyle};

/// The form. Returns whether it was closed.
pub fn dialog(cx: &mut Context, draft: &mut Draft, tab: &mut usize) -> bool {
    let compact = cx.ui.is_compact();
    let title = if compact { "" } else { t("texts.title") };
    let size = dialog_size(cx.ui, vec2(760.0, 600.0));
    let mut marks = Vec::new();
    let mut done = false;
    let answer = Modal::new("texts", size)
        .title(title)
        .show(cx.ui, |ui, mut area| {
            let mut bar = area.cut_top(40.0);
            if compact {
                bar.cut_right(46.0);
            }
            let mut names = vec![t("texts.main")];
            names.extend(Lang::ALL.map(Lang::native_name));
            Tabs::new("languages", tab, &names).show(ui, bar);
            for (index, rect) in bar.columns(names.len(), 0.0).enumerate() {
                marks.push((format!("texts:{index}"), rect));
            }
            area.cut_top(if compact { 8.0 } else { 12.0 });
            if !compact {
                let button = area.cut_bottom(46.0);
                area.cut_bottom(12.0);
                let button = button.place(pf_ui::Anchor::Right, vec2(170.0, button.h));
                done = Button::primary(t("common.done")).show(ui, button).clicked;
                marks.push(("done".into(), button));
            }

            let language = tab.checked_sub(1).and_then(|i| Lang::ALL.get(i).copied());
            let level = &draft.level;
            let before = match language {
                None => LevelText {
                    title: level.title.clone(),
                    objective: level.objective.clone(),
                    hint: level.hint.clone(),
                },
                Some(lang) => {
                    let text = level.translations.get(lang.code());
                    text.cloned().unwrap_or_default()
                }
            };
            let mut text = before.clone();
            let mut author = level.author.clone();
            let (line, gap, label) = (44.0, 10.0, 22.0);
            let (tall, low) = (92.0, 70.0);
            let first = if language.is_some() { 40.0 } else { 0.0 };
            let author_height = if language.is_none() {
                label + line + gap
            } else {
                0.0
            };
            let content = first
                + (label + line + gap)
                + (line + 4.0 + tall + gap)
                + (label + low + gap)
                + author_height;
            let mut focused = None;
            let key = ("texts", *tab);
            ScrollArea::vertical(key, content).show(ui, area, |ui, mut column| {
                let top = column.y;
                column.cut_right(10.0);
                let name = TextStyle::new(14.0).bold();
                if let Some(lang) = language {
                    let note = tf("texts.note", &[("language", lang.native_name())]);
                    let style = TextStyle::new(13.0).color(ui.theme.text_dim).wrap();
                    ui.label(column.cut_top(first), &note, style);
                }
                ui.label(column.cut_top(label), t("texts.name"), name);
                let rect = column.cut_top(line);
                column.cut_top(gap);
                marks.push(("text:title".into(), rect));
                let field = TextField::new(("title", *tab), &mut text.title)
                    .placeholder(t("editor.title"))
                    .max_chars(Field::Title.max_chars());
                if field.show(ui, rect).focused {
                    focused = Some(rect.y - label - top);
                }

                let mut row = column.cut_top(line);
                column.cut_top(4.0);
                let button = Button::secondary(t("texts.generate"))
                    .icon(Icon::Target)
                    .enabled(!level.goals.is_empty())
                    .text_size(14.0);
                let width = button.width(ui, line);
                let place = row.cut_right(width);
                marks.push(("generate".into(), place));
                if button.show(ui, place).clicked {
                    let lang = language.unwrap_or(i18n::current());
                    text.objective = words::objective(lang, &level.goals, &level.machine);
                }
                ui.label(row, t("texts.objective"), name);
                let rect = column.cut_top(tall);
                column.cut_top(gap);
                marks.push(("text:objective".into(), rect));
                let field = TextArea::new(("objective", *tab), &mut text.objective)
                    .placeholder(t("texts.objective_example"))
                    .max_chars(Field::Objective.max_chars());
                if field.show(ui, rect).focused {
                    focused = Some(rect.y - label - top);
                }

                ui.label(column.cut_top(label), t("texts.hint"), name);
                let rect = column.cut_top(low);
                column.cut_top(gap);
                marks.push(("text:hint".into(), rect));
                let field = TextArea::new(("hint", *tab), &mut text.hint)
                    .placeholder(t("texts.hint_example"))
                    .max_chars(Field::Hint.max_chars());
                if field.show(ui, rect).focused {
                    focused = Some(rect.y - label - top);
                }

                if language.is_none() {
                    ui.label(column.cut_top(label), t("texts.author"), name);
                    let rect: Rect = column.cut_top(line);
                    marks.push(("text:author".into(), rect));
                    let field = TextField::new("author", &mut author)
                        .placeholder(t("texts.author_example"))
                        .max_chars(Field::Author.max_chars());
                    if field.show(ui, rect).focused {
                        focused = Some(rect.y - label - top);
                    }
                }
            });
            if let Some(offset) = focused.filter(|_| ui.is_touch()) {
                // The keyboard covers the lower half of the screen.
                ui.scroll_to(key, offset);
            }
            let level = &mut draft.level;
            level.author = author;
            if text == before {
                return;
            }
            match language {
                None => {
                    level.title = text.title;
                    level.objective = text.objective;
                    level.hint = text.hint;
                }
                Some(lang) if text == LevelText::default() => {
                    level.translations.remove(lang.code());
                }
                Some(lang) => {
                    level.translations.insert(lang.code().into(), text);
                }
            }
        });
    for (name, rect) in marks {
        cx.core.mark(name, rect);
    }
    answer.dismissed || done || cx.back_pressed()
}
