//! Modal dialogs.

use crate::font::{Font, TextStyle};
use crate::geom::Rect;
use crate::icons::Icon;
use crate::motion::Spring;
use crate::ui::{Sense, SoundCue, Ui, layer};
use crate::widgets::button::{ButtonKind, IconButton};
use glam::{Vec2, vec2};
use std::hash::Hash;

/// Result of [`Modal::show`].
#[derive(Clone, Copy, Debug)]
pub struct ModalResponse<R> {
    pub inner: R,
    /// The user wants to leave: Escape, the close button or a click outside.
    pub dismissed: bool,
}

/// How a dialog comes up.
const ARRIVE: Spring = Spring::new(0.34, 0.68);

/// Dialog in front of a dimmed screen. Call it every frame while it is open;
/// dialogs shown later in a frame are in front of earlier ones.
#[must_use]
pub struct Modal<'a, K> {
    key: K,
    size: Vec2,
    title: &'a str,
    dismissable: bool,
}

impl<'a, K: Hash> Modal<'a, K> {
    /// `size` is reduced when the screen is smaller.
    pub fn new(key: K, size: Vec2) -> Self {
        Self {
            key,
            size,
            title: "",
            dismissable: true,
        }
    }

    pub fn title(mut self, title: &'a str) -> Self {
        self.title = title;
        self
    }

    /// Whether the user can leave without choosing one of the actions inside.
    pub fn dismissable(mut self, dismissable: bool) -> Self {
        self.dismissable = dismissable;
        self
    }

    /// Calls `f` with the area for the content.
    pub fn show<R>(self, ui: &mut Ui, f: impl FnOnce(&mut Ui, Rect) -> R) -> ModalResponse<R> {
        let id = ui.claim(self.key);
        let index = ui.modals.len() as u16;
        ui.modals.push(id);
        let appear = ui.animate_from(id, 0, 0.0, 1.0, 16.0);
        let grown = ui.spring_from(id, 1, 0.0, 1.0, ARRIVE);
        if !ui.prev_modals.contains(&id) {
            ui.cue(SoundCue::Open);
        }
        let mut dismissed = self.dismissable && ui.escape_pressed(id);
        let inner = ui.on_layer(layer::MODAL + index * 2, |ui| {
            let screen = ui.screen();
            let backdrop = id.with("backdrop");
            ui.interact(backdrop, screen, Sense::Block);
            dismissed |= self.dismissable && ui.was_clicked(backdrop);
            let dim = ui.theme.backdrop;
            // Beyond the edges as well, for when the whole screen glides in.
            ui.paint
                .rect(screen.expand(40.0), 0.0, dim.alpha(dim.a * appear));
            let margin = if ui.is_compact() { 10.0 } else { 24.0 };
            let rect = ui.safe().inset(margin).center_fit(self.size);
            let below = vec2(0.0, 22.0 * (1.0 - grown));
            let (motion, scale) = (ui.is_motion_full(), 0.94 + 0.06 * grown);
            let (below, scale) = if motion {
                (below, scale)
            } else {
                (Vec2::ZERO, 1.0)
            };
            ui.faded(appear, |ui| {
                ui.placed(below, rect.center(), scale, |ui| {
                    ui.scope_id(id, |ui| {
                        ui.panel_radius(rect, ui.theme.radius_panel + 2.0);
                        // Dialogs have to stay readable over any scene.
                        let solid = ui.theme.panel_bottom.alpha(0.55);
                        ui.paint
                            .rect(rect.inset(1.0), ui.theme.radius_panel + 1.0, solid);
                        let pad = if ui.is_compact() { 14.0 } else { 22.0 };
                        let mut body = rect.inset(pad);
                        if !self.title.is_empty() {
                            let bar = body.cut_top(36.0);
                            let style =
                                TextStyle::new(24.0).font(Font::Display).centered().fit(0.7);
                            ui.label(bar.inset_xy(48.0, 0.0), self.title, style);
                            let rule = Rect::from_center(
                                vec2(rect.center().x, bar.bottom() + 5.0),
                                vec2(46.0, 3.0),
                            );
                            let (light, dark) = (ui.theme.accent_light, ui.theme.accent_dark);
                            ui.paint.gradient(rule, 1.5, light, dark);
                            body.cut_top(20.0);
                        }
                        if self.dismissable {
                            let close = Rect::new(rect.right() - 52.0, rect.y + 8.0, 44.0, 44.0);
                            let name = ui.words.close.clone();
                            let button =
                                IconButton::new(Icon::Close, &name).kind(ButtonKind::Ghost);
                            dismissed |= button.show(ui, close).clicked;
                        }
                        f(ui, body)
                    })
                })
            })
        });
        if dismissed {
            ui.cue(SoundCue::Close);
        }
        ModalResponse { inner, dismissed }
    }
}
