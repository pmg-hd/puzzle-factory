//! Profiles swept along 3D paths: tubes, cables, springs, rims.

use super::curve::Curve;
use super::mesh::MeshBuilder;
use glam::{Mat3, Quat, Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};

/// A 3D polyline.
#[derive(Clone, Debug)]
pub struct Path {
    pub points: Vec<Vec3>,
    pub closed: bool,
}

impl Path {
    pub fn open(points: impl IntoIterator<Item = Vec3>) -> Self {
        Self {
            points: points.into_iter().collect(),
            closed: false,
        }
    }

    pub fn closed(points: impl IntoIterator<Item = Vec3>) -> Self {
        Self {
            points: points.into_iter().collect(),
            closed: true,
        }
    }

    /// Straight runs through `(point, radius)` corners with rounded bends of
    /// `steps` segments each, like bent tube.
    pub fn bent(corners: &[(Vec3, f32)], closed: bool, steps: usize) -> Self {
        let steps = super::segments(steps, 2);
        let n = corners.len();
        let mut points = Vec::new();
        for (i, &(p, radius)) in corners.iter().enumerate() {
            if (!closed && (i == 0 || i == n - 1)) || radius <= 0.0 {
                points.push(p);
                continue;
            }
            let (a, b) = (corners[(i + n - 1) % n].0, corners[(i + 1) % n].0);
            let (to_a, to_b) = ((a - p).normalize(), (b - p).normalize());
            let turn = std::f32::consts::PI - to_a.angle_between(to_b);
            if turn < 0.02 {
                points.push(p);
                continue;
            }
            let setback =
                (radius * (turn * 0.5).tan()).min(0.499 * a.distance(p).min(b.distance(p)));
            let radius = setback / (turn * 0.5).tan();
            let center =
                p + (to_a + to_b).normalize() * (radius * radius + setback * setback).sqrt();
            let start = p + to_a * setback - center;
            let axis = to_b.cross(to_a).normalize();
            for k in 0..=steps {
                let q = Quat::from_axis_angle(axis, turn * k as f32 / steps as f32);
                points.push(center + q * start);
            }
        }
        Self { points, closed }
    }

    /// Smooth line through the given points (Catmull-Rom), each span divided
    /// into `steps` segments.
    pub fn smooth(through: &[Vec3], closed: bool, steps: usize) -> Self {
        let steps = super::segments(steps, 2);
        let n = through.len() as isize;
        let p = |i: isize| {
            let i = if closed {
                i.rem_euclid(n)
            } else {
                i.clamp(0, n - 1)
            };
            through[i as usize]
        };
        let spans = if closed { n } else { n - 1 };
        let mut points = Vec::with_capacity(spans as usize * steps + 1);
        for i in 0..spans {
            let (a, b, c, d) = (p(i - 1), p(i), p(i + 1), p(i + 2));
            for k in 0..steps {
                let t = k as f32 / steps as f32;
                let linear = c - a;
                let square = 2.0 * a - 5.0 * b + 4.0 * c - d;
                let cubic = 3.0 * (b - c) + d - a;
                points.push(b + 0.5 * t * (linear + t * (square + t * cubic)));
            }
        }
        if !closed {
            points.push(p(n - 1));
        }
        Self { points, closed }
    }

    /// Helix around `z`, centred.
    pub fn helix(radius: f32, length: f32, turns: f32, segments_per_turn: usize) -> Self {
        let segments_per_turn = super::segments(segments_per_turn, 7);
        let n = (turns * segments_per_turn as f32).ceil() as usize;
        Self::open((0..=n).map(|i| {
            let t = i as f32 / n as f32;
            let (s, c) = (t * turns * TAU).sin_cos();
            Vec3::new(c * radius, s * radius, (t - 0.5) * length)
        }))
    }

    /// Rotation-minimising frames: columns are side, up and forward.
    fn frames(&self) -> Vec<Mat3> {
        let n = self.points.len();
        let direction = |i: usize| {
            let (a, b) = if self.closed {
                (self.points[(i + n - 1) % n], self.points[(i + 1) % n])
            } else {
                (
                    self.points[i.saturating_sub(1)],
                    self.points[(i + 1).min(n - 1)],
                )
            };
            (b - a).normalize_or(Vec3::Z)
        };
        let mut forward = direction(0);
        let hint = if forward.y.abs() < 0.9 {
            Vec3::Y
        } else {
            Vec3::NEG_Z
        };
        let mut side = hint.cross(forward).normalize();
        let mut frames = Vec::with_capacity(n);
        for i in 0..n {
            let next = direction(i);
            side = Quat::from_rotation_arc(forward, next) * side;
            side = (side - next * next.dot(side)).normalize();
            forward = next;
            frames.push(Mat3::from_cols(side, forward.cross(side), forward));
        }
        if self.closed {
            // Spread the leftover rotation so that the seam closes.
            let first = frames[0];
            let back = Quat::from_rotation_arc(forward, first.z_axis) * side;
            let error = back.dot(first.y_axis).atan2(back.dot(first.x_axis));
            for (i, frame) in frames.iter_mut().enumerate() {
                let q = Quat::from_axis_angle(frame.z_axis, -error * i as f32 / n as f32);
                *frame = Mat3::from_quat(q) * *frame;
            }
        }
        frames
    }
}

/// Options of [`MeshBuilder::sweep`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SweepOptions {
    /// Total rotation of the profile along the path, in radians.
    pub twist: f32,
    /// Closes the ends with flat caps; ignored for closed paths.
    pub caps: bool,
}

