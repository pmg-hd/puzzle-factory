//! Decoding of the shared surface textures and their mip chains.

use crate::fallback;
use anyhow::{Context, Result, ensure};
use pf_scene::{AssetSource, TextureId};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// Side of the texture files.
pub const FULL_SIZE: u32 = 1024;

/// One layer of both texture arrays: RGBA8 mips, largest first, tightly packed.
pub struct Layer {
    pub index: u32,
    pub albedo: Vec<u8>,
    pub surface: Vec<u8>,
}

pub fn mip_levels(size: u32) -> u32 {
    size.ilog2() + 1
}

/// Bytes of a full RGBA8 mip chain.
#[cfg(test)]
fn chain_bytes(size: u32) -> usize {
    (0..mip_levels(size))
        .map(|m| ((size >> m) as usize).pow(2) * 4)
        .sum()
}

/// Loads every texture on worker threads and hands the layers to `sink` on the
/// calling thread in arbitrary order. Missing or broken files are replaced by
/// procedural materials. `progress` is called often with the finished part.
pub fn load_all(
    assets: &dyn AssetSource,
    size: u32,
    progress: &mut dyn FnMut(f32),
    mut sink: impl FnMut(Layer) -> Result<()>,
) -> Result<()> {
    let workers = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(8);
    let next = AtomicUsize::new(0);
    // Bounded, so that slow uploads do not pile up decoded images.
    let (sender, receiver) = mpsc::sync_channel::<Layer>(2);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let sender = sender.clone();
            let next = &next;
            scope.spawn(move || {
                while let Some(&id) = TextureId::ALL.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if sender.send(load_layer(assets, id, size)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        // Dropping the receiver on an error stops the workers.
        let receiver = receiver;
        let mut done = 0;
        loop {
            match receiver.recv_timeout(Duration::from_millis(10)) {
                Ok(layer) => {
                    sink(layer)?;
                    done += 1;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
            progress(done as f32 / TextureId::ALL.len() as f32);
        }
    })
}

fn load_layer(assets: &dyn AssetSource, id: TextureId, size: u32) -> Layer {
    let name = id.name();
    let albedo = read_image(
        assets,
        &format!("textures/{name}_albedo.jpg"),
        size,
        Filter::Srgb,
    );
    let surface = read_image(
        assets,
        &format!("textures/{name}_surface.png"),
        size,
        Filter::Surface,
    );
    // Mixing a real map with a generated one would not line up, so use both or none.
    let (albedo, surface) = match (albedo, surface) {
        (Ok(albedo), Ok(surface)) => (albedo, surface),
        (Err(error), _) | (_, Err(error)) => {
            log::warn!("using a procedural `{name}` texture: {error:#}");
            fallback::texture(id, size)
        }
    };
    Layer {
        index: id as u32,
        albedo: mip_chain(albedo, size, Filter::Srgb),
        surface: mip_chain(surface, size, Filter::Surface),
    }
}

fn read_image(assets: &dyn AssetSource, path: &str, size: u32, filter: Filter) -> Result<Vec<u8>> {
    let bytes = assets.read(path)?;
    let image = image::load_from_memory(&bytes).with_context(|| format!("cannot decode {path}"))?;
    let (mut width, height) = (image.width(), image.height());
    ensure!(
        width == height && width > 0,
        "{path} is {width}x{height} instead of square"
    );
    let mut pixels = image.into_rgba8();
    if !width.is_power_of_two() || width < size {
        pixels =
            image::imageops::resize(&pixels, size, size, image::imageops::FilterType::Triangle);
        width = size;
    }
    let mut data = pixels.into_raw();
    while width > size {
        data = halve(&data, width, filter);
        width /= 2;
    }
    Ok(data)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    /// Colour, averaged as linear light.
    Srgb,
    /// Normal in RG, roughness in B, occlusion in A.
    Surface,
}

fn mip_chain(base: Vec<u8>, size: u32, filter: Filter) -> Vec<u8> {
    let mut chain = base;
    let mut start = 0;
    let mut side = size;
    while side > 1 {
        let level = halve(&chain[start..], side, filter);
        start = chain.len();
        chain.extend_from_slice(&level);
        side /= 2;
    }
    chain
}

/// Box filter from `side` to `side / 2`.
fn halve(source: &[u8], side: u32, filter: Filter) -> Vec<u8> {
    let side = side as usize;
    let half = side / 2;
    let mut out = Vec::with_capacity(half * half * 4);
    let linear = srgb_table();
    for y in 0..half {
        let top = &source[y * 2 * side * 4..][..side * 4];
        let bottom = &source[(y * 2 + 1) * side * 4..][..side * 4];
        for (a, b) in top.as_chunks::<8>().0.iter().zip(bottom.as_chunks::<8>().0) {
            let texels = [&a[..4], &a[4..], &b[..4], &b[4..]];
            match filter {
                Filter::Srgb => {
                    for c in 0..3 {
                        let sum: f32 = texels.iter().map(|t| linear[t[c] as usize]).sum();
                        out.push(encode_srgb(sum * 0.25));
                    }
                    out.push(255);
                }
                Filter::Surface => out.extend_from_slice(&average_surface(texels)),
            }
        }
    }
    out
}

/// Averages normals as vectors. Whatever bumpiness is lost turns into extra
/// roughness, so distant surfaces keep their overall look instead of becoming
/// shiny.
fn average_surface(texels: [&[u8]; 4]) -> [u8; 4] {
    let mut normal = glam::Vec3::ZERO;
    let mut alpha_squared = 0.0;
    let mut occlusion = 0u32;
    for t in texels {
        let x = t[0] as f32 / 127.5 - 1.0;
        let y = t[1] as f32 / 127.5 - 1.0;
        normal += glam::Vec3::new(x, y, (1.0 - x * x - y * y).max(0.0).sqrt());
        alpha_squared += (t[2] as f32 / 255.0).powi(4);
        occlusion += t[3] as u32;
    }
    let length = (normal.length() * 0.25).clamp(1e-3, 1.0);
    // Variance of a von Mises-Fisher lobe with this mean length.
    let variance = (1.0 - length * length) / (3.0 * length - length.powi(3));
    let alpha_squared = (alpha_squared * 0.25 + variance).min(1.0);
    let n = normal.normalize_or(glam::Vec3::Z);
    let byte = |v: f32| (v * 255.0 + 0.5) as u8;
    [
        byte(n.x * 0.5 + 0.5),
        byte(n.y * 0.5 + 0.5),
        byte(alpha_squared.sqrt().sqrt()),
        (occlusion / 4) as u8,
    ]
}

fn srgb_table() -> &'static [f32; 256] {
    static TABLE: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}

pub fn encode_srgb(linear: f32) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let encoded = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (encoded * 255.0 + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct NoAssets;
    impl AssetSource for NoAssets {
        fn read(&self, path: &str) -> Result<Vec<u8>> {
            anyhow::bail!("{path} is missing")
        }
    }

    #[test]
    fn every_layer_arrives_once_even_without_files() {
        let mut seen = HashSet::new();
        load_all(&NoAssets, 32, &mut |_| {}, |layer| {
            assert_eq!(layer.albedo.len(), chain_bytes(32));
            assert_eq!(layer.surface.len(), chain_bytes(32));
            assert!(seen.insert(layer.index));
            Ok(())
        })
        .unwrap();
        assert_eq!(seen.len(), TextureId::ALL.len());
    }

    #[test]
    fn a_failing_sink_stops_loading() {
        let mut calls = 0;
        let result = load_all(&NoAssets, 16, &mut |_| {}, |_| {
            calls += 1;
            anyhow::bail!("full")
        });
        assert!(result.is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn colours_are_averaged_as_light() {
        let checker: Vec<u8> = [
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            [255, 255, 255, 255],
            [0, 0, 0, 255],
        ]
        .concat();
        // Half the light is sRGB 188, not 128.
        assert_eq!(halve(&checker, 2, Filter::Srgb), [188, 188, 188, 255]);
    }

    #[test]
    fn lost_bumps_become_roughness() {
        let flat = [128, 128, 64, 255];
        assert!(average_surface([&flat; 4])[2].abs_diff(64) <= 1);
        let left = [40, 128, 64, 255];
        let right = [215, 128, 64, 255];
        let merged = average_surface([&left, &right, &left, &right]);
        assert!(merged[0].abs_diff(128) <= 1);
        assert!(merged[2] > 150, "roughness {}", merged[2]);
    }
}
