//! The few SDL GPU calls that the safe `sdl3` wrapper does not cover (or does
//! not cover safely enough). Every `unsafe` block of the crate lives here.

use anyhow::{Context, Result, anyhow, ensure};
use bytemuck::Pod;
use sdl3::VideoSubsystem;
use sdl3::gpu::{
    CommandBuffer, CopyPass, Device, PresentMode, SampleCount, Texture, TextureFormat, TextureType,
    TextureUsage, TransferBuffer, TransferBufferUsage,
};
use sdl3::properties::Properties;
use sdl3::sys;
use sdl3::sys::gpu::{
    SDL_GPUPresentMode, SDL_GPUSampleCount, SDL_GPUTextureFormat, SDL_GPUTextureRegion,
    SDL_GPUTextureTransferInfo, SDL_GPUTextureType,
};
use sdl3::video::Window;
use std::ffi::{CStr, c_char};

/// Opens the GPU, giving up optional features on hardware that lacks them.
/// Returns the device and whether anisotropic filtering is available.
pub fn create_device(video: &VideoSubsystem, debug: bool) -> Result<(Device, bool)> {
    match try_create_device(video, debug, true) {
        Ok(device) => Ok((device, true)),
        Err(first) => {
            log::warn!("no GPU with anisotropic filtering ({first:#}), trying without");
            let device = try_create_device(video, debug, false)
                .context("no usable GPU; the game needs Vulkan or Direct3D 12")?;
            Ok((device, false))
        }
    }
}

fn try_create_device(video: &VideoSubsystem, debug: bool, anisotropy: bool) -> Result<Device> {
    use sys::gpu::*;
    let properties = Properties::new().context("cannot create GPU properties")?;
    let set = |name: *const c_char, value: bool| -> Result<()> {
        // SAFETY: `name` is one of SDL's static NUL-terminated strings and the
        // property group stays alive for the whole function.
        let ok = unsafe { sys::properties::SDL_SetBooleanProperty(properties.raw(), name, value) };
        ensure!(ok, "cannot set GPU property: {}", sdl3::get_error());
        Ok(())
    };
    set(SDL_PROP_GPU_DEVICE_CREATE_DEBUGMODE_BOOLEAN, debug)?;
    set(SDL_PROP_GPU_DEVICE_CREATE_VERBOSE_BOOLEAN, debug)?;
    set(SDL_PROP_GPU_DEVICE_CREATE_SHADERS_SPIRV_BOOLEAN, true)?;
    set(SDL_PROP_GPU_DEVICE_CREATE_SHADERS_DXIL_BOOLEAN, true)?;
    // None of these are used, and requiring them would rule out older phones
    // and integrated graphics.
    set(
        SDL_PROP_GPU_DEVICE_CREATE_FEATURE_CLIP_DISTANCE_BOOLEAN,
        false,
    )?;
    set(
        SDL_PROP_GPU_DEVICE_CREATE_FEATURE_DEPTH_CLAMPING_BOOLEAN,
        false,
    )?;
    set(
        SDL_PROP_GPU_DEVICE_CREATE_FEATURE_INDIRECT_DRAW_FIRST_INSTANCE_BOOLEAN,
        false,
    )?;
    set(
        SDL_PROP_GPU_DEVICE_CREATE_D3D12_ALLOW_FEWER_RESOURCE_SLOTS_BOOLEAN,
        true,
    )?;
    set(
        SDL_PROP_GPU_DEVICE_CREATE_FEATURE_ANISOTROPY_BOOLEAN,
        anisotropy,
    )?;
    Device::new_with_properties(video, properties).context("cannot create a GPU device")
}

