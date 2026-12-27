//! What the bigger moments of the game have in common: the award, the stamp
//! and the shutter that passes between two scenes.

use super::medals::around;
use glam::{Vec2, vec2};
use pf_scene::Color;
use pf_ui::{Icon, Rect, Spring, TextStyle, Ui, segment};
use std::f32::consts::TAU;

/// Radius in which the award is designed, see [`super::medals::medal`].
const RADIUS: f32 = 60.0;

/// How large or far something is on its way, or where it ends for somebody who
/// wants less movement.
pub fn moving(ui: &Ui, now: f32, end: f32) -> f32 {
    if ui.is_motion_full() { now } else { end }
}

/// A gear of brass with a sign in it. `turn` is its angle in radians.
pub fn award(ui: &mut Ui, center: Vec2, radius: f32, icon: Icon, turn: f32) {
    const TEETH: usize = 12;
    ui.placed(Vec2::ZERO, center, radius / RADIUS, |ui| {
        let t = ui.theme();
        let (light, brass, dark) = (t.accent_light, t.accent, t.accent_dark);
        let shade = Color::BLACK.alpha(0.5);
        ui.paint.shadow(
            around(center + vec2(0.0, 5.0), RADIUS - 6.0),
            RADIUS,
            14.0,
            shade,
        );
        for tooth in 0..TEETH {
            let way = Vec2::from_angle(turn + TAU * tooth as f32 / TEETH as f32);
            // Those at the top catch more light.
            let color = dark.mix(light, 0.30 - 0.30 * way.y);
            let tooth = Rect::new(center.x + 40.0, center.y - 7.5, RADIUS - 40.0, 15.0);
            ui.turned(center, way.to_angle(), |ui| {
                ui.paint.rect(tooth, 3.0, color)
            });
        }
        ui.paint
            .circle_gradient(center, 52.0, light, dark.mix(Color::BLACK, 0.12));
        ui.paint.ring(center, 52.0, 1.5, Color::WHITE.alpha(0.28));
        ui.paint
            .circle_gradient(center, 41.0, dark.mix(Color::BLACK, 0.45), brass);
        ui.paint
            .circle_gradient(center, 38.5, Color::hex(0x33373e), Color::hex(0x15171a));
        let sign = around(center, 24.0);
        let below = sign.translate(vec2(0.0, 2.0));
        ui.paint.icon(icon, below, 46.0, Color::BLACK.alpha(0.6));
        ui.paint.icon(icon, sign, 46.0, light);
    });
}

/// Rays of light behind an award. `strength` runs from 0 to 1.
pub fn rays(ui: &mut Ui, center: Vec2, length: f32, turn: f32, strength: f32) {
    const RAYS: usize = 14;
    if strength <= 0.0 {
        return;
    }
    let light = ui.theme().accent_light;
    ui.paint.shadow(
        around(center, length * 0.30),
        length * 0.3,
        length * 0.42,
        light.alpha(0.26 * strength),
    );
    for ray in 0..RAYS {
        let way = Vec2::from_angle(turn + TAU * ray as f32 / RAYS as f32);
        let far = if ray % 2 == 0 { 1.0 } else { 0.74 };
        // Overlapping pieces of different length fade towards the end.
        for piece in 1..=6 {
            let end = length * far * piece as f32 / 6.0;
            let width = length * 0.052;
            ui.paint.line(
                center,
                center + way * end,
                width,
                light.alpha(0.024 * strength),
            );
        }
    }
}

/// Seconds until the stamp is on the paper.
pub const STAMP: f32 = 0.16;

/// A word in a frame that is pressed on whatever is there, a little askew.
/// `time` counts from when it comes down.
pub fn stamp(ui: &mut Ui, center: Vec2, size: f32, text: &str, color: Color, time: f32) {
    const ASKEW: f32 = -0.10;
    if time <= 0.0 {
        return;
    }
    let near = segment(time, 0.0, STAMP);
    let style = TextStyle::new(size).display().centered().tracking(0.05);
    let width = ui.measure(text, &style, f32::MAX).x;
    let frame = Rect::from_center(center, vec2(width + 1.5 * size, 1.75 * size));
    let scale = moving(ui, 2.4 - 1.4 * near * near, 1.0);
    // Gives way under the blow.
    let (bounce, _) = Spring::BOUNCY.step(0.0, 1.6, 0.0, (time - STAMP).max(0.0));
    let bounce = moving(ui, bounce, 0.0);
    ui.ripple(frame, size * 0.4, segment(time, STAMP, 0.5), color);
    ui.faded(near, |ui| {
        ui.turned(center, ASKEW, |ui| {
            ui.zoomed(center, scale - bounce, |ui| {
                let ink = Color::hex(0x0d0e10);
                ui.paint.rect(frame, size * 0.3, ink.alpha(0.86));
                ui.paint.border(frame, size * 0.3, size * 0.11, color);
                let inner = frame.inset(size * 0.19);
                ui.paint
                    .border(inner, size * 0.17, size * 0.035, color.alpha(0.8));
                ui.label(frame, text, style.color(color));
            });
        });
    });
}

/// A dark shutter with edges of brass that passes over the whole screen while
/// `t` runs from 0 to 1. At one half it hides everything, and `f` may write on
/// it. With less motion it is the dark that comes and goes.
pub fn shutter(ui: &mut Ui, t: f32, f: impl FnOnce(&mut Ui, Rect)) {
    if t <= 0.0 || t >= 1.0 {
        return;
    }
    let screen = ui.screen();
    if !ui.is_motion_full() {
        let dark = 1.0 - (2.0 * t - 1.0).abs();
        let shown = (dark * 1.6).min(1.0);
        ui.faded(shown, |ui| {
            ui.paint.rect(screen, 0.0, Color::hex(0x0e0f11));
            f(ui, screen);
        });
        return;
    }
    // Wider than the screen, so that the change behind it has some time.
    let width = screen.w * 1.16;
    let at = screen.x - width + (width + screen.w) * t;
    let panel = Rect {
        x: at,
        w: width,
        ..screen
    };
    let (light, dark) = (ui.theme.accent_light, ui.theme.accent_dark);
    for side in [-1.0, 1.0] {
        let edge = if side < 0.0 { panel.x } else { panel.right() };
        let glow = Rect::from_center(vec2(edge, screen.center().y), vec2(24.0, screen.h));
        ui.paint.shadow(glow, 0.0, 26.0, Color::BLACK.alpha(0.55));
    }
    ui.paint
        .gradient(panel, 0.0, Color::hex(0x2b2f35), Color::hex(0x131518));
    // Slats.
    let slats = 9;
    for slat in 1..slats {
        let y = screen.y + screen.h * slat as f32 / slats as f32;
        let line = Rect::new(panel.x, y, panel.w, 1.5);
        ui.paint.rect(line, 0.0, Color::BLACK.alpha(0.40));
        let line = line.translate(vec2(0.0, 1.5));
        ui.paint.rect(line, 0.0, Color::WHITE.alpha(0.045));
    }
    for x in [panel.x, panel.right() - 7.0] {
        let edge = Rect::new(x, screen.y, 7.0, screen.h);
        ui.paint.gradient(edge, 0.0, light, dark);
    }
    f(
        ui,
        screen.translate(vec2(panel.center().x - screen.center().x, 0.0)),
    );
}
