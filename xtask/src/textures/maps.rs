//! Tileable material maps and the encoder for the files the renderer reads.

use super::color::{linear_to_srgb, luminance};
use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use rayon::prelude::*;

/// Side of the maps while they are being authored. The final files have half
/// of it, which antialiases procedural detail and hides scan compression noise.
pub const WORK_SIZE: usize = 2048;
/// Side of the final textures.
pub const TEXTURE_SIZE: usize = WORK_SIZE / 2;
const JPEG_QUALITY: u8 = 88;

/// A square, tileable, single-channel image. Coordinates wrap around.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub size: usize,
    pub data: Vec<f32>,
}

impl Field {
    pub fn from_fn(size: usize, f: impl Fn(usize, usize) -> f32 + Sync) -> Self {
        let mut data = vec![0.0; size * size];
        data.par_chunks_mut(size).enumerate().for_each(|(y, row)| {
            for (x, value) in row.iter_mut().enumerate() {
                *value = f(x, y);
            }
        });
        Self { size, data }
    }

    pub fn constant(size: usize, value: f32) -> Self {
        Self {
            size,
            data: vec![value; size * size],
        }
    }

    pub fn at(&self, x: isize, y: isize) -> f32 {
        let size = self.size as isize;
        self.data[(y.rem_euclid(size) * size + x.rem_euclid(size)) as usize]
    }

    pub fn map(&self, f: impl Fn(f32) -> f32 + Sync) -> Self {
        Self {
            size: self.size,
            data: self.data.par_iter().map(|&value| f(value)).collect(),
        }
    }

    pub fn mean(&self) -> f32 {
        (self.data.iter().map(|&v| f64::from(v)).sum::<f64>() / self.data.len() as f64) as f32
    }

    /// Shifts and scales to zero mean and unit standard deviation.
    pub fn normalized(&self) -> Self {
        let mean = self.mean();
        let variance = self
            .data
            .iter()
            .map(|&v| f64::from(v - mean).powi(2))
            .sum::<f64>()
            / self.data.len() as f64;
        let scale = 1.0 / (variance.sqrt() as f32).max(1e-9);
        self.map(|v| (v - mean) * scale)
    }

    /// Wrapping blur with independent radii. Three box passes approximate a
    /// Gaussian.
    pub fn blurred(&self, radius_x: usize, radius_y: usize) -> Self {
        let mut current = self.clone();
        for _ in 0..3 {
            if radius_x > 0 {
                current = current.box_rows(radius_x);
            }
            if radius_y > 0 {
                current = current.transposed().box_rows(radius_y).transposed();
            }
        }
        current
    }

    fn transposed(&self) -> Self {
        Self::from_fn(self.size, |x, y| self.data[x * self.size + y])
    }

    fn box_rows(&self, radius: usize) -> Self {
        let size = self.size;
        // A wider window would count the same texels several times.
        let radius = radius.min((size - 1) / 2);
        let scale = 1.0 / (2 * radius + 1) as f64;
        let mut data = vec![0.0; size * size];
        data.par_chunks_mut(size)
            .zip(self.data.par_chunks(size))
            .for_each(|(out, row)| {
                let mut sum: f64 = (0..=2 * radius)
                    .map(|i| f64::from(row[(i + size - radius) % size]))
                    .sum();
                for x in 0..size {
                    out[x] = (sum * scale) as f32;
                    sum += f64::from(row[(x + radius + 1) % size]);
                    sum -= f64::from(row[(x + size - radius) % size]);
                }
            });
        Self { size, data }
    }

    /// Averages 2x2 blocks.
    pub fn halved(&self) -> Self {
        Self::from_fn(self.size / 2, |x, y| {
            let (x, y) = ((2 * x) as isize, (2 * y) as isize);
            0.25 * (self.at(x, y) + self.at(x + 1, y) + self.at(x, y + 1) + self.at(x + 1, y + 1))
        })
    }

