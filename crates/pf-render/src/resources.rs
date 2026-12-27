//! GPU buffers and textures.

use crate::environment::{self, EnvironmentMap};
use crate::geometry::{MeshInfo, PackedMesh};
use crate::gpu::Gpu;
use crate::pipelines::{ColorKind, Formats};
use crate::raw;
use crate::settings::{OcclusionQuality, Quality};
use crate::textures::{self, Storage};
use anyhow::{Context, Result};
use bytemuck::Pod;
use pf_scene::{AssetSource, MeshData, TextureId};
use sdl3::gpu::{
    Buffer, BufferRegion, BufferUsageFlags, CompareOp, CopyPass, Device, Filter, IndexElementSize,
    SampleCount, Sampler, SamplerAddressMode, SamplerCreateInfo, SamplerMipmapMode, Texture,
    TextureCreateInfo, TextureFormat, TextureRegion, TextureTransferInfo, TextureType,
    TextureUsage, TransferBuffer, TransferBufferLocation, TransferBufferUsage,
};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

pub type Texture2d = Texture<'static>;

/// Creates a 2D texture.
pub fn texture_2d(
    device: &Device,
    size: (u32, u32),
    format: TextureFormat,
    usage: TextureUsage,
    levels: u32,
    samples: SampleCount,
) -> Result<Texture2d> {
    let info = TextureCreateInfo::new()
        .with_type(TextureType::_2D)
        .with_format(format)
        .with_usage(usage)
        .with_width(size.0)
        .with_height(size.1)
        .with_layer_count_or_depth(1)
        .with_num_levels(levels)
        .with_sample_count(samples);
    device
        .create_texture(info)
        .with_context(|| format!("cannot create a {}x{} {format:?} texture", size.0, size.1))
}

/// Memory that the pixels of a texture take, for statistics.
fn texture_bytes(texture: &Texture2d, format: TextureFormat, samples: SampleCount) -> u64 {
    let samples = match samples {
        SampleCount::NoMultiSampling => 1,
        SampleCount::MSAA2x => 2,
        SampleCount::MSAA4x => 4,
        SampleCount::MSAA8x => 8,
    };
    (0..texture.num_levels())
        .map(|mip| {
            let side = |v: u32| (v >> mip).max(1);
            let (width, height) = (side(texture.width()), side(texture.height()));
            let layers = texture.layer_count_or_depth();
            u64::from(raw::level_bytes(format, width, height, layers)) * samples
        })
        .sum()
}

/// Uploads one mip of one layer from `offset` bytes into `transfer`. `block` is
/// the side of a compressed block, or 1.
fn upload_level(
    pass: &CopyPass,
    transfer: &TransferBuffer,
    offset: u32,
    texture: &Texture2d,
    layer: u32,
    mip: u32,
    block: u32,
) {
    let (width, height) = (
        (texture.width() >> mip).max(1),
        (texture.height() >> mip).max(1),
    );
    let source = TextureTransferInfo::new()
        .with_transfer_buffer(transfer)
        .with_offset(offset)
        // The data always consists of whole blocks.
        .with_pixels_per_row(width.next_multiple_of(block))
        .with_rows_per_layer(height.next_multiple_of(block));
    let region = TextureRegion::new()
        .with_texture(texture)
        .with_mip_level(mip)
        .with_layer(layer)
        .with_width(width)
        .with_height(height)
        .with_depth(1);
    pass.upload_to_gpu_texture(source, region, false);
}

/// Runs `record` in a copy pass and submits it. Waits for the GPU when
/// `wait` is set, which bounds the memory used by pending uploads.
fn submit_copies(device: &Device, wait: bool, record: impl FnOnce(&CopyPass)) -> Result<()> {
    let commands = device.acquire_command_buffer()?;
    let pass = match device.begin_copy_pass(&commands) {
        Ok(pass) => pass,
        Err(error) => {
            commands.cancel();
            return Err(error.into());
        }
    };
    record(&pass);
    device.end_copy_pass(pass);
    if wait {
        let fence = commands.submit_and_acquire_fence(device)?;
        device.wait_fences(true, &[fence])?;
    } else {
        commands.submit()?;
    }
    Ok(())
}

