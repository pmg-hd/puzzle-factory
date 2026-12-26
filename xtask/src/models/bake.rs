//! Transfers the look of a detailed model to the texture of a reduced one.

use super::bvh::Bvh;
use super::glb::Source;
use super::reduce::{Shape, Smooth, texel};
use super::unwrap::{Chart, barycentric};
use crate::textures::color::srgb_to_linear;
use glam::{Vec2, Vec3};
use pf_scene::Vertex;
use pf_scene::model_file::{Level, Part, Surface};
use rayon::prelude::*;
use std::collections::HashMap;

/// Samples per texel along each side.
const SAMPLES: usize = 3;
/// Rays for the occlusion of each sample, and how far they go.
const RAYS: u32 = 6;
const RAY_LENGTH: f32 = 0.6;
/// How far the reduced surface may be from the detailed one.
const REACH: f32 = 0.05;

/// Sums of the samples in one texel.
#[derive(Clone, Copy, Default)]
pub struct Texel {
    /// Linear.
    pub color: Vec3,
    pub normal: Vec3,
    pub roughness: f32,
    pub light: f32,
    pub weight: f32,
}

/// Square texture shared by all models.
pub struct Atlas {
    pub size: usize,
    pub texels: Vec<Texel>,
}

impl Atlas {
    pub fn new(size: usize) -> Self {
        Self {
            size,
            texels: vec![Texel::default(); size * size],
        }
    }

    /// Averages the samples and spreads them over the unused area, so that
    /// smaller versions of the texture do not mix in a foreign colour.
    pub fn finish(&mut self) {
        for t in &mut self.texels {
            if t.weight > 0.0 {
                *t = t.scaled(1.0 / t.weight);
            }
        }
        let size = self.size as isize;
        loop {
            let old = &self.texels;
            let grown: Vec<(usize, Texel)> = (0..old.len())
                .into_par_iter()
                .filter(|&i| old[i].weight == 0.0)
                .filter_map(|i| {
                    let (x, y) = (i as isize % size, i as isize / size);
                    let mut sum = Texel::default();
                    for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
                        let (x, y) = (x + dx, y + dy);
                        if (0..size).contains(&x) && (0..size).contains(&y) {
                            sum.add(&old[(y * size + x) as usize]);
                        }
                    }
                    (sum.weight > 0.0).then(|| (i, sum.scaled(1.0 / sum.weight)))
                })
                .collect();
            if grown.is_empty() {
                break;
            }
            for (i, t) in grown {
                self.texels[i] = t;
            }
        }
    }
}

impl Texel {
    fn add(&mut self, other: &Self) {
        self.color += other.color;
        self.normal += other.normal;
        self.roughness += other.roughness;
        self.light += other.light;
        self.weight += other.weight;
    }

    fn scaled(&self, by: f32) -> Self {
        Self {
            color: self.color * by,
            normal: self.normal * by,
            roughness: self.roughness * by,
            light: self.light * by,
            weight: self.weight * by,
        }
    }
}

/// Where the charts of a level are in the atlas.
pub struct Layout<'a> {
    pub charts: &'a [Chart],
    pub places: &'a [[usize; 2]],
    /// Texels per metre.
    pub scale: f32,
}

pub struct Detailed<'a> {
    pub source: &'a Source,
    pub bvh: &'a Bvh,
    /// Whether a surface of this colour (sRGB) and metalness shines.
    pub glows: fn(Vec3, f32) -> bool,
}

/// What a triangle is made of on average.
#[derive(Clone, Copy, Default)]
struct Kind {
    metal: f32,
    glow: f32,
    weight: f32,
}

/// Fills the atlas and returns the finished mesh.
pub fn bake(
    detailed: &Detailed,
    shape: &Shape,
    smooth: &Smooth,
    layout: &Layout,
    atlas: &mut Atlas,
) -> Level {
    let (vertices, triangles) = assemble(shape, smooth, layout, atlas.size);
    let near = Bvh::new((0..shape.triangles.len()).map(|i| shape.corners(i)));
    let size = atlas.size;
    let results: Vec<(Kind, Vec<(usize, Texel)>)> = triangles
        .par_iter()
        .map(|t| {
            let corners = t.map(|i| &vertices[i as usize]);
            bake_triangle(detailed, &near, corners, size)
        })
        .collect();
    let mut sections: [Vec<u32>; 3] = Default::default();
    for (triangle, (kind, texels)) in triangles.iter().zip(&results) {
        for (i, texel) in texels {
            atlas.texels[*i].add(texel);
        }
        let surface = if kind.glow * 2.0 > kind.weight {
            Surface::Glow
        } else if kind.metal * 2.0 > kind.weight {
            Surface::Metal
        } else {
            Surface::Plain
        };
        sections[surface as usize].extend(triangle);
    }

    let mut level = Level::default();
    let mut remap = vec![u32::MAX; vertices.len()];
    for (surface, indices) in [Surface::Plain, Surface::Metal, Surface::Glow]
        .into_iter()
        .zip(sections)
    {
        if indices.is_empty() {
            continue;
        }
        let indices = meshopt::optimize_vertex_cache(&indices, vertices.len());
        level.parts.push(Part {
            surface,
            first_index: level.indices.len() as u32,
            index_count: indices.len() as u32,
        });
        for i in indices {
            let slot = &mut remap[i as usize];
            if *slot == u32::MAX {
                *slot = level.vertices.len() as u32;
                level.vertices.push(vertices[i as usize]);
            }
            level.indices.push(*slot);
        }
    }
    level
}

