//! Mipmaps of the surface textures, and the files that hold them compressed.
//!
//! The GPU gets the two maps of a [`TextureId`](crate::TextureId) arranged like
//! this, see [`arrange`]:
//!
//! | Map | Channels |
//! | --- | --- |
//! | Albedo | sRGB base colour, roughness |
//! | Surface | Tangent space normal xy, ambient occlusion, unused |
//!
//! Colours and roughness of a material mostly change together and a normal has
//! its own two channels, which is what compression can make use of.
//!
//! Phones read `astc/<name>.bin`, made from the JPEG and PNG files. All numbers
//! are little-endian `u32`:
//!
//! | Part | Content |
//! | --- | --- |
//! | Header | `PFT1`, side of the image, side of an ASTC block of the albedo map and of the surface map |
//! | Lengths | Bytes of each of the following streams |
//! | Albedo | The blocks of all mip levels, largest first, each level as a zlib stream |
//! | Surface | The same |

use anyhow::{Context, Result, ensure};
use glam::Vec3;
use std::sync::OnceLock;

/// Side of the texture files.
pub const FULL_SIZE: u32 = 1024;
/// Bytes of an ASTC block of any size.
pub const BLOCK_BYTES: usize = 16;

const MAGIC: &[u8; 4] = b"PFT1";
const HEADER_BYTES: usize = 16;

/// What the channels mean, for averaging them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// Colour, averaged as linear light.
    Srgb,
    /// Normal in RG, roughness in B, occlusion in A.
    Surface,
}

pub fn mip_levels(size: u32) -> u32 {
    size.max(1).ilog2() + 1
}

/// Appends all smaller versions to an RGBA8 image of `size` by `size` pixels.
/// The size has to be a power of two.
pub fn mip_chain(base: Vec<u8>, size: u32, filter: Filter) -> Vec<u8> {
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

/// Moves the channels of both files to where the shaders expect them.
pub fn arrange(albedo: &mut [u8], surface: &mut [u8]) {
    let surface = surface.as_chunks_mut::<4>().0;
    for (color, s) in albedo.as_chunks_mut::<4>().0.iter_mut().zip(surface) {
        let [_, _, roughness, occlusion] = *s;
        color[3] = roughness;
        s[2] = occlusion;
        s[3] = 255;
    }
}

/// Box filter from `side` to `side / 2`.
pub fn halve(source: &[u8], side: u32, filter: Filter) -> Vec<u8> {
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
    let mut normal = Vec3::ZERO;
    let mut alpha_squared = 0.0;
    let mut occlusion = 0u32;
    for t in texels {
        let x = t[0] as f32 / 127.5 - 1.0;
        let y = t[1] as f32 / 127.5 - 1.0;
        normal += Vec3::new(x, y, (1.0 - x * x - y * y).max(0.0).sqrt());
        alpha_squared += (t[2] as f32 / 255.0).powi(4);
        occlusion += t[3] as u32;
    }
    let length = (normal.length() * 0.25).clamp(1e-3, 1.0);
    // Variance of a von Mises-Fisher lobe with this mean length.
    let variance = (1.0 - length * length) / (3.0 * length - length.powi(3));
    let alpha_squared = (alpha_squared * 0.25 + variance).min(1.0);
    let n = normal.normalize_or(Vec3::Z);
    let byte = |v: f32| (v * 255.0 + 0.5) as u8;
    [
        byte(n.x * 0.5 + 0.5),
        byte(n.y * 0.5 + 0.5),
        byte(alpha_squared.sqrt().sqrt()),
        (occlusion / 4) as u8,
    ]
}

fn srgb_table() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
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

/// Bytes of one level of `size` by `size` pixels in blocks of `block` by
/// `block`.
pub fn level_bytes(size: u32, block: u32) -> usize {
    (size.div_ceil(block) as usize).pow(2) * BLOCK_BYTES
}

/// Bytes of a level together with all smaller ones.
pub fn chain_bytes(size: u32, block: u32) -> usize {
    (0..mip_levels(size))
        .map(|mip| level_bytes(size >> mip, block))
        .sum()
}

/// Both maps of a texture as ASTC blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureFile<'a> {
    pub size: u32,
    /// Side of a block of the albedo map and of the surface map.
    pub blocks: [u32; 2],
    /// Packed mip levels of both maps, largest first.
    levels: [Vec<&'a [u8]>; 2],
}

impl<'a> TextureFile<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        let (header, mut data) = bytes
            .split_at_checked(HEADER_BYTES)
            .context("the file is too short")?;
        ensure!(header.starts_with(MAGIC), "the file has another format");
        let header = numbers(header);
        let (size, blocks) = (header[1], [header[2], header[3]]);
        ensure!(
            size.is_power_of_two() && size <= 1 << 14,
            "an image cannot be {size} pixels wide"
        );
        ensure!(
            blocks.iter().all(|b| (4..=12).contains(b)),
            "there are no blocks of {blocks:?} pixels"
        );
        let count = mip_levels(size) as usize;
        let mut take = |length: usize| {
            let (taken, rest) = data
                .split_at_checked(length)
                .context("the file is damaged")?;
            data = rest;
            anyhow::Ok(taken)
        };
        let lengths = numbers(take(count * 8)?);
        let mut streams = lengths.iter().map(|&length| take(length as usize));
        let mut levels = || streams.by_ref().take(count).collect::<Result<Vec<_>>>();
        let levels = [levels()?, levels()?];
        ensure!(data.is_empty(), "the file is too long");
        Ok(Self {
            size,
            blocks,
            levels,
        })
    }

    /// The blocks of both maps without the levels larger than `size`, largest
    /// first.
    pub fn maps(&self, size: u32) -> Result<[Vec<u8>; 2]> {
        ensure!(
            size.is_power_of_two() && size <= self.size,
            "a size of {size} is needed, but the file has {}",
            self.size
        );
        let first = (mip_levels(self.size) - mip_levels(size)) as usize;
        let unpack = |map: usize| {
            let block = self.blocks[map];
            let mut out = Vec::with_capacity(chain_bytes(size, block));
            for (mip, stream) in (0..).zip(&self.levels[map][first..]) {
                let length = level_bytes(size >> mip, block);
                let level = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(stream, length)
                    .ok()
                    .filter(|level| level.len() == length)
                    .context("the file is damaged")?;
                out.extend(level);
            }
            anyhow::Ok(out)
        };
        Ok([unpack(0)?, unpack(1)?])
    }
}