/// A buffer that is rewritten every frame and grows on demand.
pub struct StreamBuffer {
    usage: BufferUsageFlags,
    storage: Option<(Buffer, TransferBuffer)>,
    pending: u32,
}

impl StreamBuffer {
    pub fn new(usage: BufferUsageFlags) -> Self {
        Self {
            usage,
            storage: None,
            pending: 0,
        }
    }

    /// Stages `data`; [`Self::copy`] must follow before the data is drawn.
    pub fn write<T: Pod>(&mut self, device: &Device, data: &[T]) -> Result<()> {
        self.pending = 0;
        if data.is_empty() {
            return Ok(());
        }
        let size =
            u32::try_from(std::mem::size_of_val(data)).context("too much data in one frame")?;
        if self
            .storage
            .as_ref()
            .is_none_or(|(buffer, _)| buffer.len() < size)
        {
            let capacity = size.next_power_of_two().max(4096);
            let buffer = device
                .create_buffer()
                .with_usage(self.usage)
                .with_size(capacity)
                .build()?;
            let transfer = device
                .create_transfer_buffer()
                .with_usage(TransferBufferUsage::UPLOAD)
                .with_size(capacity)
                .build()?;
            self.storage = Some((buffer, transfer));
        }
        if let Some((_, transfer)) = &self.storage {
            raw::write_transfer(device, transfer, data, true)?;
            self.pending = size;
        }
        Ok(())
    }

    pub fn copy(&mut self, pass: &CopyPass) {
        if let (Some((buffer, transfer)), 1..) = (&self.storage, self.pending) {
            let source = TransferBufferLocation::new().with_transfer_buffer(transfer);
            let target = BufferRegion::new()
                .with_buffer(buffer)
                .with_size(self.pending);
            pass.upload_to_gpu_buffer(source, target, true);
            self.pending = 0;
        }
    }

    /// Bytes that are waiting for [`Self::copy`].
    pub fn pending(&self) -> u32 {
        self.pending
    }

    /// `None` until something was written.
    pub fn buffer(&self) -> Option<&Buffer> {
        self.storage.as_ref().map(|(buffer, _)| buffer)
    }
}

/// All meshes in shared buffers.
pub struct MeshStore {
    pub positions: Buffer,
    pub surfaces: Buffer,
    pub indices: Buffer,
    pub index_size: IndexElementSize,
    pub meshes: Vec<MeshInfo>,
}

impl MeshStore {
    pub fn new(device: &Device, meshes: &[MeshData]) -> Result<Self> {
        let packed = pack_all(meshes)?;
        // Nearly every mesh is small enough for short indices; where one is
        // not, all of them get long ones.
        let short = packed.iter().all(|m| m.positions.len() < 0xffff);
        let mut positions = Vec::new();
        let mut surfaces = Vec::new();
        let mut indices = Vec::new();
        let mut infos = Vec::with_capacity(packed.len());
        for mesh in packed {
            let vertex_offset = i32::try_from(positions.len()).context("too many vertices")?;
            let index_offset = u32::try_from(indices.len()).context("too many indices")?;
            infos.push(mesh.info.place(vertex_offset, index_offset));
            positions.extend(mesh.positions);
            surfaces.extend(mesh.surfaces);
            indices.extend(mesh.indices);
        }
        let vertex = BufferUsageFlags::VERTEX;
        let index = BufferUsageFlags::INDEX;
        Ok(Self {
            positions: static_buffer(device, vertex, bytemuck::cast_slice(&positions))?,
            surfaces: static_buffer(device, vertex, bytemuck::cast_slice(&surfaces))?,
            indices: if short {
                let indices: Vec<u16> = indices.into_iter().map(|i| i as u16).collect();
                static_buffer(device, index, bytemuck::cast_slice(&indices))?
            } else {
                static_buffer(device, index, bytemuck::cast_slice(&indices))?
            },
            index_size: if short {
                IndexElementSize::_16BIT
            } else {
                IndexElementSize::_32BIT
            },
            meshes: infos,
        })
    }

