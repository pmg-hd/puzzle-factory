//! Cuts a model into flat charts and arranges them in a rectangle.

use super::reduce::{Shape, Smooth};
use glam::{Vec2, Vec3};
use std::collections::BinaryHeap;

/// Largest angle between a triangle and the plane it is laid out on: a cosine.
const FLATNESS: f32 = 0.6;
/// Free texels around every chart.
const MARGIN: usize = 2;

/// Triangles that are laid out on one plane.
#[derive(Clone, Debug)]
pub struct Chart {
    pub triangles: Vec<u32>,
    /// Corners of each triangle in metres, `y` pointing down as in an image.
    pub corners: Vec<[Vec2; 3]>,
    pub size: Vec2,
}

impl Chart {
    pub fn area(&self) -> f32 {
        let area = |[a, b, c]: &[Vec2; 3]| (b - a).perp_dot(c - a).abs() * 0.5;
        self.corners.iter().map(area).sum()
    }
}

pub fn charts(shape: &Shape, smooth: &Smooth) -> Vec<Chart> {
    let count = shape.triangles.len();
    let mut free = vec![true; count];
    let mut order: Vec<u32> = (0..count as u32).collect();
    order.sort_by(|&a, &b| {
        let area = |i: u32| smooth.faces[i as usize].length();
        area(b).total_cmp(&area(a)).then(a.cmp(&b))
    });
    let mut charts = Vec::new();
    for seed in order {
        if !free[seed as usize] {
            continue;
        }
        // Growing twice: first to learn the direction of the area, then with
        // a projection along it.
        let own = smooth.faces[seed as usize].normalize_or(Vec3::Z);
        let first = grow(seed, own, smooth, &free);
        let sum: Vec3 = first.iter().map(|&i| smooth.faces[i as usize]).sum();
        let mut direction = sum.normalize_or(own);
        if direction.dot(own) < FLATNESS {
            direction = own;
        }
        let grown = grow(seed, direction, smooth, &free);
        let chart = flatten(shape, &grown, direction);
        for &i in &chart.triangles {
            free[i as usize] = false;
        }
        charts.push(chart);
    }
    charts
}

/// Connected triangles around `seed` that face `direction`, flattest first.
fn grow(seed: u32, direction: Vec3, smooth: &Smooth, free: &[bool]) -> Vec<u32> {
    let flatness = |i: u32| {
        smooth.faces[i as usize]
            .normalize_or(-direction)
            .dot(direction)
    };
    let mut seen = std::collections::HashSet::from([seed]);
    let mut queue = BinaryHeap::from([(u32::MAX, std::cmp::Reverse(seed))]);
    let mut grown = Vec::new();
    while let Some((_, std::cmp::Reverse(i))) = queue.pop() {
        grown.push(i);
        for j in smooth.neighbours[i as usize].into_iter().flatten() {
            if free[j as usize] && flatness(j) > FLATNESS && seen.insert(j) {
                queue.push(((flatness(j) * 1e6) as u32, std::cmp::Reverse(j)));
            }
        }
    }
    grown
}

/// Projects triangles along `direction`. Leaves out what would cover others,
/// but always keeps the first one.
fn flatten(shape: &Shape, triangles: &[u32], direction: Vec3) -> Chart {
    let x = direction.any_orthonormal_vector();
    let y = direction.cross(x);
    let mut kept = Vec::new();
    let mut corners: Vec<[Vec2; 3]> = Vec::new();
    for &i in triangles {
        let flat = shape
            .corners(i as usize)
            .map(|p| Vec2::new(p.dot(x), -p.dot(y)));
        if !corners.iter().any(|other| overlap(&flat, other)) {
            corners.push(flat);
            kept.push(i);
        }
    }
    // The turn with the smallest box wastes the least space.
    let bounds = |turn: Vec2| {
        corners
            .iter()
            .flatten()
            .map(|&p| turn.rotate(p))
            .fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(low, high), p| {
                (low.min(p), high.max(p))
            })
    };
    let turn = (0..36)
        .map(|i| Vec2::from_angle((i as f32 * 5.0).to_radians()))
        .filter(|&turn| {
            let (low, high) = bounds(turn);
            high.x - low.x >= high.y - low.y
        })
        .min_by(|&a, &b| {
            let area = |turn| {
                let (low, high) = bounds(turn);
                (high - low).element_product()
            };
            area(a).total_cmp(&area(b))
        })
        .unwrap_or(Vec2::X);
    let (low, high) = bounds(turn);
    for p in corners.iter_mut().flatten() {
        *p = turn.rotate(*p) - low;
    }
    Chart {
        triangles: kept,
        corners,
        size: high - low,
    }
}

