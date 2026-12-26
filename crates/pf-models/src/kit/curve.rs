//! 2D outlines with exact normals: the input of lathes, extrusions and sweeps.

use glam::Vec2;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Point of a [`Curve`]. The two normals differ at sharp corners.
#[derive(Clone, Copy, Debug)]
pub struct CurvePoint {
    pub pos: Vec2,
    pub normal_in: Vec2,
    pub normal_out: Vec2,
}

impl CurvePoint {
    pub fn is_sharp(&self) -> bool {
        self.normal_in.dot(self.normal_out) < 0.999
    }

    /// Displacement that moves both adjacent edges outwards by one unit.
    pub fn miter(&self) -> Vec2 {
        let sum = self.normal_in + self.normal_out;
        sum / (1.0 + self.normal_in.dot(self.normal_out)).max(0.25)
    }
}

/// A 2D polyline approximating a drawn line.
///
/// Normals point to the right of the direction of travel, so closed outlines
/// must run counter-clockwise for their normals to point outwards. Lathe
/// profiles use `x` as radius and `y` as height and run bottom to top.
#[derive(Clone, Debug)]
pub struct Curve {
    pub points: Vec<CurvePoint>,
    pub closed: bool,
}

fn right_of(direction: Vec2) -> Vec2 {
    Vec2::new(direction.y, -direction.x)
}

impl Curve {
    /// Straight segments through `(x, y, radius)` corners. A positive radius
    /// rounds the corner with an exact arc.
    pub fn new(corners: &[(f32, f32, f32)], closed: bool) -> Self {
        Self::with_quality(corners, closed, 3)
    }

    /// Closed outline, counter-clockwise.
    pub fn polygon(corners: &[(f32, f32, f32)]) -> Self {
        Self::new(corners, true)
    }

    /// Open profile.
    pub fn open(corners: &[(f32, f32, f32)]) -> Self {
        Self::new(corners, false)
    }

    /// Like [`Self::new`] with `quality` arc steps per quarter turn.
    pub fn with_quality(corners: &[(f32, f32, f32)], closed: bool, quality: usize) -> Self {
        let quality = super::segments(quality, 1);
        let n = corners.len();
        let pos = |i: usize| Vec2::new(corners[i % n].0, corners[i % n].1);
        let mut points = Vec::new();
        for (i, &(.., radius)) in corners.iter().enumerate() {
            let p = pos(i);
            let d_in = (p - pos(i + n - 1)).normalize_or_zero();
            let d_out = (pos(i + 1) - p).normalize_or_zero();
            if !closed && (i == 0 || i == n - 1) {
                let normal = right_of(if i == 0 { d_out } else { d_in });
                points.push(CurvePoint {
                    pos: p,
                    normal_in: normal,
                    normal_out: normal,
                });
                continue;
            }
            let (n_in, n_out) = (right_of(d_in), right_of(d_out));
            let turn = d_in.angle_to(d_out);
            if radius <= 0.0 || turn.abs() < 0.02 {
                points.push(CurvePoint {
                    pos: p,
                    normal_in: n_in,
                    normal_out: n_out,
                });
                continue;
            }
            // Never let two fillets eat more than the edge between them.
            let room = 0.499 * p.distance(pos(i + n - 1)).min(p.distance(pos(i + 1)));
            let setback = (radius * (turn.abs() * 0.5).tan()).min(room);
            let radius = setback / (turn.abs() * 0.5).tan();
            // Centre is to the left when turning left, where normals point out.
            let side = turn.signum();
            let center = p - d_in * setback - n_in * radius * side;
            let steps = ((turn.abs() / FRAC_PI_2 * quality as f32).ceil() as usize).max(1);
            for k in 0..=steps {
                let a = turn * k as f32 / steps as f32;
                let normal = Vec2::from_angle(a).rotate(n_in);
                points.push(CurvePoint {
                    pos: center + normal * radius * side,
                    normal_in: normal,
                    normal_out: normal,
                });
            }
        }
        Self { points, closed }
    }

