//! Controls that edit a value: toggle, slider and stepper.

use crate::font::TextStyle;
use crate::geom::{Axis, Rect};
use crate::icons::Icon;
use crate::id::Id;
use crate::motion::Spring;
use crate::ui::{Response, Sense, SoundCue, Ui};
use glam::vec2;
use pf_scene::Color;
use std::ops::RangeInclusive;

/// On/off switch.
#[must_use]
pub struct Toggle<'a> {
    id: &'a str,
    value: &'a mut bool,
    label: &'a str,
    enabled: bool,
}

impl<'a> Toggle<'a> {
    pub fn new(id: &'a str, value: &'a mut bool) -> Self {
        Self {
            id,
            value,
            label: "",
            enabled: true,
        }
    }

    /// Text at the left; the whole row then flips the switch.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = ui.claim(("toggle", self.id));
        let sense = if self.enabled {
            Sense::Click
        } else {
            Sense::Hover
        };
        let mut response = ui.interact(id, rect, sense);
        if response.clicked {
            *self.value = !*self.value;
            response.changed = true;
            ui.cue(if *self.value {
                SoundCue::ToggleOn
            } else {
                SoundCue::ToggleOff
            });
        }
        let on = ui.spring(id, 0, f32::from(*self.value), Spring::SNAPPY);
        let held = ui.spring(id, 2, f32::from(response.held), Spring::SNAPPY);
        let hover = ui.animate(id, 1, f32::from(response.hovered || response.held), 16.0);
        let mut row = rect;
        let size = vec2(54.0, 30.0);
        let track = if self.label.is_empty() {
            rect.place(crate::Anchor::Center, size)
        } else {
            row.cut_right(size.x).place(crate::Anchor::Right, size)
        };
        if !self.label.is_empty() {
            row_label(ui, row, self.label, self.enabled, hover);
        }
        let alpha = if self.enabled { 1.0 } else { 0.4 };
        let t = ui.theme.clone();
        ui.faded(alpha, |ui| {
            let r = track.h * 0.5;
            ui.well(track, r);
            let lit = track.inset(2.0);
            let glow = on.clamp(0.0, 1.0);
            ui.paint.gradient(
                lit,
                lit.h * 0.5,
                t.accent_dark.alpha(glow),
                t.accent.alpha(glow),
            );
            let x = track.x + r + (track.w - 2.0 * r) * on;
            let radius = r - 3.0 + 1.5 * held;
            knob(ui, vec2(x, track.center().y), radius, hover, false);
        });
        response
    }
}

/// Turned metal knob used by switches and sliders.
fn knob(ui: &mut Ui, center: glam::Vec2, radius: f32, hover: f32, marker: bool) {
    let p = &mut ui.paint;
    let shadow = Rect::from_center(center + vec2(0.0, 2.0), glam::Vec2::splat(radius * 2.0));
    p.shadow(shadow, radius, 4.0, Color::BLACK.alpha(0.6));
    let top = Color::hex(0xf7f3ea).mix(Color::WHITE, hover);
    let bottom = Color::hex(0xa9a69e).mix(Color::hex(0xc9c5bb), hover);
    p.circle_gradient(center, radius, top, bottom);
    // The dished centre is lit the other way round.
    p.circle_gradient(
        center,
        radius * 0.72,
        Color::hex(0xc4c0b6).mix(Color::WHITE, hover * 0.3),
        Color::hex(0xe9e5db),
    );
    if marker {
        let accent = ui.theme.accent_dark;
        ui.paint.circle(center, radius * 0.24, accent);
    }
}

fn row_label(ui: &mut Ui, rect: Rect, text: &str, enabled: bool, hover: f32) {
    let t = &ui.theme;
    let color = if enabled {
        t.text.mix(Color::WHITE, hover * 0.5)
    } else {
        t.text_faint
    };
    let style = TextStyle::new(t.text_body).color(color).fit(0.75);
    ui.label(rect.inset_ltrb(0.0, 0.0, 10.0, 0.0), text, style);
}

fn quantize(value: f32, range: &RangeInclusive<f32>, step: f32) -> f32 {
    let (min, max) = (*range.start(), *range.end());
    let value = if step > 0.0 {
        min + ((value - min) / step).round() * step
    } else {
        value
    };
    value.clamp(min.min(max), max.max(min))
}

/// Horizontal slider.
#[must_use]
pub struct Slider<'a> {
    id: &'a str,
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    label: &'a str,
    icon: Option<Icon>,
    text: Option<String>,
    ticks: usize,
    enabled: bool,
}

