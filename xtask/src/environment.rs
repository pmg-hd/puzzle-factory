//! Turns an equirectangular HDR panorama into the prefiltered environment
//! described in `crates/pf-render/ENVIRONMENT.md`.

use crate::textures::color::{linear_to_srgb, luminance, mix3, smoothstep};
use crate::{fsutil, workspace_root};
use anyhow::{Context, Result, bail, ensure};
use glam::{Vec3, vec3};
use half::f16;
use rayon::prelude::*;
use std::f32::consts::{FRAC_1_PI, PI, TAU};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"PFEV";
const VERSION: u32 = 1;
const FACE_SIZE: usize = 256;
const MIP_COUNT: usize = 7;
const SAMPLES: u32 = 1024;
/// The brightest texel, relative to the average luminance. Lamps above it only
/// cause fireflies, and the renderer has its own key light.
const MAX_LUMINANCE: f32 = 60.0;

#[derive(Debug, Default)]
pub struct Options {
    /// Turns the panorama to the right, in degrees.
    rotate: f32,
    /// Average colour ratio given to everything below the horizon.
    floor_chroma: Option<[f32; 3]>,
    /// Upper limit for the saturation of any texel, from 0 to 1.
    max_saturation: Option<f32>,
    preview: Option<PathBuf>,
}

impl Options {
    pub fn parse(
        rotate: Option<&str>,
        floor_chroma: Option<&str>,
        max_saturation: Option<&str>,
        preview: Option<&str>,
    ) -> Result<Self> {
        let number = |text: &str| -> Result<f32> {
            let value: f32 = text
                .trim()
                .parse()
                .with_context(|| format!("`{text}` is not a number"))?;
            ensure!(value.is_finite(), "`{text}` is not a finite number");
            Ok(value)
        };
        let floor_chroma = floor_chroma
            .map(|text| -> Result<[f32; 3]> {
                let parts: Vec<f32> = text.split(',').map(number).collect::<Result<_>>()?;
                let Ok(chroma) = <[f32; 3]>::try_from(parts) else {
                    bail!("--floor-chroma needs three numbers such as 1.2,1.0,0.7");
                };
                ensure!(
                    chroma.iter().all(|&c| c >= 0.0) && luminance(chroma) > 0.0,
                    "--floor-chroma needs a colour that is not black"
                );
                Ok(chroma)
            })
            .transpose()?;
        let max_saturation = max_saturation.map(number).transpose()?;
        ensure!(
            max_saturation.is_none_or(|limit| (0.0..=1.0).contains(&limit)),
            "--max-saturation goes from 0 to 1"
        );
        Ok(Self {
            rotate: rotate.map(number).transpose()?.unwrap_or(0.0),
            floor_chroma,
            max_saturation,
            preview: preview.map(PathBuf::from),
        })
    }
}

pub fn run(source: &Path, options: &Options) -> Result<()> {
    let mut panorama = Panorama::open(source)?;
    if let Some(limit) = options.max_saturation {
        panorama.limit_saturation(limit);
    }
    if let Some(chroma) = options.floor_chroma {
        panorama.tint_floor(chroma);
    }
    let clamped = panorama.normalize();
    println!(
        "{}x{} panorama, {clamped} texels clamped",
        panorama.width, panorama.height
    );

    let turn = options.rotate / 360.0;
    let base = Cube::from_fn(FACE_SIZE, |direction| panorama.sample(direction, turn));
    let sh = irradiance_sh(&base);
    let levels = prefilter(&base, MIP_COUNT, SAMPLES);
    let bytes = encode(&sh, &levels);
    let output = workspace_root().join("assets/env/environment.bin");
    fsutil::write(&output, &bytes)?;
    println!("{} KiB written to {}", bytes.len() / 1024, output.display());

    if let Some(path) = &options.preview {
        write_preview(path, &sh, &levels)?;
    }
    Ok(())
}