/// Whether two triangles share more than an edge or a corner.
fn overlap(a: &[Vec2; 3], b: &[Vec2; 3]) -> bool {
    let separated = |a: &[Vec2; 3], b: &[Vec2; 3]| {
        (0..3).any(|k| {
            let edge = a[(k + 1) % 3] - a[k];
            let normal = edge.perp().normalize_or_zero();
            let side = |p: Vec2| (p - a[k]).dot(normal);
            let inner = side(a[(k + 2) % 3]);
            // On the other side of the edge than the rest of the triangle.
            let sign = if inner < 0.0 { -1.0 } else { 1.0 };
            b.iter().all(|&p| side(p) * sign < 1e-5)
        })
    };
    !separated(a, b) && !separated(b, a)
}

/// Lower left texel of every chart when each is drawn with its number of
/// texels per metre, or `None` if they do not fit.
pub fn pack(charts: &[(&Chart, f32)], size: [usize; 2]) -> Option<Vec<[usize; 2]>> {
    let [width, height] = size;
    let masks: Vec<Mask> = charts
        .iter()
        .map(|(chart, scale)| Mask::new(chart, *scale))
        .collect();
    if masks.iter().map(Mask::count).sum::<usize>() > width * height {
        return None;
    }
    let mut order: Vec<usize> = (0..masks.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(masks[i].height * masks[i].width), i));
    let mut used = Mask {
        width,
        height,
        rows: vec![vec![0; width.div_ceil(64) + 1]; height],
    };
    let mut places = vec![[0; 2]; masks.len()];
    // Rows above this one have no space left.
    let mut start = 0;
    for i in order {
        while used.rows.get(start).is_some_and(|row| {
            row.iter().map(|bits| bits.count_ones()).sum::<u32>() as usize >= width
        }) {
            start += 1;
        }
        let mask = &masks[i];
        if mask.width > width || mask.height > height {
            return None;
        }
        let place = (start.min(height - mask.height)..=height - mask.height)
            .flat_map(|y| (0..=width - mask.width).map(move |x| [x, y]))
            .find(|&[x, y]| used.fits(mask, x, y))?;
        used.add(mask, place[0], place[1]);
        places[i] = place;
    }
    // The margin is on both sides of the chart itself.
    Some(places.into_iter().map(|p| p.map(|v| v + MARGIN)).collect())
}

/// Texels taken by a chart and the margin around it.
struct Mask {
    width: usize,
    height: usize,
    rows: Vec<Vec<u64>>,
}

impl Mask {
    fn new(chart: &Chart, scale: f32) -> Self {
        let texels = (chart.size * scale).ceil().as_uvec2();
        let width = texels.x as usize + 2 * MARGIN + 1;
        let height = texels.y as usize + 2 * MARGIN + 1;
        let mut rows = vec![vec![0u64; width.div_ceil(64)]; height];
        for corners in &chart.corners {
            let p = corners.map(|p| p * scale + MARGIN as f32);
            let reach = MARGIN as f32 * 0.75;
            let low = p[0].min(p[1]).min(p[2]) - reach;
            let high = p[0].max(p[1]).max(p[2]) + reach;
            let first = low.y.max(0.0) as usize;
            let last = (high.y as usize + 1).min(height);
            for (y, row) in rows.iter_mut().enumerate().take(last).skip(first) {
                for x in low.x.max(0.0) as usize..(high.x as usize + 1).min(width) {
                    let center = Vec2::new(x as f32, y as f32) + 0.5;
                    if distance(center, &p) < reach {
                        row[x / 64] |= 1 << (x % 64);
                    }
                }
            }
        }
        Self {
            width,
            height,
            rows,
        }
    }

