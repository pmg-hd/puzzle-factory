//! Deterministic, seamlessly tiling noise. Positions are in tiles, so every
//! function repeats with period 1 in both directions.

use super::maps::Field;

/// Integer hash with good avalanche behaviour (PCG output function).
pub fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let pcg = |value: u32| {
        let state = value.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
        (word >> 22) ^ word
    };
    pcg(x.wrapping_add(pcg(y.wrapping_add(pcg(seed)))))
}

/// Uniform value in `0..1`.
pub fn random(x: u32, y: u32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / (1 << 24) as f32
}

/// Sequence of random numbers for scattering things.
pub struct Rng {
    seed: u32,
    counter: u32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self { seed, counter: 0 }
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        self.counter += 1;
        low + (high - low) * random(self.counter, 0, self.seed)
    }
}

/// Gradient noise with `periods` lattice cells per tile, roughly in `-1..1`.
pub fn gradient(x: f32, y: f32, periods: [u32; 2], seed: u32) -> f32 {
    let (x, y) = (x * periods[0] as f32, y * periods[1] as f32);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let corner = |dx: i32, dy: i32| {
        let ix = (x0 as i32 + dx).rem_euclid(periods[0] as i32) as u32;
        let iy = (y0 as i32 + dy).rem_euclid(periods[1] as i32) as u32;
        let (sin, cos) = (random(ix, iy, seed) * std::f32::consts::TAU).sin_cos();
        cos * (fx - dx as f32) + sin * (fy - dy as f32)
    };
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (fade(fx), fade(fy));
    let top = corner(0, 0) * (1.0 - u) + corner(1, 0) * u;
    let bottom = corner(0, 1) * (1.0 - u) + corner(1, 1) * u;
    (top * (1.0 - v) + bottom * v) * std::f32::consts::SQRT_2
}

/// Octaves of [`gradient`] noise, each with twice the detail and `gain` times
/// the amplitude of the previous one.
pub fn fbm(x: f32, y: f32, periods: [u32; 2], octaves: u32, gain: f32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 1.0;
    let mut total = 0.0;
    for octave in 0..octaves {
        sum += amplitude
            * gradient(
                x,
                y,
                [periods[0] << octave, periods[1] << octave],
                seed.wrapping_add(octave * 101),
            );
        total += amplitude;
        amplitude *= gain;
    }
    sum / total
}

/// Result of a cellular noise lookup.
pub struct Cell {
    /// Distance to the nearest feature point, in cells.
    pub nearest: f32,
    /// Distance to the border with the neighbouring cell, in cells.
    pub border: f32,
    /// Random value that identifies the cell.
    pub id: f32,
}

/// Cellular noise with `cells` per tile. `jitter` goes from a regular grid (0)
/// to a fully random arrangement (1). Odd rows are staggered by half a cell, so
/// `cells` should be even.
pub fn cellular(x: f32, y: f32, cells: u32, jitter: f32, seed: u32) -> Cell {
    let (x, y) = (x * cells as f32, y * cells as f32);
    let (cx, cy) = (x.floor() as i32, y.floor() as i32);
    let mut points = [([0.0f32; 2], 0.0f32); 25];
    let mut nearest = 0;
    let distance = |p: [f32; 2]| (p[0] * p[0] + p[1] * p[1]).sqrt();
    for (i, point) in points.iter_mut().enumerate() {
        let (ix, iy) = (cx + i as i32 % 5 - 2, cy + i as i32 / 5 - 2);
        let wrapped = (
            ix.rem_euclid(cells as i32) as u32,
            iy.rem_euclid(cells as i32) as u32,
        );
        let offset = |salt: u32| (random(wrapped.0, wrapped.1, seed + salt) - 0.5) * jitter;
        let stagger = if iy.rem_euclid(2) == 1 { 0.5 } else { 0.0 };
        *point = (
            [
                ix as f32 + 0.25 + stagger + offset(1) - x,
                iy as f32 + 0.5 + offset(2) - y,
            ],
            random(wrapped.0, wrapped.1, seed + 3),
        );
    }
    for i in 1..points.len() {
        if distance(points[i].0) < distance(points[nearest].0) {
            nearest = i;
        }
    }
    let center = points[nearest].0;
    let mut border = f32::MAX;
    for (i, (point, _)) in points.iter().enumerate() {
        if i == nearest {
            continue;
        }
        let delta = [point[0] - center[0], point[1] - center[1]];
        let middle = [(point[0] + center[0]) * 0.5, (point[1] + center[1]) * 0.5];
        let length = distance(delta).max(1e-6);
        border = border.min((middle[0] * delta[0] + middle[1] * delta[1]) / length);
    }
    Cell {
        nearest: distance(center),
        border,
        id: points[nearest].1,
    }
}

