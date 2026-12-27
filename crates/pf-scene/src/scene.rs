//! Per-frame scene description.

use crate::mesh::MeshId;
use glam::{Mat4, Vec2, Vec3, Vec4};

/// Perspective camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    /// Vertical field of view in radians.
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
}

impl Camera {
    /// Camera looking straight at the machine plane so that `height` metres
    /// around `center` fit vertically at `z = 0`.
    pub fn facing(center: Vec2, height: f32, fov_y: f32) -> Self {
        let distance = height * 0.5 / (fov_y * 0.5).tan();
        Self {
            eye: Vec3::new(center.x, center.y, distance),
            target: center.extend(0.0),
            up: Vec3::Y,
            fov_y,
            near: (distance * 0.1).max(0.1),
            far: distance + 40.0,
        }
    }

    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye, self.target, self.up)
    }

    /// Projection with a `0..1` depth range (the convention of the SDL GPU API).
    pub fn projection(&self, aspect: f32) -> Mat4 {
        glam::camera::rh::proj::directx::perspective(self.fov_y, aspect, self.near, self.far)
    }

    /// Intersects the ray through normalised device coordinates (`-1..1`, `y`
    /// up) with the plane at depth `z`. `None` when the ray is parallel to it
    /// or points away.
    pub fn unproject(&self, ndc: Vec2, aspect: f32, z: f32) -> Option<Vec2> {
        let inverse = (self.projection(aspect) * self.view()).inverse();
        let far = inverse.project_point3(ndc.extend(1.0));
        let direction = far - self.eye;
        let t = (z - self.eye.z) / direction.z;
        (t.is_finite() && t > 0.0).then(|| (self.eye + direction * t).truncate())
    }

    /// Projects a world position to normalised device coordinates.
    pub fn project(&self, position: Vec3, aspect: f32) -> Vec2 {
        (self.projection(aspect) * self.view())
            .project_point3(position)
            .truncate()
    }
}

/// One drawn copy of a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub mesh: MeshId,
    pub transform: Mat4,
    /// Linear RGB multiplier applied to every section.
    pub tint: Vec3,
    /// Multiplies the emissive colour of every section; 0 is switched off.
    pub glow: f32,
    pub overlay: Overlay,
}

impl Instance {
    pub fn new(mesh: MeshId, transform: Mat4) -> Self {
        Self {
            mesh,
            transform,
            tint: Vec3::ONE,
            glow: 0.0,
            overlay: Overlay::None,
        }
    }

    pub fn with_glow(mut self, glow: f32) -> Self {
        self.glow = glow;
        self
    }

    pub fn with_tint(mut self, tint: Vec3) -> Self {
        self.tint = tint;
        self
    }
}

/// Editing feedback drawn on top of the regular shading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    None,
    /// Pointer is over the part: soft rim light.
    Hover,
    /// Selected part: bright outline.
    Selected,
    /// Being placed in a valid position: translucent green tint.
    GhostValid,
    /// Being placed in an invalid position: translucent red tint.
    GhostInvalid,
}

/// Shadow-casting key light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunLight {
    /// Direction the light travels in.
    pub direction: Vec3,
    /// Linear RGB radiance.
    pub color: Vec3,
}

/// Unshadowed local light with a smooth cut-off at `radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    pub position: Vec3,
    pub color: Vec3,
    pub radius: f32,
}

/// Image based lighting and grading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    /// Multiplies the ambient light from the environment map.
    pub ambient: f32,
    /// Rotation of the environment map around `y`, in radians.
    pub rotation: f32,
    pub exposure: f32,
    /// Background colour where nothing is drawn.
    pub background: Vec3,
    pub vignette: f32,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            ambient: 1.0,
            rotation: 0.0,
            exposure: 1.0,
            background: Vec3::splat(0.02),
            vignette: 0.25,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleKind {
    /// Soft alpha-blended puff.
    Smoke,
    /// Additive flame tongue.
    Fire,
    /// Additive streak stretched along `velocity`.
    Spark,
    /// Alpha-blended opaque chip (confetti, splinters, rubber scraps).
    Debris,
    /// Additive soft round glow.
    Glow,
}

/// Camera-facing sprite, animated by the game.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub kind: ParticleKind,
    pub position: Vec3,
    pub velocity: Vec3,
    pub size: f32,
    pub rotation: f32,
    /// Linear RGB (may exceed 1 for additive kinds) and opacity.
    pub color: Vec4,
    /// Stable per-particle random value in `0..1`, used to vary the shape.
    pub seed: f32,
}

/// Volumetric light beam (flashlight, focused light), drawn additively.
#[derive(Clone, Copy, Debug)]
pub struct Beam {
    pub from: Vec3,
    pub to: Vec3,
    pub from_radius: f32,
    pub to_radius: f32,
    pub color: Vec3,
}

/// Everything needed to draw one 3D view.
#[derive(Clone, Debug)]
pub struct Scene {
    pub camera: Camera,
    pub sun: SunLight,
    pub environment: Environment,
    pub lights: Vec<PointLight>,
    pub instances: Vec<Instance>,
    pub particles: Vec<Particle>,
    pub beams: Vec<Beam>,
    /// Focus area on the machine plane used to fit the shadow map.
    pub shadow_center: Vec2,
    pub shadow_extent: Vec2,
}

impl Scene {
    /// Empty scene with the default workshop lighting.
    pub fn new(camera: Camera) -> Self {
        Self {
            camera,
            sun: SunLight {
                direction: Vec3::new(0.45, -0.75, -0.6).normalize(),
                color: Vec3::new(3.2, 2.9, 2.5),
            },
            environment: Environment::default(),
            lights: Vec::new(),
            instances: Vec::new(),
            particles: Vec::new(),
            beams: Vec::new(),
            shadow_center: Vec2::ZERO,
            shadow_extent: Vec2::new(12.0, 8.0),
        }
    }

    /// Clears per-frame content while keeping allocations.
    pub fn clear(&mut self) {
        self.lights.clear();
        self.instances.clear();
        self.particles.clear();
        self.beams.clear();
    }
}
