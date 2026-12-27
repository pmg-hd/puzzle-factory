//! Shader loading and graphics pipeline creation.

use crate::draw_list::InstanceData;
use crate::geometry::{PackedPosition, PackedSurface};
use crate::settings::Quality;
use crate::sprites::Sprite;
use anyhow::{Context, Result, bail};
use pf_scene::{AssetSource, UiQuad};
use sdl3::gpu::{
    BlendFactor, BlendOp, ColorTargetBlendState, ColorTargetDescription, CompareOp, CullMode,
    DepthStencilState, Device, FrontFace, GraphicsPipeline, GraphicsPipelineTargetInfo,
    MultisampleState, RasterizerState, SampleCount, Shader, ShaderFormat, ShaderStage,
    TextureFormat, VertexAttribute, VertexBufferDescription, VertexElementFormat, VertexInputRate,
    VertexInputState,
};
use std::mem::offset_of;

/// Resources used by a shader. SDL needs these counts up front.
#[derive(Clone, Copy, Debug)]
pub struct ShaderInfo {
    pub name: &'static str,
    pub samplers: u32,
    pub uniform_buffers: u32,
}

const fn shader(name: &'static str, samplers: u32, uniform_buffers: u32) -> ShaderInfo {
    ShaderInfo {
        name,
        samplers,
        uniform_buffers,
    }
}

/// Number of textures bound by the lit mesh shaders.
pub const SURFACE_SAMPLERS: u32 = 6;

pub const MESH_VERT: ShaderInfo = shader("mesh.vert", 0, 1);
pub const DEPTH_VERT: ShaderInfo = shader("depth.vert", 0, 1);
pub const FULLSCREEN_VERT: ShaderInfo = shader("fullscreen.vert", 0, 0);
pub const SPRITE_VERT: ShaderInfo = shader("sprite.vert", 0, 1);
pub const UI_VERT: ShaderInfo = shader("ui.vert", 0, 1);
pub const MESH_LOW_FRAG: ShaderInfo = shader("mesh_low.frag", SURFACE_SAMPLERS, 2);
pub const MESH_MEDIUM_FRAG: ShaderInfo = shader("mesh_medium.frag", SURFACE_SAMPLERS, 2);
pub const MESH_HIGH_FRAG: ShaderInfo = shader("mesh_high.frag", SURFACE_SAMPLERS, 2);
pub const GLASS_FRAG: ShaderInfo = shader("glass.frag", SURFACE_SAMPLERS, 2);
pub const GHOST_FRAG: ShaderInfo = shader("ghost.frag", SURFACE_SAMPLERS, 2);
pub const DEPTH_FRAG: ShaderInfo = shader("depth.frag", 0, 0);
pub const DEPTH_GLASS_FRAG: ShaderInfo = shader("depth_glass.frag", 0, 0);
pub const PREPASS_FRAG: ShaderInfo = shader("prepass.frag", 0, 1);
pub const MASK_FRAG: ShaderInfo = shader("mask.frag", 0, 0);
pub const OCCLUSION_FRAG: ShaderInfo = shader("occlusion.frag", 1, 1);
pub const OCCLUSION_BLUR_FRAG: ShaderInfo = shader("occlusion_blur.frag", 1, 1);
pub const BLOOM_DOWN_FRAG: ShaderInfo = shader("bloom_down.frag", 1, 1);
pub const BLOOM_UP_FRAG: ShaderInfo = shader("bloom_up.frag", 1, 1);
pub const POST_FRAG: ShaderInfo = shader("post.frag", 3, 1);
pub const SPRITE_FRAG: ShaderInfo = shader("sprite.frag", 1, 1);
pub const UI_FRAG: ShaderInfo = shader("ui.frag", 3, 0);

