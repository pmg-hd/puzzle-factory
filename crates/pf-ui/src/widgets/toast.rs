//! Short messages that appear at the top of the screen and go away.

use crate::font::TextStyle;
use crate::geom::Rect;
use crate::icons::Icon;
use crate::motion::{Motion, Spring};
use crate::ui::{Sense, SoundCue, Ui, layer};
use glam::vec2;
use pf_scene::Color;

/// Meaning of a toast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

pub(crate) struct Toast {
    kind: ToastKind,
    text: String,
    serial: u64,
    left: f32,
    /// Runs from 0 to 1 while appearing, and back when leaving.
    shown: f32,
    /// The same on a spring, for its size.
    grown: (f32, f32),
    /// Vertical position, so that others glide when one leaves.
    y: Option<f32>,
}

const MAX_TOASTS: usize = 3;

impl Ui {
    /// Shows a message for a few seconds. Repeating the latest message only
    /// keeps it on screen longer.
    pub fn toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        let text = text.into();
        // Longer messages take longer to read.
        let left = 2.2 + 0.045 * text.chars().count().min(120) as f32;
        if let Some(last) = self.toasts.last_mut()
            && last.text == text
            && last.kind == kind
        {
            last.left = left;
            return;
        }
        self.cue(if kind == ToastKind::Error {
            SoundCue::Error
        } else {
            SoundCue::Notify
        });
        let serial = self.toasts.last().map_or(0, |t| t.serial + 1);
        self.toasts.push(Toast {
            kind,
            text,
            serial,
            left,
            shown: 0.0,
            grown: (0.0, 0.0),
            y: None,
        });
        let waiting = self.toasts.iter().filter(|t| t.left > 0.0).count();
        // A pile would cover half of a phone.
        let most = if self.is_compact() { 1 } else { MAX_TOASTS };
        if waiting > most
            && let Some(oldest) = self.toasts.iter_mut().find(|t| t.left > 0.0)
        {
            oldest.left = 0.0;
        }
    }

    /// Lets the messages go that were already on screen, because they were
    /// about something that is left behind. One of this frame stays.
    pub fn retire_toasts(&mut self) {
        for toast in self.toasts.iter_mut().filter(|t| t.y.is_some()) {
            toast.left = 0.0;
        }
    }

    /// Keeps the toasts of this frame below `y`, for example under a tool bar.
    pub fn toasts_below(&mut self, y: f32) {
        self.toast_top = self.toast_top.max(y);
    }

    pub(crate) fn draw_toasts(&mut self) {
        if self.toasts.is_empty() {
            return;
        }
        let mut toasts = std::mem::take(&mut self.toasts);
        let ease = match self.motion() {
            Motion::Off => 1.0,
            _ => 1.0 - (-self.dt * 14.0).exp(),
        };
        self.on_layer(layer::TOAST, |ui| {
            let area = ui.safe().inset(12.0);
            let mut y = area.y.max(ui.toast_top + 8.0);
            for toast in &mut toasts {
                toast.left -= ui.dt;
                let target = if toast.left > 0.0 { 1.0 } else { 0.0 };
                toast.shown += (target - toast.shown) * ease;
                let (size, speed) = toast.grown;
                toast.grown = Spring::BOUNCY.step(size, speed, 1.0, ui.dt);
                let from = toast.y.unwrap_or(y);
                let mut at = from + (y - from) * ease;
                if (at - y).abs() < 0.1 {
                    at = y;
                }
                toast.y = Some(at);
                if (target - toast.shown).abs() > 0.01 || at != y {
                    ui.keep_moving();
                }
                y += (ui.draw_toast(toast, area) + 8.0) * target;
            }
        });
        toasts.retain(|t| t.left > 0.0 || t.shown > 0.02);
        self.toasts = toasts;
    }

    /// Returns the height of the toast.
    fn draw_toast(&mut self, toast: &mut Toast, area: Rect) -> f32 {
        let t = &self.theme;
        let (icon, color) = match toast.kind {
            ToastKind::Info => (Icon::Info, t.info),
            ToastKind::Success => (Icon::Check, t.success),
            ToastKind::Warning => (Icon::Warning, t.warning),
            ToastKind::Error => (Icon::Close, t.danger_light),
        };
        let style = TextStyle::new(15.0)
            .color(t.text)
            .line_height(1.25)
            .wrap()
            .max_lines(2);
        let room = area.w.min(560.0) - 70.0;
        let text = self.measure(&toast.text, &style, room);
        let height = (text.y + 18.0).max(46.0);
        let travel = if self.motion() == Motion::Full {
            24.0
        } else {
            0.0
        };
        let y = toast.y.unwrap_or(area.y) - (1.0 - toast.shown) * travel;
        let rect = Rect::new(
            area.center().x - (text.x + 70.0) * 0.5,
            y,
            text.x + 70.0,
            height,
        );
        let id = crate::Id::ROOT.with(("toast", toast.serial));
        // While a part is being dragged a toast must not count as a place to
        // drop it back.
        let clickable = toast.left > 0.0 && self.drag_out().is_none();
        if clickable && self.interact(id, rect, Sense::Click).clicked {
            toast.left = 0.0;
        }
        let size = 0.9 + 0.1 * toast.grown.0;
        let show = |ui: &mut Ui| {
            let r = 23.0;
            let p = &mut ui.paint;
            p.shadow(
                rect.translate(vec2(0.0, 5.0)),
                r,
                14.0,
                Color::BLACK.alpha(0.5),
            );
            p.gradient(
                rect,
                r,
                Color::hex(0x353a41).alpha(0.98),
                Color::hex(0x22262a).alpha(0.98),
            );
            p.border(rect, r, 1.0, Color::WHITE.alpha(0.13));
            let disc = vec2(rect.x + r, rect.center().y);
            // The symbol comes a little later and bigger than it stays.
            let pop = 0.4 + 0.6 * toast.grown.0;
            ui.zoomed(disc, pop, |ui| {
                ui.paint.circle(disc, r - 8.0, color.alpha(0.20));
                let place = Rect::from_center(disc, vec2(20.0, 20.0));
                ui.paint.icon(icon, place, 18.0, color);
            });
            let label = rect.inset_ltrb(47.0, 0.0, 20.0, 0.0);
            ui.label(label, &toast.text, style);
        };
        self.faded(toast.shown, |ui| ui.zoomed(rect.center(), size, show));
        height
    }
}
