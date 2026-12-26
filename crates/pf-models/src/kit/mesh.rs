//! Incremental construction of [`MeshData`].

use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use pf_scene::{Material, MeshData, Section, Vertex};

/// Triangles smaller than this many square metres are dropped.
const MIN_AREA: f32 = 1e-9;

/// Vertex paint: a linear tint and a baked occlusion factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub tint: Vec3,
    /// 1 is unoccluded, 0 fully occluded.
    pub light: f32,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            tint: Vec3::ONE,
            light: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct RawVertex {
    pos: Vec3,
    normal: Vec3,
    uv: Vec2,
    paint: Paint,
}

/// Builds a mesh out of transformed primitives.
///
/// Winding never has to be thought about: every triangle is oriented so that
/// its front face agrees with its vertex normals. Tangents are derived from
/// the texture coordinates when the mesh is finished.
#[derive(Clone, Debug)]
pub struct MeshBuilder {
    vertices: Vec<RawVertex>,
    groups: Vec<(Material, Vec<u32>)>,
    group: usize,
    transform: Mat4,
    normal_transform: Mat3,
    paint: Paint,
    uv_offset: Vec2,
}

impl Default for MeshBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshBuilder {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            groups: vec![(Material::default(), Vec::new())],
            group: 0,
            transform: Mat4::IDENTITY,
            normal_transform: Mat3::IDENTITY,
            paint: Paint::default(),
            uv_offset: Vec2::ZERO,
        }
    }

    /// Selects the material of the following geometry. Equal materials share
    /// one section however often they are selected.
    pub fn material(&mut self, material: Material) -> &mut Self {
        self.group = match self.groups.iter().position(|(m, _)| *m == material) {
            Some(index) => index,
            None => {
                self.groups.push((material, Vec::new()));
                self.groups.len() - 1
            }
        };
        self
    }

    /// Sets the vertex tint of the following geometry.
    pub fn tint(&mut self, tint: impl Into<Vec3>) -> &mut Self {
        self.paint.tint = tint.into();
        self
    }

    /// Sets the baked occlusion of the following geometry, 1 being fully lit.
    pub fn light(&mut self, light: f32) -> &mut Self {
        self.paint.light = light;
        self
    }

    /// Back to a white tint without occlusion.
    pub fn clean(&mut self) -> &mut Self {
        self.paint = Paint::default();
        self
    }

    /// Shifts the texture of the following geometry, in metres, so that
    /// repeated pieces do not show the same grain.
    pub fn uv_offset(&mut self, u: f32, v: f32) -> &mut Self {
        self.uv_offset = Vec2::new(u, v);
        self
    }

    /// Runs `build` with `transform` applied on top of the current one.
    pub fn place(&mut self, transform: Mat4, build: impl FnOnce(&mut Self)) -> &mut Self {
        let saved = (self.transform, self.normal_transform);
        self.set_transform(self.transform * transform);
        build(self);
        (self.transform, self.normal_transform) = saved;
        self
    }

    fn set_transform(&mut self, transform: Mat4) {
        self.transform = transform;
        self.normal_transform = Mat3::from_mat4(transform).inverse().transpose();
    }

    /// Position in the vertex list, to be used with [`Self::repaint`].
    pub fn mark(&self) -> usize {
        self.vertices.len()
    }

    /// Edits the paint of every vertex added since `mark`. Positions and
    /// normals are given in mesh space.
    pub fn repaint(&mut self, mark: usize, mut edit: impl FnMut(Vec3, Vec3, &mut Paint)) {
        for v in &mut self.vertices[mark..] {
            edit(v.pos, v.normal, &mut v.paint);
        }
    }

    /// Replaces the texture coordinates of the vertices added since `mark`.
    pub fn remap_uv(&mut self, mark: usize, map: impl Fn(Vec3, Vec3) -> Vec2) {
        for v in &mut self.vertices[mark..] {
            v.uv = map(v.pos, v.normal);
        }
    }

    pub fn vertex(&mut self, pos: Vec3, normal: Vec3, uv: Vec2) -> u32 {
        self.vertices.push(RawVertex {
            pos: self.transform.transform_point3(pos),
            normal: (self.normal_transform * normal).normalize_or(Vec3::Z),
            uv: uv + self.uv_offset,
            paint: self.paint,
        });
        (self.vertices.len() - 1) as u32
    }

    pub fn triangle(&mut self, a: u32, b: u32, c: u32) {
        let [va, vb, vc] = [a, b, c].map(|i| self.vertices[i as usize]);
        let cross = (vb.pos - va.pos).cross(vc.pos - va.pos);
        if cross.length() < 2.0 * MIN_AREA {
            return;
        }
        let front = cross.dot(va.normal + vb.normal + vc.normal) >= 0.0;
        self.groups[self.group]
            .1
            .extend(if front { [a, b, c] } else { [a, c, b] });
    }

    /// Quad given in perimeter order, split along its shorter diagonal.
    pub fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        let p = |i: u32| self.vertices[i as usize].pos;
        if p(a).distance_squared(p(c)) <= p(b).distance_squared(p(d)) {
            self.triangle(a, b, c);
            self.triangle(a, c, d);
        } else {
            self.triangle(a, b, d);
            self.triangle(b, c, d);
        }
    }

    /// Surface patch of `rows` x `columns` vertices. `f` returns position,
    /// normal and texture coordinates.
    pub fn grid(
        &mut self,
        rows: usize,
        columns: usize,
        mut f: impl FnMut(usize, usize) -> (Vec3, Vec3, Vec2),
    ) {
        let first = self.vertices.len() as u32;
        for row in 0..rows {
            for column in 0..columns {
                let (p, n, uv) = f(row, column);
                self.vertex(p, n, uv);
            }
        }
        let index = |row: usize, column: usize| first + (row * columns + column) as u32;
        for row in 1..rows {
            for column in 1..columns {
                self.quad(
                    index(row - 1, column - 1),
                    index(row - 1, column),
                    index(row, column),
                    index(row, column - 1),
                );
            }
        }
    }

    pub fn triangle_count(&self) -> usize {
        self.groups
            .iter()
            .map(|(_, indices)| indices.len() / 3)
            .sum()
    }

    /// Computes tangents, drops unused vertices and packs everything.
    pub fn finish(self) -> MeshData {
        let tangents = self.tangents();
        let mut remap = vec![u32::MAX; self.vertices.len()];
        let mut mesh = MeshData::default();
        for (material, indices) in &self.groups {
            if indices.is_empty() {
                continue;
            }
            let first_index = mesh.indices.len() as u32;
            for &index in indices {
                let slot = &mut remap[index as usize];
                if *slot == u32::MAX {
                    *slot = mesh.vertices.len() as u32;
                    let v = &self.vertices[index as usize];
                    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                    mesh.vertices.push(Vertex {
                        position: v.pos.into(),
                        normal: v.normal.into(),
                        tangent: tangents[index as usize].into(),
                        uv: v.uv.into(),
                        color: [
                            byte(v.paint.tint.x),
                            byte(v.paint.tint.y),
                            byte(v.paint.tint.z),
                            byte(v.paint.light),
                        ],
                    });
                }
                mesh.indices.push(*slot);
            }
            mesh.sections.push(Section {
                material: *material,
                first_index,
                index_count: indices.len() as u32,
            });
        }
        mesh
    }

    fn tangents(&self) -> Vec<Vec4> {
        let mut sums = vec![(Vec3::ZERO, Vec3::ZERO); self.vertices.len()];
        for triangle in self
            .groups
            .iter()
            .flat_map(|(_, indices)| indices.as_chunks::<3>().0)
        {
            let [a, b, c] = [0, 1, 2].map(|k| &self.vertices[triangle[k] as usize]);
            let (e1, e2) = (b.pos - a.pos, c.pos - a.pos);
            let (d1, d2) = (b.uv - a.uv, c.uv - a.uv);
            let det = d1.perp_dot(d2);
            if det.abs() < 1e-14 {
                continue;
            }
            // Dividing by the determinant's sign only keeps area weighting.
            let s = det.signum();
            let t = (e1 * d2.y - e2 * d1.y) * s;
            let bt = (e2 * d1.x - e1 * d2.x) * s;
            for &index in triangle {
                sums[index as usize].0 += t;
                sums[index as usize].1 += bt;
            }
        }
        self.vertices
            .iter()
            .zip(sums)
            .map(|(v, (t, bt))| {
                let tangent = (t - v.normal * v.normal.dot(t)).normalize_or_zero();
                let tangent = if tangent == Vec3::ZERO {
                    v.normal.any_orthonormal_vector()
                } else {
                    tangent
                };
                let sign = if v.normal.cross(tangent).dot(bt) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                tangent.extend(sign)
            })
            .collect()
    }
}

/// Mirror image of a mesh in the plane `x = 0`, with front faces kept.
pub fn mirrored(mesh: &MeshData) -> MeshData {
    let mut out = mesh.clone();
    for v in &mut out.vertices {
        v.position[0] = -v.position[0];
        v.normal[0] = -v.normal[0];
        v.tangent[0] = -v.tangent[0];
        v.tangent[3] = -v.tangent[3];
    }
    for triangle in out.indices.as_chunks_mut::<3>().0 {
        triangle.swap(1, 2);
    }
    out
}