    /// Ambient occlusion estimated from how far a height field, in texels, dips
    /// below its surroundings at several scales.
    pub fn occlusion(&self, strength: f32) -> Self {
        const RADII: [usize; 3] = [3, 10, 28];
        let mut total = Self::constant(self.size, 0.0);
        for radius in RADII {
            let blurred = self.blurred(radius, radius);
            total
                .data
                .par_iter_mut()
                .zip(blurred.data.par_iter().zip(&self.data))
                .for_each(|(total, (&around, &here))| {
                    *total += (around - here).max(0.0) / radius as f32;
                });
        }
        total.map(|dip| 1.0 / (1.0 + strength * dip))
    }
}

/// Physically based surface description of one texture tile.
#[derive(Clone, Debug)]
pub struct Maps {
    pub size: usize,
    /// Linear RGB reflectance.
    pub albedo: Vec<[f32; 3]>,
    /// Unit tangent space normals, `x` right and `y` up in the image.
    pub normal: Vec<[f32; 3]>,
    pub roughness: Field,
    pub occlusion: Field,
}

impl Maps {
    /// Combines a height field in texels with per-texel colour and roughness.
    /// `relief` scales the slopes.
    pub fn from_height(
        height: &Field,
        relief: f32,
        occlusion: f32,
        shade: impl Fn(usize, usize) -> ([f32; 3], f32) + Sync,
    ) -> Self {
        let size = height.size;
        let shaded: Vec<([f32; 3], f32)> = (0..size * size)
            .into_par_iter()
            .map(|i| shade(i % size, i / size))
            .collect();
        Self {
            size,
            albedo: shaded.iter().map(|s| s.0).collect(),
            normal: normals_from_height(height, relief),
            roughness: Field {
                size,
                data: shaded.iter().map(|s| s.1).collect(),
            },
            occlusion: height.map(|h| h * relief).occlusion(occlusion),
        }
    }

    /// Turns the tile a quarter clockwise, including the normals' directions.
    pub fn rotated(&self) -> Self {
        let size = self.size;
        let source = |x: usize, y: usize| (size - 1 - x) * size + y;
        let gather = |field: &Field| Field::from_fn(size, |x, y| field.data[source(x, y)]);
        Self {
            size,
            albedo: (0..size * size)
                .map(|i| self.albedo[source(i % size, i / size)])
                .collect(),
            normal: (0..size * size)
                .map(|i| {
                    let [x, y, z] = self.normal[source(i % size, i / size)];
                    [y, -x, z]
                })
                .collect(),
            roughness: gather(&self.roughness),
            occlusion: gather(&self.occlusion),
        }
    }

    pub fn mean_albedo(&self) -> [f32; 3] {
        let mut sum = [0.0f64; 3];
        for texel in &self.albedo {
            for (sum, &value) in sum.iter_mut().zip(texel) {
                *sum += f64::from(value);
            }
        }
        sum.map(|sum| (sum / self.albedo.len() as f64) as f32)
    }

    /// Moves the average colour to `target` while scaling the variation around
    /// it by `contrast` and its colourfulness by `saturation`.
    pub fn grade(&mut self, target: [f32; 3], contrast: f32, saturation: f32) {
        let mean = self.mean_albedo();
        self.albedo.par_iter_mut().for_each(|texel| {
            // Relative to the mean, so 1 is the average of each channel.
            let ratio: [f32; 3] = std::array::from_fn(|c| texel[c] / mean[c].max(1e-4));
            let grey = luminance(ratio);
            *texel = std::array::from_fn(|c| {
                let ratio = grey + (ratio[c] - grey) * saturation;
                (target[c] * (1.0 + (ratio - 1.0) * contrast)).clamp(0.01, 0.95)
            });
        });
    }

