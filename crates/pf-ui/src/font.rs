//! Font loading, shaping, line breaking and glyph rasterisation.

use crate::atlas::{Atlas, Slot};
use crate::icons::Icon;
use anyhow::{Context, Result};
use pf_scene::AssetSource;
use pf_scene::Color;
use pf_scene::ui::{AtlasUpdate, FONT_ATLAS_SIZE};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use swash::scale::{Render, ScaleContext, Source};
use swash::shape::ShapeContext;
use swash::zeno::{Format, Vector};
use swash::{CacheKey, FontRef};

/// The typefaces of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Font {
    #[default]
    Regular,
    Bold,
    /// Large titles.
    Display,
}

/// Horizontal text alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical text alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VAlign {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// How a piece of text is set. Starts as a single left-aligned, vertically
/// centred line; the builder methods change that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub font: Font,
    pub size: f32,
    /// `None` uses the theme's text colour.
    pub color: Option<Color>,
    /// Colour at the bottom of every line, for a vertical gradient.
    pub color_bottom: Option<Color>,
    pub align: Align,
    pub valign: VAlign,
    /// Break lines at the rectangle's width and where the text has a line
    /// break. Without it everything is on one line.
    pub wrap: bool,
    /// Lines beyond this are dropped and the last one ends in an ellipsis.
    pub max_lines: usize,
    /// Shrink a single line to this fraction of its size before cutting it.
    pub min_fit: f32,
    /// Line height as a multiple of the size.
    pub line_height: f32,
    /// Extra space between letters, as a fraction of the size.
    pub tracking: f32,
    /// Digits of equal width, for timers and counters.
    pub tabular: bool,
    /// Drop shadow colour.
    pub shadow: Option<Color>,
}

impl TextStyle {
    pub const fn new(size: f32) -> Self {
        Self {
            font: Font::Regular,
            size,
            color: None,
            color_bottom: None,
            align: Align::Left,
            valign: VAlign::Middle,
            wrap: false,
            max_lines: usize::MAX,
            min_fit: 1.0,
            line_height: 1.35,
            tracking: 0.0,
            tabular: false,
            shadow: None,
        }
    }

    pub const fn font(self, font: Font) -> Self {
        Self { font, ..self }
    }

    pub const fn bold(self) -> Self {
        self.font(Font::Bold)
    }

    pub const fn display(self) -> Self {
        Self {
            font: Font::Display,
            line_height: 1.1,
            ..self
        }
    }

    pub const fn color(self, color: Color) -> Self {
        Self {
            color: Some(color),
            ..self
        }
    }

    pub const fn gradient(self, top: Color, bottom: Color) -> Self {
        Self {
            color: Some(top),
            color_bottom: Some(bottom),
            ..self
        }
    }

    pub const fn align(self, align: Align) -> Self {
        Self { align, ..self }
    }

    pub const fn valign(self, valign: VAlign) -> Self {
        Self { valign, ..self }
    }

    pub const fn centered(self) -> Self {
        self.align(Align::Center)
    }

    pub const fn right(self) -> Self {
        self.align(Align::Right)
    }

    pub const fn top(self) -> Self {
        self.valign(VAlign::Top)
    }

    pub const fn wrap(self) -> Self {
        Self { wrap: true, ..self }
    }

    pub const fn max_lines(self, max_lines: usize) -> Self {
        Self { max_lines, ..self }
    }

    /// Limits the lines to what fits a height; there is always one.
    pub fn within(self, height: f32) -> Self {
        // Tolerate rounding, as when a height was measured before.
        let lines = height / (self.size * self.line_height) + 0.01;
        self.max_lines(self.max_lines.min(lines.max(1.0) as usize))
    }

    pub const fn fit(self, min_fit: f32) -> Self {
        Self { min_fit, ..self }
    }

    pub const fn line_height(self, line_height: f32) -> Self {
        Self {
            line_height,
            ..self
        }
    }

    pub const fn tracking(self, tracking: f32) -> Self {
        Self { tracking, ..self }
    }

    pub const fn tabular(self) -> Self {
        Self {
            tabular: true,
            ..self
        }
    }

    pub const fn shadow(self, shadow: Color) -> Self {
        Self {
            shadow: Some(shadow),
            ..self
        }
    }
}

/// A positioned glyph in em units.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapedGlyph {
    face: u8,
    id: u16,
    pub advance: f32,
    offset: [f32; 2],
    /// Byte offset of its cluster in the source text.
    pub byte: u32,
}

