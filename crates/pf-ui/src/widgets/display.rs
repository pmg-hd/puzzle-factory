//! Widgets that only show something.

use crate::font::TextStyle;
use crate::geom::Rect;
use crate::icons::Icon;
use crate::motion::{ease_out_back, segment};
use crate::ui::Ui;
use glam::{Vec2, vec2};
use pf_scene::Color;
use std::f32::consts::TAU;

impl Ui {
    /// Smoked-glass panel that keeps the pointer from the world behind it.
    pub fn panel(&mut self, rect: Rect) {
        self.panel_radius(rect, self.theme.radius_panel);
    }

    pub fn panel_radius(&mut self, rect: Rect, radius: f32) {
        self.block_pointer(rect);
        let t = &self.theme;
        let (top, bottom, border, shadow) = (t.panel_top, t.panel_bottom, t.panel_border, t.shadow);
        let p = &mut self.paint;
        // A wide soft shadow for depth and a tight one that seats the panel.
        p.shadow(
            rect.translate(vec2(0.0, 10.0)),
            radius,
            26.0,
            shadow.alpha(shadow.a * 0.75),
        );
        p.shadow(
            rect.translate(vec2(0.0, 1.0)),
            radius,
            4.0,
            shadow.alpha(shadow.a * 0.55),
        );
        p.gradient(rect, radius, top, bottom);
        p.border(rect, radius, 1.0, border);
        let shine = Rect::new(rect.x + radius, rect.y, rect.w - 2.0 * radius, 1.0);
        p.rect(shine, 0.0, Color::WHITE.alpha(0.16));
    }

    /// Panel with a title bar. Returns the area below the title.
    pub fn titled_panel(&mut self, rect: Rect, title: &str) -> Rect {
        self.panel(rect);
        let pad = self.theme.padding;
        let mut body = rect.inset(pad);
        let bar = body.cut_top(28.0);
        self.heading(bar, title);
        body.cut_top(pad * 0.75);
        body
    }

    /// Title with a brass marker in front.
    pub fn heading(&mut self, rect: Rect, title: &str) {
        let size = self.theme.text_title.min(rect.h * 0.8);
        let marker = Rect::new(rect.x, rect.center().y - size * 0.42, 4.0, size * 0.84);
        let (light, dark) = (self.theme.accent_light, self.theme.accent_dark);
        self.paint.gradient(marker, 2.0, light, dark);
        let text = rect.inset_ltrb(14.0, 0.0, 0.0, 0.0);
        self.label(
            text,
            title,
            TextStyle::new(size).font(crate::Font::Display).fit(0.7),
        );
    }

    /// Small spaced capitals above a group of controls.
    pub fn section(&mut self, rect: Rect, title: &str) {
        let style = TextStyle::new(12.5)
            .bold()
            .tracking(0.09)
            .color(self.theme.accent);
        let text = title.to_uppercase();
        let used = self.label(rect, &text, style);
        let x = used.right() + 12.0;
        let line = Rect::new(x, rect.center().y, rect.right() - x, 1.0);
        self.paint.rect(line, 0.0, Color::WHITE.alpha(0.08));
    }

    /// Thin engraved line across the middle of `rect`.
    pub fn separator(&mut self, rect: Rect) {
        let line = if rect.w >= rect.h {
            Rect::new(rect.x, rect.center().y, rect.w, 1.0)
        } else {
            Rect::new(rect.center().x, rect.y, 1.0, rect.h)
        };
        let below = if rect.w >= rect.h {
            vec2(0.0, 1.0)
        } else {
            vec2(1.0, 0.0)
        };
        self.paint.rect(line, 0.0, Color::BLACK.alpha(0.45));
        self.paint
            .rect(line.translate(below), 0.0, Color::WHITE.alpha(0.07));
    }

    /// Recessed area that holds content, such as a list or a preview.
    pub fn well(&mut self, rect: Rect, radius: f32) {
        let t = &self.theme;
        let (top, bottom, border) = (t.well_top, t.well_bottom, t.well_border);
        let p = &mut self.paint;
        p.gradient(rect, radius, top, bottom);
        p.border(rect, radius, 1.0, border);
        // The lower rim catches the light.
        let rim = Rect::new(
            rect.x + radius,
            rect.bottom() - 1.0,
            rect.w - 2.0 * radius,
            1.0,
        );
        p.rect(rim, 0.0, Color::WHITE.alpha(0.09));
    }