/// Name of the backend, for example `vulkan` or `direct3d12`.
pub fn driver_name(device: &Device) -> String {
    // SAFETY: the device is alive; SDL returns NULL or a static string.
    let name = unsafe { sys::gpu::SDL_GetGPUDeviceDriver(device.raw()) };
    if name.is_null() {
        return "unknown".to_owned();
    }
    // SAFETY: checked for NULL above, and the string is NUL-terminated.
    unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

/// Properties of the device that tell what it is, as the driver words them.
pub fn device_words(device: &Device) -> [String; 2] {
    use sys::gpu::{SDL_PROP_GPU_DEVICE_DRIVER_NAME_STRING, SDL_PROP_GPU_DEVICE_NAME_STRING};
    [
        SDL_PROP_GPU_DEVICE_NAME_STRING,
        SDL_PROP_GPU_DEVICE_DRIVER_NAME_STRING,
    ]
    .map(|name| {
        // SAFETY: the device is alive and owns the property group, which SDL
        // answers with 0 if there is none; looking that up is allowed. `name`
        // is a static NUL-terminated string, and so is the default.
        let text = unsafe {
            let group = sys::gpu::SDL_GetGPUDeviceProperties(device.raw());
            sys::properties::SDL_GetStringProperty(group, name, c"".as_ptr())
        };
        if text.is_null() {
            return String::new();
        }
        // SAFETY: checked for NULL above. The text is NUL-terminated, belongs
        // to the property group and is copied before anything can change it.
        unsafe { CStr::from_ptr(text) }
            .to_string_lossy()
            .into_owned()
    })
}

pub fn supports_format(
    device: &Device,
    format: TextureFormat,
    kind: TextureType,
    usage: TextureUsage,
) -> bool {
    // SAFETY: plain query on a live device with valid enumeration values.
    unsafe {
        sys::gpu::SDL_GPUTextureSupportsFormat(
            device.raw(),
            SDL_GPUTextureFormat(format as i32),
            SDL_GPUTextureType(kind as i32),
            usage.0,
        )
    }
}

pub fn supports_samples(device: &Device, format: TextureFormat, samples: SampleCount) -> bool {
    // SAFETY: plain query on a live device with valid enumeration values.
    unsafe {
        sys::gpu::SDL_GPUTextureSupportsSampleCount(
            device.raw(),
            SDL_GPUTextureFormat(format as i32),
            SDL_GPUSampleCount(samples as i32),
        )
    }
}

/// Bytes of one level with `layers` layers, packed without padding.
pub fn level_bytes(format: TextureFormat, width: u32, height: u32, layers: u32) -> u32 {
    // SAFETY: a pure function of numbers with a valid enumeration value.
    unsafe {
        sys::gpu::SDL_CalculateGPUTextureFormatSize(
            SDL_GPUTextureFormat(format as i32),
            width,
            height,
            layers,
        )
    }
}

/// Fills all mip levels from the first one.
pub fn generate_mipmaps(commands: &CommandBuffer, texture: &Texture<'static>) {
    if texture.num_levels() > 1 {
        // SAFETY: called outside of any pass with a live command buffer and a
        // texture that has more than one level. SDL keeps the texture alive
        // until the commands have run.
        unsafe { sys::gpu::SDL_GenerateMipmapsForGPUTexture(commands.raw(), texture.raw()) }
    }
}

/// Creates an upload buffer holding a copy of `data`.
pub fn upload_buffer_with(device: &Device, data: &[u8]) -> Result<TransferBuffer> {
    let size = u32::try_from(data.len()).context("upload is too large")?;
    let transfer = device
        .create_transfer_buffer()
        .with_usage(TransferBufferUsage::UPLOAD)
        .with_size(size.max(4))
        .build()?;
    write_transfer(device, &transfer, data, false)?;
    Ok(transfer)
}

/// Copies `data` to the start of an upload buffer. With `cycle` a buffer that
/// is still in use by the GPU is swapped for a fresh one instead of waiting.
pub fn write_transfer<T: Pod>(
    device: &Device,
    transfer: &TransferBuffer,
    data: &[T],
    cycle: bool,
) -> Result<()> {
    let bytes: &[u8] = bytemuck::cast_slice(data);
    ensure!(
        bytes.len() <= transfer.len() as usize,
        "upload does not fit its transfer buffer"
    );
    // SAFETY: both handles are alive, and the pointer is checked before use.
    // The mapping covers `transfer.len()` bytes, which is at least the size of
    // `bytes`, and is released before anything else touches the buffer.
    unsafe {
        let mapped = sys::gpu::SDL_MapGPUTransferBuffer(device.raw(), transfer.raw(), cycle);
        ensure!(
            !mapped.is_null(),
            "cannot map upload memory: {}",
            sdl3::get_error()
        );
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), mapped.cast::<u8>(), bytes.len());
        sys::gpu::SDL_UnmapGPUTransferBuffer(device.raw(), transfer.raw());
    }
    Ok(())
}