/// One line of laid out text.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Bytes shown on this line, without the white space it was broken at.
    pub range: Range<usize>,
    /// Width in logical pixels, including the ellipsis.
    pub width: f32,
    pub ellipsis: bool,
    glyphs: Range<usize>,
}

/// Result of [`Fonts::layout`].
#[derive(Clone, Debug)]
pub struct TextLayout {
    pub lines: Vec<Line>,
    /// Width of the longest line.
    pub width: f32,
    pub line_height: f32,
    /// Font size after fitting.
    pub size: f32,
    tracking: f32,
    glyphs: Rc<Vec<ShapedGlyph>>,
}

impl TextLayout {
    pub fn height(&self) -> f32 {
        self.lines.len() as f32 * self.line_height
    }

    pub(crate) fn line_glyphs(&self, line: usize) -> &[ShapedGlyph] {
        &self.glyphs[self.lines[line].glyphs.clone()]
    }

    /// Horizontal position of a byte offset relative to the start of `line`.
    pub fn x_of(&self, line: usize, byte: usize) -> f32 {
        self.line_glyphs(line)
            .iter()
            .take_while(|g| (g.byte as usize) < byte)
            .map(|g| (g.advance + self.tracking) * self.size)
            .sum()
    }

    /// Byte offset of the character boundary closest to `x`.
    pub fn byte_at(&self, line: usize, x: f32) -> usize {
        let mut left = 0.0;
        for glyph in self.line_glyphs(line) {
            let width = (glyph.advance + self.tracking) * self.size;
            if width > 0.0 && x < left + width * 0.5 {
                return glyph.byte as usize;
            }
            left += width;
        }
        self.lines[line].range.end
    }

    /// Line that contains a byte offset.
    pub fn line_of(&self, byte: usize) -> usize {
        self.lines
            .iter()
            .rposition(|l| l.range.start <= byte)
            .unwrap_or(0)
    }
}

struct Face {
    data: Vec<u8>,
    offset: u32,
    key: CacheKey,
    /// Height of capital letters in em units, used to centre text optically.
    cap_height: f32,
}

impl Face {
    fn new(data: Vec<u8>) -> Result<Self> {
        let font = FontRef::from_index(&data, 0).context("not a TrueType or OpenType font")?;
        let metrics = font.metrics(&[]);
        let upem = f32::from(metrics.units_per_em.max(1));
        let cap = if metrics.cap_height > 0.0 {
            metrics.cap_height / upem
        } else {
            0.7
        };
        let (offset, key) = (font.offset, font.key);
        Ok(Self {
            data,
            offset,
            key,
            cap_height: cap,
        })
    }