    pub fn circle(radius: f32, segments: usize) -> Self {
        Self::ellipse(radius, radius, segments)
    }

    pub fn ellipse(rx: f32, ry: f32, segments: usize) -> Self {
        let segments = super::segments(segments, 6);
        let points = (0..segments)
            .map(|i| {
                let d = Vec2::from_angle(TAU * i as f32 / segments as f32);
                let normal = Vec2::new(d.x * ry, d.y * rx).normalize();
                CurvePoint {
                    pos: Vec2::new(d.x * rx, d.y * ry),
                    normal_in: normal,
                    normal_out: normal,
                }
            })
            .collect();
        Self {
            points,
            closed: true,
        }
    }

    /// Rectangle centred on the origin with rounded corners.
    pub fn rect(width: f32, height: f32, radius: f32) -> Self {
        let (x, y) = (width * 0.5, height * 0.5);
        let radius = super::rounding(radius);
        Self::polygon(&[
            (-x, -y, radius),
            (x, -y, radius),
            (x, y, radius),
            (-x, y, radius),
        ])
    }

    /// Smooth curve through the given points (Catmull-Rom), each span divided
    /// into `steps` segments.
    pub fn smooth(through: &[(f32, f32)], closed: bool, steps: usize) -> Self {
        let steps = super::segments(steps, 2);
        let n = through.len();
        let get = |i: isize| {
            let i = if closed {
                i.rem_euclid(n as isize)
            } else {
                i.clamp(0, n as isize - 1)
            };
            Vec2::from(through[i as usize])
        };
        let spans = if closed { n } else { n - 1 };
        let mut dense = Vec::with_capacity(spans * steps + 1);
        for i in 0..spans as isize {
            let (a, b, c, d) = (get(i - 1), get(i), get(i + 1), get(i + 2));
            for k in 0..steps {
                let t = k as f32 / steps as f32;
                dense.push(
                    0.5 * (2.0 * b
                        + (c - a) * t
                        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                        + (3.0 * b - a - 3.0 * c + d) * t * t * t),
                );
            }
        }
        if !closed {
            dense.push(get(n as isize - 1));
        }
        Self::through(&dense, closed)
    }

    /// Dense samples of a smooth line; normals follow the neighbours.
    pub fn through(dense: &[Vec2], closed: bool) -> Self {
        let n = dense.len();
        let points = (0..n)
            .map(|i| {
                let (previous, next) = if closed {
                    (dense[(i + n - 1) % n], dense[(i + 1) % n])
                } else {
                    (dense[i.saturating_sub(1)], dense[(i + 1).min(n - 1)])
                };
                let mut normal = right_of((next - previous).normalize_or(Vec2::Y));
                // A smooth lathe profile ending on the axis is flat there.
                if !closed && (i == 0 || i == n - 1) && dense[i].x.abs() < 1e-6 {
                    normal = Vec2::new(0.0, if i == 0 { -1.0 } else { 1.0 });
                }
                CurvePoint {
                    pos: dense[i],
                    normal_in: normal,
                    normal_out: normal,
                }
            })
            .collect();
        Self { points, closed }
    }

    /// Appends another open curve; the joint is sharp unless normals agree.
    pub fn then(mut self, next: Curve) -> Self {
        let mut rest = next.points.into_iter();
        if let (Some(last), Some(first)) = (self.points.last_mut(), rest.next()) {
            if last.pos.distance(first.pos) < 1e-5 {
                last.normal_out = first.normal_out;
            } else {
                let normal = right_of((first.pos - last.pos).normalize());
                last.normal_out = normal;
                self.points.push(CurvePoint {
                    normal_in: normal,
                    ..first
                });
            }
        }
        self.points.extend(rest);
        self
    }

