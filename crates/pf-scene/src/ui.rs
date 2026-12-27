//! 2D interface draw data. Coordinates are physical pixels, origin top-left.

use bytemuck::{Pod, Zeroable};

/// Straight-alpha sRGB colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);
    pub const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    pub const CLEAR: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Colour from a `0xRRGGBB` literal.
    pub const fn hex(value: u32) -> Self {
        Self::rgb(
            ((value >> 16) & 255) as f32 / 255.0,
            ((value >> 8) & 255) as f32 / 255.0,
            (value & 255) as f32 / 255.0,
        )
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub fn mix(self, other: Color, t: f32) -> Self {
        let f = |a: f32, b: f32| a + (b - a) * t;
        Self::rgba(
            f(self.r, other.r),
            f(self.g, other.g),
            f(self.b, other.b),
            f(self.a, other.a),
        )
    }
}

/// What a quad samples.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiTexture {
    /// No texture: rounded box with gradient, border and soft edge.
    #[default]
    Solid = 0,
    /// Single-channel coverage from the font atlas.
    Font = 1,
    /// RGBA image from the icon atlas rendered by the renderer at start-up.
    Icon = 2,
    /// Opaque image with rounded corners from the picture atlas, which the
    /// renderer fills on request.
    Picture = 3,
}

/// An instanced, optionally rounded and rotated rectangle.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct UiQuad {
    /// `x, y, width, height` before rotation.
    pub rect: [f32; 4],
    /// `u0, v0, u1, v1`, normalised.
    pub uv: [f32; 4],
    /// Colour at the top edge.
    pub color: [f32; 4],
    /// Colour at the bottom edge.
    pub color2: [f32; 4],
    pub border_color: [f32; 4],
    /// Corner radius in pixels.
    pub radius: f32,
    /// Border width in pixels, drawn inside the rectangle.
    pub border: f32,
    /// Edge blur in pixels; used for drop shadows and glows. The quad fades
    /// from inside `rect` to transparent at its edges.
    pub softness: f32,
    /// Clockwise rotation around the centre, in radians.
    pub rotation: f32,
    /// A [`UiTexture`] value.
    pub texture: u32,
    pub _pad: [u32; 3],
}

/// Scissor rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Consecutive quads sharing a scissor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiBatch {
    /// `None` means the whole target.
    pub clip: Option<ClipRect>,
    pub first_quad: u32,
    pub quad_count: u32,
}

/// A rectangle of the single-channel font atlas that must be uploaded.
#[derive(Clone, Debug)]
pub struct AtlasUpdate {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub pixels: Vec<u8>,
}

/// Side of the square font atlas texture in pixels.
pub const FONT_ATLAS_SIZE: u32 = 2048;

/// The icon atlas is a grid of `ICON_ATLAS_COLUMNS` x `ICON_ATLAS_COLUMNS`
/// square cells. Icon `n` is at column `n % COLUMNS`, row `n / COLUMNS`.
pub const ICON_ATLAS_COLUMNS: u32 = 8;

/// Normalised atlas rectangle of an icon, in [`UiQuad::uv`] order.
pub fn icon_uv(index: u32) -> [f32; 4] {
    let step = 1.0 / ICON_ATLAS_COLUMNS as f32;
    let x = (index % ICON_ATLAS_COLUMNS) as f32 * step;
    let y = (index / ICON_ATLAS_COLUMNS) as f32 * step;
    [x, y, x + step, y + step]
}

/// Size of one picture in the picture atlas, in pixels.
pub const PICTURE_SIZE: (u32, u32) = (384, 216);
pub const PICTURE_ATLAS_COLUMNS: u32 = 5;
pub const PICTURE_ATLAS_ROWS: u32 = 8;
/// Number of pictures that fit into the atlas.
pub const PICTURE_COUNT: u32 = PICTURE_ATLAS_COLUMNS * PICTURE_ATLAS_ROWS;

/// Normalised atlas rectangle of a picture, in [`UiQuad::uv`] order. Half a
/// texel is left out at the edges so that neighbours never show.
pub fn picture_uv(index: u32) -> [f32; 4] {
    let (w, h) = (
        (PICTURE_SIZE.0 * PICTURE_ATLAS_COLUMNS) as f32,
        (PICTURE_SIZE.1 * PICTURE_ATLAS_ROWS) as f32,
    );
    let x = (index % PICTURE_ATLAS_COLUMNS * PICTURE_SIZE.0) as f32;
    let y = (index / PICTURE_ATLAS_COLUMNS % PICTURE_ATLAS_ROWS * PICTURE_SIZE.1) as f32;
    [
        (x + 0.5) / w,
        (y + 0.5) / h,
        (x + PICTURE_SIZE.0 as f32 - 0.5) / w,
        (y + PICTURE_SIZE.1 as f32 - 0.5) / h,
    ]
}

/// Interface output for one frame, drawn in order over the 3D scene.
#[derive(Clone, Debug, Default)]
pub struct UiFrame {
    pub quads: Vec<UiQuad>,
    pub batches: Vec<UiBatch>,
    pub atlas_updates: Vec<AtlasUpdate>,
}
