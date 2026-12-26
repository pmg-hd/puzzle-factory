//! Turns a [`Scene`] into sorted, instanced draws. Pure CPU code.

use crate::sprites::{self, Sprite};
use crate::uniforms::MaterialUniforms;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use pf_scene::{Instance, MeshData, Overlay, Scene, Shading};

/// Per-instance vertex data, see `Input` in `mesh.vert.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct InstanceData {
    /// Rows of the affine transform.
    pub rows: [[f32; 4]; 3],
    pub tint_glow: [f32; 4],
    /// Overlay kind and sign of the determinant.
    pub extra: [f32; 4],
}

impl InstanceData {
    fn new(instance: &Instance, mirrored: bool) -> Self {
        let m = instance.transform.transpose();
        Self {
            rows: [m.x_axis.into(), m.y_axis.into(), m.z_axis.into()],
            tint_glow: instance.tint.extend(instance.glow).into(),
            extra: [
                overlay_code(instance.overlay),
                if mirrored { -1.0 } else { 1.0 },
                0.0,
                0.0,
            ],
        }
    }
}

/// Overlay values understood by the shaders.
fn overlay_code(overlay: Overlay) -> f32 {
    match overlay {
        Overlay::None => 0.0,
        Overlay::Hover => 1.0,
        Overlay::Selected => 2.0,
        Overlay::GhostValid => 3.0,
        Overlay::GhostInvalid => 4.0,
    }
}

fn is_ghost(overlay: Overlay) -> bool {
    matches!(overlay, Overlay::GhostValid | Overlay::GhostInvalid)
}

/// One material range of an uploaded mesh. Indices are relative to the shared
/// index buffer.
#[derive(Clone, Debug)]
pub struct MeshSection {
    pub first_index: u32,
    pub index_count: u32,
    pub shading: Shading,
    pub material: MaterialUniforms,
}

/// Location of a mesh in the shared buffers, plus its bounding sphere.
#[derive(Clone, Debug, Default)]
pub struct MeshInfo {
    pub vertex_offset: i32,
    pub sections: Vec<MeshSection>,
    pub center: Vec3,
    pub radius: f32,
    /// Index of a cheaper version for when this one is small.
    pub coarse: Option<u32>,
}

impl MeshInfo {
    /// Describes `mesh` stored at the given offsets. Sections that point
    /// outside of the index data are clipped.
    pub fn new(mesh: &MeshData, vertex_offset: i32, index_offset: u32) -> Self {
        let mut min = Vec3::INFINITY;
        let mut max = Vec3::NEG_INFINITY;
        for v in &mesh.vertices {
            min = min.min(v.position.into());
            max = max.max(v.position.into());
        }
        let center = if mesh.vertices.is_empty() {
            Vec3::ZERO
        } else {
            (min + max) * 0.5
        };
        let radius = mesh
            .vertices
            .iter()
            .map(|v| center.distance_squared(v.position.into()))
            .fold(0.0, f32::max)
            .sqrt();
        let available = mesh.indices.len() as u32;
        let sections = mesh
            .sections
            .iter()
            .filter_map(|s| {
                let first = s.first_index.min(available);
                let count = s.index_count.min(available - first);
                (count >= 3).then(|| MeshSection {
                    first_index: index_offset + first,
                    index_count: count,
                    shading: s.material.shading,
                    material: MaterialUniforms::new(&s.material),
                })
            })
            .collect();
        Self {
            vertex_offset,
            sections,
            center,
            radius,
            coarse: mesh.coarse.map(|id| id.0),
        }
    }

    pub fn has(&self, shading: Shading) -> bool {
        self.sections.iter().any(|s| s.shading == shading)
    }
}

/// Consecutive instances of one mesh with the same winding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch {
    pub mesh: u32,
    /// The transform flips the winding order.
    pub mirrored: bool,
    pub first: u32,
    pub count: u32,
}

/// Blended item, drawn from back to front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blended {
    /// The glass sections of a single instance.
    Glass(Batch),
    Sprites {
        first: u32,
        count: u32,
    },
}

/// Everything the render passes need, with one shared instance array.
#[derive(Clone, Debug, Default)]
pub struct DrawList {
    pub instances: Vec<InstanceData>,
    /// Visible solid parts, roughly front to back.
    pub solid: Vec<Batch>,
    /// Visible previews of parts being placed.
    pub ghosts: Vec<Batch>,
    /// Shadow casters, visible or not.
    pub casters: Vec<Batch>,
    /// Hovered or selected parts, visible or not behind others.
    pub outlined: Vec<Batch>,
    pub blended: Vec<Blended>,
    pub sprites: Vec<Sprite>,
}

