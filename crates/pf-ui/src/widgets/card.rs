//! Selectable tiles and the part cards of the palette.

use crate::font::TextStyle;
use crate::geom::Rect;
use crate::icons::Icon;
use crate::motion::Spring;
use crate::ui::{Response, Sense, SoundCue, Ui};
use glam::{Vec2, vec2};
use pf_scene::Color;
use std::hash::Hash;

impl Ui {
    /// Raised tile that can be clicked; draw the content on top of it. The
    /// first value is the response, the second the area for the content, which
    /// moves a little when the tile is pressed. One that is not `enabled` looks
    /// that way but still reports clicks, so that the owner can say why.
    pub fn tile(
        &mut self,
        key: impl Hash,
        rect: Rect,
        selected: bool,
        enabled: bool,
    ) -> (Response, Rect) {
        let id = self.claim(key);
        let response = self.interact(id, rect, Sense::Click);
        if response.clicked && enabled {
            self.cue(SoundCue::Click);
        }
        let face = self.tile_body(&response, selected, enabled);
        (response, face)
    }

    fn tile_body(&mut self, response: &Response, selected: bool, enabled: bool) -> Rect {
        let (id, rect) = (response.id, response.rect);
        let over = f32::from(response.hovered && enabled);
        let lift = self.spring(id, 0, over, Spring::SNAPPY).max(0.0);
        let press = self.spring(id, 1, f32::from(response.held), Spring::SNAPPY);
        let glow = self.animate(id, 2, f32::from(selected), 16.0);
        let t = self.theme.clone();
        let radius = t.radius_control;
        let face = rect.translate(vec2(0.0, 2.0 * press - 2.5 * lift * (1.0 - press)));
        let p = &mut self.paint;
        if enabled {
            let drop = face.translate(vec2(0.0, 3.0 + 2.0 * lift - 2.0 * press));
            p.shadow(drop, radius, 6.0 + 4.0 * lift, Color::BLACK.alpha(0.34));
        }
        if glow > 0.01 {
            p.shadow(face, radius, 10.0, t.accent.alpha(0.42 * glow));
        }
        let light = 0.07 * lift - 0.06 * press;
        let shade = |c: Color| {
            let c = if light >= 0.0 {
                c.mix(Color::WHITE, light)
            } else {
                c.mix(Color::BLACK, -light)
            };
            c.mix(t.accent_dark, 0.14 * glow)
                .alpha(if enabled { 1.0 } else { 0.5 })
        };
        p.gradient(
            face,
            radius,
            shade(Color::hex(0x3a3f46)),
            shade(Color::hex(0x262a2f)),
        );
        p.border(face, radius, 1.0, Color::WHITE.alpha(0.09 + 0.06 * lift));
        if glow > 0.01 {
            p.border(face, radius, 2.0, t.accent.alpha(glow));
        }
        face
    }
}

/// Card of a part in the palette: picture, name and how many are left. It can
/// be clicked, or dragged out into the world; see [`Ui::drag_out`].
#[must_use]
pub struct PartCard<'a> {
    name: &'a str,
    icon: u32,
    payload: u64,
    count: Option<u32>,
    selected: bool,
    locked: bool,
    show_name: bool,
}

impl<'a> PartCard<'a> {
    /// `icon` is the index in the icon atlas. `payload` is handed back in
    /// [`crate::DragOut::payload`] and identifies the card.
    pub fn new(name: &'a str, icon: u32, payload: u64) -> Self {
        Self {
            name,
            icon,
            payload,
            count: None,
            selected: false,
            locked: false,
            show_name: true,
        }
    }

    /// Remaining number; at zero the card is disabled.
    pub fn count(mut self, count: u32) -> Self {
        self.count = Some(count);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// Leaves out the name; it is then shown as a tooltip.
    pub fn picture_only(mut self) -> Self {
        self.show_name = false;
        self
    }

    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let id = ui.claim(("part card", self.payload));
        let enabled = !self.locked && self.count != Some(0);
        let sense = if enabled {
            Sense::DragOut(self.payload)
        } else {
            Sense::Hover
        };
        let response = ui.interact(id, rect, sense);
        if response.clicked {
            ui.cue(SoundCue::Click);
        }
        let taken = ui.animate(id, 3, f32::from(response.dragging), 16.0);
        let face = ui.tile_body(&response, self.selected, enabled);
        let over = f32::from(response.hovered && enabled);
        let hover = ui.spring(id, 0, over, Spring::SNAPPY);
        // One that was taken or came back is noticed at the number, and one
        // that came back at the whole card as well.
        let count = u64::from(self.count.unwrap_or_default());
        let pop = ui.bump(id, 4, count);
        let more = ui.rise(id, 5, count, 0.45);
        let t = ui.theme.clone();
        let mut content = face.inset(6.0);
        if self.show_name {
            const SHRINK: f32 = 0.85;
            let size = (rect.w * 0.125).clamp(12.0, 15.0);
            let ink = if enabled { t.text } else { t.text_faint };
            let mut style = TextStyle::new(size).color(ink).centered().fit(SHRINK);
            let mut height = size * 1.55;
            // Every part has to be readable without hovering, so long names
            // take a second line.
            if ui
                .measure(self.name, &TextStyle::new(size * SHRINK), f32::MAX)
                .x
                > content.w
            {
                style = TextStyle {
                    size: size * 0.92,
                    ..style
                }
                .wrap()
                .max_lines(2)
                .line_height(1.08);
                height = size * 2.1;
            }
            let label = content.cut_bottom(height);
            ui.label(label.translate(vec2(0.0, 1.0)), self.name, style);
            content.cut_bottom(2.0);
        }
        ui.well(content, t.radius_small);
        // A pool of light behind the picture lifts it off the dark well.
        let picture = content.square();
        ui.paint.shadow(
            Rect::from_center(picture.center(), Vec2::splat(picture.w * 0.22)),
            picture.w * 0.11,
            picture.w * 0.34,
            Color::hex(0xcfd8e6).alpha(0.15 + 0.10 * hover),
        );
        let fade = if enabled { 1.0 - 0.6 * taken } else { 0.28 };
        let zoom = picture.w * (0.03 - 0.035 * hover);
        let size = if more > 0.0 { 1.0 + 0.6 * pop } else { 1.0 };
        ui.zoomed(picture.center(), size, |ui| {
            ui.paint
                .thumbnail(picture.inset(zoom), self.icon, Color::WHITE.alpha(fade));
        });
        if more > 0.0 {
            let glow = t.accent_light.alpha(0.9 * more);
            ui.paint.border(face, t.radius_control, 2.0, glow);
        }
        if self.locked {
            ui.paint.icon(
                Icon::Lock,
                content,
                (picture.w * 0.4).clamp(18.0, 40.0),
                t.text_dim,
            );
        } else if let Some(count) = self.count {
            let corner = vec2(face.right() - 14.0, face.y + 14.0);
            ui.zoomed(corner, 1.0 + 1.6 * pop, |ui| {
                ui.count_badge(corner, count);
            });
        }
        if !self.show_name {
            ui.tooltip(&response, self.name);
        }
        response
    }
}
