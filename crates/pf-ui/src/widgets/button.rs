//! Push buttons. They look like enamelled or brass keys that travel into
//! their housing when pressed.

use crate::font::TextStyle;
use crate::geom::Rect;
use crate::icons::Icon;
use crate::id::Id;
use crate::motion::Spring;
use crate::ui::{Response, Sense, SoundCue, Ui};
use glam::vec2;
use pf_scene::Color;

/// Visual weight of a button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonKind {
    /// Brass; the main action of a screen.
    Primary,
    #[default]
    Secondary,
    /// Red; destroys something.
    Danger,
    /// No surface until touched.
    Ghost,
}

/// How far a key sinks, in logical pixels.
const TRAVEL: f32 = 3.0;

/// Button with a text and an optional icon.
#[must_use]
pub struct Button<'a> {
    text: &'a str,
    kind: ButtonKind,
    icon: Option<Icon>,
    icon_right: bool,
    enabled: bool,
    selected: bool,
    size: f32,
    id: Option<Id>,
}

impl<'a> Button<'a> {
    pub fn new(kind: ButtonKind, text: &'a str) -> Self {
        Self {
            text,
            kind,
            icon: None,
            icon_right: false,
            enabled: true,
            selected: false,
            size: 0.0,
            id: None,
        }
    }

    pub fn primary(text: &'a str) -> Self {
        Self::new(ButtonKind::Primary, text)
    }

    pub fn secondary(text: &'a str) -> Self {
        Self::new(ButtonKind::Secondary, text)
    }

    pub fn danger(text: &'a str) -> Self {
        Self::new(ButtonKind::Danger, text)
    }

    pub fn ghost(text: &'a str) -> Self {
        Self::new(ButtonKind::Ghost, text)
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Puts the icon after the text.
    pub fn icon_right(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self.icon_right = true;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Marks the active choice of several buttons.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Text size; follows the height of the button by default.
    pub fn text_size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Identity when the text is not unique or changes.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    fn style(&self, height: f32) -> TextStyle {
        let size = if self.size > 0.0 {
            self.size
        } else {
            (height * 0.37).clamp(14.0, 24.0)
        };
        TextStyle::new(size).bold().fit(0.7)
    }

    /// Width that shows the content without squeezing at a given height.
    pub fn width(&self, ui: &mut Ui, height: f32) -> f32 {
        let style = self.style(height);
        let text = ui.measure(self.text, &style, f32::MAX).x;
        let icon = if self.icon.is_some() {
            style.size * 1.75
        } else {
            0.0
        };
        (text + icon + height * 0.8).ceil()
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = match self.id {
            Some(id) => ui.claim(id),
            None => ui.claim(("button", self.text)),
        };
        let (response, scale) = touch(ui, id, rect, self.enabled);
        ui.zoomed(rect.center(), scale, |ui| self.draw(ui, response, rect));
        response
    }

    fn draw(self, ui: &mut Ui, response: Response, rect: Rect) {
        let look = key(ui, response, self.kind, self.enabled, self.selected, None);
        let style = self.style(rect.h).color(look.ink);
        let face = look.face;
        let icon_size = style.size * 1.3;
        let pad = (rect.h * 0.22).min(face.w * 0.08);
        let inner = face.inset_xy(pad, 0.0);
        let Some(icon) = self.icon else {
            ui.label(inner, self.text, style.centered());
            return;
        };
        let gap = if self.text.is_empty() {
            0.0
        } else {
            style.size * 0.5
        };
        let room = (inner.w - icon_size - gap).max(0.0);
        let text = ui.paint.fonts.layout(self.text, &style, room);
        let total = icon_size + gap + text.width;
        let left = inner.x + (inner.w - total) * 0.5;
        // One extra pixel so that rounding never triggers the ellipsis.
        let text_box = |x| Rect::new(x, face.y, text.width + 1.0, face.h);
        let icon_box = |x| Rect::new(x, face.y, icon_size, face.h);
        if self.icon_right {
            ui.paint.text_layout(text_box(left), &text, &style);
            ui.paint
                .icon(icon, icon_box(left + text.width + gap), icon_size, look.ink);
        } else {
            ui.paint.icon(icon, icon_box(left), icon_size, look.ink);
            ui.paint
                .text_layout(text_box(left + icon_size + gap), &text, &style);
        }
    }
}

/// Square button showing only an icon. Always give it a tooltip.
#[must_use]
pub struct IconButton<'a> {
    icon: Icon,
    kind: ButtonKind,
    tooltip: &'a str,
    enabled: bool,
    selected: bool,
    round: bool,
    id: Option<Id>,
}

impl<'a> IconButton<'a> {
    /// `tooltip` names the action; it also identifies the button.
    pub fn new(icon: Icon, tooltip: &'a str) -> Self {
        Self {
            icon,
            kind: ButtonKind::Secondary,
            tooltip,
            enabled: true,
            selected: false,
            round: false,
            id: None,
        }
    }

    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Lights up the icon, for modes that stay on.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    /// Identity when the tooltip is not unique or changes.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = match self.id {
            Some(id) => ui.claim(id),
            None => ui.claim(("icon button", self.tooltip)),
        };
        let radius = self.round.then_some((rect.h - TRAVEL) * 0.5);
        let (response, scale) = touch(ui, id, rect, self.enabled);
        ui.zoomed(rect.center(), scale, |ui| {
            let look = key(ui, response, self.kind, self.enabled, self.selected, radius);
            let size = (rect.w.min(rect.h) * 0.5).clamp(14.0, 40.0);
            ui.paint.icon(self.icon, look.face, size, look.ink);
        });
        ui.tooltip(&response, self.tooltip);
        response
    }
}

