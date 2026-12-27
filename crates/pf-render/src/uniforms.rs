//! Mirrors of the HLSL constant buffers. Only 16-byte members are used, which
//! makes the `repr(C)`, std140 and DXIL layouts agree.

use bytemuck::{Pod, Zeroable};
use glam::Mat4;

pub const MAX_POINT_LIGHTS: usize = 16;

pub type Float4 = [f32; 4];

/// `VertexUniforms` in `mesh.vert.hlsl`, `depth.vert.hlsl` and `sprite.vert.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VertexUniforms {
    pub view_projection: Mat4,
}

/// `FrameUniforms` in `frame.hlsli`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FrameUniforms {
    pub camera_position: Float4,
    pub camera_forward: Float4,
    pub sun_direction: Float4,
    pub sun_color: Float4,
    pub shadow_matrix: Mat4,
    pub shadow_size: Float4,
    pub environment: Float4,
    pub screen: Float4,
    pub half_view: Float4,
    pub irradiance: [Float4; 9],
    pub light_position: [Float4; MAX_POINT_LIGHTS],
    pub light_color: [Float4; MAX_POINT_LIGHTS],
}

/// `MaterialUniforms` in `surface.hlsli`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MaterialUniforms {
    pub material_tint: Float4,
    pub material_emissive: Float4,
    pub material_surface: Float4,
    pub material_mapping: Float4,
}

impl MaterialUniforms {
    pub fn new(material: &pf_scene::Material) -> Self {
        let [r, g, b] = material.tint;
        let [er, eg, eb] = material.emissive;
        Self {
            material_tint: [r, g, b, material.alpha],
            material_emissive: [er, eg, eb, material.clearcoat],
            material_surface: [
                material.metallic,
                material.roughness,
                material.normal_strength,
                material.texture as u32 as f32,
            ],
            material_mapping: [material.uv_scale, 0.0, 0.0, 0.0],
        }
    }
}

/// `PrepassUniforms` in `prepass.frag.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PrepassUniforms {
    pub view_right: Float4,
    pub view_up: Float4,
    pub view_back: Float4,
}

/// `OcclusionUniforms` in `occlusion.frag.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct OcclusionUniforms {
    pub projection: Float4,
    pub target: Float4,
    pub area: Float4,
}

/// `BlurUniforms` in `occlusion_blur.frag.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BlurUniforms {
    pub blur: Float4,
    pub area: Float4,
}

/// `BloomUniforms` in `bloom_down.frag.hlsl` and `bloom_up.frag.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BloomUniforms {
    pub bloom: Float4,
    pub area: Float4,
}

/// `PostUniforms` in `post.frag.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PostUniforms {
    pub background: Float4,
    pub grading: Float4,
    pub outline: Float4,
    pub scene_area: Float4,
    pub bloom_area: Float4,
}

/// `UiUniforms` in `ui.vert.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct UiUniforms {
    pub ui_target: Float4,
}
