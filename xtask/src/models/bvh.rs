//! Bounding volume hierarchy to find the surface near a point.

use glam::Vec3;

const LEAF: usize = 4;

struct Node {
    low: Vec3,
    high: Vec3,
    /// First triangle of a leaf, otherwise the second child; the first child
    /// follows its parent.
    link: u32,
    /// Triangles of a leaf, 0 for a node with children.
    count: u32,
}

pub struct Bvh {
    nodes: Vec<Node>,
    /// Corners in the order of the leaves, and the number each triangle had.
    triangles: Vec<([Vec3; 3], u32)>,
}

/// A point on a triangle.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub triangle: u32,
    /// Weights of the corners.
    pub weights: Vec3,
}

impl Bvh {
    pub fn new(triangles: impl Iterator<Item = [Vec3; 3]>) -> Self {
        let mut triangles: Vec<_> = triangles.zip(0..).collect();
        let mut nodes = Vec::new();
        if !triangles.is_empty() {
            split(&mut triangles, 0, &mut nodes);
        }
        Self { nodes, triangles }
    }

    /// The nearest point within `reach` on a triangle that `accept` allows.
    pub fn closest(&self, p: Vec3, reach: f32, accept: impl Fn(u32) -> bool) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        let mut limit = reach * reach;
        let mut stack = vec![0usize];
        while let Some(index) = stack.pop() {
            let Some(node) = self.nodes.get(index) else {
                continue;
            };
            if node.distance_squared(p) >= limit {
                continue;
            }
            if node.count > 0 {
                let first = node.link as usize;
                for (corners, triangle) in &self.triangles[first..first + node.count as usize] {
                    let (point, weights) = closest_point(p, corners);
                    let distance_squared = point.distance_squared(p);
                    if distance_squared < limit && accept(*triangle) {
                        limit = distance_squared;
                        best = Some(Hit {
                            triangle: *triangle,
                            weights,
                        });
                    }
                }
                continue;
            }
            // The nearer child is looked at first.
            let children = [index + 1, node.link as usize];
            let far = children.map(|i| self.nodes[i].distance_squared(p));
            stack.extend(if far[0] < far[1] {
                [children[1], children[0]]
            } else {
                children
            });
        }
        best
    }

    /// Whether anything is in the way from `origin` along `direction`.
    pub fn blocked(&self, origin: Vec3, direction: Vec3, length: f32) -> bool {
        let inverse = direction.recip();
        let mut stack = vec![0usize];
        while let Some(index) = stack.pop() {
            let Some(node) = self.nodes.get(index) else {
                continue;
            };
            let a = (node.low - origin) * inverse;
            let b = (node.high - origin) * inverse;
            let near = a.min(b).max_element().max(0.0);
            let far = a.max(b).min_element().min(length);
            if near > far {
                continue;
            }
            if node.count == 0 {
                stack.extend([index + 1, node.link as usize]);
                continue;
            }
            let first = node.link as usize;
            let leaf = &self.triangles[first..first + node.count as usize];
            if leaf
                .iter()
                .any(|(corners, _)| crosses(origin, direction, length, corners))
            {
                return true;
            }
        }
        false
    }
}

impl Node {
    fn distance_squared(&self, p: Vec3) -> f32 {
        p.clamp(self.low, self.high).distance_squared(p)
    }
}

fn split(triangles: &mut [([Vec3; 3], u32)], offset: usize, nodes: &mut Vec<Node>) {
    let mut low = Vec3::INFINITY;
    let mut high = Vec3::NEG_INFINITY;
    for p in triangles.iter().flat_map(|(corners, _)| corners) {
        low = low.min(*p);
        high = high.max(*p);
    }
    let node = nodes.len();
    nodes.push(Node {
        low,
        high,
        link: offset as u32,
        count: triangles.len() as u32,
    });
    if triangles.len() <= LEAF {
        return;
    }
    let axis = (high - low).max_position();
    let half = triangles.len() / 2;
    // The number breaks ties, so that every run gives the same tree.
    let key = |t: &([Vec3; 3], u32)| (t.0[0][axis] + t.0[1][axis] + t.0[2][axis], t.1);
    triangles.select_nth_unstable_by(half, |a, b| {
        let (a, b) = (key(a), key(b));
        a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
    });
    let (left, right) = triangles.split_at_mut(half);
    split(left, offset, nodes);
    nodes[node].link = nodes.len() as u32;
    nodes[node].count = 0;
    split(right, offset + half, nodes);
}