/// Vertices with texture coordinates and tangents, joined where all agree.
fn assemble(
    shape: &Shape,
    smooth: &Smooth,
    layout: &Layout,
    size: usize,
) -> (Vec<Vertex>, Vec<[u32; 3]>) {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut tangents: Vec<(Vec3, Vec3)> = Vec::new();
    let mut triangles = Vec::new();
    let mut known = HashMap::new();
    for (number, (chart, place)) in layout.charts.iter().zip(layout.places).enumerate() {
        let place = Vec2::new(place[0] as f32, place[1] as f32);
        for (&triangle, corners) in chart.triangles.iter().zip(&chart.corners) {
            let uv = corners.map(|p| (p * layout.scale + place) / size as f32);
            let p = shape.corners(triangle as usize);
            let normals = smooth.normals[triangle as usize];
            let ids = shape.triangles[triangle as usize];
            let (e1, e2) = (p[1] - p[0], p[2] - p[0]);
            let (d1, d2) = (uv[1] - uv[0], uv[2] - uv[0]);
            let side = d1.perp_dot(d2).signum();
            let along_u = (e1 * d2.y - e2 * d1.y) * side;
            let along_v = (e2 * d1.x - e1 * d2.x) * side;
            triangles.push(std::array::from_fn(|k| {
                let key = (ids[k], number, normals[k].to_array().map(f32::to_bits));
                let index = *known.entry(key).or_insert_with(|| {
                    vertices.push(Vertex {
                        position: p[k].into(),
                        normal: normals[k].into(),
                        uv: uv[k].into(),
                        color: [255; 4],
                        ..Vertex::default()
                    });
                    tangents.push((Vec3::ZERO, Vec3::ZERO));
                    vertices.len() as u32 - 1
                });
                let sums = &mut tangents[index as usize];
                sums.0 += along_u;
                sums.1 += along_v;
                index
            }));
        }
    }
    for (vertex, (along_u, along_v)) in vertices.iter_mut().zip(tangents) {
        let normal = Vec3::from(vertex.normal);
        let tangent = (along_u - normal * normal.dot(along_u))
            .try_normalize()
            .unwrap_or_else(|| normal.any_orthonormal_vector());
        let left = normal.cross(tangent).dot(along_v) < 0.0;
        vertex.tangent = tangent.extend(if left { -1.0 } else { 1.0 }).into();
    }
    (vertices, triangles)
}

fn bake_triangle(
    detailed: &Detailed,
    near: &Bvh,
    corners: [&Vertex; 3],
    size: usize,
) -> (Kind, Vec<(usize, Texel)>) {
    let uv = corners.map(|v| Vec2::from(v.uv) * size as f32);
    let low = uv[0].min(uv[1]).min(uv[2]).floor().max(Vec2::ZERO);
    let high = uv[0].max(uv[1]).max(uv[2]).ceil();
    let high = high.min(Vec2::splat(size as f32));
    let mut kind = Kind::default();
    let mut texels = Vec::new();
    for y in low.y as usize..high.y as usize {
        for x in low.x as usize..high.x as usize {
            let mut sum = Texel::default();
            for i in 0..SAMPLES * SAMPLES {
                let inner = Vec2::new((i % SAMPLES) as f32, (i / SAMPLES) as f32) + 0.5;
                let p = Vec2::new(x as f32, y as f32) + inner / SAMPLES as f32;
                if let Some(weights) = barycentric(p, &uv).filter(|w| w.min_element() >= 0.0) {
                    let seed = ((y * size + x) * SAMPLES * SAMPLES + i) as u32;
                    sum.add(&sample(detailed, near, corners, weights, seed, &mut kind));
                }
            }
            if sum.weight > 0.0 {
                texels.push((y * size + x, sum));
            }
        }
    }
    if kind.weight == 0.0 {
        // Smaller than the distance between samples.
        sample(
            detailed,
            near,
            corners,
            Vec3::splat(1.0 / 3.0),
            0,
            &mut kind,
        );
    }
    (kind, texels)
}