/// When to replace meshes by their coarse versions.
#[derive(Clone, Copy, Debug)]
pub struct Detail {
    /// Pixels that a metre covers at a distance of one metre.
    pub scale: f32,
    /// Pixels per metre from which on the fine meshes are used.
    pub fine_from: f32,
}

impl Detail {
    fn is_small(self, depth: f32) -> bool {
        self.scale < self.fine_from * depth
    }
}

struct Candidate {
    index: usize,
    mesh: u32,
    mirrored: bool,
    depth: f32,
}

impl DrawList {
    pub fn clear(&mut self) {
        self.instances.clear();
        self.solid.clear();
        self.ghosts.clear();
        self.casters.clear();
        self.outlined.clear();
        self.blended.clear();
        self.sprites.clear();
    }

    /// Rebuilds the list for a scene. Instances with unknown meshes or broken
    /// transforms are skipped.
    pub fn build(
        &mut self,
        scene: &Scene,
        meshes: &[MeshInfo],
        view_projection: &Mat4,
        light: &Mat4,
        detail: Detail,
    ) {
        self.clear();
        let forward = (scene.camera.target - scene.camera.eye).normalize_or(Vec3::NEG_Z);
        let eye = scene.camera.eye;
        let camera_frustum = frustum_planes(view_projection);
        let light_frustum = frustum_planes(light);

        let mut solid = Vec::new();
        let mut ghosts = Vec::new();
        let mut casters = Vec::new();
        let mut outlined = Vec::new();
        let mut blended: Vec<(f32, Blended)> = Vec::new();

        for (index, instance) in scene.instances.iter().enumerate() {
            let Some(mesh) = meshes.get(instance.mesh.0 as usize) else {
                continue;
            };
            if mesh.sections.is_empty() || !instance.transform.is_finite() {
                continue;
            }
            let center = instance.transform.transform_point3(mesh.center);
            let m = glam::Mat3::from_mat4(instance.transform);
            let stretch = m
                .x_axis
                .length_squared()
                .max(m.y_axis.length_squared())
                .max(m.z_axis.length_squared());
            // Exact for rotation and scale; the factor covers mild shearing.
            let radius = mesh.radius * stretch.sqrt() * 1.05;
            let depth = (center - eye).dot(forward);
            let coarse = mesh
                .coarse
                .filter(|&i| (i as usize) < meshes.len())
                .unwrap_or(instance.mesh.0);
            let candidate = || Candidate {
                index,
                mesh: if detail.is_small(depth) {
                    coarse
                } else {
                    instance.mesh.0
                },
                mirrored: m.determinant() < 0.0,
                depth,
            };
            let visible = sphere_in_frustum(&camera_frustum, center, radius);
            if is_ghost(instance.overlay) {
                if visible {
                    ghosts.push(candidate());
                }
                continue;
            }
            if sphere_in_frustum(&light_frustum, center, radius) {
                // Nobody can count the corners of a soft shadow.
                casters.push(Candidate {
                    mesh: coarse,
                    ..candidate()
                });
            }
            if visible {
                if mesh.has(Shading::Opaque) {
                    solid.push(candidate());
                }
                if mesh.has(Shading::Glass) {
                    let c = candidate();
                    let first = self.instances.len() as u32;
                    self.instances.push(InstanceData::new(instance, c.mirrored));
                    let batch = Batch {
                        mesh: c.mesh,
                        mirrored: c.mirrored,
                        first,
                        count: 1,
                    };
                    blended.push((c.depth, Blended::Glass(batch)));
                }
                if instance.overlay != Overlay::None {
                    outlined.push(candidate());
                }
            }
        }

        for (candidates, batches) in [
            (&mut solid, &mut self.solid),
            (&mut ghosts, &mut self.ghosts),
            (&mut casters, &mut self.casters),
            (&mut outlined, &mut self.outlined),
        ] {
            group(candidates, &scene.instances, &mut self.instances, batches);
        }

        let mut loose = Vec::with_capacity(scene.particles.len() + scene.beams.len());
        sprites::collect(scene, forward, &mut loose);
        blended.extend(loose.iter().enumerate().map(|(i, s)| {
            let depth = (Vec3::from_slice(&s.centre_kind[..3]) - eye).dot(forward);
            (
                depth,
                Blended::Sprites {
                    first: i as u32,
                    count: 1,
                },
            )
        }));
        blended.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, item) in blended {
            let Blended::Sprites { first, .. } = item else {
                self.blended.push(item);
                continue;
            };
            let position = self.sprites.len() as u32;
            self.sprites.push(loose[first as usize]);
            match self.blended.last_mut() {
                Some(Blended::Sprites { count, .. }) => *count += 1,
                _ => self.blended.push(Blended::Sprites {
                    first: position,
                    count: 1,
                }),
            }
        }
    }
}

