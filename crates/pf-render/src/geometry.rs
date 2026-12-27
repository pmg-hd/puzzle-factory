//! Turns meshes into the compact form that the GPU reads: 24 instead of 52
//! bytes per vertex. Reading vertices takes as much memory bandwidth as
//! writing the pictures, which is what limits a phone.
//!
//! Positions have a stream of their own, because the shadow pass and the
//! binning of tile-based GPUs need nothing else.

use crate::uniforms::MaterialUniforms;
use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};
use pf_scene::{MeshData, Shading, Vertex};

/// Position inside the box of the mesh, see [`Packing`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct PackedPosition {
    pub xyz: [u16; 3],
    /// 0 if the bitangent is flipped, otherwise 1 as a normalised integer.
    pub handedness: u16,
}

/// Everything else, decoded by `mesh.vert.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct PackedSurface {
    /// Unit vectors in octahedral mapping.
    pub normal: [i16; 2],
    pub tangent: [i16; 2],
    /// Relative to [`Packing::uv_size`].
    pub uv: [i16; 2],
    pub color: [u8; 4],
}

/// How to get the original values back. This is part of the transform of
/// every instance, so it costs the shaders nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Packing {
    pub offset: Vec3,
    /// Length of the largest position value, the same along every axis.
    pub size: f32,
    pub uv_size: f32,
}

impl Default for Packing {
    fn default() -> Self {
        Self {
            offset: Vec3::ZERO,
            size: 1.0,
            uv_size: 1.0,
        }
    }
}

impl Packing {
    fn new(vertices: &[Vertex]) -> Self {
        let mut min = Vec3::INFINITY;
        let mut max = Vec3::NEG_INFINITY;
        let mut uv_size = 0.0f32;
        for v in vertices {
            min = min.min(v.position.into());
            max = max.max(v.position.into());
            uv_size = uv_size.max(v.uv[0].abs()).max(v.uv[1].abs());
        }
        let extent = (max - min).max_element();
        if !min.is_finite() || !extent.is_finite() || !uv_size.is_finite() {
            return Self::default();
        }
        // All meshes share grids with steps of a power of two. Round values
        // stay exact this way, and neighbouring pieces of a wall fit.
        let mut step = 2f32.powi(-20);
        while (max / step).ceil().cmpgt((min / step).floor() + MAX).any() {
            step *= 2.0;
        }
        Self {
            offset: (min / step).floor() * step,
            size: step * MAX,
            uv_size: uv_size.max(1e-6),
        }
    }

    fn position(&self, v: &Vertex) -> PackedPosition {
        let step = self.size / MAX;
        let grid = ((Vec3::from(v.position) - self.offset) / step).round();
        PackedPosition {
            xyz: grid.to_array().map(|x| x as u16),
            handedness: if v.tangent[3] < 0.0 { 0 } else { u16::MAX },
        }
    }

    fn surface(&self, v: &Vertex) -> PackedSurface {
        let [x, y, z, _] = v.tangent;
        PackedSurface {
            normal: octahedral(v.normal.into()),
            tangent: octahedral(Vec3::new(x, y, z)),
            uv: v.uv.map(|x| snorm(x / self.uv_size)),
            color: v.color,
        }
    }
}

const MAX: f32 = u16::MAX as f32;