    /// Size of the buffers.
    pub fn bytes(&self) -> u64 {
        [&self.positions, &self.surfaces, &self.indices]
            .iter()
            .map(|b| u64::from(b.len()))
            .sum()
    }
}

/// Packs the meshes on all processor cores.
fn pack_all(meshes: &[MeshData]) -> Result<Vec<PackedMesh>> {
    let pack = |number: usize| {
        let mesh = &meshes[number];
        // The coarse version throws the shadow if there is one.
        let has_coarse = mesh.coarse.is_some_and(|id| (id.0 as usize) < meshes.len());
        PackedMesh::new(mesh, !has_coarse).with_context(|| format!("mesh {number} is broken"))
    };
    let workers = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .min(8);
    let next = AtomicUsize::new(0);
    let mut packed = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let number = next.fetch_add(1, Ordering::Relaxed);
                        if number >= meshes.len() {
                            return done;
                        }
                        done.push((number, pack(number)));
                    }
                })
            })
            .collect();
        let mut all = Vec::with_capacity(meshes.len());
        for thread in threads {
            match thread.join() {
                Ok(done) => all.extend(done),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        all
    });
    packed.sort_unstable_by_key(|(number, _)| *number);
    packed.into_iter().map(|(_, mesh)| mesh).collect()
}

fn static_buffer(device: &Device, usage: BufferUsageFlags, data: &[u8]) -> Result<Buffer> {
    let size = u32::try_from(data.len()).context("geometry is too large")?;
    let buffer = device
        .create_buffer()
        .with_usage(usage)
        .with_size(size.max(4))
        .build()?;
    if size > 0 {
        let transfer = raw::upload_buffer_with(device, data)?;
        submit_copies(device, false, |pass| {
            let source = TransferBufferLocation::new().with_transfer_buffer(&transfer);
            pass.upload_to_gpu_buffer(
                source,
                BufferRegion::new().with_buffer(&buffer).with_size(size),
                false,
            );
        })?;
    }
    Ok(buffer)
}

/// The two texture arrays indexed by [`TextureId`].
pub struct SurfaceTextures {
    pub albedo: Texture2d,
    pub surface: Texture2d,
    pub size: u32,
    /// Memory that both take.
    pub bytes: u64,
}