/// Reads back mip 0 of a single-layer texture with four bytes per pixel.
/// Consumes the command buffer and waits for the GPU.
pub fn download_rgba8(
    device: &Device,
    commands: CommandBuffer,
    texture: &Texture<'static>,
) -> Result<Vec<u8>> {
    let size = texture.width() * texture.height() * 4;
    let transfer = device
        .create_transfer_buffer()
        .with_usage(TransferBufferUsage::DOWNLOAD)
        .with_size(size)
        .build()?;
    let pass: CopyPass = device.begin_copy_pass(&commands)?;
    let source = SDL_GPUTextureRegion {
        texture: texture.raw(),
        w: texture.width(),
        h: texture.height(),
        d: 1,
        ..Default::default()
    };
    let destination = SDL_GPUTextureTransferInfo {
        transfer_buffer: transfer.raw(),
        ..Default::default()
    };
    // SAFETY: the copy pass is open, the region covers exactly the texture and
    // the transfer buffer was created with the size of the packed result.
    unsafe { sys::gpu::SDL_DownloadFromGPUTexture(pass.raw(), &source, &destination) };
    device.end_copy_pass(pass);
    let fence = commands.submit_and_acquire_fence(device)?;
    device.wait_fences(true, &[fence])?;
    // SAFETY: the fence guarantees that the GPU finished writing; the mapping
    // is checked, spans `size` bytes and is released after copying from it.
    unsafe {
        let mapped = sys::gpu::SDL_MapGPUTransferBuffer(device.raw(), transfer.raw(), false);
        ensure!(
            !mapped.is_null(),
            "cannot map download memory: {}",
            sdl3::get_error()
        );
        let data = std::slice::from_raw_parts(mapped.cast::<u8>(), size as usize).to_vec();
        sys::gpu::SDL_UnmapGPUTransferBuffer(device.raw(), transfer.raw());
        Ok(data)
    }
}

/// A window whose swapchain is managed by the device. Releases the window
/// when dropped, so it must be dropped before the device.
pub struct WindowBinding {
    device: Device,
    window: Window,
    claimed: bool,
}

impl WindowBinding {
    pub fn new(device: &Device, window: &Window) -> Result<Self> {
        let mut binding = Self {
            device: device.clone(),
            window: window.clone(),
            claimed: false,
        };
        binding.claim()?;
        Ok(binding)
    }

    fn claim(&mut self) -> Result<()> {
        // SAFETY: both handles are kept alive by this struct.
        let ok =
            unsafe { sys::gpu::SDL_ClaimWindowForGPUDevice(self.device.raw(), self.window.raw()) };
        self.claimed = ok;
        if ok {
            Ok(())
        } else {
            Err(anyhow!(
                "cannot use the window for GPU rendering: {}",
                sdl3::get_error()
            ))
        }
    }

    fn release(&mut self) {
        if self.claimed {
            // SAFETY: the window was claimed by this device and both are alive.
            unsafe {
                sys::gpu::SDL_ReleaseWindowFromGPUDevice(self.device.raw(), self.window.raw())
            };
            self.claimed = false;
        }
    }

    /// Rebuilds the swapchain from scratch after an unrecoverable error.
    pub fn reclaim(&mut self) -> Result<()> {
        self.release();
        self.claim()
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    pub fn is_claimed(&self) -> bool {
        self.claimed
    }

    /// Tearing-free presentation, or the lowest latency mode available.
    pub fn set_vsync(&self, vsync: bool) -> Result<()> {
        let supported = |mode: PresentMode| {
            // SAFETY: query on a live device and a window claimed by it.
            unsafe {
                sys::gpu::SDL_WindowSupportsGPUPresentMode(
                    self.device.raw(),
                    self.window.raw(),
                    SDL_GPUPresentMode(mode as i32),
                )
            }
        };
        let mode = if vsync {
            PresentMode::Vsync
        } else {
            [PresentMode::Mailbox, PresentMode::Immediate]
                .into_iter()
                .find(|m| supported(*m))
                .unwrap_or_default()
        };
        self.device.set_swapchain_parameters(
            &self.window,
            mode,
            sdl3::gpu::SwapchainComposition::Sdr,
        )?;
        Ok(())
    }
}

impl Drop for WindowBinding {
    fn drop(&mut self) {
        self.release();
    }
}