fn snorm(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// Unfolds the direction onto a square.
fn octahedral(v: Vec3) -> [i16; 2] {
    let length = v.x.abs() + v.y.abs() + v.z.abs();
    if !(length > 0.0 && length.is_finite()) {
        return [0, 0];
    }
    let n = v / length;
    let e = if n.z >= 0.0 {
        n.truncate()
    } else {
        let sign = |x: f32| if x >= 0.0 { 1.0 } else { -1.0 };
        Vec2::new((1.0 - n.y.abs()) * sign(n.x), (1.0 - n.x.abs()) * sign(n.y))
    };
    [snorm(e.x), snorm(e.y)]
}

/// One material range of an uploaded mesh. Indices are relative to the shared
/// index buffer.
#[derive(Clone, Debug)]
pub struct MeshSection {
    pub shading: Shading,
    pub material: MaterialUniforms,
    pub range: IndexRange,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndexRange {
    pub first: u32,
    pub count: u32,
    /// Number of different vertices.
    pub vertices: u32,
}

/// The two kinds of surfaces of a mesh, each in one piece.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ranges {
    pub opaque: IndexRange,
    pub glass: IndexRange,
}

impl Ranges {
    pub fn get(&self, shading: Shading) -> IndexRange {
        match shading {
            Shading::Opaque => self.opaque,
            Shading::Glass => self.glass,
        }
    }
}

/// Location of a mesh in the shared buffers, plus its bounding sphere.
#[derive(Clone, Debug, Default)]
pub struct MeshInfo {
    pub vertex_offset: i32,
    /// Opaque ones first.
    pub sections: Vec<MeshSection>,
    /// All sections with the same shading, for passes without materials.
    pub surfaces: Ranges,
    /// The same triangles for passes that only need positions: corners that
    /// differ in anything else are one vertex. Empty for meshes with a coarse
    /// version, which throws the shadow.
    pub shadow: Ranges,
    pub packing: Packing,
    pub center: Vec3,
    pub radius: f32,
    /// Index of a cheaper version for when this one is small.
    pub coarse: Option<u32>,
}

impl MeshInfo {
    pub fn has(&self, shading: Shading) -> bool {
        self.surfaces.get(shading).count > 0
    }

    /// Moves the ranges to where the data ends up in the shared buffers.
    pub fn place(mut self, vertex_offset: i32, index_offset: u32) -> Self {
        self.vertex_offset += vertex_offset;
        for range in self.sections.iter_mut().map(|s| &mut s.range).chain([
            &mut self.surfaces.opaque,
            &mut self.surfaces.glass,
            &mut self.shadow.opaque,
            &mut self.shadow.glass,
        ]) {
            range.first += index_offset;
        }
        self
    }
}

/// A mesh that is ready for the shared buffers, with ranges that start at 0.
#[derive(Clone, Debug, Default)]
pub struct PackedMesh {
    pub positions: Vec<PackedPosition>,
    pub surfaces: Vec<PackedSurface>,
    pub indices: Vec<u32>,
    pub info: MeshInfo,
}

impl PackedMesh {
    /// `casts_shadows` is whether the shadow pass may draw this very mesh.
    /// Sections that point outside of the index data are clipped.
    pub fn new(mesh: &MeshData, casts_shadows: bool) -> Result<Self> {
        let count = mesh.vertices.len();
        ensure!(
            mesh.indices.iter().all(|&i| (i as usize) < count),
            "it has indices without vertices"
        );
        let packing = Packing::new(&mesh.vertices);
        let positions: Vec<_> = mesh.vertices.iter().map(|v| packing.position(v)).collect();
        let surfaces = mesh.vertices.iter().map(|v| packing.surface(v)).collect();

        let mut indices = Vec::with_capacity(mesh.indices.len());
        let mut sections = Vec::new();
        let mut kinds = Ranges::default();
        for (shading, kind) in [
            (Shading::Opaque, &mut kinds.opaque),
            (Shading::Glass, &mut kinds.glass),
        ] {
            let start = indices.len();
            for s in mesh
                .sections
                .iter()
                .filter(|s| s.material.shading == shading)
            {
                let rest = mesh.indices.get(s.first_index as usize..).unwrap_or(&[]);
                let part = &rest[..rest.len().min(s.index_count as usize)];
                let part = part.as_chunks::<3>().0.as_flattened();
                if part.is_empty() {
                    continue;
                }
                sections.push(MeshSection {
                    shading,
                    material: MaterialUniforms::new(&s.material),
                    range: IndexRange {
                        first: indices.len() as u32,
                        count: part.len() as u32,
                        vertices: different(part, count),
                    },
                });
                indices.extend_from_slice(part);
            }
            *kind = IndexRange {
                first: start as u32,
                count: (indices.len() - start) as u32,
                vertices: different(&indices[start..], count),
            };
        }

        let mut shadow = Ranges::default();
        if casts_shadows {
            let same = first_at_position(&positions);
            for (source, target) in [
                (kinds.opaque, &mut shadow.opaque),
                (kinds.glass, &mut shadow.glass),
            ] {
                let range = source.first as usize..(source.first + source.count) as usize;
                let mut corners: Vec<u32> =
                    indices[range].iter().map(|&i| same[i as usize]).collect();
                // Slivers that vanish on the grid.
                corners = corners
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .filter(|[a, b, c]| a != b && b != c && a != c)
                    .flatten()
                    .copied()
                    .collect();
                corners = cache_friendly(&corners, count);
                *target = IndexRange {
                    first: indices.len() as u32,
                    count: corners.len() as u32,
                    vertices: different(&corners, count),
                };
                indices.extend_from_slice(&corners);
            }
        }

        let (center, radius) = bounding_sphere(&mesh.vertices);
        Ok(Self {
            positions,
            surfaces,
            indices,
            info: MeshInfo {
                vertex_offset: 0,
                sections,
                surfaces: kinds,
                shadow,
                packing,
                center,
                radius,
                coarse: mesh.coarse.map(|id| id.0),
            },
        })
    }
}

fn bounding_sphere(vertices: &[Vertex]) -> (Vec3, f32) {
    if vertices.is_empty() {
        return (Vec3::ZERO, 0.0);
    }
    let mut min = Vec3::INFINITY;
    let mut max = Vec3::NEG_INFINITY;
    for v in vertices {
        min = min.min(v.position.into());
        max = max.max(v.position.into());
    }
    let center = (min + max) * 0.5;
    let radius = vertices
        .iter()
        .map(|v| center.distance_squared(v.position.into()))
        .fold(0.0, f32::max)
        .sqrt();
    (center, radius)
}

/// Counts the different indices below `limit`.
fn different(indices: &[u32], limit: usize) -> u32 {
    let mut seen = vec![false; limit];
    indices
        .iter()
        .filter(|&&i| !std::mem::replace(&mut seen[i as usize], true))
        .count() as u32
}

/// For every vertex the first one with the same position.
fn first_at_position(positions: &[PackedPosition]) -> Vec<u32> {
    let mut order: Vec<u64> = positions
        .iter()
        .map(|p| {
            let [x, y, z] = p.xyz.map(u64::from);
            x << 32 | y << 16 | z
        })
        .collect();
    let keys = order.clone();
    let mut sorted: Vec<u32> = (0..positions.len() as u32).collect();
    sorted.sort_unstable_by_key(|&i| (keys[i as usize], i));
    let mut first = 0;
    for (n, &i) in sorted.iter().enumerate() {
        if n == 0 || keys[i as usize] != keys[first as usize] {
            first = i;
        }
        order[i as usize] = u64::from(first);
    }
    order.into_iter().map(|i| i as u32).collect()
}

/// Sorts triangles so that most corners were transformed shortly before
/// (Sander, Nehab and Barczak, "Fast Triangle Reordering for Vertex Locality
/// and Reduced Overdraw", 2007). Takes linear time.
fn cache_friendly(indices: &[u32], vertices: usize) -> Vec<u32> {
    /// Vertices that every GPU can be expected to remember.
    const CACHE: u32 = 16;
    let triangles = indices.as_chunks::<3>().0;
    // Triangles around each vertex, as ranges of one list.
    let mut live = vec![0u32; vertices];
    for &i in indices {
        live[i as usize] += 1;
    }
    let mut start = Vec::with_capacity(vertices + 1);
    let mut sum = 0;
    for &n in &live {
        start.push(sum);
        sum += n as usize;
    }
    start.push(sum);
    let mut around = vec![0u32; sum];
    let mut filled = start.clone();
    for (t, triangle) in triangles.iter().enumerate() {
        for &i in triangle {
            around[filled[i as usize]] = t as u32;
            filled[i as usize] += 1;
        }
    }

    let mut stamp = vec![0u32; vertices];
    let mut time = CACHE + 1;
    let mut emitted = vec![false; triangles.len()];
    let mut recent = Vec::new();
    let mut ring = Vec::new();
    let mut cursor = 0;
    let mut out = Vec::with_capacity(indices.len());
    let mut fan = indices.first().copied();
    while let Some(center) = fan {
        ring.clear();
        for &t in &around[start[center as usize]..start[center as usize + 1]] {
            if std::mem::replace(&mut emitted[t as usize], true) {
                continue;
            }
            for &i in &triangles[t as usize] {
                out.push(i);
                recent.push(i);
                ring.push(i);
                live[i as usize] -= 1;
                if time - stamp[i as usize] > CACHE {
                    stamp[i as usize] = time;
                    time += 1;
                }
            }
        }
        // Go on with the oldest corner that will still be remembered.
        fan = ring
            .iter()
            .copied()
            .filter(|&i| live[i as usize] > 0)
            .max_by_key(|&i| {
                let age = time - stamp[i as usize];
                if age + 2 * live[i as usize] <= CACHE {
                    age
                } else {
                    0
                }
            });
        while fan.is_none() {
            match recent.pop() {
                Some(i) if live[i as usize] > 0 => fan = Some(i),
                Some(_) => {}
                None => break,
            }
        }
        while fan.is_none() && cursor < vertices {
            if live[cursor] > 0 {
                fan = Some(cursor as u32);
            }
            cursor += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_scene::{Material, MeshId, Section};
    use std::collections::VecDeque;

    fn vertex(position: [f32; 3]) -> Vertex {
        Vertex {
            position,
            normal: [0.0, 0.0, 1.0],
            tangent: [1.0, 0.0, 0.0, 1.0],
            ..Vertex::default()
        }
    }

    fn section(first_index: u32, index_count: u32, shading: Shading) -> Section {
        Section {
            material: Material {
                shading,
                ..Material::default()
            },
            first_index,
            index_count,
        }
    }

    /// Like the vertex shader.
    fn unfold([x, y]: [i16; 2]) -> Vec3 {
        let [x, y] = [x, y].map(|v| f32::from(v) / 32767.0);
        let mut n = Vec3::new(x, y, 1.0 - x.abs() - y.abs());
        let t = (-n.z).max(0.0);
        n.x += if n.x >= 0.0 { -t } else { t };
        n.y += if n.y >= 0.0 { -t } else { t };
        n.normalize()
    }

    #[test]
    fn directions_survive() {
        let mut worst = 1.0f32;
        for i in 0..2000 {
            let z = 1.0 - (i as f32 + 0.5) / 1000.0;
            let angle = i as f32 * 2.4;
            let r = (1.0 - z * z).sqrt();
            let v = Vec3::new(r * angle.cos(), r * angle.sin(), z);
            worst = worst.min(unfold(octahedral(v)).dot(v));
        }
        assert!(worst > 0.999_999, "{worst}");
        for axis in [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ] {
            assert!(unfold(octahedral(axis)).dot(axis) > 0.999_999, "{axis}");
        }
        assert_eq!(octahedral(Vec3::ZERO), [0, 0]);
        assert_eq!(octahedral(Vec3::NAN), [0, 0]);
    }

    #[test]
    fn positions_and_texture_coordinates_survive() {
        let mut vertices: Vec<_> = (0..500)
            .map(|i| {
                let t = i as f32;
                Vertex {
                    uv: [t * 0.03 - 5.0, 9.0 - t * 0.01],
                    ..vertex([(t * 0.7).sin() * 0.61, t * 0.001 - 3.0, (t * 1.3).cos()])
                }
            })
            .collect();
        vertices[7].tangent[3] = -1.0;
        let packing = Packing::new(&vertices);
        for (i, v) in vertices.iter().enumerate() {
            let packed = packing.position(v);
            let back =
                packing.offset + Vec3::from(packed.xyz.map(|x| f32::from(x) / MAX)) * packing.size;
            assert!(back.abs_diff_eq(v.position.into(), 2e-5), "{back} {v:?}");
            assert_eq!(packed.handedness == 0, i == 7);
            for (a, b) in packing.surface(v).uv.iter().zip(v.uv) {
                assert!((f32::from(*a) / 32767.0 * packing.uv_size - b).abs() < 3e-4);
            }
        }
    }

    #[test]
    fn round_sizes_are_exact() {
        let packing = Packing::new(&[vertex([-1.5, 0.25, -0.3]), vertex([1.5, 2.0, 0.7])]);
        for x in [-1.5, 0.25, 1.0, 1.5] {
            let packed = packing.position(&vertex([x, 0.25, 0.0])).xyz[0];
            let back = packing.offset.x + f32::from(packed) * (packing.size / MAX);
            assert_eq!(back, x);
        }
    }

    #[test]
    fn broken_values_are_harmless() {
        for bad in [f32::NAN, f32::INFINITY, 1e30] {
            let mesh = MeshData {
                vertices: vec![vertex([bad, 0.0, 0.0]), vertex([0.0; 3]), vertex([1.0; 3])],
                indices: vec![0, 1, 2],
                sections: vec![section(0, 3, Shading::Opaque)],
                coarse: None,
            };
            PackedMesh::new(&mesh, true).unwrap();
        }
        assert!(
            PackedMesh::new(&MeshData::default(), true)
                .unwrap()
                .info
                .sections
                .is_empty()
        );
        let mesh = MeshData {
            indices: vec![0],
            ..MeshData::default()
        };
        assert!(PackedMesh::new(&mesh, true).is_err());
    }

    #[test]
    fn sections_are_clipped_and_grouped() {
        let mesh = MeshData {
            vertices: (0..4)
                .map(|i| vertex([i as f32, (i * i) as f32, 0.0]))
                .collect(),
            indices: vec![0, 1, 2, 1, 2, 3, 0, 1, 3],
            sections: vec![
                section(0, 3, Shading::Opaque),
                section(3, 3, Shading::Glass),
                section(6, 1000, Shading::Opaque),
                section(50, 3, Shading::Opaque),
            ],
            coarse: Some(MeshId(5)),
        };
        let packed = PackedMesh::new(&mesh, false).unwrap();
        assert_eq!(packed.indices, [0, 1, 2, 0, 1, 3, 1, 2, 3]);
        let info = packed.info.place(7, 100);
        let ranges: Vec<_> = info
            .sections
            .iter()
            .map(|s| (s.range.first, s.range.count))
            .collect();
        assert_eq!(ranges, [(100, 3), (103, 3), (106, 3)]);
        let expected = |first, count, vertices| IndexRange {
            first,
            count,
            vertices,
        };
        assert_eq!(info.surfaces.opaque, expected(100, 6, 4));
        assert_eq!(info.surfaces.glass, expected(106, 3, 3));
        assert_eq!((info.vertex_offset, info.coarse), (7, Some(5)));
        assert!(info.has(Shading::Glass));
    }

    /// Average number of vertices that have to be transformed per triangle.
    fn misses(indices: &[u32]) -> f32 {
        let mut cache = VecDeque::new();
        let mut misses = 0;
        for &i in indices {
            if !cache.contains(&i) {
                misses += 1;
                cache.push_back(i);
                if cache.len() > 16 {
                    cache.pop_front();
                }
            }
        }
        misses as f32 * 3.0 / indices.len() as f32
    }

    #[test]
    fn shadows_need_fewer_vertices() {
        // A grid of separate squares, as hard edges would make them.
        let side = 24;
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let first = vertices.len() as u32;
                for [dx, dy] in [[0, 0], [1, 0], [1, 1], [0, 1]] {
                    vertices.push(vertex([(x + dx) as f32, (y + dy) as f32, 0.0]));
                }
                indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
            }
        }
        let count = indices.len();
        let mesh = MeshData {
            vertices,
            indices,
            sections: vec![section(0, count as u32, Shading::Opaque)],
            coarse: None,
        };
        let packed = PackedMesh::new(&mesh, true).unwrap();
        let shadow = packed.info.shadow.opaque;
        assert_eq!(shadow.count as usize, count);
        assert_eq!(shadow.vertices, 25 * 25);
        let sorted = &packed.indices[shadow.first as usize..];
        assert!(misses(sorted) < 0.8, "{}", misses(sorted));
        // The same triangles as before, whatever their order.
        let canonical = |indices: &[u32]| {
            let mut triangles: Vec<_> = indices
                .chunks(3)
                .map(|t| {
                    let mut corners: Vec<_> = t
                        .iter()
                        .map(|&i| packed.positions[i as usize].xyz)
                        .collect();
                    let lowest = (0..3).min_by_key(|&k| corners[k]).unwrap();
                    corners.rotate_left(lowest);
                    corners
                })
                .collect();
            triangles.sort();
            triangles
        };
        assert_eq!(canonical(sorted), canonical(&packed.indices[..count]));
        let skipped = PackedMesh::new(&mesh, false).unwrap();
        assert_eq!(skipped.info.shadow, Ranges::default());
    }
}