impl SurfaceTextures {
    /// `progress` is called often with the finished part of the work.
    pub fn load(
        device: &Device,
        gpu: &Gpu,
        assets: &dyn AssetSource,
        size: u32,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Self> {
        let layers = TextureId::ALL.len() as u32;
        let levels = textures::mip_levels(size);
        let (storage, formats, blocks) = choose_storage(device, gpu, assets);
        log::debug!("textures: {storage:?} at {size}x{size}");
        let array = |format| {
            let info = TextureCreateInfo::new()
                .with_type(TextureType::_2DArray)
                .with_format(format)
                .with_usage(TextureUsage::SAMPLER)
                .with_width(size)
                .with_height(size)
                .with_layer_count_or_depth(layers)
                .with_num_levels(levels);
            device
                .create_texture(info)
                .context("cannot create a texture array")
        };
        let [albedo, surface] = [array(formats[0])?, array(formats[1])?];
        textures::load_all(assets, size, storage, progress, |layer| {
            let surface_start = layer.albedo.len() as u32;
            let mut data = layer.albedo;
            data.extend_from_slice(&layer.surface);
            let transfer = raw::upload_buffer_with(device, &data)?;
            submit_copies(device, true, |pass| {
                let maps = [(&albedo, 0), (&surface, surface_start)];
                for (i, (texture, mut offset)) in maps.into_iter().enumerate() {
                    for mip in 0..levels {
                        let index = layer.index;
                        upload_level(pass, &transfer, offset, texture, index, mip, blocks[i]);
                        offset += raw::level_bytes(formats[i], size >> mip, size >> mip, 1);
                    }
                }
            })
        })?;
        let single = SampleCount::NoMultiSampling;
        Ok(Self {
            bytes: texture_bytes(&albedo, formats[0], single)
                + texture_bytes(&surface, formats[1], single),
            albedo,
            surface,
            size,
        })
    }
}

/// Compressed textures if the build has them and the GPU can read them. Also
/// returns the formats of both maps and the sides of their blocks.
fn choose_storage(
    device: &Device,
    gpu: &Gpu,
    assets: &dyn AssetSource,
) -> (Storage, [TextureFormat; 2], [u32; 2]) {
    let plain = [
        TextureFormat::R8g8b8a8UnormSrgb,
        TextureFormat::R8g8b8a8Unorm,
    ];
    let Some(blocks) = textures::compressed_blocks(assets) else {
        return (Storage::Decoded, plain, [1; 2]);
    };
    let supported = |format: &TextureFormat| {
        raw::supports_format(
            device,
            *format,
            TextureType::_2DArray,
            TextureUsage::SAMPLER,
        )
    };
    match [astc_formats(blocks[0]), astc_formats(blocks[1])] {
        // The Android emulator claims to read ASTC. Without a graphics card it
        // then unpacks all layers in software for each part that is uploaded,
        // which takes minutes.
        _ if gpu.is_software => (Storage::DecodedAstc, plain, [1; 2]),
        [Some((color, _)), Some((_, data))] if supported(&color) && supported(&data) => {
            (Storage::Astc(blocks), [color, data], blocks)
        }
        _ => {
            log::warn!("the GPU cannot read ASTC textures, they are decoded first");
            (Storage::DecodedAstc, plain, [1; 2])
        }
    }
}

/// The formats for colours and for other data in square blocks.
fn astc_formats(block: u32) -> Option<(TextureFormat, TextureFormat)> {
    use TextureFormat as F;
    Some(match block {
        4 => (F::Astc4x4UnormSrgb, F::Astc4x4Unorm),
        5 => (F::Astc5x5UnormSrgb, F::Astc5x5Unorm),
        6 => (F::Astc6x6UnormSrgb, F::Astc6x6Unorm),
        8 => (F::Astc8x8UnormSrgb, F::Astc8x8Unorm),
        _ => return None,
    })
}

/// Uploads the prefiltered environment as a cube map.
pub fn environment_texture(device: &Device, map: &EnvironmentMap) -> Result<Texture2d> {
    let info = TextureCreateInfo::new()
        .with_type(TextureType::Cube)
        .with_format(TextureFormat::R16g16b16a16Float)
        .with_usage(TextureUsage::SAMPLER)
        .with_width(map.face_size)
        .with_height(map.face_size)
        .with_layer_count_or_depth(6)
        .with_num_levels(map.mip_count);
    let texture = device
        .create_texture(info)
        .context("cannot create the environment map")?;
    let transfer = raw::upload_buffer_with(device, &map.texels)?;
    submit_copies(device, true, |pass| {
        let mut offset = 0;
        for mip in 0..map.mip_count {
            for face in 0..6 {
                upload_level(pass, &transfer, offset, &texture, face, mip, 1);
                offset += environment::mip_bytes(map.face_size, mip) as u32;
            }
        }
    })?;
    Ok(texture)
}

/// Creates a texture from RGBA8 or R8 pixels.
pub fn texture_from_pixels(
    device: &Device,
    size: (u32, u32),
    format: TextureFormat,
    pixels: &[u8],
) -> Result<Texture2d> {
    let texture = texture_2d(
        device,
        size,
        format,
        TextureUsage::SAMPLER,
        1,
        SampleCount::NoMultiSampling,
    )?;
    let transfer = raw::upload_buffer_with(device, pixels)?;
    submit_copies(device, false, |pass| {
        upload_level(pass, &transfer, 0, &texture, 0, 0, 1)
    })?;
    Ok(texture)
}

pub struct Samplers {
    /// Surface textures: anisotropic, repeating.
    pub surface: Sampler,
    /// Trilinear, clamped.
    pub linear: Sampler,
    pub nearest: Sampler,
    /// Hardware filtered depth comparison.
    pub shadow: Sampler,
}

impl Samplers {
    /// `anisotropy` of 1 or less disables anisotropic filtering.
    pub fn new(device: &Device, anisotropy: f32) -> Result<Self> {
        let info = |filter, mipmap, address| {
            SamplerCreateInfo::new()
                .with_min_filter(filter)
                .with_mag_filter(filter)
                .with_mipmap_mode(mipmap)
                .with_address_mode_u(address)
                .with_address_mode_v(address)
                .with_address_mode_w(address)
                .with_max_lod(1000.0)
        };
        let linear = || {
            info(
                Filter::Linear,
                SamplerMipmapMode::Linear,
                SamplerAddressMode::ClampToEdge,
            )
        };
        Ok(Self {
            surface: device.create_sampler(
                info(
                    Filter::Linear,
                    SamplerMipmapMode::Linear,
                    SamplerAddressMode::Repeat,
                )
                .with_enable_anisotropy(anisotropy > 1.0)
                .with_max_anisotropy(anisotropy.max(1.0)),
            )?,
            linear: device.create_sampler(linear())?,
            nearest: device.create_sampler(info(
                Filter::Nearest,
                SamplerMipmapMode::Nearest,
                SamplerAddressMode::ClampToEdge,
            ))?,
            shadow: device.create_sampler(
                linear()
                    .with_enable_compare(true)
                    .with_compare_op(CompareOp::LessOrEqual),
            )?,
        })
    }
}

/// Size of a render target and the part of it that is drawn to, which starts
/// in the upper left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub full: (u32, u32),
    pub used: (u32, u32),
}

