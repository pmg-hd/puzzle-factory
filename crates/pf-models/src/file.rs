//! The models that are not made by code: `models/*.bin`, see
//! [`pf_scene::model_file`].

use crate::kit::smoothstep;
use glam::{Mat3, Mat4, Vec3};
use pf_scene::model_file::{self, Level, Surface};
use pf_scene::{AssetSource, Material, MeshData, Section, Vertex};

/// Reads a model, finest version first. `None` if there is no usable file.
/// Sections that shine get `emissive`.
pub fn load(
    assets: Option<&dyn AssetSource>,
    name: &str,
    emissive: [f32; 3],
) -> Option<Vec<MeshData>> {
    let bytes = assets?.read(&format!("models/{name}.bin"));
    match bytes.and_then(|bytes| model_file::decode(&bytes)) {
        Ok(levels) => {
            let base = Material {
                texture: model_file::atlas(name)?,
                ..Material::default()
            };
            let meshes: Vec<_> = levels
                .into_iter()
                .filter(|level| !level.indices.is_empty())
                .map(|level| mesh(level, base, emissive))
                .collect();
            (!meshes.is_empty()).then_some(meshes)
        }
        Err(error) => {
            log::warn!("doing without the model {name}: {error:#}");
            None
        }
    }
}

fn mesh(level: Level, base: Material, emissive: [f32; 3]) -> MeshData {
    let sections = level
        .parts
        .iter()
        .map(|part| Section {
            material: match part.surface {
                Surface::Plain => base,
                Surface::Metal => Material {
                    metallic: 1.0,
                    ..base
                },
                Surface::Glow => Material { emissive, ..base },
            },
            first_index: part.first_index,
            index_count: part.index_count,
        })
        .collect();
    MeshData {
        vertices: level.vertices,
        indices: level.indices,
        sections,
        coarse: None,
    }
}

/// Corners of the smallest box around a mesh.
pub fn bounds(mesh: &MeshData) -> (Vec3, Vec3) {
    mesh.vertices
        .iter()
        .map(|v| Vec3::from(v.position))
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(low, high), p| {
            (low.min(p), high.max(p))
        })
}

/// Moves, turns and stretches a mesh; not for mirroring.
pub fn transform(mesh: &mut MeshData, by: Mat4) {
    let turn = Mat3::from_mat4(by);
    let upright = turn.inverse().transpose();
    for v in &mut mesh.vertices {
        v.position = by.transform_point3(v.position.into()).into();
        let normal = (upright * Vec3::from(v.normal)).normalize_or(Vec3::Z);
        let [x, y, z, sign] = v.tangent;
        let tangent = turn * Vec3::new(x, y, z);
        let tangent = (tangent - normal * normal.dot(tangent))
            .try_normalize()
            .unwrap_or_else(|| normal.any_orthonormal_vector());
        v.normal = normal.into();
        v.tangent = tangent.extend(sign).into();
    }
}

/// Stretches a mesh to fill the box between two corners.
pub fn fit(mesh: &mut MeshData, low: Vec3, high: Vec3) {
    let (from, to) = bounds(mesh);
    let scale = (high - low) / (to - from).max(Vec3::splat(1e-3));
    let by = Mat4::from_translation(low) * Mat4::from_scale(scale) * Mat4::from_translation(-from);
    transform(mesh, by);
}

/// Takes the triangles out whose middle is where `wanted` says.
pub fn cut_out(mesh: &mut MeshData, wanted: impl Fn(Vec3) -> bool) -> MeshData {
    let mut taken = MeshData {
        vertices: mesh.vertices.clone(),
        ..MeshData::default()
    };
    let mut rest = MeshData {
        vertices: std::mem::take(&mut mesh.vertices),
        ..MeshData::default()
    };
    for section in &mesh.sections {
        let range = section.first_index as usize..;
        let indices = &mesh.indices[range][..section.index_count as usize];
        let starts = [&taken, &rest].map(|part| part.indices.len());
        for t in indices.as_chunks::<3>().0 {
            let corners = t.map(|i| Vec3::from(rest.vertices[i as usize].position));
            let middle = corners.iter().sum::<Vec3>() / 3.0;
            let part = if wanted(middle) {
                &mut taken
            } else {
                &mut rest
            };
            part.indices.extend(t);
        }
        for (part, start) in [&mut taken, &mut rest].into_iter().zip(starts) {
            if part.indices.len() > start {
                part.sections.push(Section {
                    material: section.material,
                    first_index: start as u32,
                    index_count: (part.indices.len() - start) as u32,
                });
            }
        }
    }
    *mesh = compact(rest);
    compact(taken)
}

/// Every section costs draw calls. Gives small ones the material of the
/// largest, which nobody notices from afar. Those that shine stay.
pub fn merge_small_sections(mesh: &mut MeshData) {
    let Some(largest) = mesh.sections.iter().max_by_key(|s| s.index_count).cloned() else {
        return;
    };
    let limit = mesh.indices.len() as u32 / 4;
    let (small, mut kept): (Vec<_>, Vec<_>) = mesh
        .sections
        .iter()
        .cloned()
        .partition(|s| s.index_count < limit && s.material.emissive == [0.0; 3]);
    kept.sort_by_key(|s| s.first_index != largest.first_index);
    let mut indices = Vec::with_capacity(mesh.indices.len());
    let mut copy = |section: &Section| {
        let range = section.first_index as usize..;
        indices.extend_from_slice(&mesh.indices[range][..section.index_count as usize]);
        indices.len() as u32
    };
    let mut start = 0;
    for (i, section) in kept.iter_mut().enumerate() {
        let mut end = copy(section);
        if i == 0 {
            end = small.iter().map(&mut copy).last().unwrap_or(end);
        }
        (section.first_index, section.index_count) = (start, end - start);
        start = end;
    }
    (mesh.indices, mesh.sections) = (indices, kept);
}