    /// Pill with a short text, centred on a point.
    pub fn badge(&mut self, center: Vec2, text: &str, fill: Color, ink: Color) -> Rect {
        let style = TextStyle::new(13.0).bold().color(ink).centered().tabular();
        let width = self.measure(text, &style, f32::MAX).x;
        let rect = Rect::from_center(center, vec2((width + 13.0).max(22.0), 22.0));
        self.paint.shadow(
            rect.translate(vec2(0.0, 1.5)),
            11.0,
            3.5,
            Color::BLACK.alpha(0.45),
        );
        self.paint.gradient(
            rect,
            11.0,
            fill.mix(Color::WHITE, 0.18),
            fill.mix(Color::BLACK, 0.1),
        );
        self.paint.border(rect, 11.0, 1.0, Color::WHITE.alpha(0.16));
        self.label(rect, text, style);
        rect
    }

    /// Badge with a number, brass by default and grey at zero.
    pub fn count_badge(&mut self, center: Vec2, count: u32) -> Rect {
        let t = &self.theme;
        let (fill, ink) = if count > 0 {
            (t.accent, t.on_accent)
        } else {
            (t.raised_bottom, t.text_faint)
        };
        let text = if count > 99 {
            "99+".to_owned()
        } else {
            count.to_string()
        };
        self.badge(center, &text, fill, ink)
    }

    /// One star of brass that fills a square, or only its outline as long as it
    /// is not earned. While `t` runs from 0 to 1 it comes down on its place.
    pub fn star(&mut self, cell: Rect, t: f32, full: Icon, outline: Icon) {
        let size = cell.w.min(cell.h);
        let star = size * 0.92;
        let center = cell.center();
        let (light, dark) = (self.theme.accent_light, self.theme.accent_dark);
        if t < 1.0 {
            self.paint
                .icon(Icon::Star, cell, star, Color::BLACK.alpha(0.42));
            // A star that says what it is for has to be read as well.
            let strength = if outline == Icon::StarOutline {
                0.16
            } else {
                0.42
            };
            self.paint.icon(
                outline,
                cell,
                star,
                Color::WHITE.alpha(strength * (1.0 - t)),
            );
        }
        if t <= 0.0 {
            return;
        }
        // Comes down on its place like a stamp.
        let pop = 1.0 + 1.1 * (1.0 - ease_out_back(segment(t, 0.0, 0.7)));
        let spot = Rect::from_center(center, Vec2::splat(size * 0.8));
        self.ripple(spot, size * 0.4, segment(t, 0.45, 0.55), light);
        self.paint.shadow(
            Rect::from_center(center, Vec2::splat(size * 0.35)),
            size * 0.17,
            size * 0.38,
            light.alpha(0.30 * t),
        );
        self.zoomed(center, pop, |ui| {
            let drop = cell.translate(vec2(0.0, size * 0.035));
            let shade = dark.mix(Color::BLACK, 0.45).alpha(t);
            ui.paint.icon(full, drop, star, shade);
            let color = light.mix(dark, 0.22).alpha(t);
            ui.paint.icon(full, cell, star, color);
        });
    }

    pub(crate) fn draw_tooltip(&mut self) {
        let Some(tip) = self.tooltip.take() else {
            return;
        };
        let bounds = self.safe().inset(8.0);
        self.on_layer(crate::ui::layer::TOOLTIP, |ui| {
            let style = TextStyle::new(14.0).wrap().color(ui.theme.text);
            let size = ui.measure(&tip.text, &style, 280.0) + vec2(24.0, 14.0);
            let above = tip.rect.y - size.y - 10.0;
            // A finger covers what is below it, so prefer the space above.
            let y = if above >= bounds.y {
                above
            } else {
                tip.rect.bottom() + 10.0
            };
            let rect = Rect::new(tip.rect.center().x - size.x * 0.5, y, size.x, size.y)
                .clamp_into(bounds)
                .translate(vec2(0.0, 5.0 * (1.0 - tip.alpha)));
            ui.faded(tip.alpha, |ui| {
                let p = &mut ui.paint;
                p.shadow(
                    rect.translate(vec2(0.0, 4.0)),
                    8.0,
                    10.0,
                    Color::BLACK.alpha(0.5),
                );
                p.gradient(rect, 8.0, Color::hex(0x3b4047), Color::hex(0x2a2e33));
                p.border(rect, 8.0, 1.0, Color::WHITE.alpha(0.14));
                ui.label(rect.inset_xy(12.0, 7.0), &tip.text, style);
            });
        });
    }
}

