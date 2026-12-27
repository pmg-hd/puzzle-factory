//! Converts shapes, text and icons in logical pixels into quads.

use crate::font::{Align, Fonts, ImageQuad, TextLayout, TextStyle, VAlign};
use crate::geom::{Axis, Rect};
use crate::icons::Icon;
use crate::ui::layer;
use glam::{Vec2, vec2};
use pf_scene::ui::{UiBatch, icon_uv, picture_uv};
use pf_scene::{ClipRect, Color, UiFrame, UiQuad, UiTexture};

/// Quads of one layer.
#[derive(Default)]
struct DrawList {
    quads: Vec<UiQuad>,
    batches: Vec<UiBatch>,
}

/// Drawing interface. Coordinates are logical pixels; axis-aligned shapes are
/// snapped to whole physical pixels to stay crisp.
pub struct Painter {
    pub fonts: Fonts,
    pub(crate) scale: f32,
    screen: Rect,
    /// Sorted by layer number.
    layers: Vec<(u16, DrawList)>,
    layer: u16,
    clip: Clip,
    alpha: f32,
    transform: Transform,
    /// Opacity and transform that every layer starts with.
    base: (f32, Transform),
    /// Used again for every line of text.
    images: Vec<ImageQuad>,
}

/// Area that drawing is limited to.
#[derive(Clone, Copy, Default)]
pub(crate) struct Clip {
    /// As laid out, in logical pixels.
    area: Option<Rect>,
    /// Where that is on the screen, in physical pixels.
    scissor: Option<Rect>,
}

/// Scale, then offset and then a turn for everything drawn, in physical
/// pixels.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Transform {
    scale: f32,
    offset: Vec2,
    /// Clockwise around a point, in radians.
    turn: f32,
    pivot: Vec2,
}

impl Transform {
    const NONE: Self = Self {
        scale: 1.0,
        offset: Vec2::ZERO,
        turn: 0.0,
        pivot: Vec2::ZERO,
    };

    /// Where a rectangle in physical pixels ends up before it is turned.
    fn apply(self, rect: [f32; 4]) -> [f32; 4] {
        let [x, y, w, h] = rect.map(|v| v * self.scale);
        [x + self.offset.x, y + self.offset.y, w, h]
    }
}

