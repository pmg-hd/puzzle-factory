//! Procedural stand-ins for texture files that are missing, so that tools and
//! tests render something recognisable without any assets.

use glam::{Vec2, Vec3, vec3};
use pf_scene::TextureId;
use pf_scene::texture_file::encode_srgb;
use std::f32::consts::TAU;

/// Side of the generated image before it is scaled up.
const DETAIL: u32 = 256;

/// Properties of one point of a generated material.
struct Texel {
    color: Vec3,
    height: f32,
    roughness: f32,
}

/// Returns RGBA8 albedo (sRGB) and surface maps of `size` squared pixels.
pub fn texture(id: TextureId, size: u32) -> (Vec<u8>, Vec<u8>) {
    let side = size.min(DETAIL);
    let texels: Vec<Texel> = (0..side * side)
        .map(|i| {
            let uv = Vec2::new((i % side) as f32 + 0.5, (i / side) as f32 + 0.5) / side as f32;
            sample(id, uv)
        })
        .collect();
    let at = |x: u32, y: u32| &texels[((y % side) * side + x % side) as usize];
    let mut albedo = image::RgbaImage::new(side, side);
    let mut surface = image::RgbaImage::new(side, side);
    for y in 0..side {
        for x in 0..side {
            let t = at(x, y);
            let c = t.color;
            albedo.put_pixel(
                x,
                y,
                image::Rgba([encode_srgb(c.x), encode_srgb(c.y), encode_srgb(c.z), 255]),
            );
            let dx = at(x + 1, y).height - at(x + side - 1, y).height;
            let dy = at(x, y + 1).height - at(x, y + side - 1).height;
            // Heights are relative to the tile size; green points up in the image.
            let slope = side as f32 * 0.5;
            let n = vec3(-dx * slope, dy * slope, 1.0).normalize();
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let occlusion = 1.0 - ((n.x.abs() + n.y.abs()) * 0.35).min(0.5);
            let pixel = [
                byte(n.x * 0.5 + 0.5),
                byte(n.y * 0.5 + 0.5),
                byte(t.roughness),
                byte(occlusion),
            ];
            surface.put_pixel(x, y, image::Rgba(pixel));
        }
    }
    let enlarge = |image: image::RgbaImage| {
        if side == size {
            image.into_raw()
        } else {
            image::imageops::resize(&image, size, size, image::imageops::FilterType::Triangle)
                .into_raw()
        }
    };
    (enlarge(albedo), enlarge(surface))
}