#[cfg(test)]
pub const ALL_SHADERS: [ShaderInfo; 21] = [
    MESH_VERT,
    DEPTH_VERT,
    FULLSCREEN_VERT,
    SPRITE_VERT,
    UI_VERT,
    MESH_LOW_FRAG,
    MESH_MEDIUM_FRAG,
    MESH_HIGH_FRAG,
    GLASS_FRAG,
    GHOST_FRAG,
    DEPTH_FRAG,
    DEPTH_GLASS_FRAG,
    PREPASS_FRAG,
    MASK_FRAG,
    OCCLUSION_FRAG,
    OCCLUSION_BLUR_FRAG,
    BLOOM_DOWN_FRAG,
    BLOOM_UP_FRAG,
    POST_FRAG,
    SPRITE_FRAG,
    UI_FRAG,
];

/// Texture formats picked for the current device.
#[derive(Clone, Copy, Debug)]
pub struct Formats {
    /// Scene colour with alpha; guaranteed to be renderable and blendable.
    pub hdr: TextureFormat,
    /// Half the size without alpha, or the same as `hdr` where the GPU cannot
    /// draw to it.
    pub compact: TextureFormat,
    pub depth: TextureFormat,
    /// 16 bits if possible: small, and filtered by every GPU, which is not
    /// certain for the others.
    pub shadow: TextureFormat,
    /// Linear depth and packed normal.
    pub prepass: TextureFormat,
    pub occlusion: TextureFormat,
    pub mask: TextureFormat,
}

/// What the lit passes draw to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorKind {
    pub format: TextureFormat,
    pub samples: SampleCount,
}

/// Loads compiled shaders in the format of the device.
pub struct ShaderLoader<'a> {
    pub device: &'a Device,
    pub assets: &'a dyn AssetSource,
}

