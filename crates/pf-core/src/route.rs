//! Geometry of ropes: how they wrap around pulleys and how they sag.

use crate::math::{angle_between, cross, left, rotate, unit};
use crate::shape::PULLEY_RADIUS;
use glam::Vec2;

/// Without knowing the past, a rope that turns this far against its side of
/// the wheel counts as lifted off, and beyond as wound around it.
const LIFT_ANGLE: f32 = -std::f32::consts::FRAC_PI_2;

/// A pulley wheel on the way of a rope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Guide {
    pub center: Vec2,
    /// `+1` when the rope turns left around the wheel, `-1` when it turns
    /// right. Fixed for the life of the rope: it cannot jump over the axle.
    pub side: f32,
}

/// Decides on which side a rope from `a` to `b` passes each wheel.
pub(crate) fn guides(a: Vec2, centers: &[Vec2], b: Vec2) -> Vec<Guide> {
    (0..centers.len())
        .map(|i| {
            let center = centers[i];
            let prev = if i == 0 { a } else { centers[i - 1] };
            let next = centers.get(i + 1).copied().unwrap_or(b);
            let (into, out) = (
                (center - prev).normalize_or_zero(),
                (next - center).normalize_or_zero(),
            );
            let turn = cross(into, out);
            let side = if turn.abs() > 0.02 {
                turn.signum()
            } else if into.dot(out) >= 0.0 && into.x < -1e-3 {
                // Straight through towards the left: lie on top of the wheel.
                1.0
            } else {
                -1.0
            };
            Guide { center, side }
        })
        .collect()
}

/// The tight path of a rope.
#[derive(Clone, Debug, Default)]
pub(crate) struct Route {
    pub length: f32,
    /// Unit directions of the rope as it leaves `a` and `b`.
    pub dir_a: Vec2,
    pub dir_b: Vec2,
    /// Straight free spans, in order.
    pub spans: Vec<[Vec2; 2]>,
    /// Arc around the wheel after each span but the last: centre, direction
    /// of the first contact point and signed angle.
    arcs: Vec<(Vec2, Vec2, f32)>,
    /// How far the rope is wound around every wheel, positive on its side.
    wound: Vec<f32>,
}

impl Route {
    pub fn new(a: Vec2, guides: &[Guide], b: Vec2) -> Self {
        Self::after(None, a, guides, b)
    }

    /// The route after its ends have moved a little. Unlike a fresh route,
    /// it can wind around a wheel any number of times.
    pub fn moved(&self, a: Vec2, guides: &[Guide], b: Vec2) -> Self {
        Self::after(Some(&self.wound), a, guides, b)
    }

    fn after(wound: Option<&[f32]>, a: Vec2, guides: &[Guide], b: Vec2) -> Self {
        // Wheels as (centre, signed radius); the ends have no radius.
        let mut nodes: Vec<(Vec2, f32)> = Vec::with_capacity(guides.len() + 2);
        nodes.push((a, 0.0));
        nodes.extend(guides.iter().map(|g| (g.center, g.side * PULLEY_RADIUS)));
        nodes.push((b, 0.0));
        let mut route = Self::around(&nodes, wound);
        let lifted: Vec<usize> = (0..guides.len())
            .filter(|&i| route.arcs[i].2 * guides[i].side < 0.0)
            .collect();
        if lifted.is_empty() {
            return route;
        }
        // Where the rope would leave the wheel, the pulley's cheeks still
        // hold it like a ring. It must take the shortest way through, or
        // else pulling on it would not agree with how its length changes.
        let wound = route.wound.clone();
        let rounds = if lifted.len() > 1 { 4 } else { 1 };
        for _ in 0..rounds {
            for &i in &lifted {
                let (from, to) = (route.spans[i][0], route.spans[i + 1][1]);
                nodes[i + 1] = (through_ring(from, guides[i].center, to), 0.0);
                route = Self::around(&nodes, Some(&wound));
            }
        }
        route.wound = wound;
        route
    }