    /// Averages 2x2 blocks into a tile with half the side.
    pub fn halved(&self) -> Self {
        let size = self.size / 2;
        let block = |x: usize, y: usize| {
            let (x, y) = (2 * x, 2 * y);
            [
                y * self.size + x,
                y * self.size + x + 1,
                (y + 1) * self.size + x,
                (y + 1) * self.size + x + 1,
            ]
        };
        let average = |data: &[[f32; 3]], i: usize| -> [f32; 3] {
            let block = block(i % size, i / size);
            std::array::from_fn(|c| block.iter().map(|&j| data[j][c]).sum::<f32>() * 0.25)
        };
        Self {
            size,
            albedo: (0..size * size)
                .into_par_iter()
                .map(|i| average(&self.albedo, i))
                .collect(),
            normal: (0..size * size)
                .into_par_iter()
                .map(|i| normalize(average(&self.normal, i)))
                .collect(),
            roughness: self.roughness.halved(),
            occlusion: self.occlusion.halved(),
        }
    }

    /// Interleaved 8-bit sRGB pixels.
    pub fn albedo_pixels(&self) -> Vec<u8> {
        self.albedo
            .iter()
            .flatten()
            .map(|&linear| to_unorm(linear_to_srgb(linear)))
            .collect()
    }

    /// Interleaved 8-bit pixels with normal x, normal y, roughness and
    /// occlusion. Normals keep `normal_levels` steps per unit and the other two
    /// channels 64 levels: scanned noise barely compresses otherwise and the
    /// difference is invisible once shaded.
    pub fn surface_pixels(&self, normal_levels: u32) -> Vec<u8> {
        let normal = |value: f32| {
            let levels = normal_levels as f32;
            let value = (value * levels).round() / levels;
            // 128 stands for a perfectly flat 0.
            (value * 127.0 + 128.0).round().clamp(0.0, 255.0) as u8
        };
        let coarse = |value: f32| to_unorm((value.clamp(0.0, 1.0) * 63.0).round() / 63.0);
        let mut pixels = Vec::with_capacity(self.normal.len() * 4);
        for i in 0..self.normal.len() {
            pixels.push(normal(self.normal[i][0]));
            pixels.push(normal(self.normal[i][1]));
            pixels.push(coarse(self.roughness.data[i]));
            pixels.push(coarse(self.occlusion.data[i]));
        }
        pixels
    }
}

/// Encodes interleaved sRGB pixels of a square image as JPEG.
pub fn encode_jpeg(size: usize, pixels: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
        .encode(pixels, size as u32, size as u32, ExtendedColorType::Rgb8)
        .context("cannot encode JPEG")?;
    Ok(bytes)
}

/// Encodes interleaved RGBA pixels of a square image as PNG.
pub fn encode_png(size: usize, pixels: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new_with_quality(&mut bytes, CompressionType::Best, FilterType::Adaptive)
        .write_image(pixels, size as u32, size as u32, ExtendedColorType::Rgba8)
        .context("cannot encode PNG")?;
    Ok(bytes)
}

/// Tangent space normals of a height field measured in texels.
pub fn normals_from_height(height: &Field, relief: f32) -> Vec<[f32; 3]> {
    let size = height.size;
    (0..size * size)
        .into_par_iter()
        .map(|i| {
            let (x, y) = ((i % size) as isize, (i / size) as isize);
            let slope_right = (height.at(x + 1, y) - height.at(x - 1, y)) * 0.5 * relief;
            let slope_down = (height.at(x, y + 1) - height.at(x, y - 1)) * 0.5 * relief;
            normalize([-slope_right, slope_down, 1.0])
        })
        .collect()
}

pub fn normalize([x, y, z]: [f32; 3]) -> [f32; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length < 1e-6 {
        return [0.0, 0.0, 1.0];
    }
    [x / length, y / length, z / length]
}

