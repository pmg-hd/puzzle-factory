//! Loading of the shared surface textures and their mip chains.
//!
//! Desktop builds have JPEG and PNG files, which are decoded to RGBA8. Phones
//! have the same images as ASTC blocks, which their GPUs read directly. That is
//! a sixth of the memory and bandwidth, and nothing needs to be decoded or
//! scaled when the game starts.

use crate::fallback;
use anyhow::{Context, Result, ensure};
use astc_decode::Footprint;
use pf_scene::texture_file::{
    BLOCK_BYTES, Filter, TextureFile, arrange, chain_bytes, halve, level_bytes, mip_chain,
    plain_block,
};
pub use pf_scene::texture_file::{FULL_SIZE, mip_levels};
use pf_scene::{AssetSource, TextureId};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

/// Files that a build can contain, and what becomes of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// JPEG and PNG files, turned into RGBA8.
    Decoded,
    /// Compressed files for a GPU that reads them as they are, with the sides
    /// of the blocks of the albedo and the surface map.
    Astc([u32; 2]),
    /// Compressed files for a GPU that cannot, turned into RGBA8.
    DecodedAstc,
}

/// Sides of the compressed blocks, if the build has compressed files instead
/// of the original ones.
pub fn compressed_blocks(assets: &dyn AssetSource) -> Option<[u32; 2]> {
    let name = TextureId::default().name();
    if assets.read(&albedo_path(name)).is_ok() {
        return None;
    }
    let bytes = assets.read(&compressed_path(name)).ok()?;
    TextureFile::parse(&bytes).ok().map(|file| file.blocks)
}

fn albedo_path(name: &str) -> String {
    format!("textures/{name}_albedo.jpg")
}

fn surface_path(name: &str) -> String {
    format!("textures/{name}_surface.png")
}

fn compressed_path(name: &str) -> String {
    format!("astc/{name}.bin")
}

/// One layer of both texture arrays: all mips, largest first, tightly packed.
/// The channels are described in [`pf_scene::texture_file`].
pub struct Layer {
    pub index: u32,
    pub albedo: Vec<u8>,
    pub surface: Vec<u8>,
}