impl Extent {
    fn new(full: (u32, u32)) -> Self {
        Self { full, used: full }
    }

    /// One texel in units of the used part.
    pub fn texel(self) -> (f32, f32) {
        (1.0 / self.used.0 as f32, 1.0 / self.used.1 as f32)
    }

    /// For the shaders: turns coordinates of the used part into texture
    /// coordinates, and the centre of the last texel, to stay inside.
    pub fn uniform(self) -> [f32; 4] {
        let [w, h] = [self.full.0 as f32, self.full.1 as f32];
        let [x, y] = [self.used.0 as f32, self.used.1 as f32];
        [x / w, y / h, (x - 0.5) / w, (y - 0.5) / h]
    }
}

/// Depth and normals of the visible surfaces, and the occlusion made from them.
pub struct OcclusionTargets {
    pub size: Extent,
    pub prepass: Texture2d,
    pub depth: Texture2d,
    /// Source and destination of the two blur directions.
    pub occlusion: [Texture2d; 2],
    pub quality: OcclusionQuality,
}

pub struct BloomLevel {
    pub size: Extent,
    pub texture: Texture2d,
}

/// Which optional passes a view needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    /// The game view with all effects.
    Full,
    /// Icons: transparent background, no screen space effects.
    Icon,
}

/// Size-dependent render targets of one view.
pub struct Targets {
    pub size: Extent,
    pub kind: ColorKind,
    /// Resolved scene colour.
    pub color: Texture2d,
    pub color_multisampled: Option<Texture2d>,
    pub depth: Texture2d,
    pub mask: Texture2d,
    pub occlusion: Option<OcclusionTargets>,
    pub bloom: Vec<BloomLevel>,
    bloom_divisor: u32,
    /// Memory that all of them take.
    pub bytes: u64,
}