fn to_unorm(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(size: usize) -> Maps {
        Maps::from_height(&Field::constant(size, 0.0), 1.0, 1.0, |_, _| {
            ([0.5, 0.25, 1.0], 0.5)
        })
    }

    #[test]
    fn surface_packs_normal_roughness_and_occlusion() {
        let mut maps = flat(2);
        maps.normal[1] = [1.0, -1.0, 0.0];
        maps.roughness.data[1] = 1.0;
        maps.occlusion.data[1] = 0.0;
        let pixels = maps.surface_pixels(127);
        assert_eq!(pixels.len(), 2 * 2 * 4);
        // Roughness is rounded to one of 64 levels.
        assert_eq!(pixels[..4], [128, 128, 130, 255]);
        assert_eq!(pixels[4..8], [255, 1, 255, 0]);
    }

    #[test]
    fn png_round_trips_with_transparent_texels() {
        let mut pixels = flat(4).surface_pixels(127);
        pixels[3] = 0;
        let png = encode_png(4, &pixels).unwrap();
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!(decoded.color(), image::ColorType::Rgba8);
        assert_eq!(decoded.into_rgba8().into_raw(), pixels);
    }

    #[test]
    fn jpeg_is_srgb_encoded() {
        let jpeg = encode_jpeg(16, &flat(16).albedo_pixels()).unwrap();
        let decoded = image::load_from_memory(&jpeg).unwrap().into_rgb8();
        assert_eq!(decoded.dimensions(), (16, 16));
        for (value, expected) in decoded.get_pixel(8, 8).0.iter().zip([188i32, 137, 255]) {
            assert!(
                (i32::from(*value) - expected).abs() <= 3,
                "{value} != {expected}"
            );
        }
    }

    #[test]
    fn normals_point_away_from_the_slope() {
        // A ridge along the middle column, and one along the middle row.
        let ridge_x = Field::from_fn(8, |x, _| -(x as f32 - 4.0).abs());
        let right_side = normals_from_height(&ridge_x, 1.0)[2 * 8 + 6];
        assert!(right_side[0] > 0.5, "the right flank faces right");
        let ridge_y = Field::from_fn(8, |_, y| -(y as f32 - 4.0).abs());
        let upper_side = normals_from_height(&ridge_y, 1.0)[2 * 8 + 6];
        assert!(upper_side[1] > 0.5, "the upper flank faces up");
    }

    #[test]
    fn rotation_keeps_normals_consistent_with_the_height() {
        let height = Field::from_fn(16, |x, y| {
            let (x, y) = (x as f32 / 16.0, y as f32 / 16.0);
            (x * std::f32::consts::TAU).sin() + 0.5 * (y * std::f32::consts::TAU).cos()
        });
        let shade = |_: usize, _: usize| ([0.5; 3], 0.5);
        let rotated_maps = Maps::from_height(&height, 1.0, 1.0, shade).rotated();
        let rotated_height = Field::from_fn(16, |x, y| height.data[(15 - x) * 16 + y]);
        let expected = Maps::from_height(&rotated_height, 1.0, 1.0, shade);
        for (a, b) in rotated_maps.normal.iter().zip(&expected.normal) {
            assert!((0..3).all(|c| (a[c] - b[c]).abs() < 1e-5), "{a:?} != {b:?}");
        }
    }

    #[test]
    fn grading_hits_the_target_mean() {
        let mut maps = flat(8);
        maps.albedo[3] = [0.1, 0.1, 0.1];
        maps.grade([0.8, 0.8, 0.8], 0.5, 0.2);
        for value in maps.mean_albedo() {
            assert!((value - 0.8).abs() < 0.01);
        }
    }

    #[test]
    fn blur_wraps_and_preserves_the_mean() {
        let mut field = Field::constant(16, 0.0);
        field.data[0] = 1.0;
        let blurred = field.blurred(2, 1);
        assert!((blurred.mean() - field.mean()).abs() < 1e-6);
        assert!(blurred.at(-1, -1) > 0.0);
        assert!((blurred.at(-1, 0) - blurred.at(1, 0)).abs() < 1e-6);
    }
}