    fn font(&self) -> FontRef<'_> {
        FontRef {
            data: &self.data,
            offset: self.offset,
            key: self.key,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ShapeKey {
    hash: u64,
    font: Font,
    tabular: bool,
}

struct ShapeEntry {
    text: Box<str>,
    glyphs: Rc<Vec<ShapedGlyph>>,
    last_used: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum ImageKey {
    /// Size in quarter pixels, horizontal position in quarter pixels.
    Glyph {
        face: u8,
        id: u16,
        size: u16,
        sub: u8,
    },
    /// Size in whole pixels.
    Icon { icon: Icon, size: u16 },
}

#[derive(Clone, Copy)]
pub(crate) struct AtlasImage {
    slot: Slot,
    /// Offset from the origin to the image, in texels.
    left: f32,
    top: f32,
}

/// Quad to draw for a glyph or icon, in physical pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ImageQuad {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
}

const FACES: usize = 3;
/// Bigger glyphs are rasterised at this size and magnified.
const MAX_RASTER_PX: f32 = 300.0;
const UNUSED_FRAMES: u64 = 600;

/// The fonts, their glyph cache and the atlas texture.
pub struct Fonts {
    faces: [Face; FACES],
    shape_context: ShapeContext,
    scale_context: ScaleContext,
    shaped: HashMap<ShapeKey, ShapeEntry>,
    images: HashMap<ImageKey, Option<AtlasImage>>,
    atlas: Atlas,
    scale: f32,
    frame: u64,
    overflowed: bool,
    /// The atlas was reset at the start of the previous frame.
    fresh: bool,
    last_reset: u64,
    /// Drops below 1 when a single frame needs more room than the atlas has.
    detail: f32,
}

impl Fonts {
    /// Loads the packaged fonts.
    pub fn load(assets: &dyn AssetSource) -> Result<Self> {
        let read = |name: &str| assets.read(&format!("fonts/{name}.ttf"));
        Self::from_bytes(read("ui_regular")?, read("ui_bold")?, read("display")?)
    }

    pub fn from_bytes(regular: Vec<u8>, bold: Vec<u8>, display: Vec<u8>) -> Result<Self> {
        Self::with_atlas_size(regular, bold, display, FONT_ATLAS_SIZE)
    }

    pub(crate) fn with_atlas_size(
        regular: Vec<u8>,
        bold: Vec<u8>,
        display: Vec<u8>,
        atlas_size: u32,
    ) -> Result<Self> {
        Ok(Self {
            faces: [
                Face::new(regular).context("regular font")?,
                Face::new(bold).context("bold font")?,
                Face::new(display).context("display font")?,
            ],
            shape_context: ShapeContext::new(),
            scale_context: ScaleContext::new(),
            shaped: HashMap::new(),
            images: HashMap::new(),
            atlas: Atlas::new(atlas_size),
            scale: 1.0,
            frame: 0,
            overflowed: false,
            fresh: true,
            last_reset: 0,
            detail: 1.0,
        })
    }

    /// Prepares for a frame drawn at `scale` physical pixels per logical one.
    /// The atlas only ever changes incompatibly here, never while quads that
    /// refer to it are being collected.
    pub(crate) fn begin_frame(&mut self, scale: f32) {
        self.frame += 1;
        if scale != self.scale {
            self.scale = scale;
            self.detail = 1.0;
            self.reset_atlas();
        } else if self.overflowed {
            // An overflow right after a reset means that everything visible
            // does not fit at full resolution.
            if self.fresh {
                self.detail = (self.detail * 0.75).max(0.25);
            }
            self.reset_atlas();
        } else {
            self.fresh = false;
            // Drop images of screens left long ago before room runs out, but
            // not over and over when everything is really in use.
            if self.atlas.fill() > 0.85 && self.frame - self.last_reset > UNUSED_FRAMES {
                self.detail = 1.0;
                self.reset_atlas();
            }
        }
        if self.frame.is_multiple_of(256) {
            let oldest = self.frame.saturating_sub(UNUSED_FRAMES);
            self.shaped.retain(|_, entry| entry.last_used >= oldest);
        }
    }

    fn reset_atlas(&mut self) {
        self.atlas.reset();
        self.images.clear();
        self.overflowed = false;
        self.fresh = true;
        self.last_reset = self.frame;
    }

    /// Uploads the whole atlas again next frame. Call it after the renderer
    /// had to recreate its textures.
    pub fn invalidate_texture(&mut self) {
        self.atlas.invalidate();
    }

    pub(crate) fn take_updates(&mut self, out: &mut Vec<AtlasUpdate>) {
        self.atlas.take_updates(out);
    }

    pub(crate) fn cap_height(&self, font: Font) -> f32 {
        self.faces[font as usize].cap_height
    }

    /// Whether `font` or one of its fallbacks can show a character.
    pub fn supports(&self, c: char) -> bool {
        self.faces.iter().any(|f| f.font().charmap().map(c) != 0)
    }

    fn shape(&mut self, text: &str, font: Font, tabular: bool) -> Rc<Vec<ShapedGlyph>> {
        let key = ShapeKey {
            hash: crate::Id::ROOT.with(text).0,
            font,
            tabular,
        };
        if let Some(entry) = self.shaped.get_mut(&key)
            && *entry.text == *text
        {
            entry.last_used = self.frame;
            return entry.glyphs.clone();
        }
        let mut glyphs = Vec::with_capacity(text.len());
        let mut start = 0;
        let mut run_face = None;
        for (i, c) in text.char_indices() {
            let face = self.face_for(font, c);
            // Line breaks are handled by the layout, so they must not reach
            // the shaper as part of a word.
            let face = if c == '\n' {
                None
            } else {
                face.or(run_face).or(Some(font as u8))
            };
            if face != run_face || c == '\n' {
                self.shape_run(&text[start..i], start, run_face, tabular, &mut glyphs);
                start = i;
                run_face = face;
            }
        }
        self.shape_run(&text[start..], start, run_face, tabular, &mut glyphs);
        let glyphs = Rc::new(glyphs);
        let entry = ShapeEntry {
            text: text.into(),
            glyphs: glyphs.clone(),
            last_used: self.frame,
        };
        self.shaped.insert(key, entry);
        glyphs
    }

    /// First face that has the character. `None` for characters that follow
    /// whatever surrounds them, or that no face has.
    fn face_for(&self, font: Font, c: char) -> Option<u8> {
        if c == ' ' {
            return None;
        }
        [font, Font::Regular, Font::Bold, Font::Display]
            .into_iter()
            .find(|&f| self.faces[f as usize].font().charmap().map(c) != 0)
            .map(|f| f as u8)
    }

    fn shape_run(
        &mut self,
        text: &str,
        base: usize,
        face: Option<u8>,
        tabular: bool,
        out: &mut Vec<ShapedGlyph>,
    ) {
        let Some(face) = face else { return };
        if text.is_empty() {
            return;
        }
        // Ligatures would make caret positions inside them ambiguous.
        let features = [("liga", 0), ("clig", 0), ("tnum", u16::from(tabular))];
        const EM: f32 = 1024.0;
        let mut shaper = self
            .shape_context
            .builder(self.faces[face as usize].font())
            .size(EM)
            .features(features)
            .build();
        shaper.add_str(text);
        shaper.shape_with(|cluster| {
            let byte = (base + cluster.source.start as usize) as u32;
            out.extend(cluster.glyphs.iter().map(|g| ShapedGlyph {
                face,
                id: g.id,
                advance: g.advance / EM,
                offset: [g.x / EM, g.y / EM],
                byte,
            }));
        });
    }

    /// Breaks text into lines. `max_width` is only used by styles that wrap,
    /// fit or limit the text.
    pub fn layout(&mut self, text: &str, style: &TextStyle, max_width: f32) -> TextLayout {
        let one_line;
        let text = if !style.wrap && text.contains('\n') {
            // A space takes as many bytes, so positions remain the same.
            one_line = text.replace('\n', " ");
            &one_line
        } else {
            text
        };
        let glyphs = self.shape(text, style.font, style.tabular);
        let mut size = style.size;
        if !style.wrap && style.min_fit < 1.0 {
            let natural = natural_width(text, &glyphs, style.tracking) * size;
            if natural > max_width {
                size *= (max_width / natural).max(style.min_fit);
            }
        }
        // Tolerate rounding when a rectangle was measured from this very text.
        let limit = if size > 0.0 {
            max_width / size + 1e-3
        } else {
            f32::MAX
        };
        let mut lines = Vec::new();
        let mut first = 0;
        let mut start = 0;
        for paragraph in text.split('\n') {
            let end = start + paragraph.len();
            let count = glyphs[first..]
                .iter()
                .take_while(|g| (g.byte as usize) < end)
                .count();
            let range = first..first + count;
            if style.wrap {
                wrap(
                    text,
                    &glyphs,
                    range.clone(),
                    start..end,
                    limit,
                    style.tracking,
                    &mut lines,
                );
            } else {
                let width = advance(&glyphs[range.clone()], style.tracking);
                lines.push(Line {
                    range: start..end,
                    width,
                    ellipsis: false,
                    glyphs: range,
                });
            }
            first += count;
            start = end + 1;
        }

        let max_lines = style.max_lines.max(1);
        let truncated = lines.len() > max_lines;
        lines.truncate(max_lines);
        let ellipsis_width = {
            let dots = self.shape("…", style.font, false);
            advance(&dots, style.tracking)
        };
        let last = lines.len() - 1;
        for (i, line) in lines.iter_mut().enumerate() {
            let cut = truncated && i == last;
            if cut || (!style.wrap && line.width > limit) {
                shorten(text, &glyphs, line, limit - ellipsis_width, style.tracking);
                line.width += ellipsis_width;
                line.ellipsis = true;
            }
            line.width *= size;
        }
        TextLayout {
            width: lines.iter().map(|l| l.width).fold(0.0, f32::max),
            lines,
            line_height: size * style.line_height,
            size,
            tracking: style.tracking,
            glyphs,
        }
    }

    /// Size of the text when set with `style`.
    pub fn measure(&mut self, text: &str, style: &TextStyle, max_width: f32) -> glam::Vec2 {
        let layout = self.layout(text, style, max_width);
        glam::vec2(layout.width, layout.height())
    }

    /// Emits the quads of one line. `x` and `baseline` are physical pixels.
    pub(crate) fn line_quads(
        &mut self,
        layout: &TextLayout,
        line: usize,
        font: Font,
        x: f32,
        baseline: f32,
        mut emit: impl FnMut(ImageQuad),
    ) {
        let em = layout.size * self.scale;
        let baseline = baseline.round();
        let mut pen = x;
        let ellipsis = if layout.lines[line].ellipsis {
            Some(self.shape("…", font, false))
        } else {
            None
        };
        let tail = ellipsis.as_deref().map_or(&[][..], |g| &g[..]);
        for glyph in layout.line_glyphs(line).iter().chain(tail) {
            let gx = pen + glyph.offset[0] * em;
            let gy = baseline - glyph.offset[1] * em;
            if let Some(quad) = self.glyph_quad(glyph.face, glyph.id, em, gx, gy) {
                emit(quad);
            }
            pen += (glyph.advance + layout.tracking) * em;
        }
    }

    fn glyph_quad(&mut self, face: u8, id: u16, em: f32, x: f32, y: f32) -> Option<ImageQuad> {
        let quarter = ((em * self.detail).min(MAX_RASTER_PX) * 4.0).round();
        if quarter < 4.0 {
            return None;
        }
        // Magnification needed to get from the rasterised to the wanted size.
        // Differences below a quarter pixel are left alone to stay crisp.
        let raster = quarter / 4.0;
        let zoom = if (em - raster).abs() <= 0.125 {
            1.0
        } else {
            em / raster
        };
        let (origin, sub) = if zoom == 1.0 {
            let snapped = (x * 4.0).round() / 4.0;
            (snapped.floor(), ((snapped - snapped.floor()) * 4.0) as u8)
        } else {
            (x, 0)
        };
        let key = ImageKey::Glyph {
            face,
            id,
            size: quarter as u16,
            sub,
        };
        let image = match self.images.get(&key) {
            Some(image) => *image,
            None => {
                let mut scaler = self
                    .scale_context
                    .builder(self.faces[face as usize].font())
                    .size(raster)
                    .hint(false)
                    .build();
                let rendered = Render::new(&[Source::Outline])
                    .format(Format::Alpha)
                    .offset(Vector::new(f32::from(sub) / 4.0, 0.0))
                    .render(&mut scaler, id);
                let image = rendered.map(|i| (i.placement, i.data));
                self.store(key, image)
            }
        }?;
        Some(self.image_quad(image, origin, y, zoom))
    }

    /// Quad for an icon centred on a point, in physical pixels.
    pub(crate) fn icon_quad(
        &mut self,
        icon: Icon,
        size: f32,
        cx: f32,
        cy: f32,
    ) -> Option<ImageQuad> {
        let wanted = size.round().max(1.0);
        let raster = (wanted * self.detail).min(MAX_RASTER_PX).round().max(1.0);
        let zoom = wanted / raster;
        let key = ImageKey::Icon {
            icon,
            size: raster as u16,
        };
        let image = match self.images.get(&key) {
            Some(image) => *image,
            None => {
                let rendered = icon.rasterize(raster as u32);
                self.store(key, Some(rendered))
            }
        }?;
        let (x, y) = ((cx - wanted * 0.5).round(), (cy - wanted * 0.5).round());
        Some(self.image_quad(image, x, y, zoom))
    }

    fn store(
        &mut self,
        key: ImageKey,
        rendered: Option<(zeno::Placement, Vec<u8>)>,
    ) -> Option<AtlasImage> {
        let image = match rendered {
            Some((place, data)) if place.width > 0 && place.height > 0 => {
                let Some(slot) = self.atlas.insert(place.width, place.height, &data) else {
                    // Not remembered, so it is retried after the reset.
                    self.overflowed = true;
                    return None;
                };
                Some(AtlasImage {
                    slot,
                    left: place.left as f32,
                    top: place.top as f32,
                })
            }
            _ => None,
        };
        self.images.insert(key, image);
        image
    }

    fn image_quad(&self, image: AtlasImage, x: f32, y: f32, zoom: f32) -> ImageQuad {
        let AtlasImage { slot, left, top } = image;
        let texel = 1.0 / self.atlas.size() as f32;
        ImageQuad {
            rect: [
                x + left * zoom,
                y - top * zoom,
                slot.w as f32 * zoom,
                slot.h as f32 * zoom,
            ],
            uv: [
                slot.x as f32 * texel,
                slot.y as f32 * texel,
                (slot.x + slot.w) as f32 * texel,
                (slot.y + slot.h) as f32 * texel,
            ],
        }
    }
}

fn advance(glyphs: &[ShapedGlyph], tracking: f32) -> f32 {
    let sum: f32 = glyphs.iter().map(|g| g.advance + tracking).sum();
    // The space after the last letter is not visible.
    if glyphs.is_empty() {
        0.0
    } else {
        sum - tracking
    }
}

fn natural_width(text: &str, glyphs: &[ShapedGlyph], tracking: f32) -> f32 {
    let mut widest = 0.0f32;
    let mut rest = glyphs;
    let mut start = 0;
    for paragraph in text.split('\n') {
        let end = start + paragraph.len();
        let count = rest.iter().take_while(|g| (g.byte as usize) < end).count();
        let (line, tail) = rest.split_at(count);
        widest = widest.max(advance(line, tracking));
        rest = tail;
        start = end + 1;
    }
    widest
}

/// Greedy line breaking at white space and hyphens, or inside words longer than a line.
fn wrap(
    text: &str,
    glyphs: &[ShapedGlyph],
    range: Range<usize>,
    bytes: Range<usize>,
    limit: f32,
    tracking: f32,
    lines: &mut Vec<Line>,
) {
    let is_space = |g: &ShapedGlyph| text[g.byte as usize..].starts_with([' ', '\t']);
    let mut push = |from: usize, to: usize, start: usize, end: usize| {
        // Trailing spaces hang over the edge.
        let mut visible = to;
        while visible > from && is_space(&glyphs[visible - 1]) {
            visible -= 1;
        }
        let end = if visible < to {
            glyphs[visible].byte as usize
        } else {
            end
        };
        lines.push(Line {
            range: start..end,
            width: advance(&glyphs[from..visible], tracking),
            ellipsis: false,
            // Kept so that carets can be placed after trailing spaces.
            glyphs: from..to,
        });
    };
    let mut from = range.start;
    let mut start = bytes.start;
    let mut width = 0.0;
    // Index of the glyph after the last break opportunity.
    let mut breakpoint = None;
    let mut i = range.start;
    while i < range.end {
        let glyph = &glyphs[i];
        let space = is_space(glyph);
        if !space && width + glyph.advance > limit && i > from {
            let next = breakpoint.unwrap_or(i);
            // Never separate the glyphs of one character.
            let next = (from + 1..=next)
                .rev()
                .find(|&n| glyphs[n].byte != glyphs[n - 1].byte)
                .unwrap_or(next);
            let byte = glyphs[next].byte as usize;
            push(from, next, start, byte);
            from = next;
            start = byte;
            width = 0.0;
            breakpoint = None;
            i = next;
            continue;
        }
        width += glyph.advance + tracking;
        i += 1;
        if space || ends_syllable(text, glyph) {
            breakpoint = Some(i).filter(|&b| b < range.end);
        }
    }
    push(from, range.end, start, bytes.end);
}

/// Whether a line may end after this glyph because it is a hyphen inside a
/// compound word, unlike the sign of a number.
fn ends_syllable(text: &str, glyph: &ShapedGlyph) -> bool {
    let (before, after) = text.split_at(glyph.byte as usize);
    after.starts_with('-') && before.ends_with(char::is_alphabetic)
}

/// Drops glyphs from the end of a line until it is at most `limit` wide.
fn shorten(text: &str, glyphs: &[ShapedGlyph], line: &mut Line, limit: f32, tracking: f32) {
    let mut range = line.glyphs.clone();
    let mut width = advance(&glyphs[range.clone()], tracking);
    while !range.is_empty()
        && (width > limit || text[glyphs[range.end - 1].byte as usize..].starts_with(' '))
    {
        range.end -= 1;
        width -= glyphs[range.end].advance + tracking;
    }
    if range.end < line.glyphs.end {
        line.range.end = glyphs[range.end].byte as usize;
    }
    line.width = width.max(0.0);
    line.glyphs = range;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{assets, fonts};

    fn shown<'a>(text: &'a str, layout: &TextLayout) -> Vec<&'a str> {
        layout
            .lines
            .iter()
            .map(|l| &text[l.range.clone()])
            .collect()
    }