/// Equirectangular image whose centre is `-z` and whose top is `+y`.
struct Panorama {
    width: usize,
    height: usize,
    texels: Vec<Vec3>,
}

impl Panorama {
    fn open(path: &Path) -> Result<Self> {
        let image = image::ImageReader::open(path)
            .with_context(|| format!("cannot open {}", path.display()))?
            .with_guessed_format()?
            .decode()
            .with_context(|| format!("cannot decode {}", path.display()))?
            .into_rgb32f();
        let (width, height) = (image.width() as usize, image.height() as usize);
        ensure!(
            width == 2 * height && height >= 2,
            "{} is {width}x{height}, but a panorama must be twice as wide as high",
            path.display()
        );
        let texels = image
            .pixels()
            .map(|pixel| {
                let texel = Vec3::from_array(pixel.0);
                if texel.is_finite() {
                    texel.max(Vec3::ZERO)
                } else {
                    Vec3::ZERO
                }
            })
            .collect();
        Ok(Self {
            width,
            height,
            texels,
        })
    }

    /// Solid angle of the texels in a row.
    fn row_weight(&self, row: usize) -> f32 {
        let step = PI / self.height as f32;
        let (top, bottom) = (row as f32 * step, (row + 1) as f32 * step);
        (top.cos() - bottom.cos()) * TAU / self.width as f32
    }

    /// Average over the sphere if no texel were brighter than `limit`.
    fn average_luminance(&self, limit: f32) -> f32 {
        let sum: f64 = self
            .texels
            .chunks(self.width)
            .enumerate()
            .map(|(y, row)| {
                let sum: f32 = row.iter().map(|t| luminance(t.to_array()).min(limit)).sum();
                f64::from(sum * self.row_weight(y))
            })
            .sum();
        (sum / f64::from(4.0 * PI)) as f32
    }

    /// Clamps very bright texels, keeping their hue, and scales the average
    /// luminance to 1. Returns the number of clamped texels.
    fn normalize(&mut self) -> usize {
        // Fireflies raise the average themselves, so lower the limit until the
        // clamped image agrees with it.
        let mut limit = f32::INFINITY;
        for _ in 0..8 {
            limit = MAX_LUMINANCE * self.average_luminance(limit);
        }
        let mut clamped = 0;
        for texel in &mut self.texels {
            let luminance = luminance(texel.to_array());
            if luminance > limit {
                *texel *= limit / luminance;
                clamped += 1;
            }
        }
        let average = self.average_luminance(f32::INFINITY);
        if average > 0.0 {
            for texel in &mut self.texels {
                *texel /= average;
            }
        }
        clamped
    }

    /// Replaces the hue of the lower hemisphere, keeping its luminance, so that
    /// a coloured floor in the photograph does not tint the scene from below.
    fn tint_floor(&mut self, chroma: [f32; 3]) {
        let chroma = Vec3::from_array(chroma) / luminance(chroma);
        for y in 0..self.height {
            let up = ((y as f32 + 0.5) / self.height as f32 * PI).cos();
            let amount = 0.9 * smoothstep(0.02, -0.12, up);
            for texel in &mut self.texels[y * self.width..(y + 1) * self.width] {
                let tinted = chroma * luminance(texel.to_array());
                *texel = Vec3::from_array(mix3(texel.to_array(), tinted.to_array(), amount));
            }
        }
    }

    /// Washes out vivid objects that would show up as coloured blotches in
    /// blurry reflections, keeping their luminance.
    fn limit_saturation(&mut self, limit: f32) {
        for texel in &mut self.texels {
            let (low, high) = (texel.min_element(), texel.max_element());
            if high - low > limit * high {
                // Solves (high' - low') = limit * high' after mixing with grey.
                let grey = luminance(texel.to_array());
                let keep = limit * grey / (high - low - limit * (high - grey));
                *texel = Vec3::splat(grey).lerp(*texel, keep);
            }
        }
    }

