//! Reduces a scanned-looking model of millions of triangles to a few thousand.

use super::glb::Source;
use glam::{Vec3, Vec4};
use image::RgbImage;
use meshopt::SimplifyOptions;
use std::collections::HashMap;

/// Faces that meet at a larger angle get a hard edge between them, in radians.
const CREASE: f32 = 0.85;

/// Triangles between shared corners.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

/// A detailed model with the corners joined that were split for its texture,
/// and what the reduction should preserve besides the shape.
pub struct Welded {
    pub shape: Shape,
    /// Colour and metalness.
    looks: Vec<Vec4>,
}

/// Texel at texture coordinates, 0 to 1.
pub fn texel(image: &RgbImage, u: f32, v: f32) -> Vec3 {
    let at = |t: f32, size: u32| ((t.rem_euclid(1.0) * size as f32) as u32).min(size - 1);
    let pixel = image.get_pixel(at(u, image.width()), at(v, image.height()));
    Vec3::from(pixel.0.map(f32::from)) / 255.0
}

pub fn weld(source: &Source) -> Welded {
    let mut known: HashMap<[u32; 3], u32> = HashMap::new();
    let mut shape = Shape::default();
    let mut looks: Vec<(Vec4, f32)> = Vec::new();
    let remap: Vec<u32> = source
        .positions
        .iter()
        .zip(&source.uvs)
        .map(|(&p, uv)| {
            let key = p.to_array().map(|x| (x + 0.0).to_bits());
            let index = *known.entry(key).or_insert_with(|| {
                shape.positions.push(p);
                looks.push((Vec4::ZERO, 0.0));
                shape.positions.len() as u32 - 1
            });
            let metal = texel(&source.surface, uv.x, uv.y).z;
            let look = &mut looks[index as usize];
            look.0 += texel(&source.base, uv.x, uv.y).extend(metal);
            look.1 += 1.0;
            index
        })
        .collect();
    shape.triangles = source
        .triangles
        .iter()
        .map(|t| t.map(|i| remap[i as usize]))
        .filter(|[a, b, c]| a != b && b != c && a != c)
        .collect();
    Welded {
        shape,
        looks: looks.into_iter().map(|(sum, n)| sum / n).collect(),
    }
}

impl Welded {
    /// The same model with about `target` triangles.
    pub fn reduced(&self, target: usize) -> Shape {
        let mut indices: Vec<u32> = self.shape.triangles.iter().flatten().copied().collect();
        let mut positions: Vec<[f32; 3]> =
            self.shape.positions.iter().map(|p| p.to_array()).collect();
        let mut looks: Vec<f32> = self.looks.iter().flat_map(|v| v.to_array()).collect();
        // The colour itself is baked. It only counts a little here, so that
        // edges stay where one material ends and another begins.
        let weights = [0.02, 0.02, 0.02, 0.06];
        let count = meshopt::simplify_with_update(
            &mut indices,
            &mut positions,
            &mut looks,
            &weights,
            size_of::<[f32; 4]>(),
            None,
            target * 3,
            0.2,
            SimplifyOptions::Prune | SimplifyOptions::RegularizeLight,
            None,
        );
        indices.truncate(count);
        let mut remap = vec![u32::MAX; positions.len()];
        let mut shape = Shape::default();
        for triangle in indices.as_chunks::<3>().0 {
            let p = triangle.map(|i| Vec3::from(positions[i as usize]));
            // Too thin to have a direction.
            if (p[1] - p[0]).cross(p[2] - p[0]).length() < 1e-7 {
                continue;
            }
            shape.triangles.push(triangle.map(|i| {
                let slot = &mut remap[i as usize];
                if *slot == u32::MAX {
                    *slot = shape.positions.len() as u32;
                    shape.positions.push(Vec3::from(positions[i as usize]));
                }
                *slot
            }));
        }
        shape
    }
}

/// Shading normals of the corners of every triangle and, across each edge, the
/// neighbour that shares them.
pub struct Smooth {
    pub normals: Vec<[Vec3; 3]>,
    /// Neighbour over the edge from corner `k` to the next one, unless there
    /// is a hard edge or none.
    pub neighbours: Vec<[Option<u32>; 3]>,
    /// Direction of the faces, with their area as length.
    pub faces: Vec<Vec3>,
}

impl Shape {
    pub fn corners(&self, triangle: usize) -> [Vec3; 3] {
        self.triangles[triangle].map(|i| self.positions[i as usize])
    }

    /// Without the triangles that face far away from `+z`. The limit leaves
    /// room for turning the model a little and for looking at it from aside.
    pub fn front(&self) -> Shape {
        let faces_away = |&i: &usize| {
            let [a, b, c] = self.corners(i);
            (b - a).cross(c - a).normalize_or(Vec3::Z).z < -0.6
        };
        Shape {
            positions: self.positions.clone(),
            triangles: (0..self.triangles.len())
                .filter(|i| !faces_away(i))
                .map(|i| self.triangles[i])
                .collect(),
        }
    }