    pub fn moved(mut self, x: f32, y: f32) -> Self {
        for p in &mut self.points {
            p.pos += Vec2::new(x, y);
        }
        self
    }

    pub fn rotated(mut self, angle: f32) -> Self {
        let r = Vec2::from_angle(angle);
        for p in &mut self.points {
            p.pos = r.rotate(p.pos);
            p.normal_in = r.rotate(p.normal_in);
            p.normal_out = r.rotate(p.normal_out);
        }
        self
    }

    /// Arc length up to every point, plus the total as the last element for
    /// closed curves.
    pub fn arc_lengths(&self) -> Vec<f32> {
        let mut total = 0.0;
        let mut lengths = vec![0.0];
        for pair in self.points.windows(2) {
            total += pair[0].pos.distance(pair[1].pos);
            lengths.push(total);
        }
        if self.closed {
            let ends = self.points[0]
                .pos
                .distance(self.points[self.points.len() - 1].pos);
            lengths.push(total + ends);
        }
        lengths
    }

    pub fn signed_area(&self) -> f32 {
        let n = self.points.len();
        (0..n)
            .map(|i| self.points[i].pos.perp_dot(self.points[(i + 1) % n].pos))
            .sum::<f32>()
            * 0.5
    }

    /// Same line walked backwards, so that normals point to the other side.
    pub fn reversed(mut self) -> Self {
        self.points.reverse();
        for p in &mut self.points {
            (p.normal_in, p.normal_out) = (-p.normal_out, -p.normal_in);
        }
        self
    }
}

/// Filled area with optional holes.
#[derive(Clone, Debug)]
pub struct Shape {
    pub outline: Curve,
    pub holes: Vec<Curve>,
}

impl Shape {
    pub fn new(outline: Curve) -> Self {
        let outline = if outline.signed_area() < 0.0 {
            outline.reversed()
        } else {
            outline
        };
        Self {
            outline,
            holes: Vec::new(),
        }
    }

    /// Cuts a hole; its direction does not matter.
    pub fn hole(mut self, hole: Curve) -> Self {
        self.holes.push(if hole.signed_area() > 0.0 {
            hole.reversed()
        } else {
            hole
        });
        self
    }

    pub fn holes(self, holes: impl IntoIterator<Item = Curve>) -> Self {
        holes.into_iter().fold(self, Self::hole)
    }
}

impl From<Curve> for Shape {
    fn from(outline: Curve) -> Self {
        Self::new(outline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rectangle_stays_inside_its_box_and_points_outwards() {
        let c = Curve::rect(2.0, 1.0, 0.2);
        assert!(c.signed_area() > 1.9 && c.signed_area() < 2.0);
        for p in &c.points {
            assert!(p.pos.x.abs() <= 1.0001 && p.pos.y.abs() <= 0.5001);
            assert!(!p.is_sharp());
            assert!(p.normal_in.dot(p.pos) > 0.0);
            assert!((p.normal_in.length() - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn concave_fillets_keep_the_normal_side() {
        let c = Curve::polygon(&[
            (0.0, 0.0, 0.0),
            (2.0, 0.0, 0.0),
            (2.0, 2.0, 0.0),
            (1.0, 2.0, 0.0),
            (1.0, 1.0, 0.3),
            (0.0, 1.0, 0.0),
        ]);
        let fillet: Vec<_> = c
            .points
            .iter()
            .filter(|p| p.pos.x < 0.99 && p.pos.y > 1.01)
            .collect();
        assert!(!fillet.is_empty());
        for p in fillet {
            assert!(p.normal_in.x <= 0.0 && p.normal_in.y >= 0.0, "{p:?}");
        }
    }

    #[test]
    fn oversized_fillets_are_clamped() {
        let c = Curve::rect(1.0, 0.2, 5.0);
        assert!(
            c.points
                .iter()
                .all(|p| p.pos.is_finite() && p.pos.x.abs() <= 0.5001)
        );
    }
}