/// Horizontal progress bar.
#[must_use]
pub struct ProgressBar {
    value: f32,
    color: Option<Color>,
}

impl ProgressBar {
    /// `value` runs from 0 to 1.
    pub fn new(value: f32) -> Self {
        Self {
            value: if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            },
            color: None,
        }
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) {
        let radius = rect.h * 0.5;
        ui.well(rect, radius);
        let groove = rect.inset(2.0);
        if self.value <= 0.0 {
            return;
        }
        let bar = Rect {
            w: (groove.w * self.value).max(groove.h),
            ..groove
        };
        let (top, bottom) = match self.color {
            Some(c) => (c.mix(Color::WHITE, 0.25), c.mix(Color::BLACK, 0.15)),
            None => (ui.theme.accent_light, ui.theme.accent_dark),
        };
        ui.paint.shadow(bar, bar.h * 0.5, 6.0, top.alpha(0.22));
        ui.paint.gradient(bar, bar.h * 0.5, top, bottom);
        let shine = Rect::new(
            bar.x + radius,
            bar.y + bar.h * 0.18,
            bar.w - 2.0 * radius,
            1.0,
        );
        ui.paint.rect(shine, 0.5, Color::WHITE.alpha(0.45));
    }
}

/// Row of stars, for level results.
#[must_use]
pub struct StarRating {
    earned: f32,
    total: u32,
}

impl StarRating {
    pub fn new(earned: u32, total: u32) -> Self {
        Self {
            earned: earned as f32,
            total,
        }
    }

    /// Fractional number of stars shown so far; animate it from zero to make
    /// the stars pop in one after another.
    pub fn progress(earned: f32, total: u32) -> Self {
        Self { earned, total }
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) {
        let size = (rect.w / self.total.max(1) as f32).min(rect.h);
        let row = rect.place(crate::Anchor::Center, vec2(size * self.total as f32, size));
        for (i, cell) in row.columns(self.total as usize, 0.0).enumerate() {
            let t = (self.earned - i as f32).clamp(0.0, 1.0);
            ui.star(cell, t, Icon::Star, Icon::StarOutline);
        }
    }
}

/// Picture of a keyboard key, optionally followed by what it does.
#[must_use]
pub struct KeyHint<'a> {
    key: &'a str,
    action: &'a str,
}

impl<'a> KeyHint<'a> {
    pub fn new(key: &'a str, action: &'a str) -> Self {
        Self { key, action }
    }

    /// Draws at the left of `rect` and returns the area used.
    pub fn show(self, ui: &mut Ui, rect: Rect) -> Rect {
        let style = TextStyle::new(13.0).bold().centered();
        let width = (ui.measure(self.key, &style, f32::MAX).x + 14.0).max(26.0);
        let cap = Rect::new(rect.x, rect.center().y - 13.0, width, 26.0);
        let t = &ui.theme;
        let (top, bottom, lip, dim) = (t.raised_top, t.raised_bottom, t.raised_lip, t.text_dim);
        ui.paint.rect(cap, 6.0, lip);
        let face = Rect {
            h: cap.h - 3.0,
            ..cap
        };
        ui.paint.gradient(face, 6.0, top, bottom);
        ui.paint.border(face, 6.0, 1.0, Color::WHITE.alpha(0.13));
        ui.label(face, self.key, style);
        let text = rect.inset_ltrb(width + 8.0, 0.0, 0.0, 0.0);
        let used = ui.label(text, self.action, TextStyle::new(14.0).color(dim));
        Rect {
            w: used.right().max(cap.right()) - rect.x,
            ..rect
        }
    }
}

/// Endless activity indicator.
#[must_use]
#[derive(Default)]
pub struct Spinner;

impl Spinner {
    pub fn show(self, ui: &mut Ui, rect: Rect) {
        let square = rect.square();
        let radius = square.w * 0.5;
        let width = (square.w * 0.11).max(2.0);
        let color = ui.theme.accent;
        // Dots fading along a circle, like the balls of a bearing.
        const DOTS: usize = 10;
        let turn = (ui.time() * 1.1).fract() as f32;
        for i in 0..DOTS {
            let at = i as f32 / DOTS as f32;
            let age = (turn - at).rem_euclid(1.0);
            let pos = square.center() + Vec2::from_angle(at * TAU) * (radius - width);
            let strength = (1.0 - age).powi(2);
            ui.paint.circle(
                pos,
                width * (0.55 + 0.45 * strength),
                color.alpha(0.12 + 0.88 * strength),
            );
        }
    }
}