    /// Bilinear lookup after turning the image to the right by `turn` of a
    /// revolution.
    fn sample(&self, direction: Vec3, turn: f32) -> Vec3 {
        let s = 0.5 + direction.x.atan2(-direction.z) / TAU - turn;
        let t = direction.y.clamp(-1.0, 1.0).acos() / PI;
        let x = s.rem_euclid(1.0) * self.width as f32 - 0.5;
        let y = t * self.height as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let texel = |dx: isize, dy: isize| {
            let x = (x0 as isize + dx).rem_euclid(self.width as isize) as usize;
            let y = (y0 as isize + dy).clamp(0, self.height as isize - 1) as usize;
            self.texels[y * self.width + x]
        };
        texel(0, 0)
            .lerp(texel(1, 0), fx)
            .lerp(texel(0, 1).lerp(texel(1, 1), fx), fy)
    }
}

/// Unnormalised direction of a point on a cube face, `u` right and `v` down.
fn face_direction(face: usize, u: f32, v: f32) -> Vec3 {
    match face {
        0 => vec3(1.0, -v, -u),
        1 => vec3(-1.0, -v, u),
        2 => vec3(u, 1.0, v),
        3 => vec3(u, -1.0, -v),
        4 => vec3(u, -v, 1.0),
        _ => vec3(-u, -v, -1.0),
    }
}

/// Inverse of [`face_direction`].
fn face_coordinates(direction: Vec3) -> (usize, f32, f32) {
    let Vec3 { x, y, z } = direction;
    let size = direction.abs();
    if size.x >= size.y && size.x >= size.z {
        let scale = 1.0 / size.x;
        if x > 0.0 {
            (0, -z * scale, -y * scale)
        } else {
            (1, z * scale, -y * scale)
        }
    } else if size.y >= size.z {
        let scale = 1.0 / size.y;
        if y > 0.0 {
            (2, x * scale, z * scale)
        } else {
            (3, x * scale, -z * scale)
        }
    } else {
        let scale = 1.0 / size.z;
        if z > 0.0 {
            (4, x * scale, -y * scale)
        } else {
            (5, -x * scale, -y * scale)
        }
    }
}

/// One mip level of a cubemap.
#[derive(Clone)]
struct Cube {
    size: usize,
    /// Faces in the order of [`face_direction`], rows from top to bottom.
    texels: Vec<Vec3>,
}

impl Cube {
    /// Evaluates a function of the direction with 4x4 samples per texel.
    fn from_fn(size: usize, f: impl Fn(Vec3) -> Vec3 + Sync) -> Self {
        const GRID: usize = 4;
        let texels = (0..6 * size * size)
            .into_par_iter()
            .map(|i| {
                let (face, x, y) = (i / (size * size), i % size, i / size % size);
                let mut sum = Vec3::ZERO;
                for sample in 0..GRID * GRID {
                    let dx = ((sample % GRID) as f32 + 0.5) / GRID as f32;
                    let dy = ((sample / GRID) as f32 + 0.5) / GRID as f32;
                    let u = 2.0 * (x as f32 + dx) / size as f32 - 1.0;
                    let v = 2.0 * (y as f32 + dy) / size as f32 - 1.0;
                    sum += f(face_direction(face, u, v).normalize());
                }
                sum / (GRID * GRID) as f32
            })
            .collect();
        Self { size, texels }
    }

    fn direction(&self, index: usize) -> Vec3 {
        let size = self.size;
        let (face, x, y) = (index / (size * size), index % size, index / size % size);
        let coordinate = |i: usize| 2.0 * (i as f32 + 0.5) / size as f32 - 1.0;
        face_direction(face, coordinate(x), coordinate(y)).normalize()
    }

    fn halved(&self) -> Self {
        let size = self.size / 2;
        let texels = (0..6 * size * size)
            .map(|i| {
                let (face, x, y) = (i / (size * size), i % size, i / size % size);
                let corner = (face * self.size + 2 * y) * self.size + 2 * x;
                let below = corner + self.size;
                0.25 * (self.texels[corner]
                    + self.texels[corner + 1]
                    + self.texels[below]
                    + self.texels[below + 1])
            })
            .collect();
        Self { size, texels }
    }