impl Targets {
    pub fn new(
        device: &Device,
        formats: &Formats,
        quality: Quality,
        color: ColorKind,
        size: (u32, u32),
        kind: ViewKind,
    ) -> Result<Self> {
        let samples = color.samples;
        let sampled = TextureUsage::COLOR_TARGET | TextureUsage::SAMPLER;
        let bytes = Cell::new(0);
        let target = |size, format, usage, samples| {
            let texture = texture_2d(device, size, format, usage, 1, samples)?;
            bytes.set(bytes.get() + texture_bytes(&texture, format, samples));
            anyhow::Ok(texture)
        };
        let single = SampleCount::NoMultiSampling;
        let color_multisampled = if samples == single {
            None
        } else {
            Some(target(
                size,
                color.format,
                TextureUsage::COLOR_TARGET,
                samples,
            )?)
        };
        let full = kind == ViewKind::Full;
        let occlusion = match quality.occlusion() {
            Some(quality) if full => {
                let half = divided(size, quality.divisor);
                Some(OcclusionTargets {
                    size: Extent::new(half),
                    prepass: target(half, formats.prepass, sampled, single)?,
                    depth: target(
                        half,
                        formats.depth,
                        TextureUsage::DEPTH_STENCIL_TARGET,
                        single,
                    )?,
                    occlusion: [
                        target(half, formats.occlusion, sampled, single)?,
                        target(half, formats.occlusion, sampled, single)?,
                    ],
                    quality,
                })
            }
            _ => None,
        };
        let mut bloom = Vec::new();
        if full {
            for level in bloom_sizes(size, quality) {
                bloom.push(BloomLevel {
                    size: Extent::new(level),
                    texture: target(level, formats.compact, sampled, single)?,
                });
            }
        }
        let depth = TextureUsage::DEPTH_STENCIL_TARGET;
        Ok(Self {
            size: Extent::new(size),
            kind: color,
            color: target(size, color.format, sampled, single)?,
            color_multisampled,
            depth: target(size, formats.depth, depth, samples)?,
            mask: target(
                if full { size } else { (1, 1) },
                formats.mask,
                sampled,
                single,
            )?,
            occlusion,
            bloom,
            bloom_divisor: quality.bloom().0,
            bytes: bytes.get(),
        })
    }

    /// Chooses which part of the targets is drawn to, relative to the full
    /// size. Costs nothing, unlike new targets.
    pub fn set_scale(&mut self, scale: f32) {
        let scaled = |v: u32| ((v as f32 * scale).round() as u32).clamp(1, v);
        let used = (scaled(self.size.full.0), scaled(self.size.full.1));
        // Smaller targets keep their exact ratio to the view.
        let part = |extent: &mut Extent, divisor: u32| {
            let (w, h) = divided(used, divisor);
            extent.used = (w.min(extent.full.0), h.min(extent.full.1));
        };
        part(&mut self.size, 1);
        if let Some(occlusion) = &mut self.occlusion {
            part(&mut occlusion.size, occlusion.quality.divisor);
        }
        for (i, level) in self.bloom.iter_mut().enumerate() {
            part(&mut level.size, self.bloom_divisor << i);
        }
    }
}

fn divided(size: (u32, u32), divisor: u32) -> (u32, u32) {
    (
        size.0.div_ceil(divisor).max(1),
        size.1.div_ceil(divisor).max(1),
    )
}

fn bloom_sizes(size: (u32, u32), quality: Quality) -> Vec<(u32, u32)> {
    let (divisor, levels) = quality.bloom();
    (0..levels)
        .map(|i| divided(size, divisor << i))
        .enumerate()
        // The smallest useful level is a few pixels high; the first one must
        // exist for the composition.
        .take_while(|(i, level)| *i == 0 || level.0.min(level.1) >= 4)
        .map(|(_, level)| level)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloom_levels_halve_and_stop_before_vanishing() {
        assert_eq!(
            bloom_sizes((640, 360), Quality::High),
            [(320, 180), (160, 90), (80, 45), (40, 23), (20, 12), (10, 6)]
        );
        assert_eq!(bloom_sizes((2, 2), Quality::High), [(1, 1)]);
        assert_eq!(bloom_sizes((640, 360), Quality::Low).len(), 4);
    }

    #[test]
    fn used_parts_are_mapped_to_texture_coordinates() {
        let whole = Extent::new((200, 100));
        assert_eq!(whole.uniform(), [1.0, 1.0, 199.5 / 200.0, 99.5 / 100.0]);
        let part = Extent {
            full: (200, 100),
            used: (150, 80),
        };
        assert_eq!(part.uniform(), [0.75, 0.8, 149.5 / 200.0, 79.5 / 100.0]);
        assert_eq!(part.texel(), (1.0 / 150.0, 1.0 / 80.0));
    }

    #[test]
    fn compressed_formats_come_in_pairs() {
        for block in [4, 5, 6, 8] {
            assert!(astc_formats(block).is_some());
        }
        assert!(astc_formats(7).is_none());
    }
}