    #[test]
    fn wraps_at_spaces_within_the_width() {
        let mut fonts = fonts();
        let text = "Guide the bowling ball into the basket";
        let style = TextStyle::new(16.0).wrap();
        let layout = fonts.layout(text, &style, 120.0);
        assert!(layout.lines.len() >= 3);
        assert!(layout.lines.iter().all(|l| l.width <= 120.5 && !l.ellipsis));
        assert_eq!(shown(text, &layout).join(" "), text);
        assert_eq!(
            layout.height(),
            layout.lines.len() as f32 * layout.line_height
        );
    }

    #[test]
    fn keeps_line_breaks_and_empty_lines() {
        let mut fonts = fonts();
        let text = "Hint:\n\nañadir\n";
        let layout = fonts.layout(text, &TextStyle::new(16.0).wrap(), 500.0);
        assert_eq!(shown(text, &layout), ["Hint:", "", "añadir", ""]);
        assert_eq!(layout.line_of(text.len()), 3);
        assert_eq!(layout.line_of(6), 1);
    }

    #[test]
    fn only_styles_that_wrap_have_several_lines() {
        let mut fonts = fonts();
        let text = "a\nb\n\nc";
        let style = TextStyle::new(16.0);
        let layout = fonts.layout(text, &style, 500.0);
        assert_eq!(shown(text, &layout), [text]);
        assert_eq!(layout.width, fonts.measure("a b  c", &style, 500.0).x);
        let wrapped = style.wrap();
        for (height, lines) in [(0.0, 1), (f32::NAN, 1), (22.0, 1), (43.2, 2), (1e9, 4)] {
            let layout = fonts.layout(text, &wrapped.within(height), 500.0);
            assert_eq!(layout.lines.len(), lines, "{height}");
        }
    }