    /// Bilinear lookup that continues on the neighbouring faces.
    fn sample(&self, direction: Vec3) -> Vec3 {
        let (face, u, v) = face_coordinates(direction);
        let size = self.size as isize;
        let x = (u * 0.5 + 0.5) * size as f32 - 0.5;
        let y = (v * 0.5 + 0.5) * size as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let texel = |dx: isize, dy: isize| {
            let (x, y) = (x0 as isize + dx, y0 as isize + dy);
            let (face, x, y) = if (0..size).contains(&x) && (0..size).contains(&y) {
                (face, x, y)
            } else {
                let coordinate = |i: isize| 2.0 * (i as f32 + 0.5) / size as f32 - 1.0;
                let outside = face_direction(face, coordinate(x), coordinate(y));
                let (face, u, v) = face_coordinates(outside);
                let index = |c: f32| (((c * 0.5 + 0.5) * size as f32) as isize).clamp(0, size - 1);
                (face, index(u), index(v))
            };
            self.texels[((face as isize * size + y) * size + x) as usize]
        };
        texel(0, 0)
            .lerp(texel(1, 0), fx)
            .lerp(texel(0, 1).lerp(texel(1, 1), fx), fy)
    }
}

/// Convolves the environment with the GGX distribution for growing roughness.
fn prefilter(base: &Cube, mip_count: usize, samples: u32) -> Vec<Cube> {
    let mut sources = vec![base.clone()];
    while let Some(last) = sources.last()
        && last.size > 1
    {
        let next = last.halved();
        sources.push(next);
    }
    let texel_angle = 4.0 * PI / (6 * base.size * base.size) as f32;

    let mut levels = vec![base.clone()];
    for mip in 1..mip_count {
        let roughness = mip as f32 / (mip_count - 1) as f32;
        let lobe = ggx_lobe(roughness * roughness, samples, texel_angle);
        let weight: f32 = lobe.iter().map(|sample| sample.direction.z).sum();
        let mut level = Cube {
            size: base.size >> mip,
            texels: Vec::new(),
        };
        level.texels = (0..6 * level.size * level.size)
            .into_par_iter()
            .map(|i| {
                let normal = level.direction(i);
                let (tangent, bitangent) = normal.any_orthonormal_pair();
                let mut sum = Vec3::ZERO;
                for sample in &lobe {
                    let local = sample.direction;
                    let direction = tangent * local.x + bitangent * local.y + normal * local.z;
                    let lod = sample.lod.clamp(0.0, (sources.len() - 1) as f32);
                    let (fine, blend) = (lod as usize, lod.fract());
                    let mut radiance = sources[fine].sample(direction);
                    if blend > 0.0 {
                        radiance = radiance.lerp(sources[fine + 1].sample(direction), blend);
                    }
                    sum += radiance * local.z;
                }
                sum / weight
            })
            .collect();
        levels.push(level);
    }
    levels
}

struct LobeSample {
    /// Light direction in a frame where `z` is the normal, view and mirror
    /// direction.
    direction: Vec3,
    /// Level of the source with texels as large as the sample's share.
    lod: f32,
}