/// Merges candidates that share a mesh and winding into instanced batches,
/// nearest batch first to benefit from early depth rejection.
fn group(
    candidates: &mut [Candidate],
    source: &[Instance],
    instances: &mut Vec<InstanceData>,
    batches: &mut Vec<Batch>,
) {
    candidates.sort_by(|a, b| {
        (a.mesh, a.mirrored)
            .cmp(&(b.mesh, b.mirrored))
            .then_with(|| a.depth.total_cmp(&b.depth))
    });
    let mut keyed: Vec<(f32, Batch)> = Vec::new();
    for c in candidates.iter() {
        let position = instances.len() as u32;
        instances.push(InstanceData::new(&source[c.index], c.mirrored));
        match keyed.last_mut() {
            Some((_, batch)) if batch.mesh == c.mesh && batch.mirrored == c.mirrored => {
                batch.count += 1
            }
            _ => {
                let batch = Batch {
                    mesh: c.mesh,
                    mirrored: c.mirrored,
                    first: position,
                    count: 1,
                };
                keyed.push((c.depth, batch));
            }
        }
    }
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    batches.extend(keyed.into_iter().map(|(_, batch)| batch));
}

/// Inward-facing planes of a clip space volume with depth from 0 to 1.
pub fn frustum_planes(view_projection: &Mat4) -> [Vec4; 6] {
    let m = view_projection.transpose();
    let (x, y, z, w) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);
    [w + x, w - x, w + y, w - y, z, w - z].map(|p| p / p.truncate().length().max(1e-12))
}

