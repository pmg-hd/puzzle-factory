//! Mesh geometry and physically based materials.

use bytemuck::{Pod, Zeroable};

/// Vertex layout shared by every 3D mesh. UVs are expressed in metres so a
/// texture keeps the same density on every part; the material then scales them.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// `xyz` is the tangent and `w` the bitangent sign (MikkTSpace style).
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    /// Linear RGB tint multiplied with the material and, in alpha, a baked
    /// occlusion factor (255 = unoccluded).
    pub color: [u8; 4],
}

/// Layers of the shared texture arrays. Every layer has an albedo map
/// (`textures/<name>_albedo.jpg`, sRGB) and a packed surface map
/// (`textures/<name>_surface.png`, linear: R,G = OpenGL-style tangent space
/// normal xy, B = roughness, A = ambient occlusion). The Android build has them
/// in the form of [`texture_file`](crate::texture_file) instead.
///
/// Textures listed as *neutral* have a near-white albedo so that materials can
/// tint them to any colour.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureId {
    /// Perfectly smooth white surface with fine micro scratches. Neutral.
    #[default]
    Smooth = 0,
    /// Light varnished wood grain, for planks and toys.
    WoodLight,
    /// Dark stained wood, for frames and furniture.
    WoodDark,
    /// Workshop back wall made of wide wooden boards.
    WoodPlanks,
    /// Red clay bricks.
    BrickRed,
    /// Whitewashed bricks, alternative wall.
    BrickPainted,
    Concrete,
    /// Painted plaster wall. Neutral.
    Plaster,
    /// Clean brushed steel. Neutral.
    MetalBrushed,
    /// Diamond or riveted plate.
    MetalPlate,
    /// Worn or slightly rusty metal.
    MetalWorn,
    /// Pebbled leather or ball rubber. Neutral.
    Leather,
    /// Fuzzy felt or fabric. Neutral.
    Felt,
    /// Ribbed matte rubber, for belts. Neutral.
    Rubber,
    /// Twisted rope fibres running along `u`. Neutral.
    Rope,
    /// Orange-peel enamel paint with small chips. Neutral.
    Enamel,
    /// Woven wicker.
    Wicker,
    /// Atlases for the models of [`crate::model_file`]. Not tileable; their
    /// texture coordinates run from 0 to 1.
    Props,
    /// More of the same.
    Props2,
    Props3,
}

impl TextureId {
    pub const ALL: [TextureId; 20] = [
        TextureId::Smooth,
        TextureId::WoodLight,
        TextureId::WoodDark,
        TextureId::WoodPlanks,
        TextureId::BrickRed,
        TextureId::BrickPainted,
        TextureId::Concrete,
        TextureId::Plaster,
        TextureId::MetalBrushed,
        TextureId::MetalPlate,
        TextureId::MetalWorn,
        TextureId::Leather,
        TextureId::Felt,
        TextureId::Rubber,
        TextureId::Rope,
        TextureId::Enamel,
        TextureId::Wicker,
        TextureId::Props,
        TextureId::Props2,
        TextureId::Props3,
    ];

    /// Base name of the texture files on disk.
    pub fn name(self) -> &'static str {
        match self {
            TextureId::Smooth => "smooth",
            TextureId::WoodLight => "wood_light",
            TextureId::WoodDark => "wood_dark",
            TextureId::WoodPlanks => "wood_planks",
            TextureId::BrickRed => "brick_red",
            TextureId::BrickPainted => "brick_painted",
            TextureId::Concrete => "concrete",
            TextureId::Plaster => "plaster",
            TextureId::MetalBrushed => "metal_brushed",
            TextureId::MetalPlate => "metal_plate",
            TextureId::MetalWorn => "metal_worn",
            TextureId::Leather => "leather",
            TextureId::Felt => "felt",
            TextureId::Rubber => "rubber",
            TextureId::Rope => "rope",
            TextureId::Enamel => "enamel",
            TextureId::Wicker => "wicker",
            TextureId::Props => "props",
            TextureId::Props2 => "props2",
            TextureId::Props3 => "props3",
        }
    }
}

/// How a surface is composited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shading {
    #[default]
    Opaque,
    /// Clear glass: refraction-free transparency with Fresnel reflections.
    Glass,
}

/// Metallic-roughness material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub texture: TextureId,
    pub shading: Shading,
    /// Linear RGB multiplied with the albedo map.
    pub tint: [f32; 3],
    /// Opacity, only used by [`Shading::Glass`].
    pub alpha: f32,
    pub metallic: f32,
    /// Multiplies the roughness map.
    pub roughness: f32,
    pub normal_strength: f32,
    /// Texture repeats per metre.
    pub uv_scale: f32,
    /// Linear RGB radiance. Multiplied by [`crate::Instance::glow`].
    pub emissive: [f32; 3],
    /// Strength of an extra smooth varnish layer, from 0 to 1.
    pub clearcoat: f32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            texture: TextureId::Smooth,
            shading: Shading::Opaque,
            tint: [1.0; 3],
            alpha: 1.0,
            metallic: 0.0,
            roughness: 1.0,
            normal_strength: 1.0,
            uv_scale: 1.0,
            emissive: [0.0; 3],
            clearcoat: 0.0,
        }
    }
}

/// A range of indices drawn with one material.
#[derive(Clone, Debug)]
pub struct Section {
    pub material: Material,
    pub first_index: u32,
    pub index_count: u32,
}

/// An indexed triangle mesh, counter-clockwise front faces.
#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub sections: Vec<Section>,
    /// Another mesh with fewer triangles that looks the same when small.
    pub coarse: Option<MeshId>,
}

/// Handle to a mesh. Ids are indices into the list handed to the renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MeshId(pub u32);