    #[test]
    fn breaks_words_longer_than_a_line_between_characters() {
        let mut fonts = fonts();
        let text = "ñandúñandúñandúñandú";
        let style = TextStyle::new(16.0).wrap();
        let layout = fonts.layout(text, &style, 50.0);
        assert!(layout.lines.len() > 1);
        assert_eq!(shown(text, &layout).concat(), text);
        // Even without any room there is progress.
        for width in [0.0, -10.0, f32::NAN] {
            let layout = fonts.layout(text, &style, width);
            assert_eq!(shown(text, &layout).concat(), text);
        }
    }

    #[test]
    fn compound_words_break_after_the_hyphen() {
        let mut fonts = fonts();
        let style = TextStyle::new(16.0).wrap();
        let mut lines = |text: &str, width: f32| {
            let layout = fonts.layout(text, &style, width);
            shown(text, &layout).join("|")
        };
        assert_eq!(lines("Robo-Hamster", 80.0), "Robo-|Hamster");
        assert_eq!(lines("Move by -100", 78.0), "Move by|-100");
    }

    #[test]
    fn text_measured_once_fits_its_own_size() {
        let mut fonts = fonts();
        for text in ["Run machine", "AVATAR To Yes", "Máquina de café"] {
            for size in [12.0, 17.0, 33.3] {
                let style = TextStyle::new(size).bold();
                let width = fonts.measure(text, &style, f32::MAX).x;
                for style in [style, style.wrap()] {
                    let layout = fonts.layout(text, &style, width);
                    assert_eq!(layout.lines.len(), 1);
                    assert!(!layout.lines[0].ellipsis);
                }
            }
        }
    }

