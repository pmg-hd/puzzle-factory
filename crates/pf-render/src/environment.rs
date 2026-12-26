//! Image based lighting data: the `environment.bin` parser and a procedural
//! stand-in. The format is documented in `ENVIRONMENT.md`.

use anyhow::{Result, bail, ensure};
use glam::{Vec2, Vec3, vec3};
use std::f32::consts::PI;

pub const ASSET_PATH: &str = "env/environment.bin";

const MAGIC: &[u8; 4] = b"PFEV";
const VERSION: u32 = 1;
const HEADER_SIZE: usize = 16 + 9 * 12;
/// Average luminance of the irradiance after normalisation. Chosen so that the
/// default sun is about twice as bright as the ambient light.
const TARGET_LUMINANCE: f32 = 0.42;

/// Prefiltered cube map (RGBA half floats) and diffuse irradiance.
#[derive(Clone, Debug)]
pub struct EnvironmentMap {
    pub face_size: u32,
    pub mip_count: u32,
    /// Nine spherical harmonics coefficients, already scaled.
    pub irradiance: [Vec3; 9],
    /// Factor that brings the cube map to the same scale as `irradiance`.
    pub scale: f32,
    /// All mips, largest first, six faces each.
    pub texels: Vec<u8>,
}

impl EnvironmentMap {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() >= HEADER_SIZE && &bytes[..4] == MAGIC,
            "not an environment map"
        );
        let word = |at: usize| [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        let version = u32::from_le_bytes(word(4));
        ensure!(
            version == VERSION,
            "unsupported environment map version {version}"
        );
        let face_size = u32::from_le_bytes(word(8));
        let mip_count = u32::from_le_bytes(word(12));
        ensure!(
            face_size.is_power_of_two() && (16..=512).contains(&face_size),
            "bad face size {face_size}"
        );
        ensure!(
            (2..=face_size.ilog2() + 1).contains(&mip_count),
            "bad mip count {mip_count}"
        );
        let expected = HEADER_SIZE + texel_bytes(face_size, mip_count);
        ensure!(
            bytes.len() == expected,
            "environment map has {} bytes instead of {expected}",
            bytes.len()
        );

        let mut irradiance = [Vec3::ZERO; 9];
        for (i, c) in irradiance.iter_mut().enumerate() {
            let float = |k: usize| f32::from_le_bytes(word(16 + i * 12 + k * 4));
            *c = vec3(float(0), float(1), float(2));
        }
        Self::normalised(
            face_size,
            mip_count,
            irradiance,
            bytes[HEADER_SIZE..].to_vec(),
        )
    }

    fn normalised(
        face_size: u32,
        mip_count: u32,
        mut irradiance: [Vec3; 9],
        texels: Vec<u8>,
    ) -> Result<Self> {
        // Only the constant term survives averaging over the sphere.
        let average = (irradiance[0] * 0.282_095).dot(vec3(0.2126, 0.7152, 0.0722));
        if !(irradiance.iter().all(|c| c.is_finite()) && average > 1e-6) {
            bail!("environment map has no usable irradiance");
        }
        let scale = TARGET_LUMINANCE / average;
        for c in &mut irradiance {
            *c *= scale;
        }
        Ok(Self {
            face_size,
            mip_count,
            irradiance,
            scale,
            texels,
        })
    }

    /// A softly lit workshop: a big window and two ceiling lamps behind the
    /// viewer, warm walls and a wooden floor.
    pub fn procedural() -> Self {
        const SIZE: u32 = 64;
        const MIPS: u32 = 5;
        let mut texels = Vec::with_capacity(texel_bytes(SIZE, MIPS));
        for mip in 0..MIPS {
            let size = SIZE >> mip;
            let alpha = (mip as f32 / (MIPS - 1) as f32).powi(2);
            // Pixels cover more of the sphere on the way down, so fewer of
            // them can afford more samples.
            let samples = if mip == 0 { 1 } else { 24 << mip };
            for face in 0..6 {
                for y in 0..size {
                    for x in 0..size {
                        let n = face_direction(face, x, y, size);
                        let color = if mip == 0 {
                            workshop_radiance(n)
                        } else {
                            prefilter(n, alpha, samples)
                        };
                        for c in [color.x, color.y, color.z, 1.0] {
                            texels.extend_from_slice(&half_bits(c).to_le_bytes());
                        }
                    }
                }
            }
        }
        let irradiance = project_irradiance(workshop_radiance);
        Self::normalised(SIZE, MIPS, irradiance, texels).expect("the built-in environment is valid")
    }
}

/// Size of all mips and faces in bytes.
pub fn texel_bytes(face_size: u32, mip_count: u32) -> usize {
    (0..mip_count).map(|m| mip_bytes(face_size, m) * 6).sum()
}

