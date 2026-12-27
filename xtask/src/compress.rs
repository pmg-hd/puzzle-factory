//! Builds `assets/astc`, the textures of the Android build, from the JPEG and
//! PNG files. See [`pf_scene::texture_file`] for the format.

use crate::{fsutil, workspace_root};
use anyhow::{Context, Result, ensure};
use ctt_astcenc::bindings::{astcenc_config, astcenc_image, astcenc_type_ASTCENC_TYPE_U8};
use ctt_astcenc::{Context as Encoder, Flags, Preset, Profile, Swizzle, config_init};
use pf_scene::TextureId;
use pf_scene::texture_file::{
    self, FULL_SIZE, Filter, arrange, level_bytes, mip_chain, mip_levels,
};
use std::ffi::c_void;
use std::path::Path;

/// Sides of the blocks. With 16 bytes per block this is 5.12 bits per pixel
/// for each map, where RGBA8 needs 32.
const ALBEDO_BLOCK: u32 = 5;
const SURFACE_BLOCK: u32 = 5;

pub fn run(only: Option<&str>) -> Result<()> {
    let assets = workspace_root().join("assets");
    let mut total = 0;
    for texture in crate::textures::select(TextureId::ALL.to_vec(), only)? {
        let name = texture.name();
        let bytes =
            compress(&assets, texture).with_context(|| format!("cannot compress {name}"))?;
        fsutil::write(&assets.join(format!("astc/{name}.bin")), &bytes)?;
        println!("{name:14} {:5} KiB", bytes.len() / 1024);
        total += bytes.len();
    }
    println!("{:.1} MiB written to assets/astc", total as f64 / 1048576.0);
    Ok(())
}

fn compress(assets: &Path, texture: TextureId) -> Result<Vec<u8>> {
    let [albedo, surface] = originals(assets, texture)?;
    let albedo = encode(albedo, FULL_SIZE, ALBEDO_BLOCK, Map::Albedo)?;
    let surface = encode(surface, FULL_SIZE, SURFACE_BLOCK, Map::Surface)?;
    let blocks = [ALBEDO_BLOCK, SURFACE_BLOCK];
    texture_file::encode(FULL_SIZE, blocks, [&albedo, &surface])
}