/// Drops the vertices that nothing uses.
fn compact(mut mesh: MeshData) -> MeshData {
    let mut places = vec![u32::MAX; mesh.vertices.len()];
    let mut vertices: Vec<Vertex> = Vec::new();
    for i in &mut mesh.indices {
        let place = &mut places[*i as usize];
        if *place == u32::MAX {
            *place = vertices.len() as u32;
            vertices.push(mesh.vertices[*i as usize]);
        }
        *i = *place;
    }
    mesh.vertices = vertices;
    mesh
}

/// Makes the lamp glass of a mesh brightest around the flame in its lower half.
pub fn shine(mesh: &mut MeshData) {
    for section in &mesh.sections {
        if section.material.emissive == [0.0; 3] {
            continue;
        }
        let range = section.first_index as usize..;
        let indices = &mesh.indices[range][..section.index_count as usize];
        let heights = indices
            .iter()
            .map(|&i| mesh.vertices[i as usize].position[1]);
        let (low, high) = heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), y| {
            (low.min(y), high.max(y))
        });
        for &i in indices {
            let v = &mut mesh.vertices[i as usize];
            let t = (v.position[1] - low) / (high - low).max(1e-3);
            let light = 1.0 - 0.75 * smoothstep(0.0, 0.62, (t - 0.38).abs());
            let byte = (light * 255.0) as u8;
            v.color = [byte, byte, byte, 255];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Triangles in a row along `x`, one metre each, with the given materials.
    fn row(sections: &[(Material, u32)]) -> MeshData {
        let mut mesh = MeshData::default();
        for &(material, count) in sections {
            mesh.sections.push(Section {
                material,
                first_index: mesh.indices.len() as u32,
                index_count: count * 3,
            });
            for _ in 0..count {
                let x = (mesh.vertices.len() / 3) as f32;
                for (dx, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                    mesh.indices.push(mesh.vertices.len() as u32);
                    mesh.vertices.push(Vertex {
                        position: [x + dx, y, 0.0],
                        normal: [0.0, 0.0, 1.0],
                        tangent: [1.0, 0.0, 0.0, 1.0],
                        ..Vertex::default()
                    });
                }
            }
        }
        mesh
    }

    fn metal() -> Material {
        Material {
            metallic: 1.0,
            ..Material::default()
        }
    }

    #[test]
    fn cutting_keeps_every_triangle_and_its_material() {
        let mut rest = row(&[(Material::default(), 6), (metal(), 4)]);
        let taken = cut_out(&mut rest, |p| p.x > 4.0 && p.x < 8.0);
        let counts = |mesh: &MeshData| -> Vec<_> {
            mesh.sections
                .iter()
                .map(|s| (s.material.metallic, s.index_count / 3))
                .collect()
        };
        assert_eq!(counts(&taken), [(0.0, 2), (1.0, 2)]);
        assert_eq!(counts(&rest), [(0.0, 4), (1.0, 2)]);
        assert_eq!(taken.vertices.len(), 12);
        crate::kit::validate(&taken).unwrap();
        crate::kit::validate(&rest).unwrap();
        assert!(cut_out(&mut rest, |_| false).indices.is_empty());
    }

    #[test]
    fn small_sections_join_the_largest() {
        let glass = Material {
            emissive: [1.0; 3],
            ..Material::default()
        };
        let mut mesh = row(&[(glass, 1), (Material::default(), 2), (metal(), 9)]);
        merge_small_sections(&mut mesh);
        crate::kit::validate(&mesh).unwrap();
        let counts: Vec<_> = mesh.sections.iter().map(|s| s.index_count / 3).collect();
        assert_eq!(counts, [11, 1]);
        assert_eq!(mesh.sections[0].material, metal());
        assert_eq!(mesh.sections[1].material, glass);
        assert_eq!(mesh.vertices[mesh.indices[33] as usize].position[0], 0.0);
    }

    #[test]
    fn meshes_fill_their_box() {
        let mut mesh = row(&[(Material::default(), 3)]);
        transform(&mut mesh, Mat4::from_rotation_y(0.7));
        let (low, high) = (Vec3::new(-1.0, 0.0, 2.0), Vec3::new(1.0, 4.0, 3.0));
        fit(&mut mesh, low, high);
        let (from, to) = bounds(&mesh);
        assert!(from.abs_diff_eq(low, 1e-5) && to.abs_diff_eq(high, 1e-5));
        crate::kit::validate(&mesh).unwrap();
        // Normals stay at right angles to the stretched surface.
        let p = [0, 1, 2].map(|i| Vec3::from(mesh.vertices[i].position));
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
        assert!(normal.dot(mesh.vertices[0].normal.into()) > 0.999);
    }
}
