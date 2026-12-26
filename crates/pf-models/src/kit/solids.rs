//! Solid primitives.

use super::curve::{Curve, Shape};
use super::mesh::MeshBuilder;
use super::segments;
use glam::{Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

/// Options of [`MeshBuilder::extrude`]. The solid is centred on `z = 0`.
#[derive(Clone, Copy, Debug)]
pub struct Extrude {
    pub depth: f32,
    /// Rounding radius of the front and back edges.
    pub bevel: f32,
    /// Steps of that rounding.
    pub steps: usize,
    /// Whether the back cap and its bevel are built.
    pub back: bool,
}

impl Extrude {
    pub fn new(depth: f32, bevel: f32) -> Self {
        Self {
            depth,
            bevel,
            steps: 2,
            back: true,
        }
    }

    pub fn steps(self, steps: usize) -> Self {
        Self { steps, ..self }
    }

    /// Leaves out the back side of something mounted on a surface.
    pub fn front_only(self) -> Self {
        Self {
            back: false,
            ..self
        }
    }
}

impl MeshBuilder {
    /// Box centred on the origin with rounded edges. `steps` is the number of
    /// segments per half edge: 1 is right for small items, 2 for large ones.
    pub fn rounded_box(&mut self, size: Vec3, radius: f32, steps: usize) {
        let half = size * 0.5;
        if super::rounding(radius) == 0.0 {
            return self.sharp_box(half);
        }
        let radius = radius.min(half.min_element() * 0.999).max(1e-4);
        let inner = half - radius;
        let steps = segments(steps, 1).max(1);
        // Angle and side (-1 or 1) of every grid line across a face.
        let lines: Vec<(f32, f32)> = (0..=steps)
            .map(|i| (-FRAC_PI_4 * (1.0 - i as f32 / steps as f32), -1.0))
            .chain((0..=steps).map(|i| (FRAC_PI_4 * i as f32 / steps as f32, 1.0)))
            .collect();
        let faces = [
            (Vec3::X, Vec3::NEG_Z, Vec3::Y),
            (Vec3::NEG_X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::X, Vec3::NEG_Z),
            (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
        ];
        for (normal, u, v) in faces {
            let (iu, iv) = (inner.dot(u.abs()), inner.dot(v.abs()));
            let center = normal * inner.dot(normal.abs());
            self.grid(lines.len(), lines.len(), |row, column| {
                let ((av, sv), (au, su)) = (lines[row], lines[column]);
                let n = (normal + u * au.tan() + v * av.tan()).normalize();
                let p = center + u * (iu * su) + v * (iv * sv) + n * radius;
                (
                    p,
                    n,
                    Vec2::new(iu * su + radius * au, iv * sv + radius * av),
                )
            });
        }
    }

    fn sharp_box(&mut self, half: Vec3) {
        for normal in [Vec3::X, Vec3::Y, Vec3::Z] {
            let u = Vec3::new(normal.z, normal.x, normal.y);
            for side in [-1.0f32, 1.0] {
                let normal = normal * side;
                let v = normal.cross(u);
                self.grid(2, 2, |row, column| {
                    let flat = Vec2::new(column as f32 * 2.0 - 1.0, row as f32 * 2.0 - 1.0)
                        * Vec2::new(half.dot(u.abs()), half.dot(v.abs()));
                    let p = normal * half.dot(normal.abs()) + u * flat.x + v * flat.y;
                    (p, normal, flat)
                });
            }
        }
    }

    /// Surface of revolution around `z`. The profile gives `(radius, z)` from
    /// back to front with the outside on its right.
    pub fn lathe(&mut self, profile: &Curve, segments: usize) {
        self.lathe_arc(profile, segments, 0.0, TAU);
    }

    /// Part of a surface of revolution between two angles, without end caps.
    pub fn lathe_arc(&mut self, profile: &Curve, segments: usize, from: f32, to: f32) {
        let segments = super::segments(segments, 6);
        let lengths = profile.arc_lengths();
        let reference = profile.points.iter().fold(0.0f32, |r, p| r.max(p.pos.x));
        let n = profile.points.len();
        for i in 1..lengths.len() {
            let ends = [
                (
                    profile.points[i - 1].pos,
                    profile.points[i - 1].normal_out,
                    lengths[i - 1],
                ),
                (
                    profile.points[i % n].pos,
                    profile.points[i % n].normal_in,
                    lengths[i],
                ),
            ];
            if ends[0].0.distance_squared(ends[1].0) < 1e-12 {
                continue;
            }
            self.grid(2, segments + 1, |row, column| {
                let angle = from + (to - from) * column as f32 / segments as f32;
                let (s, c) = angle.sin_cos();
                let (p, normal, v) = ends[row];
                (
                    Vec3::new(p.x * c, p.x * s, p.y),
                    Vec3::new(normal.x * c, normal.x * s, normal.y),
                    Vec2::new(angle * reference, v),
                )
            });
        }
    }

    /// Solid cylinder along `z`, centred, with rounded rims.
    pub fn cylinder(&mut self, radius: f32, length: f32, bevel: f32, segments: usize) {
        let z = length * 0.5;
        let profile = Curve::with_quality(
            &[
                (0.0, -z, 0.0),
                (radius, -z, bevel),
                (radius, z, bevel),
                (0.0, z, 0.0),
            ],
            false,
            2,
        );
        self.lathe(&profile, segments);
    }

    /// Hollow cylinder along `z`, centred, with rounded rims.
    pub fn ring(&mut self, outer: f32, inner: f32, length: f32, bevel: f32, segments: usize) {
        let z = length * 0.5;
        let profile = Curve::with_quality(
            &[
                (inner, -z, bevel),
                (outer, -z, bevel),
                (outer, z, bevel),
                (inner, z, bevel),
            ],
            true,
            2,
        );
        self.lathe(&profile, segments);
    }

    /// Truncated cone along `z`, centred, from radius `back` to `front`.
    pub fn cone(&mut self, back: f32, front: f32, length: f32, bevel: f32, segments: usize) {
        let z = length * 0.5;
        let profile = Curve::with_quality(
            &[
                (0.0, -z, 0.0),
                (back, -z, bevel),
                (front, z, bevel),
                (0.0, z, 0.0),
            ],
            false,
            2,
        );
        self.lathe(&profile, segments);
    }

    /// Spherical cap standing on `z = 0`.
    pub fn dome(&mut self, radius: f32, height: f32, rings: usize, segments: usize) {
        let rings = super::segments(rings, 1);
        let ball = (radius * radius + height * height) / (2.0 * height);
        let start = (radius / ball).clamp(-1.0, 1.0).asin();
        let start = if height > radius {
            std::f32::consts::PI - start
        } else {
            start
        };
        let dense: Vec<(Vec2, Vec2)> = (0..=rings)
            .map(|i| {
                let a = start * (1.0 - i as f32 / rings as f32);
                let normal = Vec2::new(a.sin(), a.cos());
                (
                    Vec2::new(normal.x * ball, height - ball + normal.y * ball),
                    normal,
                )
            })
            .collect();
        let points = dense
            .into_iter()
            .map(|(pos, n)| super::curve::CurvePoint {
                pos,
                normal_in: n,
                normal_out: n,
            })
            .collect();
        self.lathe(
            &Curve {
                points,
                closed: false,
            },
            segments,
        );
    }

    /// Sphere made of six bent square grids, which texture evenly.
    pub fn sphere(&mut self, radius: f32, steps: usize) {
        let steps = segments(steps, 2);
        let faces = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ];
        for normal in faces {
            let u = if normal.x.abs() > 0.5 {
                Vec3::Z * -normal.x
            } else {
                Vec3::X
            };
            let v = normal.cross(u);
            self.grid(steps + 1, steps + 1, |row, column| {
                let angle = |i: usize| FRAC_PI_4 * (2.0 * i as f32 / steps as f32 - 1.0);
                let (a, b) = (angle(column), angle(row));
                let n = (normal + u * a.tan() + v * b.tan()).normalize();
                (n * radius, n, Vec2::new(a, b) * radius)
            });
        }
    }

    /// Cylinder along `z` with hemispherical ends; `length` includes them.
    pub fn capsule(&mut self, radius: f32, length: f32, rings: usize, segments: usize) {
        let rings = super::segments(rings, 2);
        let straight = (length * 0.5 - radius).max(0.0);
        let arc = |i: usize, base: f32, z: f32| {
            let a = base + FRAC_PI_2 * i as f32 / rings as f32;
            let normal = Vec2::new(a.cos().max(0.0), a.sin());
            let pos = normal * radius + Vec2::new(0.0, z);
            super::curve::CurvePoint {
                pos,
                normal_in: normal,
                normal_out: normal,
            }
        };
        let points = (0..=rings)
            .map(|i| arc(i, -FRAC_PI_2, -straight))
            .chain((0..=rings).map(|i| arc(i, 0.0, straight)))
            .collect();
        self.lathe(
            &Curve {
                points,
                closed: false,
            },
            segments,
        );
    }

    pub fn torus(&mut self, radius: f32, tube: f32, segments: usize, sides: usize) {
        self.lathe(&Curve::circle(tube, sides).moved(radius, 0.0), segments);
    }

    /// Prism of a 2D shape along `z`, centred, with rounded front and back
    /// edges. Rounded corners need a radius of at least the bevel.
    pub fn extrude(&mut self, shape: &Shape, options: Extrude) {
        let half = options.depth * 0.5;
        let bevel = super::rounding(options.bevel).min(half).max(0.0);
        let steps = if bevel > 0.0 {
            segments(options.steps, 1).max(1)
        } else {
            0
        };
        // Cross-section of the edge: inset, z and how far the normal leans
        // towards the viewer, from back to front.
        let mut section: Vec<(f32, f32, f32)> = Vec::new();
        for i in 0..=steps {
            let a = if steps == 0 {
                0.0
            } else {
                FRAC_PI_2 * i as f32 / steps as f32
            };
            section.push((bevel * (1.0 - a.cos()), half - bevel + bevel * a.sin(), a));
        }
        let mut rows: Vec<(f32, f32, f32)> = Vec::new();
        if options.back {
            rows.extend(section.iter().rev().map(|&(inset, z, a)| (inset, -z, -a)));
        } else {
            rows.push((0.0, -half, 0.0));
        }
        rows.extend(section);

        for curve in std::iter::once(&shape.outline).chain(&shape.holes) {
            let lengths = curve.arc_lengths();
            let n = curve.points.len();
            for i in 1..=n {
                let (a, b) = (&curve.points[i - 1], &curve.points[i % n]);
                if a.pos.distance_squared(b.pos) < 1e-12 {
                    continue;
                }
                let ends = [
                    (a.pos, a.normal_out, a.miter(), lengths[i - 1]),
                    (b.pos, b.normal_in, b.miter(), lengths[i]),
                ];
                self.grid(rows.len(), 2, |row, column| {
                    let (inset, z, lean) = rows[row];
                    let (p, normal, miter, s) = ends[column];
                    (
                        (p - miter * inset).extend(z),
                        (normal * lean.cos()).extend(lean.sin()),
                        Vec2::new(s, z + inset * lean.signum()),
                    )
                });
            }
        }

        let (points, triangles) = triangulate(shape, bevel);
        let sides: &[f32] = if options.back { &[1.0, -1.0] } else { &[1.0] };
        for &side in sides {
            let first = self.mark() as u32;
            for p in &points {
                self.vertex(p.extend(half * side), Vec3::Z * side, *p);
            }
            for t in triangles.as_chunks::<3>().0 {
                self.triangle(first + t[0], first + t[1], first + t[2]);
            }
        }
    }

    /// Smooth surface through `position(row, column)`, with normals computed
    /// from the neighbours; they point along `d/dcolumn x d/drow`. Columns wrap
    /// around when `closed`. Texture `u` runs along the rows.
    pub fn surface(
        &mut self,
        rows: usize,
        columns: usize,
        closed: bool,
        position: impl Fn(usize, usize) -> Vec3,
    ) {
        let wrap = |c: isize| {
            if closed {
                c.rem_euclid(columns as isize) as usize
            } else {
                c.clamp(0, columns as isize - 1) as usize
            }
        };
        let count = if closed { columns + 1 } else { columns };
        let mut along_row = vec![0.0; count];
        let mut along_column = vec![0.0f32; count];
        self.grid(rows, count, |row, column| {
            let p = position(row, wrap(column as isize));
            let across =
                position(row, wrap(column as isize + 1)) - position(row, wrap(column as isize - 1));
            let along = position((row + 1).min(rows - 1), wrap(column as isize))
                - position(row.saturating_sub(1), wrap(column as isize));
            if column == 0 {
                along_row[0] = 0.0;
            } else {
                along_row[column] =
                    along_row[column - 1] + p.distance(position(row, wrap(column as isize - 1)));
            }
            if row > 0 {
                along_column[column] += p.distance(position(row - 1, wrap(column as isize)));
            }
            let normal = across.cross(along).normalize_or(Vec3::Z);
            (
                p,
                normal,
                Vec2::new(along_column[column], along_row[column]),
            )
        });
    }

    /// Flat sheet of a shape facing `+z`.
    pub fn plate(&mut self, shape: &Shape) {
        let (points, triangles) = triangulate(shape, 0.0);
        let first = self.mark() as u32;
        for p in &points {
            self.vertex(p.extend(0.0), Vec3::Z, *p);
        }
        for t in triangles.as_chunks::<3>().0 {
            self.triangle(first + t[0], first + t[1], first + t[2]);
        }
    }
}

/// Triangulates a shape whose edges are moved inwards by `inset`.
fn triangulate(shape: &Shape, inset: f32) -> (Vec<Vec2>, Vec<u32>) {
    let mut points = Vec::new();
    let mut hole_starts = Vec::new();
    for (index, curve) in std::iter::once(&shape.outline)
        .chain(&shape.holes)
        .enumerate()
    {
        if index > 0 {
            hole_starts.push(points.len());
        }
        points.extend(curve.points.iter().map(|p| p.pos - p.miter() * inset));
    }
    let flat: Vec<f64> = points
        .iter()
        .flat_map(|p| [p.x as f64, p.y as f64])
        .collect();
    let triangles = earcutr::earcut(&flat, &hole_starts, 2).unwrap_or_default();
    debug_assert!(
        {
            // Edges that touch or cross each other once they are rounded would
            // silently fill holes.
            let corner = |i: usize| points[triangles[i]];
            let covered: f32 = (0..triangles.len() / 3)
                .map(|t| {
                    (corner(3 * t + 1) - corner(3 * t)).perp_dot(corner(3 * t + 2) - corner(3 * t))
                })
                .map(|twice| twice.abs() * 0.5)
                .sum();
            let area = |from: usize, to: usize| {
                let ring = &points[from..to];
                let twice: f32 = (0..ring.len())
                    .map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()]))
                    .sum();
                twice.abs() * 0.5
            };
            let ends = hole_starts.iter().copied().chain([points.len()]);
            let mut rings = std::iter::once(0)
                .chain(hole_starts.iter().copied())
                .zip(ends);
            let outline = rings.next().map_or(0.0, |(from, to)| area(from, to));
            let expected = outline - rings.map(|(from, to)| area(from, to)).sum::<f32>();
            (covered - expected).abs() <= 0.01 * outline
        },
        "edges of a shape collide with an inset of {inset}, first point {:?}",
        points.first()
    );
    (points, triangles.into_iter().map(|i| i as u32).collect())
}