/// Ericson, "Real-Time Collision Detection", 5.1.5. Also returns the weights of
/// the corners.
fn closest_point(p: Vec3, &[a, b, c]: &[Vec3; 3]) -> (Vec3, Vec3) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let on = |weights: Vec3| (a * weights.x + b * weights.y + c * weights.z, weights);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return on(Vec3::X);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return on(Vec3::Y);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let t = d1 / (d1 - d3).max(f32::MIN_POSITIVE);
        return on(Vec3::new(1.0 - t, t, 0.0));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return on(Vec3::Z);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let t = d2 / (d2 - d6).max(f32::MIN_POSITIVE);
        return on(Vec3::new(1.0 - t, 0.0, t));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let t = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(f32::MIN_POSITIVE);
        return on(Vec3::new(0.0, 1.0 - t, t));
    }
    let scale = 1.0 / (va + vb + vc).max(f32::MIN_POSITIVE);
    let (v, w) = (vb * scale, vc * scale);
    on(Vec3::new(1.0 - v - w, v, w))
}

/// Möller and Trumbore's intersection test, for both sides.
fn crosses(origin: Vec3, direction: Vec3, length: f32, &[a, b, c]: &[Vec3; 3]) -> bool {
    let (ab, ac) = (b - a, c - a);
    let h = direction.cross(ac);
    let det = ab.dot(h);
    if det.abs() < 1e-12 {
        return false;
    }
    let s = (origin - a) / det;
    let u = s.dot(h);
    let q = s.cross(ab);
    let v = direction.dot(q);
    let t = ac.dot(q);
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 1e-5 && t < length
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unevenly spread triangles around the unit sphere.
    fn cloud() -> Vec<[Vec3; 3]> {
        (0..300)
            .map(|i| {
                let t = i as f32;
                let p = Vec3::new((t * 1.7).sin(), (t * 2.3).cos(), (t * 0.9).sin());
                let (e, f) = (p.any_orthogonal_vector(), Vec3::new(0.1, 0.05, -0.08));
                [p, p + 0.1 * e.normalize_or(Vec3::X), p + f]
            })
            .collect()
    }

    #[test]
    fn the_nearest_point_is_found() {
        let triangles = cloud();
        let bvh = Bvh::new(triangles.iter().copied());
        for i in 0..60 {
            let p = Vec3::new(i as f32 * 0.05 - 1.5, (i as f32).sin(), 0.3);
            let slow = triangles
                .iter()
                .map(|t| closest_point(p, t).0.distance_squared(p))
                .fold(f32::INFINITY, f32::min);
            let hit = bvh.closest(p, 10.0, |_| true).unwrap();
            let [a, b, c] = triangles[hit.triangle as usize];
            let point = a * hit.weights.x + b * hit.weights.y + c * hit.weights.z;
            assert!((point.distance_squared(p) - slow).abs() < 1e-5);
            let other = bvh.closest(p, 10.0, |t| t != hit.triangle).unwrap();
            assert_ne!(other.triangle, hit.triangle);
        }
        assert!(bvh.closest(Vec3::splat(9.0), 0.5, |_| true).is_none());
    }

    #[test]
    fn rays_stop_at_triangles() {
        let bvh = Bvh::new([[Vec3::ZERO, Vec3::X, Vec3::Y]].into_iter());
        let from = Vec3::new(0.2, 0.2, 1.0);
        assert!(bvh.blocked(from, Vec3::NEG_Z, 2.0));
        assert!(!bvh.blocked(from, Vec3::NEG_Z, 0.5));
        assert!(!bvh.blocked(from, Vec3::Z, 2.0));
        assert!(!bvh.blocked(Vec3::new(0.8, 0.8, 1.0), Vec3::NEG_Z, 2.0));
        assert!(!Bvh::new(std::iter::empty()).blocked(from, Vec3::Z, 1.0));
    }
}