pub fn sphere_in_frustum(planes: &[Vec4; 6], center: Vec3, radius: f32) -> bool {
    planes.iter().all(|p| p.dot(center.extend(1.0)) >= -radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, vec3};
    use pf_scene::{Camera, Material, MeshId, Particle, ParticleKind, Section, Vertex};

    fn mesh(shadings: &[Shading]) -> MeshData {
        let vertex = |x: f32, y: f32| Vertex {
            position: [x, y, 0.0],
            ..Default::default()
        };
        MeshData {
            vertices: vec![vertex(-0.5, -0.5), vertex(0.5, -0.5), vertex(0.0, 0.5)],
            indices: [0, 1, 2].repeat(shadings.len()),
            sections: shadings
                .iter()
                .enumerate()
                .map(|(i, &shading)| Section {
                    material: Material {
                        shading,
                        ..Default::default()
                    },
                    first_index: i as u32 * 3,
                    index_count: 3,
                })
                .collect(),
            coarse: None,
        }
    }

    fn infos() -> Vec<MeshInfo> {
        vec![
            MeshInfo::new(&mesh(&[Shading::Opaque]), 0, 0),
            MeshInfo::new(&mesh(&[Shading::Opaque, Shading::Glass]), 3, 3),
        ]
    }

    fn scene() -> Scene {
        Scene::new(Camera::facing(Vec2::ZERO, 8.0, 0.5))
    }

    fn at(mesh: u32, x: f32, z: f32) -> Instance {
        Instance::new(MeshId(mesh), Mat4::from_translation(vec3(x, 0.0, z)))
    }

    fn build(scene: &Scene) -> DrawList {
        build_from(scene, &infos())
    }

    fn build_from(scene: &Scene, infos: &[MeshInfo]) -> DrawList {
        let view_projection = scene.camera.projection(1.5) * scene.camera.view();
        let light = crate::shadow::ShadowFit::new(
            scene.sun.direction,
            scene.shadow_center,
            scene.shadow_extent,
            1024,
        );
        let mut list = DrawList::default();
        let detail = Detail {
            scale: 1000.0,
            fine_from: 50.0,
        };
        list.build(
            scene,
            infos,
            &view_projection,
            &light.view_projection,
            detail,
        );
        list
    }

    fn total(batches: &[Batch]) -> u32 {
        batches.iter().map(|b| b.count).sum()
    }

    #[test]
    fn distant_meshes_and_shadow_casters_are_coarse() {
        let mut infos = infos();
        infos[1].coarse = Some(0);
        let mut s = scene();
        s.instances = vec![at(1, 0.0, 0.0)];
        // 1000 pixels per metre at one metre are 50 at 20 metres.
        let distance = s.camera.eye.z;
        assert!(distance < 20.0, "{distance}");
        let near = build_from(&s, &infos);
        assert_eq!((near.solid[0].mesh, near.casters[0].mesh), (1, 0));
        s.instances = vec![at(1, 0.0, distance - 25.0)];
        let far = build_from(&s, &infos);
        assert_eq!(far.solid[0].mesh, 0);
        // A reference to nowhere is ignored.
        infos[1].coarse = Some(99);
        assert_eq!(build_from(&s, &infos).solid[0].mesh, 1);
    }

    #[test]
    fn same_meshes_share_a_batch() {
        let mut s = scene();
        s.instances = vec![
            at(0, 0.0, 0.0),
            at(1, 1.0, 0.5),
            at(0, 2.0, 0.0),
            at(0, -2.0, -0.5),
        ];
        let list = build(&s);
        assert_eq!(list.solid.len(), 2);
        // Mesh 1 is nearest, so its batch comes first.
        assert_eq!((list.solid[0].mesh, list.solid[0].count), (1, 1));
        assert_eq!((list.solid[1].mesh, list.solid[1].count), (0, 3));
        assert_eq!(total(&list.casters), 4);
        let end = list
            .solid
            .iter()
            .chain(&list.casters)
            .map(|b| b.first + b.count)
            .max()
            .unwrap();
        assert!(end as usize <= list.instances.len());
    }

    #[test]
    fn mirrored_instances_get_their_own_batch() {
        let mut s = scene();
        let mut mirrored = at(0, 1.0, 0.0);
        mirrored.transform *= Mat4::from_scale(vec3(-1.0, 1.0, 1.0));
        s.instances = vec![at(0, 0.0, 0.0), mirrored, at(0, 2.0, 0.0)];
        let list = build(&s);
        assert_eq!(list.solid.len(), 2);
        let flipped = list.solid.iter().find(|b| b.mirrored).unwrap();
        assert_eq!(flipped.count, 1);
        assert_eq!(list.instances[flipped.first as usize].extra[1], -1.0);
    }

    #[test]
    fn invisible_instances_still_cast_shadows() {
        let mut s = scene();
        s.shadow_extent = Vec2::new(30.0, 10.0);
        s.instances = vec![at(0, 0.0, 0.0), at(0, 12.0, 0.0), at(0, 500.0, 0.0)];
        let list = build(&s);
        assert_eq!(total(&list.solid), 1);
        assert_eq!(total(&list.casters), 2);
    }

    #[test]
    fn ghosts_neither_cast_shadows_nor_count_as_solid() {
        let mut s = scene();
        s.instances = vec![Instance {
            overlay: Overlay::GhostValid,
            ..at(1, 0.0, 0.0)
        }];
        let list = build(&s);
        assert!(list.solid.is_empty() && list.casters.is_empty() && list.blended.is_empty());
        assert_eq!(total(&list.ghosts), 1);
    }

    #[test]
    fn blended_items_are_sorted_back_to_front() {
        let mut s = scene();
        s.instances = vec![at(1, 0.0, 0.5), at(1, 0.0, -0.5)];
        let puff = |z: f32| Particle {
            kind: ParticleKind::Smoke,
            position: vec3(0.0, 0.0, z),
            velocity: Vec3::ZERO,
            size: 0.2,
            rotation: 0.0,
            color: Vec4::ONE,
            seed: 0.0,
        };
        s.particles = vec![puff(1.0), puff(0.0), puff(0.2)];
        let list = build(&s);
        let depth = |batch: &Batch| list.instances[batch.first as usize].rows[2][3];
        match list.blended.as_slice() {
            [
                Blended::Glass(a),
                Blended::Sprites { first: 0, count: 2 },
                Blended::Glass(b),
                Blended::Sprites { first: 2, count: 1 },
            ] => {
                assert_eq!((depth(a), depth(b)), (-0.5, 0.5));
            }
            other => panic!("unexpected order: {other:?}"),
        }
        assert_eq!(list.sprites[0].centre_kind[2], 0.0);
        assert_eq!(list.sprites[2].centre_kind[2], 1.0);
    }

    #[test]
    fn bad_instances_are_skipped() {
        let mut s = scene();
        s.instances = vec![at(99, 0.0, 0.0), at(0, f32::NAN, 0.0), at(0, 0.0, 0.0)];
        assert_eq!(total(&build(&s).solid), 1);
    }

    #[test]
    fn sections_outside_the_index_data_are_clipped() {
        let mut data = mesh(&[Shading::Opaque]);
        data.sections[0].index_count = 1000;
        data.sections.push(Section {
            material: Material::default(),
            first_index: 50,
            index_count: 3,
        });
        let info = MeshInfo::new(&data, 0, 10);
        assert_eq!(info.sections.len(), 1);
        assert_eq!(
            (info.sections[0].first_index, info.sections[0].index_count),
            (10, 3)
        );
    }
}