/// Size of one face of a mip in bytes.
pub fn mip_bytes(face_size: u32, mip: u32) -> usize {
    let side = (face_size >> mip) as usize;
    side * side * 8
}

fn face_direction(face: u32, x: u32, y: u32, size: u32) -> Vec3 {
    let u = 2.0 * (x as f32 + 0.5) / size as f32 - 1.0;
    let v = 2.0 * (y as f32 + 0.5) / size as f32 - 1.0;
    match face {
        0 => vec3(1.0, -v, -u),
        1 => vec3(-1.0, -v, u),
        2 => vec3(u, 1.0, v),
        3 => vec3(u, -1.0, -v),
        4 => vec3(u, -v, 1.0),
        _ => vec3(-u, -v, -1.0),
    }
    .normalize()
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn workshop_radiance(d: Vec3) -> Vec3 {
    // Rounded rectangle of light on the unit sphere, seen from the centre.
    let panel = |toward: Vec3, half: Vec2, softness: f32| -> f32 {
        let toward = toward.normalize();
        let side = Vec3::Y.cross(toward).normalize();
        let up = toward.cross(side);
        let depth = d.dot(toward);
        if depth <= 0.05 {
            return 0.0;
        }
        let p = Vec2::new(d.dot(side), d.dot(up)) / depth;
        let q = p.abs() - half;
        1.0 - smoothstep(-softness, softness, q.max_element())
    };
    let wall = vec3(0.30, 0.25, 0.20).lerp(vec3(0.42, 0.38, 0.33), smoothstep(-0.2, 0.9, d.y));
    let floor = vec3(0.17, 0.105, 0.065);
    let mut color = floor.lerp(wall, smoothstep(-0.35, -0.2, d.y));
    color = color.lerp(vec3(0.36, 0.34, 0.31), smoothstep(0.72, 0.8, d.y));
    let window = vec3(-0.75, 0.55, 0.75);
    // Four panes separated by the window frame.
    let side = Vec3::Y.cross(window).normalize();
    let bars = (d.dot(side) / d.dot(window.normalize()).max(0.05)).abs();
    color += vec3(0.85, 0.95, 1.1)
        * 7.0
        * panel(window, Vec2::new(0.42, 0.55), 0.03)
        * smoothstep(0.015, 0.03, bars);
    color += vec3(1.0, 0.82, 0.6) * 9.0 * panel(vec3(0.7, 0.9, 0.5), Vec2::new(0.10, 0.34), 0.04);
    color += vec3(1.0, 0.82, 0.6) * 5.0 * panel(vec3(0.1, 1.0, -0.6), Vec2::new(0.3, 0.09), 0.04);
    color
}

fn hammersley(i: u32, count: u32) -> Vec2 {
    Vec2::new(
        (i as f32 + 0.5) / count as f32,
        i.reverse_bits() as f32 / 4_294_967_296.0,
    )
}

fn prefilter(n: Vec3, alpha: f32, samples: u32) -> Vec3 {
    let tangent = if n.y.abs() < 0.99 {
        Vec3::Y.cross(n)
    } else {
        Vec3::X.cross(n)
    }
    .normalize();
    let bitangent = n.cross(tangent);
    let mut sum = Vec3::ZERO;
    let mut weight = 0.0;
    for i in 0..samples {
        let xi = hammersley(i, samples);
        let cos = ((1.0 - xi.x) / (1.0 + (alpha * alpha - 1.0) * xi.x)).sqrt();
        let sin = (1.0 - cos * cos).max(0.0).sqrt();
        let (s, c) = (2.0 * PI * xi.y).sin_cos();
        let h = tangent * (sin * c) + bitangent * (sin * s) + n * cos;
        let l = h * (2.0 * n.dot(h)) - n;
        let n_dot_l = n.dot(l);
        if n_dot_l > 0.0 {
            sum += workshop_radiance(l) * n_dot_l;
            weight += n_dot_l;
        }
    }
    sum / weight.max(1e-4)
}

/// Real spherical harmonics basis in the order used by the file format.
fn harmonics(d: Vec3) -> [f32; 9] {
    [
        0.282_095,
        0.488_603 * d.y,
        0.488_603 * d.z,
        0.488_603 * d.x,
        1.092_548 * d.x * d.y,
        1.092_548 * d.y * d.z,
        0.315_392 * (3.0 * d.z * d.z - 1.0),
        1.092_548 * d.x * d.z,
        0.546_274 * (d.x * d.x - d.y * d.y),
    ]
}

/// Cosine-convolved radiance divided by pi.
fn project_irradiance(radiance: impl Fn(Vec3) -> Vec3) -> [Vec3; 9] {
    const SAMPLES: u32 = 4096;
    let mut sum = [Vec3::ZERO; 9];
    for i in 0..SAMPLES {
        let xi = hammersley(i, SAMPLES);
        let z = 1.0 - 2.0 * xi.x;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let (s, c) = (2.0 * PI * xi.y).sin_cos();
        let d = vec3(r * c, r * s, z);
        let value = radiance(d);
        for (total, y) in sum.iter_mut().zip(harmonics(d)) {
            *total += value * y;
        }
    }
    let measure = 4.0 * PI / SAMPLES as f32;
    std::array::from_fn(|i| {
        let band = match i {
            0 => 1.0,
            1..=3 => 2.0 / 3.0,
            _ => 0.25,
        };
        sum[i] * (measure * band)
    })
}

/// Half float with flush to zero for tiny values and saturation.
fn half_bits(value: f32) -> u16 {
    let bits = value.clamp(-65504.0, 65504.0).to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let magnitude = bits & 0x7fff_ffff;
    if magnitude < 0x3880_0000 {
        return sign;
    }
    // Rebias the exponent from 127 to 15 and round the mantissa to nearest.
    sign | (((magnitude - 0x3800_0000 + 0x0fff) >> 13) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate(c: &[Vec3; 9], n: Vec3) -> Vec3 {
        harmonics(n).iter().zip(c).map(|(y, c)| *c * *y).sum()
    }

    fn half_to_f32(h: u16) -> f32 {
        let exponent = (h >> 10) & 31;
        let mantissa = (h & 1023) as f32 / 1024.0;
        if exponent == 0 {
            0.0
        } else {
            (1.0 + mantissa) * 2f32.powi(exponent as i32 - 15)
        }
    }

    fn file(face_size: u32, mip_count: u32) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        for word in [VERSION, face_size, mip_count] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        for i in 0..27 {
            let value: f32 = if i < 3 { 1.0 / 0.282_095 } else { 0.0 };
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.resize(HEADER_SIZE + texel_bytes(face_size, mip_count), 0);
        bytes
    }

    #[test]
    fn recommended_size_matches_the_documentation() {
        assert_eq!(HEADER_SIZE, 124);
        assert_eq!(HEADER_SIZE + texel_bytes(256, 7), 4_194_172);
    }

    #[test]
    fn parses_and_normalises() {
        let map = EnvironmentMap::parse(&file(32, 4)).unwrap();
        assert_eq!((map.face_size, map.mip_count), (32, 4));
        let e = evaluate(&map.irradiance, Vec3::Y);
        assert!((e - Vec3::splat(TARGET_LUMINANCE)).abs().max_element() < 1e-3);
        assert!((map.scale - TARGET_LUMINANCE).abs() < 1e-3);
    }

    #[test]
    fn rejects_damaged_files() {
        assert!(EnvironmentMap::parse(b"").is_err());
        assert!(EnvironmentMap::parse(&file(32, 4)[1..]).is_err());
        let mut truncated = file(32, 4);
        truncated.pop();
        assert!(EnvironmentMap::parse(&truncated).is_err());
        let mut huge = file(16, 2);
        huge[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(EnvironmentMap::parse(&huge).is_err());
        let mut dark = file(16, 2);
        dark[16..28].fill(0);
        assert!(EnvironmentMap::parse(&dark).is_err());
    }

    #[test]
    fn constant_environment_has_constant_irradiance() {
        let c = project_irradiance(|_| Vec3::ONE);
        for n in [Vec3::X, Vec3::NEG_Y, Vec3::new(0.6, 0.0, 0.8)] {
            assert!((evaluate(&c, n) - Vec3::ONE).abs().max_element() < 0.01);
        }
    }

    #[test]
    fn procedural_environment_is_brighter_above_and_in_front() {
        let map = EnvironmentMap::procedural();
        assert_eq!(map.texels.len(), texel_bytes(map.face_size, map.mip_count));
        let e = |n: Vec3| evaluate(&map.irradiance, n).element_sum();
        assert!(e(Vec3::Y) > e(Vec3::NEG_Y) && e(Vec3::Z) > e(Vec3::NEG_Z));
    }

    #[test]
    fn half_floats_round_trip() {
        for v in [0.0f32, 1.0, 0.5, 3.75, 1000.0, 65504.0, 0.1] {
            let back = half_to_f32(half_bits(v));
            assert!((back - v).abs() <= v * 0.001, "{v} -> {back}");
        }
        assert_eq!(half_to_f32(half_bits(1e9)), 65504.0);
    }

    #[test]
    fn face_directions_match_the_documented_table() {
        let centre = |face| face_direction(face, 8, 8, 17);
        let axes = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ];
        for (face, axis) in axes.into_iter().enumerate() {
            assert!((centre(face as u32) - axis).length() < 1e-5);
        }
        assert!(face_direction(4, 0, 0, 17).cmplt(vec3(0.0, 2.0, 2.0)).all());
        assert!(face_direction(4, 0, 0, 17).y > 0.0);
    }
}
