//! GPU buffers and textures.

use crate::draw_list::MeshInfo;
use crate::environment::{self, EnvironmentMap};
use crate::pipelines::{ColorKind, Formats};
use crate::settings::{OcclusionQuality, Quality};
use crate::{raw, textures};
use anyhow::{Context, Result, ensure};
use bytemuck::Pod;
use pf_scene::{AssetSource, MeshData, TextureId};
use sdl3::gpu::{
    Buffer, BufferRegion, BufferUsageFlags, CompareOp, CopyPass, Device, Filter, SampleCount,
    Sampler, SamplerAddressMode, SamplerCreateInfo, SamplerMipmapMode, Texture, TextureCreateInfo,
    TextureFormat, TextureRegion, TextureTransferInfo, TextureType, TextureUsage, TransferBuffer,
    TransferBufferLocation, TransferBufferUsage,
};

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

/// Uploads one mip of one layer from `offset` bytes into `transfer`.
fn upload_level(
    pass: &CopyPass,
    transfer: &TransferBuffer,
    offset: u32,
    texture: &Texture2d,
    layer: u32,
    mip: u32,
) {
    let (width, height) = (
        (texture.width() >> mip).max(1),
        (texture.height() >> mip).max(1),
    );
    let source = TextureTransferInfo::new()
        .with_transfer_buffer(transfer)
        .with_offset(offset)
        .with_pixels_per_row(width)
        .with_rows_per_layer(height);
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

    /// `None` until something was written.
    pub fn buffer(&self) -> Option<&Buffer> {
        self.storage.as_ref().map(|(buffer, _)| buffer)
    }
}

/// All meshes in one vertex and one index buffer.
pub struct MeshStore {
    pub vertices: Buffer,
    pub indices: Buffer,
    pub meshes: Vec<MeshInfo>,
}

impl MeshStore {
    pub fn new(device: &Device, meshes: &[MeshData]) -> Result<Self> {
        let mut vertices = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut infos = Vec::with_capacity(meshes.len());
        for (number, mesh) in meshes.iter().enumerate() {
            let limit = mesh.vertices.len() as u32;
            ensure!(
                mesh.indices.iter().all(|&i| i < limit),
                "mesh {number} has indices without vertices"
            );
            let vertex_offset = i32::try_from(vertices.len()).context("too many vertices")?;
            let index_offset = u32::try_from(indices.len()).context("too many indices")?;
            infos.push(MeshInfo::new(mesh, vertex_offset, index_offset));
            vertices.extend_from_slice(&mesh.vertices);
            indices.extend_from_slice(&mesh.indices);
        }
        Ok(Self {
            vertices: static_buffer(
                device,
                BufferUsageFlags::VERTEX,
                bytemuck::cast_slice(&vertices),
            )?,
            indices: static_buffer(
                device,
                BufferUsageFlags::INDEX,
                bytemuck::cast_slice(&indices),
            )?,
            meshes: infos,
        })
    }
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
}

impl SurfaceTextures {
    /// `progress` is called often with the finished part of the work.
    pub fn load(
        device: &Device,
        assets: &dyn AssetSource,
        size: u32,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Self> {
        let array = |format| {
            let info = TextureCreateInfo::new()
                .with_type(TextureType::_2DArray)
                .with_format(format)
                .with_usage(TextureUsage::SAMPLER)
                .with_width(size)
                .with_height(size)
                .with_layer_count_or_depth(TextureId::ALL.len() as u32)
                .with_num_levels(textures::mip_levels(size));
            device
                .create_texture(info)
                .context("cannot create a texture array")
        };
        let albedo = array(TextureFormat::R8g8b8a8UnormSrgb)?;
        let surface = array(TextureFormat::R8g8b8a8Unorm)?;
        textures::load_all(assets, size, progress, |layer| {
            let surface_start = layer.albedo.len() as u32;
            let mut data = layer.albedo;
            data.extend_from_slice(&layer.surface);
            let transfer = raw::upload_buffer_with(device, &data)?;
            submit_copies(device, true, |pass| {
                let mut offset = 0;
                for mip in 0..textures::mip_levels(size) {
                    upload_level(pass, &transfer, offset, &albedo, layer.index, mip);
                    upload_level(
                        pass,
                        &transfer,
                        surface_start + offset,
                        &surface,
                        layer.index,
                        mip,
                    );
                    offset += (size >> mip).pow(2) * 4;
                }
            })
        })?;
        Ok(Self {
            albedo,
            surface,
            size,
        })
    }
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
                upload_level(pass, &transfer, offset, &texture, face, mip);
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
        upload_level(pass, &transfer, 0, &texture, 0, 0)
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

/// Depth and normals of the visible surfaces, and the occlusion made from them.
pub struct OcclusionTargets {
    pub size: (u32, u32),
    pub prepass: Texture2d,
    pub depth: Texture2d,
    /// Source and destination of the two blur directions.
    pub occlusion: [Texture2d; 2],
    pub quality: OcclusionQuality,
}

pub struct BloomLevel {
    pub size: (u32, u32),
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
    pub size: (u32, u32),
    pub kind: ColorKind,
    /// Resolved scene colour.
    pub color: Texture2d,
    pub color_multisampled: Option<Texture2d>,
    pub depth: Texture2d,
    pub mask: Texture2d,
    pub occlusion: Option<OcclusionTargets>,
    pub bloom: Vec<BloomLevel>,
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
        let target =
            |size, format, usage, samples| texture_2d(device, size, format, usage, 1, samples);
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
                    size: half,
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
                    size: level,
                    texture: target(level, formats.compact, sampled, single)?,
                });
            }
        }
        Ok(Self {
            size,
            kind: color,
            color: target(size, color.format, sampled, single)?,
            color_multisampled,
            depth: target(
                size,
                formats.depth,
                TextureUsage::DEPTH_STENCIL_TARGET,
                samples,
            )?,
            mask: target(
                if full { size } else { (1, 1) },
                formats.mask,
                sampled,
                single,
            )?,
            occlusion,
            bloom,
        })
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
}