/// White noise smeared over `length` texels along x, with unit deviation.
pub fn streaks(size: usize, length: usize, thickness: usize, seed: u32) -> Field {
    Field::from_fn(size, |x, y| random(x as u32, y as u32, seed) - 0.5)
        .blurred(length / 3, thickness / 3)
        .normalized()
}

/// A curved, tapered line used for scratches and fibres. Lengths are in texels.
pub struct Stroke {
    pub start: [f32; 2],
    pub angle: f32,
    /// Change of direction over the whole length, in radians.
    pub bend: f32,
    pub length: f32,
    pub radius: f32,
    pub value: f32,
}

/// Draws a stroke with a rounded profile, keeping the highest value of each
/// texel. The stroke wraps around the borders.
pub fn draw_stroke(field: &mut Field, stroke: &Stroke) {
    let steps = (stroke.length / (stroke.radius * 0.7).clamp(0.5, 4.0))
        .ceil()
        .max(1.0);
    let step = stroke.length / steps;
    let [mut x, mut y] = stroke.start;
    let reach = stroke.radius.ceil() as isize + 1;
    let size = field.size as isize;
    for i in 0..=steps as usize {
        let t = i as f32 / steps;
        let taper = (1.0 - (2.0 * t - 1.0).powi(4)).max(0.0).sqrt();
        let (cx, cy) = (x.floor() as isize, y.floor() as isize);
        for ty in cy - reach..=cy + reach {
            for tx in cx - reach..=cx + reach {
                let (dx, dy) = (tx as f32 - x, ty as f32 - y);
                let falloff = 1.0 - (dx * dx + dy * dy) / (stroke.radius * stroke.radius);
                if falloff > 0.0 {
                    let index = ty.rem_euclid(size) * size + tx.rem_euclid(size);
                    let texel = &mut field.data[index as usize];
                    *texel = texel.max(stroke.value * taper * falloff.sqrt());
                }
            }
        }
        let (sin, cos) = (stroke.angle + stroke.bend * (t - 0.5)).sin_cos();
        x += cos * step;
        y += sin * step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_tiles_seamlessly() {
        for i in 0..50 {
            let t = i as f32 / 50.0;
            let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} != {b}");
            close(
                fbm(0.0, t, [3, 5], 4, 0.5, 7),
                fbm(1.0, t, [3, 5], 4, 0.5, 7),
            );
            close(
                fbm(t, 0.0, [3, 5], 4, 0.5, 7),
                fbm(t, 1.0, [3, 5], 4, 0.5, 7),
            );
            close(
                cellular(1e-6, t, 6, 0.8, 3).nearest,
                cellular(1.0 + 1e-6, t, 6, 0.8, 3).nearest,
            );
            close(
                cellular(t, 1e-6, 6, 0.8, 3).border,
                cellular(t, 1.0 + 1e-6, 6, 0.8, 3).border,
            );
        }
    }

    #[test]
    fn cell_borders_are_not_negative() {
        for i in 0..400 {
            let cell = cellular(random(i, 0, 1), random(i, 1, 1), 8, 1.0, 5);
            assert!(cell.border >= -1e-4);
            assert!((0.0..1.0).contains(&cell.id));
        }
    }

    #[test]
    fn strokes_wrap_around() {
        let mut field = Field::constant(32, 0.0);
        let stroke = Stroke {
            start: [28.0, 0.0],
            angle: 0.0,
            bend: 0.0,
            length: 10.0,
            radius: 2.0,
            value: 1.0,
        };
        draw_stroke(&mut field, &stroke);
        assert!(field.at(1, 0) > 0.5);
        assert!(field.at(1, 31) > 0.5);
        assert_eq!(field.at(16, 16), 0.0);
    }
}