/// The mip chains that the desktop build makes when it starts.
fn originals(assets: &Path, texture: TextureId) -> Result<[Vec<u8>; 2]> {
    let read = |file: String| -> Result<Vec<u8>> {
        let path = assets.join("textures").join(file);
        let image =
            image::open(&path).with_context(|| format!("cannot read {}", path.display()))?;
        ensure!(
            (image.width(), image.height()) == (FULL_SIZE, FULL_SIZE),
            "{} has the wrong size",
            path.display()
        );
        Ok(image.into_rgba8().into_raw())
    };
    let name = texture.name();
    let albedo = read(format!("{name}_albedo.jpg"))?;
    let surface = read(format!("{name}_surface.png"))?;
    let mut albedo = mip_chain(albedo, FULL_SIZE, Filter::Srgb);
    let mut surface = mip_chain(surface, FULL_SIZE, Filter::Surface);
    arrange(&mut albedo, &mut surface);
    Ok([albedo, surface])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Map {
    Albedo,
    Surface,
}

fn config(block: u32, map: Map) -> Result<astcenc_config> {
    let profile = match map {
        Map::Albedo => Profile::LdrSrgb,
        Map::Surface => Profile::Ldr,
    };
    let flags = Flags::USE_DECODE_UNORM8;
    let mut config = config_init(profile, block, block, 1, Preset::Thorough, flags)?;
    if map == Map::Surface {
        // Errors of the normal are far more visible than those of the occlusion.
        config.cw_b_weight = 0.5;
    }
    Ok(config)
}

fn square_image(side: u32, pixels: &mut *mut c_void) -> astcenc_image {
    astcenc_image {
        dim_x: side,
        dim_y: side,
        dim_z: 1,
        data_type: astcenc_type_ASTCENC_TYPE_U8,
        data: pixels,
    }
}

/// Compresses all levels of an RGBA8 mip chain.
fn encode(mut chain: Vec<u8>, size: u32, block: u32, map: Map) -> Result<Vec<u8>> {
    let swizzle = match map {
        Map::Albedo => Swizzle::IDENTITY,
        Map::Surface => Swizzle::RGB1,
    };
    let config = config(block, map)?;
    let mut encoder = Encoder::new_parallel(&config)?;
    let mut out = Vec::new();
    let mut start = 0;
    for mip in 0..mip_levels(size) {
        let side = size >> mip;
        let bytes = (side as usize).pow(2) * 4;
        let mut pixels = chain[start..start + bytes].as_mut_ptr().cast();
        start += bytes;
        let mut image = square_image(side, &mut pixels);
        let mut blocks = vec![0; level_bytes(side, block)];
        encoder.compress(&mut image, swizzle, &mut blocks)?;
        encoder.compress_reset()?;
        out.extend(blocks);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_scene::texture_file::TextureFile;
    use rayon::prelude::*;

    fn decode(blocks: &[u8], size: u32, block: u32, map: Map) -> Vec<u8> {
        let config = config(block, map).unwrap();
        let mut data = vec![0; (size * size * 4) as usize];
        let mut pixels = data.as_mut_ptr().cast();
        let mut image = square_image(size, &mut pixels);
        Encoder::new(&config)
            .unwrap()
            .decompress(blocks, &mut image, Swizzle::IDENTITY)
            .unwrap();
        data
    }

    /// Both sets of files have to show the same surfaces.
    #[test]
    fn shipped_files_are_up_to_date() {
        let assets = workspace_root().join("assets");
        TextureId::ALL.par_iter().for_each(|&texture| {
            let name = texture.name();
            let bytes = std::fs::read(assets.join(format!("astc/{name}.bin"))).unwrap();
            let file = TextureFile::parse(&bytes).unwrap();
            assert_eq!(file.size, FULL_SIZE, "{name}");
            assert_eq!(file.blocks, [ALBEDO_BLOCK, SURFACE_BLOCK], "{name}");
            // The small levels depend on all pixels. The smallest ones look like
            // noise, so there is no fixed limit for the losses.
            let small = file.maps(64).unwrap();
            let originals = originals(&assets, texture).unwrap();
            for (map, block, blocks, original) in [
                (Map::Albedo, ALBEDO_BLOCK, &small[0], &originals[0]),
                (Map::Surface, SURFACE_BLOCK, &small[1], &originals[1]),
            ] {
                let original = &original[original.len() - mip_chain_pixels(64) * 4..];
                let fresh = encode(original.to_vec(), 64, block, map).unwrap();
                let error = |blocks: &[u8]| {
                    let pixels = decode(&blocks[..level_bytes(64, block)], 64, block, map);
                    let sum: f32 = pixels
                        .iter()
                        .zip(original)
                        .map(|(a, b)| (f32::from(*a) - f32::from(*b)).powi(2))
                        .sum();
                    (sum / pixels.len() as f32).sqrt()
                };
                let (error, expected) = (error(blocks), error(&fresh));
                assert!(
                    error < expected + 0.2,
                    "{name} is off by {error} instead of {expected}; run `cargo xtask compress`"
                );
            }
        });
    }

    fn mip_chain_pixels(size: usize) -> usize {
        (0..=size.ilog2()).map(|mip| (size >> mip).pow(2)).sum()
    }

    #[test]
    fn all_levels_are_compressed() {
        let pixel = [180, 90, 30, 200];
        let chain = pixel.repeat(16 * 16 + 8 * 8 + 4 * 4 + 2 * 2 + 1);
        for map in [Map::Albedo, Map::Surface] {
            let blocks = encode(chain.clone(), 16, 5, map).unwrap();
            assert_eq!(
                blocks.len(),
                texture_file::chain_bytes(16, 5),
                "one block for each part of every level"
            );
            // A single colour has a block of its own kind.
            let mut color = pixel;
            if map == Map::Surface {
                color[3] = 255;
            }
            assert_eq!(blocks[..16], texture_file::plain_block(color));
        }
    }
}