/// Importance samples of the GGX distribution for `N = V = R`.
fn ggx_lobe(alpha: f32, samples: u32, texel_angle: f32) -> Vec<LobeSample> {
    let alpha2 = alpha * alpha;
    (0..samples)
        .filter_map(|i| {
            let xi1 = (i as f32 + 0.5) / samples as f32;
            let xi2 = i.reverse_bits() as f32 / 4_294_967_296.0;
            let cos2 = (1.0 - xi1) / (1.0 + (alpha2 - 1.0) * xi1);
            let (cos, sin) = (cos2.sqrt(), (1.0 - cos2).max(0.0).sqrt());
            let (sin_phi, cos_phi) = (TAU * xi2).sin_cos();
            let half = vec3(sin * cos_phi, sin * sin_phi, cos);
            let direction = 2.0 * cos * half - Vec3::Z;
            if direction.z <= 0.0 {
                return None;
            }
            let denominator = cos2 * (alpha2 - 1.0) + 1.0;
            let distribution = alpha2 * FRAC_1_PI / (denominator * denominator);
            // Density of the light direction: D * (N.H) / (4 * V.H), with V = N.
            let density = 0.25 * distribution;
            let sample_angle = 1.0 / (samples as f32 * density);
            Some(LobeSample {
                direction,
                lod: 0.5 * (sample_angle / texel_angle).log2(),
            })
        })
        .collect()
}

fn sh_basis(n: Vec3) -> [f32; 9] {
    [
        0.282_095,
        0.488_603 * n.y,
        0.488_603 * n.z,
        0.488_603 * n.x,
        1.092_548 * n.x * n.y,
        1.092_548 * n.y * n.z,
        0.315_392 * (3.0 * n.z * n.z - 1.0),
        1.092_548 * n.x * n.z,
        0.546_274 * (n.x * n.x - n.y * n.y),
    ]
}

/// Projects cosine convolved radiance divided by pi on spherical harmonics.
fn irradiance_sh(cube: &Cube) -> [Vec3; 9] {
    const BANDS: [f32; 9] = [
        1.0,
        2.0 / 3.0,
        2.0 / 3.0,
        2.0 / 3.0,
        0.25,
        0.25,
        0.25,
        0.25,
        0.25,
    ];
    let size = cube.size;
    let mut sum = [glam::DVec3::ZERO; 9];
    let mut total = 0.0f64;
    for (i, &radiance) in cube.texels.iter().enumerate() {
        let coordinate = |i: usize| 2.0 * (i as f32 + 0.5) / size as f32 - 1.0;
        let (u, v) = (coordinate(i % size), coordinate(i / size % size));
        let solid_angle = f64::from((1.0 + u * u + v * v).powf(-1.5));
        total += solid_angle;
        for (sum, basis) in sum.iter_mut().zip(sh_basis(cube.direction(i))) {
            *sum += radiance.as_dvec3() * solid_angle * f64::from(basis);
        }
    }
    let scale = 4.0 * std::f64::consts::PI / total;
    std::array::from_fn(|i| (sum[i] * scale * f64::from(BANDS[i])).as_vec3())
}