/// Handles the interaction of a button. The second value is its size: it gives
/// way under the finger and springs back.
fn touch(ui: &mut Ui, id: Id, rect: Rect, enabled: bool) -> (Response, f32) {
    /// How much smaller a button gets, in logical pixels.
    const GIVE: f32 = 5.0;
    let response = ui.interact(id, rect, if enabled { Sense::Click } else { Sense::Hover });
    if response.clicked {
        ui.cue(SoundCue::Click);
    }
    let spring = if response.held {
        Spring::SNAPPY
    } else {
        Spring::BOUNCY
    };
    let squeeze = ui.spring(id, 3, f32::from(response.held), spring);
    let give = (GIVE / rect.w.max(rect.h).max(1.0)).min(0.09);
    (response, 1.0 - give * squeeze)
}

struct KeyLook {
    /// Where the content goes; moves with the key.
    face: Rect,
    ink: Color,
}

/// Draws the body of a button.
fn key(
    ui: &mut Ui,
    response: Response,
    kind: ButtonKind,
    enabled: bool,
    selected: bool,
    radius: Option<f32>,
) -> KeyLook {
    let Response { id, rect, .. } = response;
    let hover = ui.animate(id, 0, f32::from(response.hovered && enabled), 16.0);
    let press = ui.animate(
        id,
        1,
        f32::from(response.held),
        if response.held { 45.0 } else { 14.0 },
    );
    let glow = ui.animate(id, 2, f32::from(selected), 14.0);
    // One button may turn into another, as Start into Stop.
    let brass = ui.animate(id, 4, f32::from(kind == ButtonKind::Primary), 14.0);
    let red = ui.animate(id, 5, f32::from(kind == ButtonKind::Danger), 14.0);
    let t = ui.theme.clone();
    let radius = radius.unwrap_or(t.radius_control.min(rect.h * 0.3));

    if kind == ButtonKind::Ghost {
        let fill = 0.10 * hover + 0.10 * press + 0.10 * glow;
        ui.paint.rect(rect, radius, Color::WHITE.alpha(fill));
        let ink = t
            .text_dim
            .mix(t.text, hover.max(press))
            .mix(t.accent_light, glow);
        let ink = if enabled {
            ink
        } else {
            t.text_faint.alpha(0.6)
        };
        let face = rect.translate(vec2(0.0, press));
        return KeyLook { face, ink };
    }

    let blend = |neutral: Color, primary: Color, danger: Color| {
        neutral.mix(primary, brass).mix(danger, red)
    };
    let top = blend(t.raised_top, t.accent_light.mix(t.accent, 0.35), t.danger);
    let bottom = blend(t.raised_bottom, t.accent_dark, t.danger_dark);
    let lip = blend(t.raised_lip, t.accent_lip, t.danger_lip);
    let ink = blend(t.text, t.on_accent, Color::hex(0xfff3ee));
    if !enabled {
        // A dead key: flush with the panel, with no travel left.
        let face = rect.inset_ltrb(0.0, TRAVEL * 0.5, 0.0, TRAVEL * 0.5);
        ui.paint.rect(face, radius, t.raised_bottom.alpha(0.45));
        ui.paint.border(face, radius, 1.0, Color::WHITE.alpha(0.05));
        return KeyLook {
            face,
            ink: t.text_faint.alpha(0.75),
        };
    }

    let sink = press * (TRAVEL - 1.0);
    let face = Rect::new(rect.x, rect.y + sink, rect.w, rect.h - TRAVEL);
    let body = Rect::new(rect.x, face.y, rect.w, rect.bottom() - face.y);
    // The contact shadow tightens as the key goes down.
    ui.paint.shadow(
        body.translate(vec2(0.0, 3.0 - 2.0 * press))
            .inset_xy(1.0, 0.0),
        radius,
        7.0 - 3.0 * press,
        t.shadow.alpha(0.42),
    );
    if glow > 0.01 {
        ui.paint
            .shadow(body, radius, 9.0, t.accent.alpha(0.35 * glow));
    }
    ui.paint.rect(body, radius, lip);
    let light = 0.10 * hover;
    let dark = 0.16 * press;
    let shade = |c: Color| c.mix(Color::WHITE, light).mix(Color::BLACK, dark);
    let (top, bottom, ink) = if kind == ButtonKind::Secondary {
        // Selected neutral keys are pushed in and lit from behind.
        (
            top.mix(t.accent_lip, 0.55 * glow),
            bottom.mix(t.accent_lip, 0.75 * glow),
            ink.mix(t.accent_light, glow),
        )
    } else {
        (top, bottom, ink)
    };
    ui.paint.gradient(face, radius, shade(top), shade(bottom));
    ui.paint
        .border(face, radius, 1.0, Color::WHITE.alpha(0.10 + 0.05 * hover));
    if glow > 0.01 {
        ui.paint
            .border(face, radius, 1.5, t.accent.alpha(0.8 * glow));
    }
    // Light catching the upper bevel.
    let shine = Rect::new(
        face.x + radius * 0.8,
        face.y + 1.0,
        face.w - radius * 1.6,
        1.0,
    );
    let strength = 0.14 + 0.28 * brass.max(red);
    ui.paint.rect(
        shine,
        0.5,
        Color::WHITE.alpha(strength * (1.0 - 0.7 * press)),
    );
    KeyLook { face, ink }
}