impl MeshBuilder {
    /// Sweeps a closed profile along a path. Texture `u` runs along the path.
    pub fn sweep(&mut self, profile: &Curve, path: &Path, options: SweepOptions) {
        let frames = path.frames();
        let n = path.points.len();
        let count = if path.closed { n + 1 } else { n };
        let mut along = vec![0.0; count];
        for i in 1..count {
            along[i] = along[i - 1] + path.points[i % n].distance(path.points[i - 1]);
        }
        let around = profile.arc_lengths();
        let sides = profile.points.len();
        let total = along[count - 1];
        let frame = |i: usize| {
            let twist = options.twist * along[i] / total;
            (path.points[i % n], frames[i % n], Vec2::from_angle(twist))
        };
        for k in 1..around.len() {
            let (a, b) = (&profile.points[k - 1], &profile.points[k % sides]);
            let ends = [
                (a.pos, a.normal_out, around[k - 1]),
                (b.pos, b.normal_in, around[k]),
            ];
            self.grid(2, count, |row, i| {
                let (origin, basis, twist) = frame(i);
                let (p, normal, v) = ends[row];
                (
                    origin + basis * twist.rotate(p).extend(0.0),
                    basis * twist.rotate(normal).extend(0.0),
                    Vec2::new(along[i], v),
                )
            });
        }
        if options.caps && !path.closed {
            for (i, sign) in [(0, -1.0), (n - 1, 1.0)] {
                let (origin, basis, twist) = frame(i);
                let normal = basis.z_axis * sign;
                let center = self.vertex(origin, normal, Vec2::ZERO);
                let ring: Vec<u32> = profile
                    .points
                    .iter()
                    .map(|p| {
                        let q = twist.rotate(p.pos);
                        self.vertex(origin + basis * q.extend(0.0), normal, q)
                    })
                    .collect();
                for k in 0..sides {
                    self.triangle(center, ring[k], ring[(k + 1) % sides]);
                }
            }
        }
    }

    /// Round tube or wire along a path, with flat ends.
    pub fn tube(&mut self, path: &Path, radius: f32, sides: usize) {
        self.sweep(
            &Curve::circle(radius, sides),
            path,
            SweepOptions {
                caps: true,
                ..Default::default()
            },
        );
    }

    /// Coil spring along `z`, centred, whose outside measures `radius`.
    pub fn spring(&mut self, radius: f32, wire: f32, length: f32, turns: f32, sides: usize) {
        self.tube(
            &Path::helix(radius - wire, length - 2.0 * wire, turns, 12),
            wire,
            sides,
        );
    }

    /// Rope made of three twisted strands along `x`, centred. The ends match
    /// up when `length` is a multiple of a third of the lay (`turns` = n/3).
    pub fn rope(&mut self, radius: f32, length: f32, turns: f32, steps: usize, sides: usize) {
        let steps = super::segments(steps, 4);
        let strand = radius * 0.55;
        let offset = radius - strand;
        for k in 0..3 {
            let phase = TAU * k as f32 / 3.0;
            let path = Path::open((0..=steps).map(|i| {
                let t = i as f32 / steps as f32;
                let (s, c) = (phase + t * turns * TAU).sin_cos();
                Vec3::new((t - 0.5) * length, c * offset, s * offset)
            }));
            let mark = self.mark();
            self.sweep(
                &Curve::circle(strand, sides),
                &path,
                SweepOptions::default(),
            );
            self.repaint(mark, |p, _, paint| {
                let r = (p.y * p.y + p.z * p.z).sqrt();
                paint.light = 0.35 + 0.65 * super::smoothstep(radius * 0.45, radius * 0.95, r);
            });
        }
    }

    /// Quarter-turn helper for hooks and handles: arc of a tube in the `xy`
    /// plane around the origin.
    pub fn tube_arc(&mut self, radius: f32, tube: f32, from: f32, to: f32, sides: usize) {
        let steps = ((to - from).abs() / FRAC_PI_2 * 6.0).ceil().max(2.0) as usize;
        let steps = super::segments(steps, 2);
        let path = Path::open((0..=steps).map(|i| {
            let a = from + (to - from) * i as f32 / steps as f32;
            Vec3::new(a.cos() * radius, a.sin() * radius, 0.0)
        }));
        self.tube(&path, tube, sides);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bends_follow_the_corner() {
        let path = Path::bent(
            &[
                (Vec3::ZERO, 0.0),
                (Vec3::X * 2.0, 0.5),
                (Vec3::new(2.0, 2.0, 0.0), 0.0),
            ],
            false,
            8,
        );
        let middle = path.points[path.points.len() / 2];
        // Centre of the bend is (1.5, 0.5).
        assert!(
            (middle.distance(Vec3::new(1.5, 0.5, 0.0)) - 0.5).abs() < 1e-4,
            "{middle}"
        );
        assert!(path.points.iter().all(|p| p.x <= 2.0001 && p.y >= -0.0001));
    }

    #[test]
    fn smooth_lines_pass_through_their_points() {
        let through = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.5), Vec3::Y];
        let open = Path::smooth(&through, false, 5);
        assert_eq!(open.points.len(), 16);
        let closed = Path::smooth(&through, true, 5);
        assert_eq!(closed.points.len(), 20);
        for (i, p) in through.iter().enumerate() {
            assert!(open.points[i * 5].distance(*p) < 1e-5);
            assert!(closed.points[i * 5].distance(*p) < 1e-5);
        }
    }

    #[test]
    fn closed_frames_meet() {
        let path = Path::closed((0..40).map(|i| {
            let a = TAU * i as f32 / 40.0;
            Vec3::new(a.cos(), a.sin(), 0.3 * (2.0 * a).sin())
        }));
        let frames = path.frames();
        for i in 0..frames.len() {
            let next = &frames[(i + 1) % frames.len()];
            assert!(frames[i].x_axis.dot(next.x_axis) > 0.95, "jump at {i}");
        }
    }
}