fn mix(values: [Vec3; 3], weights: Vec3) -> Vec3 {
    values[0] * weights.x + values[1] * weights.y + values[2] * weights.z
}

fn sample(
    detailed: &Detailed,
    near: &Bvh,
    corners: [&Vertex; 3],
    weights: Vec3,
    seed: u32,
    kind: &mut Kind,
) -> Texel {
    let source = detailed.source;
    let point = mix(corners.map(|v| v.position.into()), weights);
    let normal = mix(corners.map(|v| v.normal.into()), weights).normalize_or(Vec3::Z);
    let positions = |i: u32| source.triangles[i as usize].map(|k| source.positions[k as usize]);
    // The other side of a thin wall may be nearer.
    let same_side = |i: u32| {
        let [a, b, c] = positions(i);
        (b - a).cross(c - a).normalize_or_zero().dot(normal) > 0.25
    };
    let hit = detailed
        .bvh
        .closest(point, REACH, same_side)
        .or_else(|| detailed.bvh.closest(point, f32::INFINITY, |_| true));
    let Some(hit) = hit else {
        return Texel::default();
    };

    let ids = source.triangles[hit.triangle as usize].map(|k| k as usize);
    let uvs = ids.map(|k| source.uvs[k]);
    let uv = mix(uvs.map(|v| v.extend(0.0)), hit.weights);
    let color = texel(&source.base, uv.x, uv.y);
    let surface = texel(&source.surface, uv.x, uv.y);
    kind.weight += 1.0;
    kind.metal += surface.z;
    kind.glow += f32::from((detailed.glows)(color, surface.z));

    // Shading normal of the source in its own tangent space, then the world.
    let base = mix(ids.map(|k| source.normals[k]), hit.weights).normalize_or(normal);
    let p = positions(hit.triangle);
    let (e1, e2) = (p[1] - p[0], p[2] - p[0]);
    let (d1, d2) = (uvs[1] - uvs[0], uvs[2] - uvs[0]);
    let side = d1.perp_dot(d2).signum();
    let flat = |v: Vec3| (v - base * base.dot(v)).normalize_or_zero();
    let along_u = flat((e1 * d2.y - e2 * d1.y) * side);
    let along_v = flat((e2 * d1.x - e1 * d2.x) * side);
    let bump = texel(&source.normal, uv.x, uv.y) * 2.0 - 1.0;
    let fine = (along_u * bump.x - along_v * bump.y + base * bump.z.max(0.1)).normalize_or(base);
    let fine = if fine.dot(normal) > 0.0 { fine } else { normal };

    // The same basis as in the shader.
    let raw = mix(
        corners.map(|v| Vec3::new(v.tangent[0], v.tangent[1], v.tangent[2])),
        weights,
    );
    let tangent = (raw - normal * normal.dot(raw)).normalize_or(normal.any_orthonormal_vector());
    let bitangent = normal.cross(tangent) * corners[0].tangent[3];
    Texel {
        color: Vec3::from(color.to_array().map(srgb_to_linear)),
        normal: Vec3::new(
            fine.dot(tangent),
            -fine.dot(bitangent),
            fine.dot(normal).max(0.0),
        ),
        roughness: surface.y,
        light: openness(near, point, normal, seed),
        weight: 1.0,
    }
}

/// Share of the light from all around that reaches a point.
fn openness(shape: &Bvh, point: Vec3, normal: Vec3, seed: u32) -> f32 {
    let x = normal.any_orthonormal_vector();
    let y = normal.cross(x);
    let start = point + normal * 0.004;
    let free = (0..RAYS)
        .filter(|&i| {
            // A regular pattern that is turned differently for every sample.
            let turn = (seed.wrapping_mul(0x9E37_79B9) >> 8) as f32 / (1 << 24) as f32;
            let lift = (seed.wrapping_mul(0x85EB_CA6B) >> 8) as f32 / (1 << 24) as f32;
            let angle = std::f32::consts::TAU * (turn + i as f32 * 0.618_034);
            let spread = (i as f32 + lift) / RAYS as f32;
            let around = Vec2::from_angle(angle) * spread.sqrt();
            let direction = x * around.x + y * around.y + normal * (1.0 - spread).max(1e-3).sqrt();
            !shape.blocked(start, direction, RAY_LENGTH)
        })
        .count();
    free as f32 / RAYS as f32
}