fn encode(sh: &[Vec3; 9], levels: &[Cube]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(MAGIC);
    for value in [VERSION, levels[0].size as u32, levels.len() as u32] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in sh.iter().flat_map(|c| c.to_array()) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for texel in levels.iter().flat_map(|level| &level.texels) {
        for value in texel.extend(1.0).to_array() {
            let value = f16::from_f32(value.clamp(0.0, 65504.0));
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes
}

/// Tone-mapped contact sheet: one panorama per level, then the irradiance.
fn write_preview(path: &Path, sh: &[Vec3; 9], levels: &[Cube]) -> Result<()> {
    const WIDTH: u32 = 640;
    const HEIGHT: u32 = WIDTH / 2;
    let tiles = levels.len() as u32 + 1;
    let image = image::RgbImage::from_fn(2 * WIDTH, tiles.div_ceil(2) * HEIGHT, |x, y| {
        let tile = (y / HEIGHT * 2 + x / WIDTH) as usize;
        let angle = ((x % WIDTH) as f32 / WIDTH as f32 - 0.5) * TAU;
        let polar = (y % HEIGHT) as f32 / HEIGHT as f32 * PI;
        let direction = vec3(
            angle.sin() * polar.sin(),
            polar.cos(),
            -angle.cos() * polar.sin(),
        );
        let radiance = match levels.get(tile) {
            Some(level) => level.sample(direction),
            None if tile == levels.len() => sh_basis(direction)
                .iter()
                .zip(sh)
                .map(|(&basis, &coefficient)| coefficient * basis)
                .sum(),
            None => Vec3::ZERO,
        };
        let mapped = radiance.max(Vec3::ZERO) * 0.5;
        let mapped = mapped / (mapped + 1.0);
        image::Rgb(
            mapped
                .to_array()
                .map(|c| (linear_to_srgb(c) * 255.0).round() as u8),
        )
    });
    image
        .save(path)
        .with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate(sh: &[Vec3; 9], normal: Vec3) -> Vec3 {
        sh_basis(normal)
            .iter()
            .zip(sh)
            .map(|(&basis, &coefficient)| coefficient * basis)
            .sum()
    }

    fn directions() -> impl Iterator<Item = Vec3> {
        (0..200).map(|i| {
            let y = 1.0 - (2 * i + 1) as f32 / 200.0;
            let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
            let r = (1.0 - y * y).sqrt();
            vec3(r * cos, y, r * sin)
        })
    }

    #[test]
    fn faces_and_directions_are_inverse() {
        for direction in directions() {
            let (face, u, v) = face_coordinates(direction);
            assert!(u.abs() <= 1.0 && v.abs() <= 1.0);
            let back = face_direction(face, u, v).normalize();
            assert!(back.distance(direction) < 1e-5);
        }
    }

    #[test]
    fn constant_environments_stay_constant() {
        let color = vec3(1.0, 0.5, 0.25);
        let base = Cube::from_fn(16, |_| color);
        let sh = irradiance_sh(&base);
        for normal in directions() {
            assert!(evaluate(&sh, normal).distance(color) < 2e-3);
        }
        for level in prefilter(&base, 4, 64) {
            for texel in level.texels {
                assert!(texel.distance(color) < 1e-3);
            }
        }
    }

    #[test]
    fn irradiance_matches_brute_force() {
        let sky = |d: Vec3| Vec3::splat(0.4 + 0.5 * d.y + 0.3 * d.x * d.z + 0.2 * d.z);
        let base = Cube::from_fn(32, sky);
        let sh = irradiance_sh(&base);
        for normal in directions().step_by(17) {
            let (mut sum, mut weight) = (0.0, 0.0);
            for (i, texel) in base.texels.iter().enumerate() {
                let direction = base.direction(i);
                // Texels near face corners cover a smaller angle.
                let solid_angle = direction.abs().max_element().powi(3);
                let cosine = direction.dot(normal).max(0.0) * solid_angle;
                sum += texel.x * cosine;
                weight += cosine;
            }
            let difference = evaluate(&sh, normal).x - sum / weight;
            assert!(difference.abs() < 5e-3, "{difference}");
        }
    }

    #[test]
    fn prefiltering_matches_brute_force() {
        let sky = |d: Vec3| Vec3::splat(if d.y > 0.8 { 5.0 } else { 0.1 });
        let base = Cube::from_fn(32, sky);
        let levels = prefilter(&base, 4, 1024);
        let mip = 2;
        let alpha2 = (mip as f32 / 3.0).powi(4);
        let level = &levels[mip];
        for i in (0..level.texels.len()).step_by(23) {
            let normal = level.direction(i);
            let (mut sum, mut weight) = (0.0, 0.0);
            for (j, texel) in base.texels.iter().enumerate() {
                let light = base.direction(j);
                let cosine = light.dot(normal);
                if cosine <= 0.0 {
                    continue;
                }
                let half = (light + normal).normalize().dot(normal);
                let denominator = half * half * (alpha2 - 1.0) + 1.0;
                let share = alpha2 / (denominator * denominator)
                    * cosine
                    * light.abs().max_element().powi(3);
                sum += texel.x * share;
                weight += share;
            }
            let expected = sum / weight;
            let difference = level.texels[i].x - expected;
            assert!(
                difference.abs() < 0.12 + 0.05 * expected,
                "{difference} at {expected}"
            );
        }
    }

    #[test]
    fn panorama_lookup_follows_the_convention() {
        // One bright texel right of the centre and above the horizon.
        let mut texels = vec![Vec3::ZERO; 16 * 8];
        texels[2 * 16 + 12] = Vec3::ONE;
        let panorama = Panorama {
            width: 16,
            height: 8,
            texels,
        };
        let angle = (12.5f32 / 16.0 - 0.5) * TAU;
        let polar = 2.5 / 8.0 * PI;
        let direction = vec3(
            angle.sin() * polar.sin(),
            polar.cos(),
            -angle.cos() * polar.sin(),
        );
        assert!(direction.x > 0.0 && direction.y > 0.0);
        assert!(panorama.sample(direction, 0.0).x > 0.99);
        // Half a turn moves it to the opposite side.
        let opposite = vec3(-direction.x, direction.y, -direction.z);
        assert!(panorama.sample(opposite, 0.5).x > 0.99);
    }

    #[test]
    fn normalizing_clamps_fireflies() {
        let mut texels = vec![vec3(1.0, 0.5, 0.2); 64 * 32];
        texels[16 * 64] = vec3(9000.0, 9000.0, 0.0);
        let mut panorama = Panorama {
            width: 64,
            height: 32,
            texels,
        };
        assert_eq!(panorama.normalize(), 1);
        assert!((panorama.average_luminance(f32::INFINITY) - 1.0).abs() < 1e-3);
        let bright = panorama.texels[16 * 64];
        assert_eq!(bright.x, bright.y);
        assert!(luminance(bright.to_array()) < 1.01 * MAX_LUMINANCE);
    }

    #[test]
    fn saturation_is_limited_without_changing_luminance() {
        let vivid = vec3(4.0, 3.0, 0.1);
        let calm = vec3(1.0, 0.9, 0.8);
        let mut panorama = Panorama {
            width: 2,
            height: 1,
            texels: vec![vivid, calm],
        };
        panorama.limit_saturation(0.4);
        let [limited, untouched] = panorama.texels[..] else {
            unreachable!()
        };
        assert_eq!(untouched, calm);
        let saturation = 1.0 - limited.min_element() / limited.max_element();
        assert!((saturation - 0.4).abs() < 1e-3);
        let change = luminance(limited.to_array()) - luminance(vivid.to_array());
        assert!(change.abs() < 1e-3);
    }

    #[test]
    fn file_layout_matches_the_specification() {
        let base = Cube::from_fn(16, |d| d.abs() * 1.0e6);
        let levels = prefilter(&base, 2, 16);
        let sh = [vec3(1.0, 2.0, 3.0); 9];
        let bytes = encode(&sh, &levels);
        assert_eq!(bytes.len(), 124 + 8 * 6 * (16 * 16 + 8 * 8));
        assert_eq!(&bytes[..4], b"PFEV");
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        assert_eq!([word(4), word(8), word(12)], [1, 16, 2]);
        assert_eq!(f32::from_bits(word(20)), 2.0);
        let first = f16::from_le_bytes(bytes[124..126].try_into().unwrap());
        assert_eq!(
            first.to_f32(),
            65504.0,
            "values are clamped to the half range"
        );
        assert_eq!(&bytes[130..132], &f16::ONE.to_le_bytes());
    }

    #[test]
    fn options_are_validated() {
        let options = Options::parse(Some("-90"), Some("1.2, 1,0.7"), Some("0.5"), None).unwrap();
        assert_eq!(options.rotate, -90.0);
        assert_eq!(options.floor_chroma, Some([1.2, 1.0, 0.7]));
        assert!(Options::parse(Some("east"), None, None, None).is_err());
        assert!(Options::parse(None, Some("1,2"), None, None).is_err());
        assert!(Options::parse(None, Some("0,0,0"), None, None).is_err());
        assert!(Options::parse(None, None, Some("2"), None).is_err());
    }
}
