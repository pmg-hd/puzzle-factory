//! What a part model is and how it reaches the screen.

use crate::kit::{MeshBuilder, coarsely, mirrored};
use glam::{Mat4, Vec3};
use pf_core::PartView;
use pf_scene::{Beam, Instance, MeshData, MeshId, Overlay, Particle, PointLight, Scene};

/// Where visuals are written to. Borrow it from a [`Scene`] with
/// [`Emit::new`]; everything is appended.
pub struct Emit<'a> {
    pub instances: &'a mut Vec<Instance>,
    pub lights: &'a mut Vec<PointLight>,
    pub particles: &'a mut Vec<Particle>,
    pub beams: &'a mut Vec<Beam>,
    /// Seconds since any fixed moment; drives flicker and other idle motion
    /// that is not part of the simulation.
    pub time: f32,
    /// Whether the machine runs. While it is being built, everything at rest stays
    /// perfectly still, so that the picture does not have to be drawn again.
    pub running: bool,
    /// Applied to every instance emitted while it is set.
    pub overlay: Overlay,
}

impl<'a> Emit<'a> {
    pub fn new(scene: &'a mut Scene, time: f32) -> Self {
        Self {
            instances: &mut scene.instances,
            lights: &mut scene.lights,
            particles: &mut scene.particles,
            beams: &mut scene.beams,
            time,
            running: false,
            overlay: Overlay::None,
        }
    }

    pub(crate) fn push(&mut self, mesh: MeshId, transform: Mat4) -> &mut Instance {
        let mut instance = Instance::new(mesh, transform);
        instance.overlay = self.overlay;
        self.instances.push(instance);
        self.instances.last_mut().expect("just pushed")
    }
}

/// Handle to a registered mesh and, for parts that can be flipped, its twin.
#[derive(Clone, Copy, Debug)]
pub struct Mesh {
    pub id: MeshId,
    mirror: Option<MeshId>,
}

/// Collects the meshes of all models.
#[derive(Default)]
pub struct Library {
    meshes: Vec<MeshData>,
    /// Whether mirrored twins are needed for what is being built.
    pub(crate) mirror: bool,
}

impl Library {
    /// Builds and registers a mesh together with its coarse version.
    pub fn mesh(&mut self, build: impl Fn(&mut MeshBuilder)) -> Mesh {
        let built = || {
            let mut builder = MeshBuilder::new();
            build(&mut builder);
            builder.finish()
        };
        let coarse = coarsely(built);
        // The fine meshes would only take up memory on a phone.
        if cfg!(target_os = "android") {
            return self.add(coarse, None);
        }
        let fine = built();
        // Flat things have nothing to save.
        let worth_it = coarse.indices.len() * 5 < fine.indices.len() * 4;
        self.add(fine, worth_it.then_some(coarse))
    }

    /// Registers the versions of a finished mesh, finest first.
    pub(crate) fn levels(&mut self, levels: impl IntoIterator<Item = MeshData>) -> Mesh {
        let mut levels = levels.into_iter();
        let fine = levels.next().unwrap_or_default();
        self.add(fine, levels.next())
    }

    /// Registers a finished mesh and, if there is one, its coarse version.
    pub(crate) fn add(&mut self, mesh: MeshData, coarse: Option<MeshData>) -> Mesh {
        let twins = self
            .mirror
            .then(|| (mirrored(&mesh), coarse.as_ref().map(mirrored)));
        let mut push = |mut mesh: MeshData, coarse: Option<MeshData>| {
            let mut register = |mesh| {
                self.meshes.push(mesh);
                MeshId(self.meshes.len() as u32 - 1)
            };
            mesh.coarse = coarse.map(&mut register);
            register(mesh)
        };
        Mesh {
            id: push(mesh, coarse),
            mirror: twins.map(|(mesh, coarse)| push(mesh, coarse)),
        }
    }

    pub fn meshes(&self) -> &[MeshData] {
        &self.meshes
    }

    pub fn into_meshes(self) -> Vec<MeshData> {
        self.meshes
    }
}

/// A part model: owns mesh handles and places them for a given state.
///
/// Implementations work in the unflipped local frame of the catalogue: `+x`
/// is forward, the origin is the centre of the bounding box. [`Stage`] takes
/// care of position, rotation and mirroring.
pub trait PartModel: Send + Sync {
    fn emit(&self, stage: &mut Stage);
}

/// Emits one part. See [`PartModel`].
pub struct Stage<'a, 'b> {
    pub view: PartView,
    out: &'a mut Emit<'b>,
    root: Mat4,
}

impl<'a, 'b> Stage<'a, 'b> {
    pub(crate) fn new(view: &PartView, out: &'a mut Emit<'b>) -> Self {
        let root = Mat4::from_translation(view.pos.extend(0.0)) * Mat4::from_rotation_z(view.angle);
        Self {
            view: *view,
            out,
            root,
        }
    }

    /// Accumulated rotation of the moving element in the local frame.
    /// `PartView` counts it in the world, where a flipped part turns the
    /// other way.
    pub fn spin(&self) -> f32 {
        if self.view.flip {
            -self.view.spin
        } else {
            self.view.spin
        }
    }

    /// An articulation angle, converted to the local frame like `spin`.
    pub fn local_angle(&self, angle: f32) -> f32 {
        if self.view.flip { -angle } else { angle }
    }

    pub fn time(&self) -> f32 {
        self.out.time
    }

    /// See [`Emit::running`].
    pub fn is_running(&self) -> bool {
        self.out.running
    }

    /// Conjugates a local transform by the flip.
    fn world(&self, local: Mat4) -> Mat4 {
        if self.view.flip {
            let flip = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0));
            self.root * flip * local * flip
        } else {
            self.root * local
        }
    }

    /// World position of a local point.
    pub fn point(&self, local: Vec3) -> Vec3 {
        let x = if self.view.flip { -local.x } else { local.x };
        self.root.transform_point3(Vec3::new(x, local.y, local.z))
    }

    /// World direction of a local direction.
    pub fn direction(&self, local: Vec3) -> Vec3 {
        let x = if self.view.flip { -local.x } else { local.x };
        self.root.transform_vector3(Vec3::new(x, local.y, local.z))
    }

    /// Draws a mesh at `local`; the returned instance can be adjusted.
    pub fn mesh(&mut self, mesh: Mesh, local: Mat4) -> &mut Instance {
        let transform = self.world(local);
        match mesh.mirror {
            Some(twin) if self.view.flip => self.out.push(twin, transform),
            // Without a twin, half a turn about `y` is the closest look.
            None if self.view.flip => {
                let turn = Mat4::from_rotation_y(std::f32::consts::PI);
                self.out.push(mesh.id, transform * turn)
            }
            _ => self.out.push(mesh.id, transform),
        }
    }

    /// Draws a mesh in the part's own frame.
    pub fn fixed(&mut self, mesh: Mesh) -> &mut Instance {
        self.mesh(mesh, Mat4::IDENTITY)
    }

    /// Adds a local light; nothing happens when it is dark.
    pub fn light(&mut self, local: Vec3, color: Vec3, radius: f32) {
        if color.max_element() > 1e-3 {
            let position = self.point(local);
            self.out.lights.push(PointLight {
                position,
                color,
                radius,
            });
        }
    }

    /// Adds a sprite given in world space.
    pub fn particle(&mut self, particle: Particle) {
        self.out.particles.push(particle);
    }

    /// Adds a volumetric beam given in world space.
    pub fn beam(&mut self, beam: Beam) {
        self.out.beams.push(beam);
    }
}