    pub fn smooth(&self) -> Smooth {
        let faces: Vec<Vec3> = (0..self.triangles.len())
            .map(|i| {
                let [a, b, c] = self.corners(i);
                (b - a).cross(c - a) * 0.5
            })
            .collect();
        let mut edges: HashMap<(u32, u32), (u32, u32)> = HashMap::new();
        for (i, t) in self.triangles.iter().enumerate() {
            for k in 0..3 {
                edges.insert((t[k], t[(k + 1) % 3]), (i as u32, k as u32));
            }
        }
        let mut neighbours = vec![[None; 3]; self.triangles.len()];
        // Corners that are joined by soft edges form a group with one normal.
        let mut groups = Groups::new(self.triangles.len() * 3);
        for (i, t) in self.triangles.iter().enumerate() {
            for k in 0..3 {
                let next = (k + 1) % 3;
                let Some(&(j, l)) = edges.get(&(t[next], t[k])) else {
                    continue;
                };
                let (a, b) = (faces[i], faces[j as usize]);
                if a.angle_between(b) > CREASE {
                    continue;
                }
                neighbours[i][k] = Some(j);
                let (j, l) = (j as usize, l as usize);
                groups.join(i * 3 + k, j * 3 + (l + 1) % 3);
                groups.join(i * 3 + next, j * 3 + l);
            }
        }
        let mut sums = vec![Vec3::ZERO; self.triangles.len() * 3];
        for (i, &face) in faces.iter().enumerate() {
            let p = self.corners(i);
            for k in 0..3 {
                let (to_next, to_last) = (p[(k + 1) % 3] - p[k], p[(k + 2) % 3] - p[k]);
                let angle = to_next.angle_between(to_last);
                sums[groups.root(i * 3 + k)] += face.normalize_or_zero() * angle;
            }
        }
        let normals = faces
            .iter()
            .enumerate()
            .map(|(i, face)| {
                std::array::from_fn(|k| {
                    let own = face.normalize_or(Vec3::Z);
                    let normal = sums[groups.root(i * 3 + k)].normalize_or(own);
                    // Folded spots would shade the wrong side otherwise.
                    if normal.dot(own) > 0.2 { normal } else { own }
                })
            })
            .collect();
        Smooth {
            normals,
            neighbours,
            faces,
        }
    }
}

/// Disjoint sets.
struct Groups(Vec<u32>);

impl Groups {
    fn new(count: usize) -> Self {
        Self((0..count as u32).collect())
    }

    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] as usize != i {
            self.0[i] = self.0[self.0[i] as usize];
            i = self.0[i] as usize;
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b) as u32;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn cube() -> Shape {
        let positions = (0..8)
            .map(|i| Vec3::new((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2) as f32))
            .collect();
        let quads = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        Shape {
            positions,
            triangles: quads
                .iter()
                .flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]])
                .collect(),
        }
    }

    #[test]
    fn a_cube_has_hard_edges() {
        let smooth = cube().smooth();
        for (i, normals) in smooth.normals.iter().enumerate() {
            let face = smooth.faces[i].normalize();
            assert!(face.dot(cube().corners(i)[0] - Vec3::splat(0.5)) > 0.0);
            assert!(normals.iter().all(|n| n.distance(face) < 1e-5));
            // Only the diagonal is soft.
            assert_eq!(smooth.neighbours[i].iter().flatten().count(), 1);
        }
    }

    #[test]
    fn the_front_of_a_cube_has_five_sides() {
        let front = cube().front();
        assert_eq!(front.triangles.len(), 10);
        assert!((0..10).all(|i| front.corners(i).iter().any(|p| p.z > 0.5)));
    }

    #[test]
    fn a_dense_sphere_keeps_its_shape() {
        let (rows, columns) = (60u32, 120u32);
        let mut shape = Shape::default();
        for row in 0..=rows {
            for column in 0..columns {
                let (s, c) = (row as f32 / rows as f32 * std::f32::consts::PI).sin_cos();
                let around = column as f32 / columns as f32 * std::f32::consts::TAU;
                shape
                    .positions
                    .push(Vec3::new(s * around.cos(), c, -s * around.sin()));
            }
        }
        for row in 0..rows {
            for column in 0..columns {
                let next = (column + 1) % columns;
                let [a, b] = [column, next].map(|c| row * columns + c);
                let [c, d] = [column, next].map(|c| (row + 1) * columns + c);
                shape.triangles.extend([[a, c, b], [b, c, d]]);
            }
        }
        let welded = Welded {
            looks: vec![Vec4::ZERO; shape.positions.len()],
            shape,
        };
        let reduced = welded.reduced(400);
        assert!((200..=400).contains(&reduced.triangles.len()));
        for p in &reduced.positions {
            assert!((p.length() - 1.0).abs() < 0.05, "{p}");
        }
        let smooth = reduced.smooth();
        for (i, normals) in smooth.normals.iter().enumerate() {
            for (n, p) in normals.iter().zip(reduced.corners(i)) {
                assert!(n.dot(p) > 0.9, "{n} at {p}");
            }
        }
    }
}