impl<'a> Slider<'a> {
    pub fn new(id: &'a str, value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            id,
            value,
            range,
            step: 0.0,
            label: "",
            icon: None,
            text: None,
            ticks: 0,
            enabled: true,
        }
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step.max(0.0);
        self
    }

    /// Text at the left.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Current value as text, shown at the right.
    pub fn value_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Number of scale marks below the groove.
    pub fn ticks(mut self, ticks: usize) -> Self {
        self.ticks = ticks;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show(mut self, ui: &mut Ui, rect: Rect) -> Response {
        let mut row = rect;
        let ink = if self.enabled {
            ui.theme.text
        } else {
            ui.theme.text_faint
        };
        if let Some(icon) = self.icon {
            let cell = row.cut_left(24.0);
            row.cut_left(10.0);
            let color = if self.enabled {
                ui.theme.accent
            } else {
                ui.theme.text_faint
            };
            ui.paint.icon(icon, cell, 22.0, color);
        }
        if !self.label.is_empty() {
            let cell = row.cut_left((row.w * 0.36).min(180.0));
            row_label(ui, cell, self.label, self.enabled, 0.0);
        }
        if let Some(text) = self.text.take() {
            let cell = row.cut_right(52.0);
            let style = TextStyle::new(ui.theme.text_body)
                .bold()
                .tabular()
                .right()
                .color(ink);
            ui.label(cell, &text, style.fit(0.7));
            row.cut_right(6.0);
        }

        let id = ui.claim(("slider", self.id));
        let sense = if self.enabled {
            Sense::Slide(Axis::Horizontal)
        } else {
            Sense::Hover
        };
        let mut response = ui.interact(id, row, sense);
        const KNOB: f32 = 12.0;
        let travel = row.inset_xy(KNOB, 0.0);
        let (min, max) = (*self.range.start(), *self.range.end());
        let span = max - min;
        if (response.dragging || response.clicked || ui.capture_ended(id)) && travel.w > 0.0 {
            let t = ((ui.pointer.x - travel.x) / travel.w).clamp(0.0, 1.0);
            let new = quantize(min + t * span, &self.range, self.step);
            if new != *self.value {
                *self.value = new;
                response.changed = true;
                if self.step > 0.0 {
                    ui.cue(SoundCue::Tick);
                }
            }
        }
        let fraction = if span != 0.0 {
            ((*self.value - min) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Stepped sliders glide between their positions.
        let shown = ui.animate(id, 0, fraction, if self.step > 0.0 { 35.0 } else { 90.0 });
        let hover = ui.animate(id, 1, f32::from(response.hovered || response.held), 16.0);
        let held = ui.spring(id, 2, f32::from(response.held), Spring::BOUNCY);

        let t = ui.theme.clone();
        ui.faded(if self.enabled { 1.0 } else { 0.4 }, |ui| {
            let y = row.center().y;
            if self.ticks > 1 {
                for i in 0..self.ticks {
                    let at = i as f32 / (self.ticks - 1) as f32;
                    let x = travel.x + travel.w * at;
                    let long = i == 0 || i == self.ticks - 1 || i * 2 == self.ticks - 1;
                    let len = if long { 7.0 } else { 4.0 };
                    let color = if at <= shown + 1e-3 {
                        t.accent.alpha(0.75)
                    } else {
                        Color::WHITE.alpha(0.22)
                    };
                    ui.paint
                        .rect(Rect::new(x - 0.5, y + 14.0, 1.0, len), 0.0, color);
                }
            }
            let groove = Rect::new(row.x, y - 4.0, row.w, 8.0);
            ui.well(groove, 4.0);
            let x = travel.x + travel.w * shown;
            let filled = Rect::new(groove.x + 1.0, groove.y + 1.0, x - groove.x - 1.0, 6.0);
            ui.paint.gradient(filled, 3.0, t.accent, t.accent_dark);
            if hover > 0.01 {
                ui.paint
                    .circle(vec2(x, y), KNOB + 7.0 * hover, t.accent.alpha(0.16 * hover));
            }
            knob(ui, vec2(x, y), KNOB + 2.5 * held, hover, true);
        });
        response
    }
}

/// Number with buttons to decrease and increase it. Holding a button repeats.
#[must_use]
pub struct Stepper<'a> {
    id: &'a str,
    value: &'a mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    label: &'a str,
    text: Option<String>,
    icons: (Icon, Icon),
    enabled: bool,
}

impl<'a> Stepper<'a> {
    pub fn new(id: &'a str, value: &'a mut f32, range: RangeInclusive<f32>) -> Self {
        Self {
            id,
            value,
            range,
            step: 1.0,
            label: "",
            text: None,
            icons: (Icon::Minus, Icon::Plus),
            enabled: true,
        }
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self
    }

    /// Current value as text; the plain number by default.
    pub fn value_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Symbols for the two buttons, for example arrows to browse choices.
    pub fn icons(mut self, less: Icon, more: Icon) -> Self {
        self.icons = (less, more);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = ui.claim(("stepper", self.id));
        let mut row = rect;
        if !self.label.is_empty() {
            let control = (rect.w * 0.55).clamp(132.0, 190.0);
            let label = row.cut_left(rect.w - control);
            row_label(ui, label, self.label, self.enabled, 0.0);
        }
        let mut response = ui.interact(id, row, Sense::Hover);
        let radius = ui.theme.radius_control;
        ui.well(row, radius);
        let side = row.h.min(row.w * 0.4);
        let mut inner = row;
        let less = inner.cut_left(side);
        let more = inner.cut_right(side);
        let (min, max) = (*self.range.start(), *self.range.end());
        let old = *self.value;
        let can_less = self.enabled && old > min;
        let can_more = self.enabled && old < max;
        let (icon_less, icon_more) = self.icons;
        let down = step_button(ui, id.with(0), less, icon_less, can_less, can_more, radius);
        let up = step_button(ui, id.with(1), more, icon_more, can_more, can_less, radius);
        let direction = f32::from(up) - f32::from(down);
        if direction != 0.0 {
            *self.value = quantize(old + direction * self.step, &self.range, self.step);
            response.changed = *self.value != old;
        }
        let text = self.text.unwrap_or_else(|| {
            // Enough decimals to tell neighbouring steps apart.
            let decimals = if self.step.fract() == 0.0 { 0 } else { 2 };
            format!("{:.decimals$}", *self.value)
        });
        let color = if self.enabled {
            ui.theme.text
        } else {
            ui.theme.text_faint
        };
        let style = TextStyle::new(ui.theme.text_body)
            .bold()
            .tabular()
            .centered()
            .fit(0.7);
        ui.label(inner.inset_xy(4.0, 0.0), &text, style.color(color));
        response
    }
}

/// One side of a stepper. Returns whether to step in this frame.
fn step_button(
    ui: &mut Ui,
    id: Id,
    rect: Rect,
    icon: Icon,
    enabled: bool,
    other_enabled: bool,
    radius: f32,
) -> bool {
    // Stay clickable at the limit while the other side works, so that an
    // impatient extra click gives feedback instead of falling through.
    let sense = if enabled || other_enabled {
        Sense::Click
    } else {
        Sense::Hover
    };
    let response = ui.interact(id, rect, sense);
    let hover = ui.animate(id, 0, f32::from(response.hovered && enabled), 16.0);
    let press = ui.animate(id, 1, f32::from(response.held && enabled), 30.0);
    let t = ui.theme.clone();
    let key = rect.inset(4.0).translate(vec2(0.0, press));
    let fill = if enabled { 1.0 } else { 0.25 };
    let shade = |c: Color| {
        c.mix(Color::WHITE, 0.08 * hover)
            .mix(Color::BLACK, 0.18 * press)
            .alpha(fill)
    };
    ui.paint.gradient(
        key,
        radius - 3.0,
        shade(t.raised_top),
        shade(t.raised_bottom),
    );
    ui.paint
        .border(key, radius - 3.0, 1.0, Color::WHITE.alpha(0.10 * fill));
    let ink = if enabled {
        t.accent_light
    } else {
        t.text_faint.alpha(0.6)
    };
    ui.paint.icon(icon, key, 18.0, ink);

    // Auto-repeat: after a pause, step whenever the hold time crosses the next
    // multiple of the interval.
    const DELAY: f32 = 0.42;
    const INTERVAL: f32 = 0.075;
    let count = |held: f32| ((held - DELAY) / INTERVAL).floor();
    let repeat = response.held_for > DELAY
        && count(response.held_for) > count((response.held_for - ui.dt).max(DELAY - 1e-3));
    // The click that ends a repeat must not add another step.
    let clicked = response.clicked && ui.press_duration() <= DELAY;
    if !repeat && !clicked {
        return false;
    }
    if enabled {
        ui.cue(SoundCue::Tick);
    } else if clicked {
        ui.cue(SoundCue::Error);
    }
    enabled
}