    fn around(nodes: &[(Vec2, f32)], wound: Option<&[f32]>) -> Self {
        let mut route = Route::default();
        for pair in nodes.windows(2) {
            let [(c0, r0), (c1, r1)] = [pair[0], pair[1]];
            let delta = c1 - c0;
            let distance = delta.length();
            // Common tangent of two circles that both lie on the given sides.
            let (normal, reach) = if distance > 1e-4 {
                let along = delta / distance;
                let k = ((r1 - r0) / distance).clamp(-1.0, 1.0);
                let c = (1.0 - k * k).sqrt();
                (along * k + left(along) * c, distance * c)
            } else {
                (Vec2::Y, 0.0)
            };
            route.spans.push([c0 - normal * r0, c1 - normal * r1]);
            let dir = -left(normal);
            if route.spans.len() == 1 {
                route.dir_a = dir;
            }
            route.dir_b = -dir;
            route.length += reach;
        }
        for (i, node) in nodes[1..nodes.len() - 1].iter().enumerate() {
            let dir = |s: [Vec2; 2], fallback: Vec2| (s[1] - s[0]).normalize_or(fallback);
            let into = dir(route.spans[i], Vec2::X);
            let out = dir(route.spans[i + 1], into);
            let (center, radius) = *node;
            let mut angle = angle_between(into, out);
            if radius != 0.0 {
                let side = radius.signum();
                let known = wound.and_then(|w| w.get(i)).filter(|w| w.is_finite());
                if let Some(known) = known {
                    let turns = (known * side - angle) / std::f32::consts::TAU;
                    angle += turns.round() * std::f32::consts::TAU;
                } else if angle * side < LIFT_ANGLE {
                    angle += side * std::f32::consts::TAU;
                }
                route.wound.push(angle * side);
                route.length += (angle * radius).max(0.0);
            } else {
                angle = 0.0;
                route.wound.push(0.0);
            }
            route.arcs.push((center, -left(into) * radius, angle));
        }
        route
    }

    /// Polyline of the rope when it is `slack` metres longer than the route.
    /// The slack hangs in the span that is widest from side to side.
    pub fn polyline(&self, slack: f32, floor: f32) -> Vec<Vec2> {
        let widest = (0..self.spans.len())
            .max_by(|&i, &j| {
                let width = |k: usize| {
                    let [p, q] = self.spans[k];
                    (p.x - q.x).abs() + 0.1 * p.distance(q)
                };
                width(i).total_cmp(&width(j)).then(j.cmp(&i))
            })
            .unwrap_or(0);
        let mut points = Vec::new();
        for (i, span) in self.spans.iter().enumerate() {
            if i == widest && slack > 1e-3 {
                points.extend(sagging(span[0], span[1], slack, floor));
            } else {
                points.extend(span);
            }
            if let Some(&(center, arm, angle)) = self.arcs.get(i)
                && angle != 0.0
            {
                let steps = (angle.abs() / 0.2).ceil() as i32;
                points.extend(
                    (1..steps).map(|k| center + rotate(unit(angle * k as f32 / steps as f32), arm)),
                );
            }
        }
        points.dedup_by(|a, b| a.distance_squared(*b) < 1e-8);
        if points.len() < 2 {
            points.push(points.first().copied().unwrap_or_default() + Vec2::new(0.0, -1e-3));
        }
        points
    }
}