fn sample(id: TextureId, uv: Vec2) -> Texel {
    let fine = fbm(uv, 32, 7);
    let coarse = fbm(uv, 4, 3);
    match id {
        TextureId::Smooth => Texel {
            color: Vec3::splat(0.92),
            height: 0.0,
            roughness: 0.42 + 0.06 * coarse,
        },
        TextureId::WoodLight => wood(uv, vec3(0.62, 0.40, 0.20), vec3(0.42, 0.24, 0.10), 0.5),
        TextureId::WoodDark => wood(uv, vec3(0.20, 0.10, 0.05), vec3(0.09, 0.04, 0.02), 0.45),
        TextureId::WoodPlanks => {
            let row = uv.y * 4.0;
            let board = row.floor();
            let gap = edge(row.fract(), 0.03);
            let shifted = Vec2::new((uv.x + hash(board as i32, 5)).fract(), uv.y);
            let mut t = wood(
                shifted,
                vec3(0.36, 0.22, 0.12),
                vec3(0.22, 0.12, 0.06),
                0.65,
            );
            t.color *= (0.8 + 0.4 * hash(board as i32, 9)) * (0.25 + 0.75 * gap);
            t.height += gap * 0.006;
            t
        }
        TextureId::BrickRed => brick(uv, vec3(0.42, 0.13, 0.08), vec3(0.45, 0.42, 0.38)),
        TextureId::BrickPainted => brick(uv, vec3(0.70, 0.68, 0.63), vec3(0.62, 0.60, 0.56)),
        TextureId::Concrete => Texel {
            color: Vec3::splat(0.32 + 0.14 * coarse + 0.08 * fine),
            height: fine * 0.002 + coarse * 0.002,
            roughness: 0.8,
        },
        TextureId::Plaster => Texel {
            color: Vec3::splat(0.80 + 0.06 * coarse),
            height: fine * 0.0025 + coarse * 0.003,
            roughness: 0.85,
        },
        TextureId::MetalBrushed => {
            let streak = fbm(Vec2::new(uv.x, uv.y * 24.0), 4, 11);
            Texel {
                color: Vec3::splat(0.80 + 0.08 * streak),
                height: streak * 0.0004,
                roughness: 0.26 + 0.14 * streak,
            }
        }
        TextureId::MetalPlate => {
            // Alternating raised lozenges.
            let p = uv * 8.0;
            let odd = (p.x.floor() as i32 + p.y.floor() as i32) & 1 == 0;
            let q = p.fract() - 0.5;
            let r = if odd {
                Vec2::new(q.x + q.y, q.x - q.y)
            } else {
                Vec2::new(q.x - q.y, q.x + q.y)
            };
            let bump = 1.0 - smooth((r * Vec2::new(1.1, 3.6)).length(), 0.35, 0.55);
            Texel {
                color: Vec3::splat(0.50 + 0.10 * coarse),
                height: bump * 0.006,
                roughness: 0.42 - 0.12 * bump,
            }
        }
        TextureId::MetalWorn => {
            let rust = smooth(coarse * 0.7 + fine * 0.3, 0.48, 0.62);
            Texel {
                color: vec3(0.52, 0.50, 0.47).lerp(vec3(0.30, 0.13, 0.05), rust),
                height: fine * 0.002 * (0.3 + rust),
                roughness: 0.38 + 0.45 * rust,
            }
        }
        TextureId::Leather => {
            let cells = cellular(uv, 40);
            Texel {
                color: Vec3::splat(0.72 + 0.18 * cells),
                height: cells * 0.004,
                roughness: 0.62,
            }
        }
        TextureId::Felt => Texel {
            color: Vec3::splat(0.70 + 0.2 * fbm(uv, 64, 13)),
            height: fbm(uv, 64, 13) * 0.004,
            roughness: 0.98,
        },
        TextureId::Rubber => {
            let rib = (uv.x * TAU * 16.0).sin() * 0.5 + 0.5;
            Texel {
                color: Vec3::splat(0.70 + 0.1 * fine),
                height: rib * 0.004,
                roughness: 0.80,
            }
        }
        TextureId::Rope => {
            let twist = ((uv.x * 6.0 + uv.y * 3.0) * TAU).sin().abs();
            let fibre = fbm(Vec2::new((uv.x + uv.y).fract(), uv.y), 32, 17);
            Texel {
                color: Vec3::splat(0.45 + 0.4 * twist + 0.1 * fibre),
                height: twist * 0.02,
                roughness: 0.92,
            }
        }
        TextureId::Enamel => {
            let chip = smooth(fbm(uv, 12, 23), 0.76, 0.80);
            Texel {
                color: Vec3::splat(0.90).lerp(vec3(0.30, 0.26, 0.23), chip),
                height: coarse * 0.0015 - chip * 0.002,
                roughness: 0.28 + 0.4 * chip,
            }
        }
        TextureId::Wicker => {
            let p = uv * 10.0;
            let over = (p.x.floor() as i32 + p.y.floor() as i32) & 1 == 0;
            let q = p.fract() - 0.5;
            let (across, along) = if over { (q.y, q.x) } else { (q.x, q.y) };
            let strand = (1.0 - (across * 2.0).powi(2)).max(0.0).sqrt()
                * (0.6 + 0.4 * (along * TAU * 0.5).cos());
            Texel {
                color: vec3(0.55, 0.36, 0.17) * (0.35 + 0.65 * strand) * (0.85 + 0.3 * fine),
                height: strand * 0.02,
                roughness: 0.7,
            }
        }
        // Without the atlas nobody knows what is where in it.
        TextureId::Props | TextureId::Props2 | TextureId::Props3 => Texel {
            color: vec3(0.30, 0.25, 0.20),
            height: 0.0,
            roughness: 0.7,
        },
    }
}

fn wood(uv: Vec2, light: Vec3, dark: Vec3, roughness: f32) -> Texel {
    // Slow bending of the growth rings, stretched along u.
    let bend = fbm(uv, 2, 31) * 0.35;
    let rings = ((uv.y + bend) * TAU * 7.0).sin() * 0.5 + 0.5;
    let grain = fbm(Vec2::new(uv.x, uv.y * 20.0), 4, 37);
    let shade = (rings * 0.55 + grain * 0.6).clamp(0.0, 1.0);
    Texel {
        color: light.lerp(dark, shade),
        height: -grain * 0.0012,
        roughness: roughness + 0.12 * grain,
    }
}