    #[test]
    fn cuts_with_an_ellipsis() {
        let mut fonts = fonts();
        let text = "Robo-Hamster Wheel";
        let layout = fonts.layout(text, &TextStyle::new(16.0), 80.0);
        assert!(layout.lines[0].ellipsis);
        assert!(layout.width <= 80.5 && layout.width > 40.0);
        assert!(text.starts_with(shown(text, &layout)[0]));

        let two = fonts.layout(
            "one two three four",
            &TextStyle::new(16.0).wrap().max_lines(2),
            40.0,
        );
        assert_eq!(two.lines.len(), 2);
        assert!(two.lines[1].ellipsis && two.width <= 40.5);
    }

    #[test]
    fn shrinks_before_cutting() {
        let mut fonts = fonts();
        let style = TextStyle::new(20.0).fit(0.5);
        let natural = fonts.measure("Conveyor Belt", &style, f32::MAX).x;
        let layout = fonts.layout("Conveyor Belt", &style, natural * 0.8);
        assert!((layout.size - 16.0).abs() < 0.1);
        assert!(!layout.lines[0].ellipsis);
    }

    #[test]
    fn kerning_and_tabular_digits() {
        let mut fonts = fonts();
        let style = TextStyle::new(100.0);
        let mut width = |text: &str, style: &TextStyle| fonts.measure(text, style, f32::MAX).x;
        assert!(width("AV", &style) < width("A", &style) + width("V", &style) - 1.0);
        let digits = style.tabular();
        assert_eq!(width("0:11", &digits), width("0:48", &digits));
    }