/// Where the shortest way from `a` to `b` meets a ring the size of a wheel.
fn through_ring(a: Vec2, center: Vec2, b: Vec2) -> Vec2 {
    let along = b - a;
    let t = ((center - a).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
    let nearest = a + along * t;
    if nearest.distance(center) <= PULLEY_RADIUS {
        return nearest;
    }
    // The way bends at the rim, equally steep on both sides.
    let arm = (a - center).normalize_or(Vec2::Y) * PULLEY_RADIUS;
    let sector = angle_between(a - center, b - center);
    let (mut low, mut high) = (0.0, 1.0);
    let mut point = center + arm;
    for _ in 0..20 {
        let mid = 0.5 * (low + high);
        let offset = rotate(unit(sector * mid), arm);
        point = center + offset;
        let pull = (a - point).normalize_or_zero() + (b - point).normalize_or_zero();
        if cross(offset, pull) * sector > 0.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    point
}

/// Curve from `a` to `b` that is `slack` longer than the straight line and
/// hangs down, resting on the floor when it reaches it.
pub(crate) fn sagging(a: Vec2, b: Vec2, slack: f32, floor: f32) -> Vec<Vec2> {
    const STEPS: usize = 20;
    let curve = |sag: f32| {
        let mut points = [Vec2::ZERO; STEPS + 1];
        for (i, point) in points.iter_mut().enumerate() {
            let t = i as f32 / STEPS as f32;
            *point = a.lerp(b, t) - Vec2::new(0.0, sag * 4.0 * t * (1.0 - t));
        }
        points
    };
    let wanted = a.distance(b) + slack;
    let (mut low, mut high) = (0.0, 0.5 * wanted + 0.1);
    for _ in 0..14 {
        let mid = 0.5 * (low + high);
        let length: f32 = curve(mid).windows(2).map(|w| w[0].distance(w[1])).sum();
        if length < wanted {
            low = mid;
        } else {
            high = mid;
        }
    }
    curve(0.5 * (low + high))
        .into_iter()
        .map(|p| Vec2::new(p.x, p.y.max(floor.min(a.y).min(b.y))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    /// The pull on the ends must be the gradient of the length, or else ropes
    /// create energy.
    #[test]
    fn length_changes_along_the_pull() {
        let hoist = [Guide {
            center: Vec2::ZERO,
            side: -1.0,
        }];
        let double = [
            hoist[0],
            Guide {
                center: v(1.5, 0.4),
                side: 1.0,
            },
        ];
        for guides in [&hoist[..], &double[..]] {
            let a = v(-0.6, -3.0);
            let mut route = Route::new(a, guides, v(3.0, -2.0));
            let center = guides[guides.len() - 1].center;
            // Swing the other end around the last wheel both ways.
            for step in (0..700).chain((0..1400).map(|i| 700 - i)) {
                let b = center + 2.6 * unit(-0.5 + step as f32 * 0.02);
                route = route.moved(a, guides, b);
                let length = |a: Vec2, b: Vec2| route.moved(a, guides, b).length;
                const H: f32 = 2e-3;
                for (dir, shift) in [(route.dir_a, 0), (route.dir_b, 1)] {
                    for axis in [Vec2::X, Vec2::Y] {
                        let at = |h: f32| match shift {
                            0 => length(a + axis * h, b),
                            _ => length(a, b + axis * h),
                        };
                        let slope = (at(H) - at(-H)) / (2.0 * H);
                        assert!(
                            (slope + dir.dot(axis)).abs() < 0.03,
                            "end {shift} at {b}: {slope} but {dir}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn over_a_wheel() {
        let (a, b) = (v(-2.0, -3.0), v(2.0, -3.0));
        let g = guides(a, &[Vec2::ZERO], b);
        assert_eq!(g[0].side, -1.0);
        let route = Route::new(a, &g, b);
        assert!(route.length > 2.0 * a.length());
        let top = route
            .polyline(0.0, 0.0)
            .iter()
            .map(|p| p.y)
            .fold(f32::MIN, f32::max);
        assert!((top - PULLEY_RADIUS).abs() < 0.01, "{top}");
        // The polyline's length agrees with the analytic one.
        let sum: f32 = route
            .polyline(0.0, 0.0)
            .windows(2)
            .map(|w| w[0].distance(w[1]))
            .sum();
        assert!((sum - route.length).abs() < 0.01);
    }

    #[test]
    fn u_turn_wraps_half_the_wheel() {
        let (a, b) = (v(-PULLEY_RADIUS, -2.0), v(PULLEY_RADIUS, -1.0));
        let route = Route::new(a, &guides(a, &[Vec2::ZERO], b), b);
        assert!((route.length - 3.0 - PI * PULLEY_RADIUS).abs() < 1e-4);
        assert!(route.dir_a.distance(Vec2::Y) < 1e-4 && route.dir_b.distance(Vec2::Y) < 1e-4);
    }

    #[test]
    fn length_changes_continuously_and_matches_the_directions() {
        // Swing one end all the way from below to above the wheel.
        let a = v(-2.0, -1.0);
        let g = guides(a, &[Vec2::ZERO], v(2.0, -1.0));
        let mut last: Option<(Vec2, Route)> = None;
        for i in 0..400 {
            let b = v(2.0, -1.0 + i as f32 * 0.01);
            let route = Route::new(a, &g, b);
            if let Some((p, old)) = last {
                let expected = -old.dir_b.dot(b - p);
                let change = route.length - old.length;
                assert!(
                    (change - expected).abs() < 2e-3,
                    "step {i}: {change} vs {expected}"
                );
            }
            last = Some((b, route));
        }
    }

    #[test]
    fn winds_around_the_wheel_without_jumps() {
        let g = [Guide {
            center: Vec2::ZERO,
            side: -1.0,
        }];
        let a = v(-2.0, -1.0);
        let end = |turn: f32| rotate(unit(-turn), v(1.5, 0.0));
        let mut route = Route::new(a, &g, end(0.0));
        let start = route.length;
        for i in 1..=400 {
            let next = route.moved(a, &g, end(i as f32 * 0.01 * 2.0 * PI));
            assert!((next.length - route.length).abs() < 0.03, "step {i}");
            route = next;
        }
        // Four turns, and back the other way.
        let turn = 2.0 * PI * PULLEY_RADIUS;
        assert!((route.length - start - 4.0 * turn).abs() < 1e-3);
        for i in (-200..400).rev() {
            let next = route.moved(a, &g, end(i as f32 * 0.01 * 2.0 * PI));
            assert!((next.length - route.length).abs() < 0.12, "step {i}");
            route = next;
        }
    }

    #[test]
    fn sag_has_the_requested_length() {
        let points = sagging(v(0.0, 5.0), v(3.0, 4.0), 0.7, 0.0);
        let length: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        assert!((length - 10f32.sqrt() - 0.7).abs() < 0.01);
        assert!(points.iter().any(|p| p.y < 3.9));
    }

    #[test]
    fn degenerate_routes_are_finite() {
        let route = Route::new(
            Vec2::ZERO,
            &guides(Vec2::ZERO, &[Vec2::ZERO], Vec2::ZERO),
            Vec2::ZERO,
        );
        assert!(route.length.is_finite());
        assert!(route.polyline(0.5, 0.0).iter().all(|p| p.is_finite()));
    }
}
