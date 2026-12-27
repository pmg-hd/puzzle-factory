//! Segmented tabs with a sliding highlight.

use crate::font::TextStyle;
use crate::geom::{Axis, Rect};
use crate::icons::Icon;
use crate::ui::{Response, Sense, SoundCue, Ui};
use glam::vec2;
use pf_scene::Color;

/// A short remark below the name of a tab, such as how much of it is done.
#[derive(Clone, Copy, Debug)]
pub struct TabNote<'a> {
    pub icon: Icon,
    pub text: &'a str,
    /// Whether it wants to be noticed.
    pub bright: bool,
}

/// A row or column of mutually exclusive choices.
#[must_use]
pub struct Tabs<'a> {
    id: &'a str,
    selected: &'a mut usize,
    names: &'a [&'a str],
    icons: &'a [Icon],
    notes: &'a [TabNote<'a>],
    axis: Axis,
    icons_only: bool,
}

impl<'a> Tabs<'a> {
    pub fn new(id: &'a str, selected: &'a mut usize, names: &'a [&'a str]) -> Self {
        Self {
            id,
            selected,
            names,
            icons: &[],
            notes: &[],
            axis: Axis::Horizontal,
            icons_only: false,
        }
    }

    /// One icon per tab.
    pub fn icons(mut self, icons: &'a [Icon]) -> Self {
        self.icons = icons;
        self
    }

    /// One remark per tab, in a second line.
    pub fn notes(mut self, notes: &'a [TabNote<'a>]) -> Self {
        self.notes = notes;
        self
    }

    /// Shows the names only as tooltips, to save space.
    pub fn icons_only(mut self) -> Self {
        self.icons_only = true;
        self
    }

    /// Stacks the tabs from top to bottom.
    pub fn vertical(mut self) -> Self {
        self.axis = Axis::Vertical;
        self
    }

    /// Reports `changed` when another tab was selected.
    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = ui.claim(("tabs", self.id));
        let mut response = ui.interact(id, rect, Sense::Block);
        let count = self.names.len();
        if count == 0 {
            return response;
        }
        let radius = ui.theme.radius_control;
        ui.well(rect, radius);
        let inner = rect.inset(3.0);
        let cells: Vec<Rect> = match self.axis {
            Axis::Horizontal => inner.columns(count, 2.0).collect(),
            Axis::Vertical => inner.rows(count, 2.0).collect(),
        };
        *self.selected = (*self.selected).min(count - 1);
        let mut touches = Vec::with_capacity(count);
        for (i, &cell) in cells.iter().enumerate() {
            let tab = ui.interact(id.with(i), cell, Sense::Click);
            if tab.clicked && *self.selected != i {
                *self.selected = i;
                response.changed = true;
                ui.cue(SoundCue::Tab);
            }
            touches.push(tab);
        }

        // The highlight slides to the chosen tab.
        let target = *self.selected as f32;
        let slot = ui.animate(id, 0, target, 24.0);
        let first = cells[0];
        let pitch = if count > 1 {
            cells[1].min() - first.min()
        } else {
            glam::Vec2::ZERO
        };
        // Its front hurries ahead, so that it stretches on the way.
        let rear = if ui.is_motion_full() {
            ui.animate(id, 1, target, 13.0)
        } else {
            slot
        };
        let lit = first
            .translate(pitch * slot)
            .union(first.translate(pitch * rear));
        let t = ui.theme.clone();
        let r = radius - 2.0;
        let p = &mut ui.paint;
        p.shadow(
            lit.translate(glam::vec2(0.0, 2.0)),
            r,
            4.0,
            Color::BLACK.alpha(0.4),
        );
        p.gradient(
            lit,
            r,
            t.raised_top.mix(Color::WHITE, 0.05),
            t.raised_bottom,
        );
        p.border(lit, r, 1.0, Color::WHITE.alpha(0.12));
        let bar = match self.axis {
            Axis::Horizontal => {
                let w = (lit.w * 0.42).min(34.0);
                Rect::new(lit.center().x - w * 0.5, lit.bottom() - 3.0, w, 3.0)
            }
            Axis::Vertical => {
                let h = (lit.h * 0.5).min(28.0);
                Rect::new(lit.x, lit.center().y - h * 0.5, 3.0, h)
            }
        };
        p.shadow(bar, 1.5, 5.0, t.accent.alpha(0.4));
        p.gradient(bar, 1.5, t.accent_light, t.accent);

        for (i, (cell, tab)) in cells.into_iter().zip(touches).enumerate() {
            let near = 1.0 - (slot - i as f32).abs().min(1.0);
            let hover = ui.animate(tab.id, 0, f32::from(tab.hovered || tab.held), 16.0);
            ui.paint
                .rect(cell, r, Color::WHITE.alpha(0.05 * hover * (1.0 - near)));
            let ink = t.text_dim.mix(t.text, near.max(hover * 0.7));
            let icon_ink = t
                .text_dim
                .mix(t.text, hover * 0.7)
                .mix(t.accent_light, near);
            let icon = self.icons.get(i).copied();
            let size = (cell.h * 0.38).clamp(13.0, 17.0);
            let style = TextStyle::new(size).bold().color(ink).centered().fit(0.7);
            if let Some(note) = self.notes.get(i) {
                let ink = if note.bright {
                    t.accent
                } else {
                    t.text_faint.mix(t.text_dim, near.max(hover))
                };
                let size = (cell.h * 0.35).clamp(12.0, 16.0);
                let small = (cell.h * 0.28).clamp(10.5, 13.0);
                let (first, second) = (size * 1.3, small * 1.35);
                let mut lines = cell
                    .inset_xy(6.0, 0.0)
                    .center_fit(vec2(cell.w - 12.0, first + second));
                ui.label(
                    lines.cut_top(first),
                    self.names[i],
                    TextStyle { size, ..style },
                );
                let style = TextStyle::new(small).bold().tabular().color(ink);
                let width = ui.measure(note.text, &style, f32::MAX).x;
                let icon = small * 1.15;
                let mut line = lines.center_fit(vec2(icon + 4.0 + width, second));
                ui.paint.icon(note.icon, line.cut_left(icon), icon, ink);
                line.cut_left(4.0);
                line.w += 1.0;
                ui.label(line, note.text, style);
                continue;
            }
            match icon {
                Some(icon) if self.icons_only => {
                    let icon_size = (cell.w.min(cell.h) * 0.55).clamp(16.0, 28.0);
                    ui.paint.icon(icon, cell, icon_size, icon_ink);
                    ui.tooltip(&tab, self.names[i]);
                }
                Some(icon) if self.axis == Axis::Vertical || cell.h > 50.0 => {
                    // Icon above the name.
                    let mut rest = cell.inset_xy(4.0, (cell.h * 0.12).max(3.0));
                    let label = rest.cut_bottom(16.0);
                    ui.paint.icon(icon, rest, rest.h.min(26.0), icon_ink);
                    ui.label(
                        label,
                        self.names[i],
                        TextStyle {
                            size: 12.5,
                            ..style
                        },
                    );
                }
                Some(icon) => {
                    let icon_size = size * 1.3;
                    let width = ui.measure(self.names[i], &style, f32::MAX).x;
                    let total = (icon_size + 7.0 + width).min(cell.w - 12.0);
                    let mut content = Rect {
                        x: cell.center().x - total * 0.5,
                        w: total,
                        ..cell
                    };
                    ui.paint
                        .icon(icon, content.cut_left(icon_size), icon_size, icon_ink);
                    content.cut_left(7.0);
                    content.w += 1.0;
                    ui.label(content, self.names[i], style.align(crate::Align::Left));
                }
                None => {
                    ui.label(cell.inset_xy(6.0, 0.0), self.names[i], style);
                }
            }
        }
        response
    }
}