    fn count(&self) -> usize {
        let bits = self.rows.iter().flatten().map(|bits| bits.count_ones());
        bits.sum::<u32>() as usize
    }

    fn fits(&self, other: &Mask, x: usize, y: usize) -> bool {
        let (word, shift) = (x / 64, x % 64);
        other.rows.iter().zip(&self.rows[y..]).all(|(row, own)| {
            row.iter().enumerate().all(|(i, &bits)| {
                let high = if shift == 0 { 0 } else { bits >> (64 - shift) };
                own[word + i] & (bits << shift) == 0
                    && own.get(word + i + 1).is_none_or(|own| own & high == 0)
            })
        })
    }

    fn add(&mut self, other: &Mask, x: usize, y: usize) {
        let (word, shift) = (x / 64, x % 64);
        for (row, own) in other.rows.iter().zip(&mut self.rows[y..]) {
            for (i, &bits) in row.iter().enumerate() {
                own[word + i] |= bits << shift;
                if shift > 0
                    && let Some(own) = own.get_mut(word + i + 1)
                {
                    *own |= bits >> (64 - shift);
                }
            }
        }
    }
}

/// Distance from a point to a triangle, 0 inside.
fn distance(p: Vec2, corners: &[Vec2; 3]) -> f32 {
    if barycentric(p, corners).is_some_and(|w| w.min_element() >= 0.0) {
        return 0.0;
    }
    (0..3)
        .map(|k| {
            let (a, b) = (corners[k], corners[(k + 1) % 3]);
            let t = (p - a).dot(b - a) / (b - a).length_squared().max(1e-12);
            p.distance(a.lerp(b, t.clamp(0.0, 1.0)))
        })
        .fold(f32::INFINITY, f32::min)
}

/// Weights of the corners at `p`; negative ones mean outside.
pub fn barycentric(p: Vec2, &[a, b, c]: &[Vec2; 3]) -> Option<Vec3> {
    let area = (b - a).perp_dot(c - a);
    if area.abs() < 1e-9 {
        return None;
    }
    let v = (p - a).perp_dot(c - a) / area;
    let w = (b - a).perp_dot(p - a) / area;
    Some(Vec3::new(1.0 - v - w, v, w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::reduce::tests::cube;

    #[test]
    fn a_cube_becomes_six_squares_that_fit_without_overlap() {
        let shape = cube();
        let charts = charts(&shape, &shape.smooth());
        assert_eq!(charts.len(), 6);
        let scaled: Vec<_> = charts.iter().map(|c| (c, 15.0)).collect();
        assert!(pack(&scaled, [32, 32]).is_none());
        let places = pack(&scaled, [80, 60]).unwrap();
        for (i, a) in places.iter().enumerate() {
            assert!((charts[i].size - Vec2::ONE).abs().max_element() < 1e-4);
            for b in &places[..i] {
                let apart = |k: usize| a[k].abs_diff(b[k]) >= 15 + MARGIN;
                assert!(apart(0) || apart(1), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn neighbours_do_not_overlap() {
        let t = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| [a.into(), b.into(), c.into()];
        let one = t((0.0, 0.0), (1.0, 0.0), (0.0, 1.0));
        assert!(!overlap(&one, &t((1.0, 0.0), (1.0, 1.0), (0.0, 1.0))));
        assert!(!overlap(&one, &t((0.0, 0.0), (-1.0, 0.0), (0.0, -1.0))));
        assert!(overlap(&one, &t((0.2, 0.2), (2.0, 0.0), (0.0, 2.0))));
        assert!(overlap(&one, &one));
    }
}