fn brick(uv: Vec2, clay: Vec3, mortar: Vec3) -> Texel {
    const ROWS: i32 = 8;
    const COLUMNS: i32 = 4;
    let y = uv.y * ROWS as f32;
    let row = y.floor();
    let x = uv.x * COLUMNS as f32 + if row as i32 & 1 == 0 { 0.0 } else { 0.5 };
    let column = (x.floor() as i32).rem_euclid(COLUMNS);
    let mask = edge(x.fract(), 0.03).min(edge(y.fract(), 0.06));
    let rough = fbm(uv, 24, 41);
    let shade = 0.75 + 0.5 * hash(row as i32 * 17 + column, 43);
    Texel {
        color: mortar.lerp(clay * shade * (0.8 + 0.4 * rough), mask),
        height: mask * 0.012 + rough * 0.003,
        roughness: 0.9,
    }
}

/// 0 at the borders of a unit cell, 1 inside.
fn edge(t: f32, width: f32) -> f32 {
    smooth(t.min(1.0 - t), width * 0.5, width * 1.6)
}

fn smooth(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(i: i32, seed: i32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x9E37_79B9) ^ (seed as u32).wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 15)).wrapping_mul(0xC2B2_AE35);
    h = (h ^ (h >> 13)).wrapping_mul(0x27D4_EB2F);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

/// Value noise that repeats after `period` cells.
fn noise(p: Vec2, period: i32, seed: i32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let f = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let cell = |x: i32, y: i32| {
        hash(
            (i.x as i32 + x).rem_euclid(period) + (i.y as i32 + y).rem_euclid(period) * 7919,
            seed,
        )
    };
    let top = cell(0, 0) + (cell(1, 0) - cell(0, 0)) * f.x;
    let bottom = cell(0, 1) + (cell(1, 1) - cell(0, 1)) * f.x;
    top + (bottom - top) * f.y
}

fn fbm(uv: Vec2, period: i32, seed: i32) -> f32 {
    let mut sum = 0.0;
    let mut weight = 0.5;
    let mut cells = period;
    for octave in 0..4 {
        sum += noise(uv * cells as f32, cells, seed + octave) * weight;
        weight *= 0.5;
        cells *= 2;
    }
    sum / 0.9375
}

/// Distance to the nearest of a jittered grid of points: 0 in the creases.
fn cellular(uv: Vec2, cells: i32) -> f32 {
    let p = uv * cells as f32;
    let i = p.floor();
    let mut nearest = f32::MAX;
    let mut second = f32::MAX;
    for y in -1..=1 {
        for x in -1..=1 {
            let c = i + Vec2::new(x as f32, y as f32);
            let id = (c.x as i32).rem_euclid(cells) + (c.y as i32).rem_euclid(cells) * 7919;
            let d = (c + Vec2::new(hash(id, 53), hash(id, 59))).distance(p);
            if d < nearest {
                second = nearest;
                nearest = d;
            } else if d < second {
                second = d;
            }
        }
    }
    smooth(second - nearest, 0.0, 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_tiles_seamlessly() {
        for i in 0..20 {
            let y = i as f32 / 20.0;
            assert!((fbm(Vec2::new(0.0, y), 8, 1) - fbm(Vec2::new(1.0, y), 8, 1)).abs() < 1e-3);
        }
    }

    #[test]
    fn surfaces_are_mostly_flat_and_have_sane_roughness() {
        for id in TextureId::ALL {
            let (albedo, surface) = texture(id, 64);
            assert_eq!((albedo.len(), surface.len()), (64 * 64 * 4, 64 * 64 * 4));
            let mean = |channel: usize| {
                surface
                    .iter()
                    .skip(channel)
                    .step_by(4)
                    .map(|&v| v as f32)
                    .sum::<f32>()
                    / (64.0 * 64.0)
            };
            assert!(
                (mean(0) - 127.5).abs() < 12.0 && (mean(1) - 127.5).abs() < 12.0,
                "{id:?}"
            );
            assert!(mean(2) > 40.0, "{id:?}");
        }
    }
}