    #[test]
    fn carets_map_to_character_boundaries() {
        let mut fonts = fonts();
        let text = "año é…";
        let layout = fonts.layout(text, &TextStyle::new(16.0), f32::MAX);
        for (byte, _) in text.char_indices() {
            assert_eq!(layout.byte_at(0, layout.x_of(0, byte) + 0.5), byte);
        }
        assert_eq!(layout.byte_at(0, 1e6), text.len());
        assert_eq!(layout.byte_at(0, -5.0), 0);
        assert!((layout.x_of(0, text.len()) - layout.width).abs() < 0.01);
    }

    #[test]
    fn the_interface_characters_are_available() {
        let fonts = fonts();
        let missing: String = ('!'..='~')
            .chain('¡'..='ÿ')
            .chain("…–—‘’“”•×−€".chars())
            .filter(|&c| !fonts.supports(c))
            .collect();
        // The soft hyphen has no shape of its own.
        assert_eq!(missing.replace('\u{ad}', ""), "");
    }

    #[test]
    fn unknown_characters_do_not_break_the_layout() {
        let mut fonts = fonts();
        let text = "a漢\u{200d}🙂\u{301}\tb\r\u{0}";
        let layout = fonts.layout(text, &TextStyle::new(16.0).wrap(), 30.0);
        assert_eq!(layout.lines.last().unwrap().range.end, text.len());
        fonts.line_quads(&layout, 0, Font::Regular, 0.0, 20.0, |_| {});
    }