fn numbers(bytes: &[u8]) -> Vec<u32> {
    let words = bytes.as_chunks::<4>().0;
    words.iter().map(|w| u32::from_le_bytes(*w)).collect()
}

/// Packs the blocks of all levels of both maps.
pub fn encode(size: u32, blocks: [u32; 2], maps: [&[u8]; 2]) -> Result<Vec<u8>> {
    let mut lengths = Vec::new();
    let mut streams = Vec::new();
    for (map, block) in maps.into_iter().zip(blocks) {
        ensure!(
            map.len() == chain_bytes(size, block),
            "the levels are not complete"
        );
        let mut rest = map;
        for mip in 0..mip_levels(size) {
            let (level, smaller) = rest.split_at(level_bytes(size >> mip, block));
            rest = smaller;
            let stream = miniz_oxide::deflate::compress_to_vec_zlib(level, 10);
            lengths.extend((stream.len() as u32).to_le_bytes());
            streams.extend(stream);
        }
    }
    let mut out = MAGIC.to_vec();
    for number in [size, blocks[0], blocks[1]] {
        out.extend(number.to_le_bytes());
    }
    out.extend(lengths);
    out.extend(streams);
    Ok(out)
}

/// A block of any size with a single colour.
pub fn plain_block(color: [u8; 4]) -> [u8; BLOCK_BYTES] {
    let mut block = [0xff; BLOCK_BYTES];
    block[0] = 0xfc;
    block[1] = 0xfd;
    for (bytes, c) in block[8..].as_chunks_mut::<2>().0.iter_mut().zip(color) {
        *bytes = [c, c];
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn channels_are_rearranged() {
        let mut albedo = [1, 2, 3, 255];
        let mut surface = [4, 5, 6, 7];
        arrange(&mut albedo, &mut surface);
        assert_eq!((albedo, surface), ([1, 2, 3, 6], [4, 5, 7, 255]));
    }

    #[test]
    fn files_round_trip_and_can_be_cut() {
        let sizes = [chain_bytes(16, 4), chain_bytes(16, 6)];
        // 16, 4, 1, 1, 1 and 9, 4, 1, 1, 1 blocks.
        assert_eq!(sizes, [23 * 16, 16 * 16]);
        let maps = sizes.map(|size| (0..size).map(|i| (i / 16) as u8).collect::<Vec<_>>());
        let bytes = encode(16, [4, 6], [&maps[0], &maps[1]]).unwrap();
        let file = TextureFile::parse(&bytes).unwrap();
        assert_eq!((file.size, file.blocks), (16, [4, 6]));
        assert_eq!(file.maps(16).unwrap(), maps);
        let half = file.maps(8).unwrap();
        assert_eq!((half[0][0], half[0].len()), (16, 7 * 16));
        assert_eq!((half[1][0], half[1].len()), (9, 7 * 16));
        assert!(file.maps(32).is_err());
        assert!(encode(8, [4, 6], [&maps[0], &maps[1]]).is_err());

        assert!(TextureFile::parse(&bytes[..bytes.len() - 1]).is_err());
        assert!(TextureFile::parse(&[&bytes[..], &[0]].concat()).is_err());
        assert!(TextureFile::parse(&bytes[..9]).is_err());
        for (at, value) in [(0, 0), (4, 17), (8, 0), (12, 200), (7, 255), (18, 9)] {
            let mut broken = bytes.clone();
            broken[at] = value;
            assert!(TextureFile::parse(&broken).is_err(), "byte {at}");
        }
        // Damage inside of a stream.
        let start = HEADER_BYTES + 10 * 4;
        let mut broken = bytes.clone();
        broken[start + 3..start + 8].fill(0xaa);
        assert!(TextureFile::parse(&broken).unwrap().maps(16).is_err());
    }
}
