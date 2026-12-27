//! Renderer-agnostic description of everything that appears on screen.
//!
//! This crate is the contract between the code that *produces* visuals
//! (`pf-models`, `pf-ui`, `pf-game`) and the code that *draws* them
//! (`pf-render`). It contains plain data only.
//!
//! World space is right-handed: `x` points right, `y` up and `z` towards the
//! viewer. One unit is one metre. Machines live around the `z = 0` plane and
//! the workshop wall sits at `z = WALL_Z`.

pub mod assets;
pub mod mesh;
pub mod model_file;
pub mod scene;
pub mod texture_file;
pub mod ui;

pub use assets::AssetSource;
pub use mesh::{Material, MeshData, MeshId, Section, Shading, TextureId, Vertex};
pub use scene::{
    Beam, Camera, Environment, Instance, Overlay, Particle, ParticleKind, PointLight, Scene,
    SunLight,
};
pub use ui::{ClipRect, Color, UiFrame, UiQuad, UiTexture};

/// Depth of the workshop back wall.
pub const WALL_Z: f32 = -1.0;