    fn small_atlas(size: u32) -> Fonts {
        let read = |name: &str| assets().read(&format!("fonts/{name}.ttf")).unwrap();
        let (regular, bold, display) = (read("ui_regular"), read("ui_bold"), read("display"));
        Fonts::with_atlas_size(regular, bold, display, size).unwrap()
    }

    /// Draws a text and returns how many glyphs got an image.
    fn draw(fonts: &mut Fonts, text: &str, size: f32) -> usize {
        fonts.begin_frame(1.0);
        let layout = fonts.layout(text, &TextStyle::new(size), f32::MAX);
        let mut count = 0;
        fonts.line_quads(&layout, 0, Font::Regular, 0.0, 50.0, |q| {
            assert!(q.uv.iter().all(|v| (0.0..=1.0).contains(v)));
            count += 1;
        });
        count
    }

    #[test]
    fn a_full_atlas_is_rebuilt_for_what_is_visible() {
        let mut fonts = small_atlas(128);
        // Every size leaves other images behind.
        for size in 14..60 {
            let sample = "Gears";
            draw(&mut fonts, sample, size as f32);
            assert_eq!(draw(&mut fonts, sample, size as f32), 5, "size {size}");
            assert_eq!(fonts.detail, 1.0);
        }
    }

    #[test]
    fn detail_drops_when_one_frame_needs_more_than_the_atlas() {
        let mut fonts = small_atlas(128);
        let sample = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let frames = (0..12).position(|_| draw(&mut fonts, sample, 48.0) == sample.len());
        assert!(frames.is_some_and(|n| n > 0), "{frames:?}");
        assert!(fonts.detail < 1.0);
        // Stays that way instead of flickering.
        for _ in 0..5 {
            assert_eq!(draw(&mut fonts, sample, 48.0), sample.len());
        }
    }

    #[test]
    fn changing_the_scale_uploads_everything_again() {
        let mut fonts = fonts();
        let mut updates = Vec::new();
        draw(&mut fonts, "Gears", 20.0);
        fonts.take_updates(&mut updates);
        assert!(!updates.is_empty());
        updates.clear();
        draw(&mut fonts, "Gears", 20.0);
        fonts.take_updates(&mut updates);
        assert!(updates.is_empty());
        fonts.begin_frame(2.0);
        assert!(fonts.images.is_empty());
    }
}