impl Painter {
    pub(crate) fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            scale: 1.0,
            screen: Rect::default(),
            layers: Vec::new(),
            layer: 0,
            clip: Clip::default(),
            alpha: 1.0,
            transform: Transform::NONE,
            base: (1.0, Transform::NONE),
            images: Vec::new(),
        }
    }

    /// `alpha` and `offset` apply to all layers below the messages.
    pub(crate) fn begin(&mut self, scale: f32, screen: Rect, alpha: f32, offset: Vec2) {
        self.scale = scale;
        self.screen = screen;
        self.layer = 0;
        self.clip = Clip::default();
        let transform = Transform {
            offset: (offset * scale).round(),
            ..Transform::NONE
        };
        self.base = (alpha.clamp(0.0, 1.0), transform);
        (self.alpha, self.transform) = self.base;
        for (_, list) in &mut self.layers {
            list.quads.clear();
            list.batches.clear();
        }
        self.fonts.begin_frame(scale);
    }

    pub(crate) fn finish(&mut self, frame: &mut UiFrame) {
        frame.quads.clear();
        frame.batches.clear();
        frame.atlas_updates.clear();
        for (_, list) in &self.layers {
            let base = frame.quads.len() as u32;
            frame.quads.extend_from_slice(&list.quads);
            frame.batches.extend(list.batches.iter().map(|b| UiBatch {
                first_quad: b.first_quad + base,
                ..*b
            }));
        }
        self.fonts.take_updates(&mut frame.atlas_updates);
    }

    /// Switches layers and returns the previous state for [`Self::restore`].
    pub(crate) fn enter_layer(&mut self, layer: u16) -> PaintState {
        let saved = self.save();
        self.layer = layer;
        self.clip = Clip::default();
        (self.alpha, self.transform) = if layer < layer::CURTAIN {
            self.base
        } else {
            (1.0, Transform::NONE)
        };
        saved
    }

    fn save(&self) -> PaintState {
        PaintState {
            layer: self.layer,
            clip: self.clip,
            alpha: self.alpha,
            transform: self.transform,
        }
    }

    pub(crate) fn restore(&mut self, saved: PaintState) {
        self.layer = saved.layer;
        self.clip = saved.clip;
        self.alpha = saved.alpha;
        self.transform = saved.transform;
    }

    /// Scales everything drawn from now on around `pivot` and moves it by
    /// `offset`, on top of what is in force. Returns what that was, for
    /// [`Self::set_transform`]. Clips made before stay
    /// where they are.
    pub(crate) fn transform(&mut self, offset: Vec2, pivot: Vec2, scale: f32) -> Transform {
        let saved = self.transform;
        let shift = (offset + pivot * (1.0 - scale)) * self.scale;
        self.transform = Transform {
            scale: saved.scale * scale,
            offset: saved.offset + shift * saved.scale,
            ..saved
        };
        if self.transform.scale == 1.0 {
            // Text that only moves stays sharp on whole pixels.
            self.transform.offset = self.transform.offset.round();
        }
        saved
    }

    /// Turns everything drawn from now on clockwise around `pivot`, together
    /// with whatever is drawn inside. Clips are not turned. Returns what was in
    /// force, for [`Self::set_transform`].
    pub(crate) fn turn(&mut self, pivot: Vec2, angle: f32) -> Transform {
        let saved = self.transform;
        self.transform.pivot = pivot * self.scale * saved.scale + saved.offset;
        self.transform.turn = angle;
        saved
    }

    pub(crate) fn set_transform(&mut self, transform: Transform) {
        self.transform = transform;
    }

    /// Limits drawing to `rect` within the current clip. Undo with
    /// [`Self::set_clip`] and the returned value.
    pub(crate) fn push_clip(&mut self, rect: Rect) -> Clip {
        let saved = self.clip;
        let [x, y, w, h] = self.transform.apply(self.exact(rect));
        let seen = Rect::new(x, y, w, h);
        let within = |outer: Option<Rect>, inner: Rect| {
            Some(outer.map_or(inner, |outer| outer.intersect(inner)))
        };
        self.clip = Clip {
            area: within(saved.area, rect),
            scissor: within(saved.scissor, seen),
        };
        saved
    }

    pub(crate) fn set_clip(&mut self, clip: Clip) {
        self.clip = clip;
    }

    /// Visible area at this point.
    pub fn clip(&self) -> Rect {
        self.clip.area.unwrap_or(self.screen).intersect(self.screen)
    }

    /// Multiplies the opacity of everything drawn by `f`.
    pub fn faded(&mut self, alpha: f32, f: impl FnOnce(&mut Painter)) {
        let saved = self.fade(alpha);
        f(self);
        self.alpha = saved;
    }

    pub(crate) fn fade(&mut self, alpha: f32) -> f32 {
        let saved = self.alpha;
        self.alpha *= alpha.clamp(0.0, 1.0);
        saved
    }

    pub(crate) fn set_fade(&mut self, alpha: f32) {
        self.alpha = alpha;
    }

    /// Adds a quad given in physical pixels.
    pub fn quad(&mut self, mut quad: UiQuad) {
        for color in [&mut quad.color, &mut quad.color2, &mut quad.border_color] {
            color[3] *= self.alpha;
        }
        if self.transform != Transform::NONE {
            let scale = self.transform.scale;
            quad.rect = self.transform.apply(quad.rect);
            quad.radius *= scale;
            quad.softness *= scale;
            if quad.border > 0.0 {
                quad.border = (quad.border * scale).max(1.0);
            }
            let Transform { turn, pivot, .. } = self.transform;
            if turn != 0.0 {
                let [x, y, w, h] = quad.rect;
                let half = vec2(w, h) * 0.5;
                let away = vec2(x, y) + half - pivot;
                let corner = pivot + Vec2::from_angle(turn).rotate(away) - half;
                quad.rect = [corner.x, corner.y, w, h];
                quad.rotation += turn;
            }
        }
        let ink = quad.color[3].max(quad.color2[3]).max(quad.border_color[3]);
        if ink <= 0.002 || quad.rect[2] <= 0.0 || quad.rect[3] <= 0.0 {
            return;
        }
        let bounds = {
            let [x, y, w, h] = quad.rect;
            let r = Rect::new(x, y, w, h);
            if quad.rotation == 0.0 {
                r
            } else {
                Rect::from_center(r.center(), Vec2::splat(r.size().length()))
            }
        };
        // Scissors outside the render target are invalid, so stay within it.
        let target = Rect::from_min_max(Vec2::ZERO, self.screen.max() * self.scale);
        let scissor = self.clip.scissor.map(|s| s.intersect(target));
        if !bounds.intersects(scissor.unwrap_or(target)) {
            return;
        }
        let clip = scissor.map(|scissor| {
            let (min, max) = (scissor.min().round(), scissor.max().round());
            let size = (max - min).max(Vec2::ZERO);
            ClipRect {
                x: min.x as i32,
                y: min.y as i32,
                w: size.x as i32,
                h: size.y as i32,
            }
        });
        if clip.is_some_and(|c| c.w == 0 || c.h == 0) {
            return;
        }
        let index = match self
            .layers
            .binary_search_by_key(&self.layer, |(layer, _)| *layer)
        {
            Ok(index) => index,
            Err(index) => {
                self.layers.insert(index, (self.layer, DrawList::default()));
                index
            }
        };
        let list = &mut self.layers[index].1;
        match list.batches.last_mut() {
            Some(batch) if batch.clip == clip => batch.quad_count += 1,
            _ => list.batches.push(UiBatch {
                clip,
                first_quad: list.quads.len() as u32,
                quad_count: 1,
            }),
        }
        list.quads.push(quad);
    }

    /// Physical rectangle snapped to pixels.
    fn snap(&self, r: Rect) -> [f32; 4] {
        let min = (r.min() * self.scale).round();
        let max = (r.max() * self.scale).round();
        [min.x, min.y, max.x - min.x, max.y - min.y]
    }

    /// Physical rectangle at its exact position, for things that move.
    fn exact(&self, r: Rect) -> [f32; 4] {
        [r.x, r.y, r.w, r.h].map(|v| v * self.scale)
    }

    /// Line width in physical pixels, never thinner than one.
    fn hairline(&self, width: f32) -> f32 {
        (width * self.scale).round().max(1.0)
    }

    pub fn rect(&mut self, r: Rect, radius: f32, color: Color) {
        self.gradient(r, radius, color, color);
    }

    /// Rounded box with a vertical gradient.
    pub fn gradient(&mut self, r: Rect, radius: f32, top: Color, bottom: Color) {
        self.quad(UiQuad {
            rect: self.snap(r),
            color: rgba(top),
            color2: rgba(bottom),
            radius: radius * self.scale,
            ..Default::default()
        });
    }

    /// Outline drawn inside the rectangle.
    pub fn border(&mut self, r: Rect, radius: f32, width: f32, color: Color) {
        self.quad(UiQuad {
            rect: self.snap(r),
            color: rgba(color.alpha(0.0)),
            color2: rgba(color.alpha(0.0)),
            border_color: rgba(color),
            border: self.hairline(width),
            radius: radius * self.scale,
            ..Default::default()
        });
    }

    /// Soft shadow or glow of a rounded box: half intensity at its edge,
    /// fading out over `blur` pixels.
    pub fn shadow(&mut self, r: Rect, radius: f32, blur: f32, color: Color) {
        self.quad(UiQuad {
            rect: self.exact(r.expand(blur)),
            color: rgba(color),
            color2: rgba(color),
            radius: (radius + blur) * self.scale,
            softness: 2.0 * blur * self.scale,
            ..Default::default()
        });
    }

    pub fn circle(&mut self, center: Vec2, radius: f32, color: Color) {
        self.circle_gradient(center, radius, color, color);
    }

    pub fn circle_gradient(&mut self, center: Vec2, radius: f32, top: Color, bottom: Color) {
        self.quad(UiQuad {
            rect: self.exact(Rect::from_center(center, Vec2::splat(2.0 * radius))),
            color: rgba(top),
            color2: rgba(bottom),
            radius: radius * self.scale,
            ..Default::default()
        });
    }

    /// Circle outline; `radius` is measured to its outer edge.
    pub fn ring(&mut self, center: Vec2, radius: f32, width: f32, color: Color) {
        self.quad(UiQuad {
            rect: self.exact(Rect::from_center(center, Vec2::splat(2.0 * radius))),
            color: rgba(color.alpha(0.0)),
            color2: rgba(color.alpha(0.0)),
            border_color: rgba(color),
            border: (width * self.scale).max(1.0),
            radius: radius * self.scale,
            ..Default::default()
        });
    }

    /// Straight line with round ends.
    pub fn line(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        let width = width.max(1.0 / self.scale);
        let delta = b - a;
        let size = vec2(delta.length() + width, width);
        self.quad(UiQuad {
            rect: self.exact(Rect::from_center((a + b) * 0.5, size)),
            color: rgba(color),
            color2: rgba(color),
            radius: width * 0.5 * self.scale,
            rotation: delta.y.atan2(delta.x),
            ..Default::default()
        });
    }

    /// Connected lines. Joints of translucent lines are slightly denser.
    pub fn polyline(&mut self, points: &[Vec2], closed: bool, width: f32, color: Color) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], width, color);
        }
        if closed && points.len() > 2 {
            self.line(points[points.len() - 1], points[0], width, color);
        }
    }

    /// Circular arc, clockwise from `start` to `end` in radians, zero pointing
    /// right. `radius` is measured to the middle of the line.
    pub fn arc(
        &mut self,
        center: Vec2,
        radius: f32,
        start: f32,
        end: f32,
        width: f32,
        color: Color,
    ) {
        let sweep = (end - start).abs();
        // Keep the deviation from the true arc below a fifth of a pixel.
        let radius_px = (radius * self.scale).max(1.0);
        let step = (8.0 * 0.2 / radius_px).sqrt().clamp(0.02, 0.5);
        let segments = (sweep / step).ceil().clamp(1.0, 256.0) as usize;
        let point = |i: usize| {
            center + Vec2::from_angle(start + (end - start) * i as f32 / segments as f32) * radius
        };
        for i in 0..segments {
            self.line(point(i), point(i + 1), width, color);
        }
    }

    /// Fades an edge of a scrolled area into `color`. `edge` tells which side:
    /// `false` for left or top, `true` for right or bottom.
    pub(crate) fn edge_fade(&mut self, r: Rect, axis: Axis, edge: bool, color: Color) {
        match axis {
            Axis::Vertical => {
                let (top, bottom) = if edge { (0.0, color.a) } else { (color.a, 0.0) };
                self.gradient(r, 0.0, color.alpha(top), color.alpha(bottom));
            }
            // Gradients only run vertically, so turn the quad on its side.
            Axis::Horizontal => {
                let turned = Rect::from_center(r.center(), vec2(r.h, r.w));
                let (top, bottom) = if edge { (color.a, 0.0) } else { (0.0, color.a) };
                self.quad(UiQuad {
                    rect: self.exact(turned),
                    color: rgba(color.alpha(top)),
                    color2: rgba(color.alpha(bottom)),
                    rotation: std::f32::consts::FRAC_PI_2,
                    ..Default::default()
                });
            }
        }
    }

    /// Picture from the icon atlas rendered by the renderer.
    pub fn thumbnail(&mut self, r: Rect, index: u32, tint: Color) {
        self.quad(UiQuad {
            rect: self.snap(r),
            uv: icon_uv(index),
            color: rgba(tint),
            color2: rgba(tint),
            texture: UiTexture::Icon as u32,
            ..Default::default()
        });
    }

    /// Picture from the picture atlas of the renderer, with rounded corners.
    pub fn picture(&mut self, r: Rect, radius: f32, index: u32, tint: Color) {
        self.quad(UiQuad {
            rect: self.snap(r),
            uv: picture_uv(index),
            color: rgba(tint),
            color2: rgba(tint),
            radius: radius * self.scale,
            texture: UiTexture::Picture as u32,
            ..Default::default()
        });
    }

    /// Built-in icon centred in a rectangle, `size` logical pixels wide.
    pub fn icon(&mut self, icon: Icon, r: Rect, size: f32, color: Color) {
        self.icon_rotated(icon, r, size, 0.0, color);
    }

    pub fn icon_rotated(&mut self, icon: Icon, r: Rect, size: f32, rotation: f32, color: Color) {
        let center = r.center() * self.scale;
        if let Some(image) = self
            .fonts
            .icon_quad(icon, size * self.scale, center.x, center.y)
        {
            self.quad(UiQuad {
                rect: image.rect,
                uv: image.uv,
                color: rgba(color),
                color2: rgba(color),
                rotation,
                texture: UiTexture::Font as u32,
                ..Default::default()
            });
        }
    }

    /// Draws text in a rectangle and returns the area it covers.
    pub fn text(&mut self, r: Rect, text: &str, style: &TextStyle) -> Rect {
        if text.is_empty() {
            return Rect {
                w: 0.0,
                h: 0.0,
                ..r
            };
        }
        let layout = self.fonts.layout(text, style, r.w);
        self.text_layout(r, &layout, style)
    }

    /// Draws text that is already laid out.
    pub fn text_layout(&mut self, r: Rect, layout: &TextLayout, style: &TextStyle) -> Rect {
        let height = layout.height();
        let top = match style.valign {
            VAlign::Top => r.y,
            VAlign::Middle => r.y + (r.h - height) * 0.5,
            VAlign::Bottom => r.bottom() - height,
        };
        let mut left_edge = f32::MAX;
        // Capitals are centred in the line, which looks centred in buttons.
        let cap = self.fonts.cap_height(style.font) * layout.size;
        let clip = self.clip();
        for index in 0..layout.lines.len() {
            let line_top = top + index as f32 * layout.line_height;
            let width = layout.lines[index].width;
            let x = match style.align {
                Align::Left => r.x,
                Align::Center => r.x + (r.w - width) * 0.5,
                Align::Right => r.right() - width,
            };
            left_edge = left_edge.min(x);
            let is_in_place = self.transform == Transform::NONE;
            if is_in_place
                && (line_top > clip.bottom() || line_top + 2.0 * layout.line_height < clip.y)
            {
                continue;
            }
            let baseline = line_top + (layout.line_height + cap) * 0.5;
            if let Some(shadow) = style.shadow {
                let drop = (layout.size * 0.05).max(1.0 / self.scale);
                self.text_line(
                    layout,
                    index,
                    style,
                    vec2(x, baseline + drop),
                    shadow,
                    shadow,
                    cap,
                );
            }
            let color = style.color.unwrap_or(Color::WHITE);
            let bottom = style.color_bottom.unwrap_or(color);
            self.text_line(layout, index, style, vec2(x, baseline), color, bottom, cap);
        }
        Rect::new(left_edge, top, layout.width, height)
    }

    fn text_line(
        &mut self,
        layout: &TextLayout,
        line: usize,
        style: &TextStyle,
        origin: Vec2,
        top: Color,
        bottom: Color,
        cap: f32,
    ) {
        let origin = origin * self.scale;
        let cap_top = origin.y - cap * self.scale;
        let mut images = std::mem::take(&mut self.images);
        self.fonts
            .line_quads(layout, line, style.font, origin.x, origin.y, |image| {
                images.push(image)
            });
        // The gradient spans the capitals, not each glyph on its own.
        let cap_px = (cap * self.scale).max(1.0);
        let shade = |y: f32| {
            let t = (y - cap_top) / cap_px;
            rgba(top.mix(bottom, t.clamp(0.0, 1.0)))
        };
        for image in images.drain(..) {
            self.quad(UiQuad {
                rect: image.rect,
                uv: image.uv,
                color: shade(image.rect[1]),
                color2: shade(image.rect[1] + image.rect[3]),
                texture: UiTexture::Font as u32,
                ..Default::default()
            });
        }
        self.images = images;
    }
}

/// Saved drawing state. See [`Painter::enter_layer`].
pub(crate) struct PaintState {
    layer: u16,
    clip: Clip,
    alpha: f32,
    transform: Transform,
}

fn rgba(c: Color) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}