/// Loads every texture on worker threads and hands the layers to `sink` on the
/// calling thread in arbitrary order. Missing or broken files are replaced by
/// procedural materials. `progress` is called often with the finished part.
pub fn load_all(
    assets: &dyn AssetSource,
    size: u32,
    storage: Storage,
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
                    if sender.send(load_layer(assets, id, size, storage)).is_err() {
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

fn load_layer(assets: &dyn AssetSource, id: TextureId, size: u32, storage: Storage) -> Layer {
    let name = id.name();
    let maps = match storage {
        Storage::Decoded => read_originals(assets, name, size),
        Storage::Astc(blocks) => read_blocks(assets, name, size, blocks),
        Storage::DecodedAstc => decode_blocks(assets, name, size),
    };
    let (albedo, surface) = maps.unwrap_or_else(|error| {
        log::warn!("using a procedural `{name}` texture: {error:#}");
        match storage {
            // Not worth a compressor.
            Storage::Astc(blocks) => {
                let (albedo, surface) = with_mips(fallback::texture(id, 1), 1);
                let plain = |pixel: Vec<u8>, block| {
                    let color = std::array::from_fn(|i| pixel[i]);
                    plain_block(color).repeat(chain_bytes(size, block) / BLOCK_BYTES)
                };
                (plain(albedo, blocks[0]), plain(surface, blocks[1]))
            }
            Storage::Decoded | Storage::DecodedAstc => with_mips(fallback::texture(id, size), size),
        }
    });
    Layer {
        index: id as u32,
        albedo,
        surface,
    }
}

/// Mip chains of both images with their channels in place.
fn with_mips((albedo, surface): (Vec<u8>, Vec<u8>), size: u32) -> (Vec<u8>, Vec<u8>) {
    let mut albedo = mip_chain(albedo, size, Filter::Srgb);
    let mut surface = mip_chain(surface, size, Filter::Surface);
    arrange(&mut albedo, &mut surface);
    (albedo, surface)
}

/// Fails if either is missing: a real map would not line up with a generated
/// one.
fn read_originals(assets: &dyn AssetSource, name: &str, size: u32) -> Result<(Vec<u8>, Vec<u8>)> {
    let albedo = read_image(assets, &albedo_path(name), size, Filter::Srgb)?;
    let surface = read_image(assets, &surface_path(name), size, Filter::Surface)?;
    Ok(with_mips((albedo, surface), size))
}

fn read_blocks(
    assets: &dyn AssetSource,
    name: &str,
    size: u32,
    blocks: [u32; 2],
) -> Result<(Vec<u8>, Vec<u8>)> {
    let bytes = assets.read(&compressed_path(name))?;
    let file = TextureFile::parse(&bytes)?;
    ensure!(file.blocks == blocks, "its blocks have another size");
    let [albedo, surface] = file.maps(size)?;
    Ok((albedo, surface))
}

fn decode_blocks(assets: &dyn AssetSource, name: &str, size: u32) -> Result<(Vec<u8>, Vec<u8>)> {
    let bytes = assets.read(&compressed_path(name))?;
    let file = TextureFile::parse(&bytes)?;
    let [albedo, surface] = file.maps(size)?;
    Ok((
        decode_chain(&albedo, size, file.blocks[0]),
        decode_chain(&surface, size, file.blocks[1]),
    ))
}

/// RGBA8 pixels of all levels.
fn decode_chain(mut blocks: &[u8], size: u32, block: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for mip in 0..mip_levels(size) {
        let side = size >> mip;
        let (level, rest) = blocks.split_at(level_bytes(side, block));
        blocks = rest;
        let start = out.len();
        out.resize(start + (side as usize).pow(2) * 4, 255);
        let pixels = &mut out[start..];
        let across = side.div_ceil(block);
        for (number, data) in (0..).zip(level.as_chunks::<BLOCK_BYTES>().0) {
            let (left, top) = (number % across * block, number / across * block);
            astc_decode::astc_decode_block(data, Footprint::new(block, block), |x, y, color| {
                let (x, y) = (left + x, top + y);
                if x < side && y < side {
                    pixels[((y * side + x) * 4) as usize..][..4].copy_from_slice(&color);
                }
            });
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use pf_scene::texture_file::encode;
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
        for (storage, sizes) in [
            // 1024 + 256 + 64 + 16 + 4 + 1 pixels of 4 bytes.
            (Storage::Decoded, [1365 * 4; 2]),
            (Storage::DecodedAstc, [1365 * 4; 2]),
            (
                Storage::Astc([4, 6]),
                [chain_bytes(32, 4), chain_bytes(32, 6)],
            ),
        ] {
            seen.clear();
            load_all(&NoAssets, 32, storage, &mut |_| {}, |layer| {
                assert_eq!([layer.albedo.len(), layer.surface.len()], sizes);
                assert!(seen.insert(layer.index));
                Ok(())
            })
            .unwrap();
            assert_eq!(seen.len(), TextureId::ALL.len());
        }
    }

    #[test]
    fn a_failing_sink_stops_loading() {
        let mut calls = 0;
        let result = load_all(&NoAssets, 16, Storage::Decoded, &mut |_| {}, |_| {
            calls += 1;
            anyhow::bail!("full")
        });
        assert!(result.is_err());
        assert_eq!(calls, 1);
    }

    /// Has nothing but the compressed file of one texture.
    struct OneFile(TextureId, Vec<u8>);
    impl AssetSource for OneFile {
        fn read(&self, path: &str) -> Result<Vec<u8>> {
            ensure!(path == compressed_path(self.0.name()), "{path} is missing");
            Ok(self.1.clone())
        }
    }

    #[test]
    fn compressed_files_replace_missing_originals() {
        let size = 16;
        let [red, blue] = [[200, 10, 20, 90], [30, 40, 250, 255]];
        let blocks = [5, 4];
        let [albedo, surface] = [(red, 5), (blue, 4)]
            .map(|(c, b)| plain_block(c).repeat(chain_bytes(size, b) / BLOCK_BYTES));
        let file = encode(size, blocks, [&albedo, &surface]).unwrap();
        let assets = OneFile(TextureId::Smooth, file);
        assert_eq!(compressed_blocks(&assets), Some(blocks));
        assert_eq!(compressed_blocks(&NoAssets), None);

        // As they are, without the largest level.
        let layer = load_layer(&assets, TextureId::Smooth, 8, Storage::Astc(blocks));
        assert_eq!(layer.albedo, albedo[..chain_bytes(8, 5)]);
        // Decoded: 64 + 16 + 4 + 1 pixels.
        let layer = load_layer(&assets, TextureId::Smooth, 8, Storage::DecodedAstc);
        assert_eq!(layer.albedo, red.repeat(85));
        assert_eq!(layer.surface, blue.repeat(85));
        // A file that does not fit the others is replaced.
        let layer = load_layer(&assets, TextureId::Smooth, 8, Storage::Astc([6, 6]));
        assert_eq!(layer.surface.len(), chain_bytes(8, 6));
    }
}
