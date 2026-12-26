//! Balls with seams, channels and holes.

use super::mesh::{MeshBuilder, Paint};
use glam::{Vec2, Vec3};
use pf_scene::Material;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_4;

/// A sphere whose relief is a function of the distance to feature lines.
///
/// The mesh is cut exactly along the given `levels` of that distance, so thin
/// grooves stay crisp without a dense mesh everywhere.
pub struct Shell<'a> {
    pub radius: f32,
    /// Grid cells along each side of the six cube faces.
    pub steps: usize,
    /// Distances at which edges are inserted, on both sides of every line.
    pub levels: &'a [f32],
    /// Signed distances from a point on the unit sphere to each line. The
    /// sign must change across the line, or else a groove narrower than the
    /// grid could slip through between two vertices.
    pub lines: &'a [&'a dyn Fn(Vec3) -> f32],
    /// Displacement along the normal, in metres, at a given distance.
    pub relief: &'a dyn Fn(f32) -> f32,
}

struct Point {
    dir: Vec3,
    uv: Vec2,
}

type Line<'a> = &'a dyn Fn(Vec3) -> f32;

impl MeshBuilder {
    /// Builds a [`Shell`]. `material` chooses the material for the area at a
    /// given distance (`None` leaves a hole) and `paint` the vertex paint.
    pub fn shell(
        &mut self,
        shell: &Shell,
        material: impl Fn(f32) -> Option<Material>,
        paint: impl Fn(Vec3, f32) -> Paint,
    ) {
        for normal in [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ] {
            let (points, triangles) = shell.face(normal);
            let first = self.mark() as u32;
            let distances: Vec<f32> = points.iter().map(|p| shell.distance(p.dir)).collect();
            for (p, &distance) in points.iter().zip(&distances) {
                let (pos, normal) = shell.surface(p.dir, distance);
                let painted = paint(p.dir, distance);
                self.tint(painted.tint).light(painted.light);
                self.vertex(pos, normal, p.uv * shell.radius);
            }
            for t in triangles {
                // The corners do not tell: all three may lie on the edges of a
                // groove that the triangle spans.
                let middle = t.iter().map(|&i| points[i as usize].dir).sum::<Vec3>();
                if let Some(m) = material(shell.distance(middle.normalize())) {
                    self.material(m);
                    self.triangle(first + t[0], first + t[1], first + t[2]);
                }
            }
        }
        self.clean();
    }
}

impl Shell<'_> {
    /// Unsigned distance to the nearest line.
    fn distance(&self, dir: Vec3) -> f32 {
        self.lines
            .iter()
            .map(|line| line(dir).abs())
            .fold(f32::INFINITY, f32::min)
    }

    fn surface(&self, dir: Vec3, distance: f32) -> (Vec3, Vec3) {
        const STEP: f32 = 2e-3;
        let (u, v) = dir.any_orthonormal_pair();
        let height = |d: Vec3| (self.relief)(self.distance(d.normalize()));
        let slope = |t: Vec3| (height(dir + t * STEP) - height(dir - t * STEP)) / (2.0 * STEP);
        let r = self.radius + (self.relief)(distance);
        let normal = (dir - (u * slope(u) + v * slope(v)) / r).normalize();
        (dir * r, normal)
    }

    fn face(&self, normal: Vec3) -> (Vec<Point>, Vec<[u32; 3]>) {
        let u = if normal.x.abs() > 0.5 {
            Vec3::Z * -normal.x
        } else {
            Vec3::X
        };
        let v = normal.cross(u);
        let steps = super::segments(self.steps, 6);
        let n = steps + 1;
        let mut points = Vec::with_capacity(n * n * 2);
        let angle = |i: usize| FRAC_PI_4 * (2.0 * i as f32 / steps as f32 - 1.0);
        for row in 0..n {
            for column in 0..n {
                let uv = Vec2::new(angle(column), angle(row));
                let dir = (normal + u * uv.x.tan() + v * uv.y.tan()).normalize();
                points.push(Point { dir, uv });
            }
        }
        let mut triangles = Vec::with_capacity(n * n * 3);
        for row in 1..n {
            for column in 1..n {
                let i = |r: usize, c: usize| (r * n + c) as u32;
                let (a, b) = (i(row - 1, column - 1), i(row - 1, column));
                let (c, d) = (i(row, column), i(row, column - 1));
                // Alternate diagonals so that shading has no directional bias.
                if (row + column) % 2 == 0 {
                    triangles.extend([[a, b, c], [a, c, d]]);
                } else {
                    triangles.extend([[a, b, d], [b, c, d]]);
                }
            }
        }
        for line in self.lines {
            let mut values: Vec<f32> = points.iter().map(|p| line(p.dir)).collect();
            for level in self.levels.iter().flat_map(|&l| [l, -l]) {
                triangles = split(line, &mut points, &mut values, &triangles, level);
            }
        }
        (points, triangles)
    }
}

/// Cuts triangles along the line where `line` has the value `level`. `values`
/// caches it for every point.
fn split(
    line: Line,
    points: &mut Vec<Point>,
    values: &mut Vec<f32>,
    input: &[[u32; 3]],
    level: f32,
) -> Vec<[u32; 3]> {
    let mut cuts: HashMap<(u32, u32), u32> = HashMap::new();
    let mut output = Vec::with_capacity(input.len() + input.len() / 4);
    for &t in input {
        let side = t.map(|i| {
            let d = values[i as usize] - level;
            if d.abs() < 1e-5 { 0 } else { d.signum() as i32 }
        });
        if !(side.contains(&1) && side.contains(&-1)) {
            output.push(t);
            continue;
        }
        let mut cut = |a: u32, b: u32| {
            let key = (a.min(b), a.max(b));
            *cuts.entry(key).or_insert_with(|| {
                let ends = [key.0, key.1].map(|i| i as usize);
                let point = crossing(
                    line,
                    ends.map(|i| &points[i]),
                    ends.map(|i| values[i] - level),
                    level,
                );
                points.push(point);
                values.push(level);
                (points.len() - 1) as u32
            })
        };
        if let Some(k) = side.iter().position(|&s| s == 0) {
            let (z, a, b) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let m = cut(a, b);
            output.extend([[z, a, m], [z, m, b]]);
        } else {
            // The vertex alone on its side of the level line.
            let sum: i32 = side.iter().sum();
            let k = side.iter().position(|&s| s == -sum).unwrap_or(0);
            let (o, a, b) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let (ma, mb) = (cut(o, a), cut(o, b));
            output.extend([[o, ma, mb], [ma, a, b], [ma, b, mb]]);
        }
    }
    output
}

/// Point on the arc between two points where `line` crosses `level`; `ends`
/// are its values there, relative to `level`.
fn crossing(line: Line, between: [&Point; 2], ends: [f32; 2], level: f32) -> Point {
    let [a, b] = between;
    let at = |t: f32| a.dir.lerp(b.dir, t).normalize();
    let (mut low, mut high) = ((0.0, ends[0]), (1.0, ends[1]));
    let mut t = 0.5;
    for _ in 0..5 {
        // False position, kept away from the ends to guarantee progress.
        t = (low.0 + (high.0 - low.0) * low.1 / (low.1 - high.1)).clamp(
            low.0 + 0.02 * (high.0 - low.0),
            high.0 - 0.02 * (high.0 - low.0),
        );
        let d = line(at(t)) - level;
        if d == 0.0 {
            break;
        }
        if (d > 0.0) == (low.1 > 0.0) {
            low = (t, d)
        } else {
            high = (t, d)
        }
    }
    Point {
        dir: at(t),
        uv: a.uv.lerp(b.uv, t),
    }
}