impl ShaderLoader<'_> {
    pub fn load(&self, info: ShaderInfo) -> Result<Shader> {
        let formats = self.device.get_shader_formats();
        let (format, extension) = if formats & ShaderFormat::SPIRV == ShaderFormat::SPIRV {
            (ShaderFormat::SPIRV, "spv")
        } else if formats & ShaderFormat::DXIL == ShaderFormat::DXIL {
            (ShaderFormat::DXIL, "dxil")
        } else {
            bail!("the GPU driver accepts neither SPIR-V nor DXIL shaders");
        };
        let stage = if info.name.ends_with(".vert") {
            ShaderStage::Vertex
        } else {
            ShaderStage::Fragment
        };
        let path = format!("shaders/{}.{extension}", info.name);
        let code = self.assets.read(&path)?;
        self.device
            .create_shader()
            .with_code(format, &code, stage)
            .with_entrypoint(c"main")
            .with_samplers(info.samplers)
            .with_uniform_buffers(info.uniform_buffers)
            .build()
            .with_context(|| format!("cannot create shader {path}"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// Vertices with all attributes plus instances.
    Mesh,
    /// Positions plus instance transforms.
    MeshPosition,
    Sprite,
    Ui,
    /// No vertex buffers.
    None,
}

impl Layout {
    fn buffers(self) -> Vec<VertexBufferDescription> {
        let buffer = |slot: u32, pitch: usize, rate: VertexInputRate| {
            VertexBufferDescription::new()
                .with_slot(slot)
                .with_pitch(pitch as u32)
                .with_input_rate(rate)
        };
        match self {
            Self::Mesh => vec![
                buffer(0, size_of::<PackedPosition>(), VertexInputRate::Vertex),
                buffer(1, size_of::<InstanceData>(), VertexInputRate::Instance),
                buffer(2, size_of::<PackedSurface>(), VertexInputRate::Vertex),
            ],
            Self::MeshPosition => vec![
                buffer(0, size_of::<PackedPosition>(), VertexInputRate::Vertex),
                buffer(1, size_of::<InstanceData>(), VertexInputRate::Instance),
            ],
            Self::Sprite => vec![buffer(0, size_of::<Sprite>(), VertexInputRate::Instance)],
            Self::Ui => vec![buffer(0, size_of::<UiQuad>(), VertexInputRate::Instance)],
            Self::None => Vec::new(),
        }
    }

    fn attributes(self) -> Vec<VertexAttribute> {
        use VertexElementFormat::{Float4, Short2Norm, Ubyte4Norm, Uint, Ushort4Norm};
        let rows = offset_of!(InstanceData, rows);
        let fields: Vec<(u32, VertexElementFormat, usize)> = match self {
            Self::Mesh => vec![
                (0, Ushort4Norm, 0),
                (2, Short2Norm, offset_of!(PackedSurface, normal)),
                (2, Short2Norm, offset_of!(PackedSurface, tangent)),
                (2, Short2Norm, offset_of!(PackedSurface, uv)),
                (2, Ubyte4Norm, offset_of!(PackedSurface, color)),
                (1, Float4, rows),
                (1, Float4, rows + 16),
                (1, Float4, rows + 32),
                (1, Float4, offset_of!(InstanceData, tint_glow)),
                (1, Float4, offset_of!(InstanceData, extra)),
            ],
            Self::MeshPosition => vec![
                (0, Ushort4Norm, 0),
                (1, Float4, rows),
                (1, Float4, rows + 16),
                (1, Float4, rows + 32),
            ],
            Self::Sprite => vec![
                (0, Float4, offset_of!(Sprite, centre_kind)),
                (0, Float4, offset_of!(Sprite, axis_u_seed)),
                (0, Float4, offset_of!(Sprite, axis_v_extra)),
                (0, Float4, offset_of!(Sprite, color)),
            ],
            Self::Ui => vec![
                (0, Float4, offset_of!(UiQuad, rect)),
                (0, Float4, offset_of!(UiQuad, uv)),
                (0, Float4, offset_of!(UiQuad, color)),
                (0, Float4, offset_of!(UiQuad, color2)),
                (0, Float4, offset_of!(UiQuad, border_color)),
                // Radius, border, softness and rotation are consecutive.
                (0, Float4, offset_of!(UiQuad, radius)),
                (0, Uint, offset_of!(UiQuad, texture)),
            ],
            Self::None => Vec::new(),
        };
        fields
            .into_iter()
            .enumerate()
            .map(|(location, (slot, format, offset))| {
                VertexAttribute::new()
                    .with_location(location as u32)
                    .with_buffer_slot(slot)
                    .with_format(format)
                    .with_offset(offset as u32)
            })
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Blend {
    Opaque,
    Premultiplied,
    Additive,
    /// Leaves the colour untouched, for depth-only draws.
    Discard,
}

impl Blend {
    fn state(self) -> ColorTargetBlendState {
        let state = ColorTargetBlendState::new();
        let blend = |destination: BlendFactor| {
            ColorTargetBlendState::new()
                .with_enable_blend(true)
                .with_color_blend_op(BlendOp::Add)
                .with_alpha_blend_op(BlendOp::Add)
                .with_src_color_blendfactor(BlendFactor::One)
                .with_src_alpha_blendfactor(BlendFactor::One)
                .with_dst_color_blendfactor(destination)
                .with_dst_alpha_blendfactor(destination)
        };
        match self {
            Self::Opaque => state,
            Self::Premultiplied => blend(BlendFactor::OneMinusSrcAlpha),
            Self::Additive => blend(BlendFactor::One),
            // An enabled mask without any channel set writes nothing.
            Self::Discard => state.with_enable_color_write_mask(true),
        }
    }
}

struct Spec<'a> {
    vertex: &'a Shader,
    fragment: &'a Shader,
    layout: Layout,
    color: Option<(TextureFormat, Blend)>,
    /// Format, comparison and whether depth is written.
    depth: Option<(TextureFormat, CompareOp, bool)>,
    samples: SampleCount,
    cull: CullMode,
    mirrored: bool,
}

impl<'a> Spec<'a> {
    fn new(vertex: &'a Shader, fragment: &'a Shader, layout: Layout) -> Self {
        Self {
            vertex,
            fragment,
            layout,
            color: None,
            depth: None,
            samples: SampleCount::NoMultiSampling,
            cull: CullMode::None,
            mirrored: false,
        }
    }

    fn build(&self, device: &Device) -> Result<GraphicsPipeline> {
        let colors: Vec<ColorTargetDescription> = self
            .color
            .iter()
            .map(|&(format, blend)| {
                ColorTargetDescription::new()
                    .with_format(format)
                    .with_blend_state(blend.state())
            })
            .collect();
        let mut targets = GraphicsPipelineTargetInfo::new().with_color_target_descriptions(&colors);
        let mut depth_state = DepthStencilState::new();
        if let Some((format, compare, write)) = self.depth {
            targets = targets
                .with_depth_stencil_format(format)
                .with_has_depth_stencil_target(true);
            depth_state = depth_state
                .with_enable_depth_test(true)
                .with_enable_depth_write(write)
                .with_compare_op(compare);
        }
        let buffers = self.layout.buffers();
        let attributes = self.layout.attributes();
        let front = if self.mirrored {
            FrontFace::Clockwise
        } else {
            FrontFace::CounterClockwise
        };
        let rasterizer = RasterizerState::new()
            .with_cull_mode(self.cull)
            .with_front_face(front)
            // Clamping is an optional feature on older phones.
            .with_enable_depth_clip(true);
        let pipeline = device
            .create_graphics_pipeline()
            .with_vertex_shader(self.vertex)
            .with_fragment_shader(self.fragment)
            .with_rasterizer_state(rasterizer)
            .with_depth_stencil_state(depth_state)
            .with_multisample_state(MultisampleState::new().with_sample_count(self.samples))
            .with_vertex_input_state(
                VertexInputState::new()
                    .with_vertex_buffer_descriptions(&buffers)
                    .with_vertex_attributes(&attributes),
            )
            .with_target_info(targets)
            .build()?;
        Ok(pipeline)
    }

    /// Variants for regular and for mirrored instances.
    fn build_both(mut self, device: &Device) -> Result<[GraphicsPipeline; 2]> {
        let regular = self.build(device)?;
        self.mirrored = true;
        Ok([regular, self.build(device)?])
    }
}

/// Pipelines that render into the multisampled scene target. Arrays are
/// indexed by whether the instance is mirrored.
pub struct ScenePipelines {
    pub solid: [GraphicsPipeline; 2],
    pub ghost_depth: [GraphicsPipeline; 2],
    pub ghost: [GraphicsPipeline; 2],
    pub glass_back: [GraphicsPipeline; 2],
    pub glass_front: [GraphicsPipeline; 2],
    pub sprite: GraphicsPipeline,
}

impl ScenePipelines {
    pub fn new(
        loader: &ShaderLoader,
        formats: &Formats,
        quality: Quality,
        target: ColorKind,
    ) -> Result<Self> {
        let ColorKind { format, samples } = target;
        let device = loader.device;
        let mesh = loader.load(MESH_VERT)?;
        let surface = loader.load(match quality {
            Quality::Low => MESH_LOW_FRAG,
            Quality::Medium => MESH_MEDIUM_FRAG,
            Quality::High => MESH_HIGH_FRAG,
        })?;
        let ghost = loader.load(GHOST_FRAG)?;
        let glass = loader.load(GLASS_FRAG)?;
        let nothing = loader.load(DEPTH_FRAG)?;
        let spec = |fragment, blend, compare, write, cull| Spec {
            color: Some((format, blend)),
            depth: Some((formats.depth, compare, write)),
            samples,
            cull,
            ..Spec::new(&mesh, fragment, Layout::Mesh)
        };
        use Blend::{Discard, Opaque, Premultiplied};
        use CompareOp::{Less, LessOrEqual};
        let sprite_vertex = loader.load(SPRITE_VERT)?;
        let sprite_fragment = loader.load(SPRITE_FRAG)?;
        Ok(Self {
            solid: spec(&surface, Opaque, Less, true, CullMode::Back).build_both(device)?,
            ghost_depth: spec(&nothing, Discard, Less, true, CullMode::Back).build_both(device)?,
            ghost: spec(&ghost, Premultiplied, LessOrEqual, false, CullMode::Back)
                .build_both(device)?,
            glass_back: spec(&glass, Premultiplied, Less, false, CullMode::Front)
                .build_both(device)?,
            glass_front: spec(&glass, Premultiplied, Less, false, CullMode::Back)
                .build_both(device)?,
            sprite: Spec {
                color: Some((format, Premultiplied)),
                depth: Some((formats.depth, Less, false)),
                samples,
                ..Spec::new(&sprite_vertex, &sprite_fragment, Layout::Sprite)
            }
            .build(device)?,
        })
    }
}

/// Pipelines that do not depend on settings.
pub struct SharedPipelines {
    pub shadow: GraphicsPipeline,
    pub shadow_glass: GraphicsPipeline,
    pub prepass: [GraphicsPipeline; 2],
    pub mask: GraphicsPipeline,
    pub occlusion: GraphicsPipeline,
    pub occlusion_blur: GraphicsPipeline,
    pub bloom_down: GraphicsPipeline,
    pub bloom_up: GraphicsPipeline,
}

impl SharedPipelines {
    pub fn new(loader: &ShaderLoader, formats: &Formats) -> Result<Self> {
        let device = loader.device;
        let mesh = loader.load(MESH_VERT)?;
        let depth = loader.load(DEPTH_VERT)?;
        let fullscreen = loader.load(FULLSCREEN_VERT)?;
        let shadow = |fragment: ShaderInfo| -> Result<GraphicsPipeline> {
            let fragment = loader.load(fragment)?;
            Spec {
                depth: Some((formats.shadow, CompareOp::Less, true)),
                ..Spec::new(&depth, &fragment, Layout::MeshPosition)
            }
            .build(device)
        };
        let filter = |fragment: ShaderInfo, format, blend| -> Result<GraphicsPipeline> {
            let fragment = loader.load(fragment)?;
            Spec {
                color: Some((format, blend)),
                ..Spec::new(&fullscreen, &fragment, Layout::None)
            }
            .build(device)
        };
        let prepass = loader.load(PREPASS_FRAG)?;
        let mask = loader.load(MASK_FRAG)?;
        Ok(Self {
            shadow: shadow(DEPTH_FRAG)?,
            shadow_glass: shadow(DEPTH_GLASS_FRAG)?,
            prepass: Spec {
                color: Some((formats.prepass, Blend::Opaque)),
                depth: Some((formats.depth, CompareOp::Less, true)),
                cull: CullMode::Back,
                ..Spec::new(&mesh, &prepass, Layout::Mesh)
            }
            .build_both(device)?,
            mask: Spec {
                color: Some((formats.mask, Blend::Opaque)),
                ..Spec::new(&mesh, &mask, Layout::Mesh)
            }
            .build(device)?,
            occlusion: filter(OCCLUSION_FRAG, formats.occlusion, Blend::Opaque)?,
            occlusion_blur: filter(OCCLUSION_BLUR_FRAG, formats.occlusion, Blend::Opaque)?,
            bloom_down: filter(BLOOM_DOWN_FRAG, formats.compact, Blend::Opaque)?,
            bloom_up: filter(BLOOM_UP_FRAG, formats.compact, Blend::Additive)?,
        })
    }
}

/// Pipelines that write the final image in the format of its target.
pub struct OutputPipelines {
    pub format: TextureFormat,
    pub post: GraphicsPipeline,
    pub ui: GraphicsPipeline,
}

impl OutputPipelines {
    pub fn new(loader: &ShaderLoader, format: TextureFormat) -> Result<Self> {
        let fullscreen = loader.load(FULLSCREEN_VERT)?;
        let post = loader.load(POST_FRAG)?;
        let ui_vertex = loader.load(UI_VERT)?;
        let ui = loader.load(UI_FRAG)?;
        Ok(Self {
            format,
            post: Spec {
                color: Some((format, Blend::Opaque)),
                ..Spec::new(&fullscreen, &post, Layout::None)
            }
            .build(loader.device)?,
            ui: Spec {
                color: Some((format, Blend::Premultiplied)),
                ..Spec::new(&ui_vertex, &ui, Layout::Ui)
            }
            .build(loader.device)?,
        })
    }
}
