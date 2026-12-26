//! Physically based renderer built on the SDL3 GPU API.
//!
//! [`Renderer`] draws a [`pf_scene::Scene`] and a [`pf_scene::UiFrame`] into a
//! window, or into an image with [`Renderer::capture`].
//!
//! # Units
//!
//! * [`SunLight::color`](pf_scene::SunLight) is irradiance: a white surface
//!   facing the sun reflects `color / π`.
//! * [`PointLight::color`](pf_scene::PointLight) is intensity: at a distance of
//!   `d` metres the irradiance is `color / d²`, faded out smoothly at `radius`.
//! * The environment map is normalised, so that `ambient = 1` always means the
//!   same average brightness.
//! * [`Particle::size`](pf_scene::Particle) is the full width of the sprite in
//!   metres. Flames are 1.8 times taller than wide and centred on `position`.
//!
//! # Frame
//!
//! 1. Shadow map of the sun.
//! 2. Depth and normal prepass, ambient occlusion (Medium and High).
//! 3. Lit scene into a multisampled HDR target: solid parts, ghosts, then glass,
//!    particles and beams from back to front.
//! 4. Bloom, tone mapping, outlines and the interface, straight into the
//!    swapchain.
//!
//! Set the environment variable `PF_GPU_DEBUG=1` to turn on the validation
//! layers of the graphics API, and `PF_GPU_STATS=1` to log the cost of every
//! picture taken with [`Renderer::capture`].

mod draw_list;
mod environment;
mod fallback;
mod gpu;
mod pipelines;
mod raw;
mod renderer;
mod resources;
mod settings;
mod shadow;
mod sprites;
mod textures;
mod uniforms;

#[cfg(test)]
mod shader_tests;

pub use gpu::Gpu;
pub use renderer::{FrameStats, ICON_CELL, Renderer, Splash};
pub use settings::{Quality, Settings};
