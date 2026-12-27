//! Frame orchestration.

use crate::draw_list::{Batch, Blended, Detail, DrawList, same_shapes};
use crate::environment::{self, EnvironmentMap};
use crate::geometry::{IndexRange, MeshInfo, PackedPosition, PackedSurface, Ranges};
use crate::gpu::Gpu;
use crate::pipelines::{
    ColorKind, Formats, OutputPipelines, ScenePipelines, ShaderLoader, SharedPipelines,
};
use crate::raw::{self, WindowBinding};
use crate::resources::{
    BloomLevel, Extent, MeshStore, OcclusionTargets, Samplers, StreamBuffer, SurfaceTextures,
    Targets, Texture2d, ViewKind, environment_texture, texture_2d, texture_from_pixels,
};
use crate::settings::{Quality, Settings};
use crate::shadow::ShadowFit;
use crate::uniforms::*;
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use pf_scene::ui::{
    AtlasUpdate, FONT_ATLAS_SIZE, ICON_ATLAS_COLUMNS, PICTURE_ATLAS_COLUMNS, PICTURE_ATLAS_ROWS,
    PICTURE_COUNT, PICTURE_SIZE,
};
use pf_scene::{AssetSource, ClipRect, MeshData, Scene, Shading, UiFrame, WALL_Z};
use sdl3::VideoSubsystem;
use sdl3::gpu::{
    BufferBinding, BufferUsageFlags, ColorTargetInfo, CommandBuffer, DepthStencilTargetInfo,
    Device, GraphicsPipeline, LoadOp, RenderPass, SampleCount, Sampler, StoreOp, Texture,
    TextureFormat, TextureRegion, TextureSamplerBinding, TextureTransferInfo, TextureType,
    TextureUsage, Viewport,
};
use sdl3::pixels::Color;
use sdl3::rect::Rect;
use sdl3::video::Window;
use std::cell::Cell;
use std::time::Instant;

/// Side of one icon in the icon atlas, in pixels.
pub const ICON_CELL: u32 = 192;
/// Icons are rendered larger and scaled down for extra antialiasing.
const ICON_SUPERSAMPLING: u32 = 2;
/// Three halvings still leave the transparent border of every icon intact.
const ICON_MIP_LEVELS: u32 = 4;
/// Brings the scene units to a pleasant brightness at `exposure = 1`.
const BASE_EXPOSURE: f32 = 1.0;
/// Range of the ambient occlusion in metres.
const OCCLUSION_RADIUS: f32 = 0.45;
const BLOOM_THRESHOLD: f32 = 1.1;
const BLOOM_STRENGTH: f32 = 0.10;
/// Shader clock used for captures and icons, so that they are reproducible.
const STILL_TIME: f32 = 7.3;
/// After this many failed frames the swapchain is rebuilt from scratch.
const FAILURES_BEFORE_RECLAIM: u32 = 3;
/// Size of a vertex in both streams.
const VERTEX_BYTES: usize = size_of::<PackedPosition>() + size_of::<PackedSurface>();
/// Smallest value of [`Renderer::set_dynamic_scale`].
const MIN_DYNAMIC_SCALE: f32 = 0.6;

/// Draws scenes and interfaces. See the crate documentation for units.
pub struct Renderer {
    // Fields are dropped in order and the window must be released first.
    window: Option<WindowBinding>,
    gpu: Gpu,
    settings: Settings,
    dynamic_scale: f32,
    anisotropy_supported: bool,
    formats: Formats,
    shared: SharedPipelines,
    /// Colour buffer of the current quality.
    scene_kind: ColorKind,
    scene_pipelines: ScenePipelines,
    /// Icons need transparency, so they have their own unless the scene is
    /// drawn in the same format.
    icon_pipelines: Option<(ColorKind, ScenePipelines)>,
    /// Work of the last view, see [`Self::stats`].
    stats: Cell<FrameStats>,
    /// For the swapchain format, if there is a window, and for captures.
    outputs: Vec<OutputPipelines>,
    samplers: Samplers,
    meshes: MeshStore,
    textures: SurfaceTextures,
    environment: EnvironmentMap,
    environment_texture: Texture2d,
    shadow_map: Texture2d,
    /// One transparent black pixel, bound wherever a map is not available.
    empty: Texture2d,
    font_atlas: Texture2d,
    icon_atlas: Option<Texture2d>,
    picture_atlas: Option<Texture2d>,
    targets: Option<Targets>,
    list: DrawList,
    /// What the shadow map and `targets` still show, with the list that it
    /// was drawn from.
    drawn: Option<Drawn>,
    drawn_list: DrawList,
    instance_buffer: StreamBuffer,
    sprite_buffer: StreamBuffer,
    ui_buffer: StreamBuffer,
    start: Instant,
    failures: u32,
    device: Device,
}

/// Work that one view gives to the GPU.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStats {
    pub passes: u32,
    /// Draws of meshes; full screen passes, sprites and the interface add a
    /// few more.
    pub draw_calls: u32,
    /// Triangles of all mesh passes together.
    pub triangles: u64,
    /// What the passes write to memory, without multisampled and depth
    /// buffers that never leave the tile memory of a phone.
    pub written_bytes: u64,
    /// What the mesh passes read at least: every vertex of a draw once.
    pub vertex_bytes: u64,
    /// Instances, sprites and interface quads sent to the GPU.
    pub uploaded_bytes: u64,
    /// Time that the processor needed to prepare and record the view.
    pub record_micros: u32,
}

/// Memory of the GPU in bytes, without what the driver adds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryStats {
    /// The surface textures, the only ones that depend on the quality.
    pub textures: u64,
    pub meshes: u64,
    /// Render targets of the window and the shadow map.
    pub targets: u64,
}

/// Everything besides the draw list that decides what a view looks like.
#[derive(Clone, Copy, PartialEq)]
struct Drawn {
    camera: Mat4,
    light: Mat4,
    size: Extent,
    /// With the time left out.
    frame: FrameUniforms,
    background: Vec3,
    exposure: f32,
}

/// Which passes have to be drawn again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stale {
    instances: bool,
    shadow: bool,
    prepass: bool,
    /// Scene, bloom and outline mask.
    scene: bool,
}

impl Stale {
    const ALL: Self = Self {
        instances: true,
        shadow: true,
        prepass: true,
        scene: true,
    };

    /// Compares a view with the last one.
    fn since(old: (&Drawn, &DrawList), new: (&Drawn, &DrawList)) -> Self {
        let (was, is) = (old.0, new.0);
        let (old, new) = (old.1, new.1);
        let same = |a: &[Batch], b: &[Batch]| same_shapes((a, &old.instances), (b, &new.instances));
        Self {
            instances: old.instances != new.instances,
            shadow: was.light != is.light || !same(&old.casters, &new.casters),
            prepass: was.camera != is.camera
                || was.size != is.size
                || !same(&old.solid, &new.solid),
            // Sprites move by themselves.
            scene: was != is || old != new || !new.sprites.is_empty(),
        }
    }
}

/// Per-view values shared by the passes.
struct FrameData {
    camera: VertexUniforms,
    light: VertexUniforms,
    frame: FrameUniforms,
    view: Mat4,
    /// Tangents of half the field of view.
    tangent: (f32, f32),
}

/// Where and how the finished image is written.
struct Output<'a> {
    texture: &'a Texture<'a>,
    size: (u32, u32),
    /// Position of the image inside the texture.
    viewport: (u32, u32),
    format: TextureFormat,
    load: LoadOp,
    keep_alpha: bool,
}

/// Draws a plain interface while the renderer is still loading.
pub struct Splash<'a> {
    /// Finished part of the work, from 0 to 1.
    pub progress: f32,
    device: &'a Device,
    window: Option<&'a WindowBinding>,
    pipelines: &'a OutputPipelines,
    font_atlas: &'a Texture2d,
    empty: &'a Texture2d,
    sampler: &'a Sampler,
    quads: StreamBuffer,
}

impl Splash<'_> {
    /// Shows `ui` on black. Use the same interface for the finished renderer:
    /// glyphs that were sent once are kept.
    pub fn draw(&mut self, ui: &UiFrame) -> Result<()> {
        let Some(window) = self.window else {
            return Ok(());
        };
        let commands = self.device.acquire_command_buffer()?;
        let swapchain = commands.wait_and_acquire_swapchain_texture(window.window());
        let result = match &swapchain {
            Ok(Some(target)) => self.record(&commands, Some(target), ui),
            _ => self.record(&commands, None, ui),
        };
        drop(swapchain);
        // An acquired image must be submitted even if recording failed.
        commands.submit()?;
        result
    }

    fn record(
        &mut self,
        commands: &CommandBuffer,
        target: Option<&Texture>,
        ui: &UiFrame,
    ) -> Result<()> {
        self.quads.write(self.device, &ui.quads)?;
        let streams = [&mut self.quads];
        copy_interface(self.device, commands, streams, self.font_atlas, ui)?;
        let Some(target) = target else {
            return Ok(());
        };
        let size = (target.width(), target.height());
        let color = ColorTargetInfo::default()
            .with_texture(target)
            .with_load_op(LoadOp::CLEAR)
            .with_clear_color(Color::RGBA(0, 0, 0, 255))
            .with_store_op(StoreOp::STORE);
        let pass = self.device.begin_render_pass(commands, &[color], None)?;
        draw_interface(
            commands,
            &pass,
            &self.pipelines.ui,
            &self.quads,
            [self.font_atlas, self.empty, self.empty],
            self.sampler,
            ui,
            size,
        );
        self.device.end_render_pass(pass);
        Ok(())
    }
}

impl Renderer {
    /// Creates a renderer that presents into `window`.
    pub fn new(
        video: &VideoSubsystem,
        window: &Window,
        assets: &dyn AssetSource,
        meshes: &[MeshData],
        settings: Settings,
    ) -> Result<Self> {
        Self::create(
            video,
            Some(window),
            assets,
            meshes,
            &|_| settings,
            &mut |_| {},
        )
    }

    /// Like [`Self::new`], but calls `progress` every few milliseconds, so that
    /// the window can stay responsive and show a [`Splash`] meanwhile.
    /// `settings` may depend on what the picture is drawn with.
    pub fn with_progress(
        video: &VideoSubsystem,
        window: &Window,
        assets: &dyn AssetSource,
        meshes: &[MeshData],
        settings: &dyn Fn(&Gpu) -> Settings,
        progress: &mut dyn FnMut(&mut Splash),
    ) -> Result<Self> {
        Self::create(video, Some(window), assets, meshes, settings, progress)
    }

    /// Creates a renderer without a window; only [`Self::capture`] and
    /// [`Self::render_icons`] produce images. Works with SDL's `offscreen`
    /// video driver.
    pub fn headless(
        video: &VideoSubsystem,
        assets: &dyn AssetSource,
        meshes: &[MeshData],
        settings: Settings,
    ) -> Result<Self> {
        Self::create(video, None, assets, meshes, &|_| settings, &mut |_| {})
    }

    fn create(
        video: &VideoSubsystem,
        window: Option<&Window>,
        assets: &dyn AssetSource,
        meshes: &[MeshData],
        settings: &dyn Fn(&Gpu) -> Settings,
        progress: &mut dyn FnMut(&mut Splash),
    ) -> Result<Self> {
        let debug = std::env::var_os("PF_GPU_DEBUG").is_some_and(|v| v != "0" && !v.is_empty());
        let (device, anisotropy_supported) = raw::create_device(video, debug)?;
        let gpu = Gpu::of(&device);
        let settings = settings(&gpu).sanitised();
        let window = window.map(|w| WindowBinding::new(&device, w)).transpose()?;
        if let Some(window) = &window {
            window.set_vsync(settings.vsync)?;
        }
        let formats = choose_formats(&device)?;
        let scene_kind = choose_color(&device, &formats, settings.quality);
        log::info!(
            "rendering with {} on {}{} at {:?} quality, {:?}",
            raw::driver_name(&device),
            gpu.name,
            if gpu.is_software { " (software)" } else { "" },
            settings.quality,
            scene_kind.samples
        );
        log::debug!("{scene_kind:?}, {formats:?}");

        let loader = ShaderLoader {
            device: &device,
            assets,
        };
        let mut outputs = vec![OutputPipelines::new(&loader, TextureFormat::R8g8b8a8Unorm)?];
        if let Some(window) = &window {
            let format = device.get_swapchain_texture_format(window.window());
            if format != TextureFormat::R8g8b8a8Unorm {
                outputs.push(OutputPipelines::new(&loader, format)?);
            }
        }
        let font_pixels = vec![0; (FONT_ATLAS_SIZE * FONT_ATLAS_SIZE) as usize];
        let font_atlas = texture_from_pixels(
            &device,
            (FONT_ATLAS_SIZE, FONT_ATLAS_SIZE),
            TextureFormat::R8Unorm,
            &font_pixels,
        )?;
        let empty = texture_from_pixels(&device, (1, 1), TextureFormat::R8g8b8a8Unorm, &[0; 4])?;
        let samplers = samplers_for(&device, settings.quality, anisotropy_supported)?;
        let mut splash = Splash {
            progress: 0.0,
            device: &device,
            window: window.as_ref(),
            pipelines: outputs.last().context("there is no output")?,
            font_atlas: &font_atlas,
            empty: &empty,
            sampler: &samplers.linear,
            quads: StreamBuffer::new(BufferUsageFlags::VERTEX),
        };
        let mut reached = |part: f32| {
            splash.progress = part;
            progress(&mut splash);
        };
        reached(0.05);
        let shared = SharedPipelines::new(&loader, &formats)?;
        reached(0.15);
        let scene_pipelines = ScenePipelines::new(&loader, &formats, settings.quality, scene_kind)?;
        let icon_pipelines = icon_pipelines_for(&loader, &formats, settings.quality, scene_kind)?;
        reached(0.3);

        let environment = assets
            .read(environment::ASSET_PATH)
            .and_then(|bytes| EnvironmentMap::parse(&bytes))
            .unwrap_or_else(|error| {
                log::warn!("using the built-in environment: {error:#}");
                EnvironmentMap::procedural()
            });
        let meshes = MeshStore::new(&device, meshes)?;
        reached(0.35);
        let textures = SurfaceTextures::load(
            &device,
            &gpu,
            assets,
            settings.quality.texture_size(),
            &mut |part| reached(0.35 + 0.65 * part),
        )?;

        Ok(Self {
            window,
            gpu,
            settings,
            dynamic_scale: 1.0,
            anisotropy_supported,
            formats,
            shared,
            scene_kind,
            scene_pipelines,
            icon_pipelines,
            stats: Cell::default(),
            outputs,
            samplers,
            meshes,
            textures,
            environment_texture: environment_texture(&device, &environment)?,
            environment,
            shadow_map: shadow_texture(&device, &formats, settings.quality)?,
            empty,
            font_atlas,
            icon_atlas: None,
            picture_atlas: None,
            targets: None,
            list: DrawList::default(),
            drawn: None,
            drawn_list: DrawList::default(),
            instance_buffer: StreamBuffer::new(BufferUsageFlags::VERTEX),
            sprite_buffer: StreamBuffer::new(BufferUsageFlags::VERTEX),
            ui_buffer: StreamBuffer::new(BufferUsageFlags::VERTEX),
            start: Instant::now(),
            failures: 0,
            device,
        })
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// What the picture is drawn with.
    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// Name of the graphics backend, for example `vulkan` or `direct3d12`.
    pub fn driver_name(&self) -> String {
        raw::driver_name(&self.device)
    }

    /// Applies new settings. Changing to or from [`Quality::Low`] reloads the
    /// textures, which takes a moment. On an error the old settings stay.
    pub fn set_settings(&mut self, settings: Settings, assets: &dyn AssetSource) -> Result<()> {
        let settings = settings.sanitised();
        if settings.quality != self.settings.quality {
            let quality = settings.quality;
            let kind = choose_color(&self.device, &self.formats, quality);
            let loader = ShaderLoader {
                device: &self.device,
                assets,
            };
            let pipelines = ScenePipelines::new(&loader, &self.formats, quality, kind)?;
            let icon_pipelines = icon_pipelines_for(&loader, &self.formats, quality, kind)?;
            let samplers = samplers_for(&self.device, quality, self.anisotropy_supported)?;
            let shadow_map = shadow_texture(&self.device, &self.formats, quality)?;
            if self.textures.size != quality.texture_size() {
                self.textures = SurfaceTextures::load(
                    &self.device,
                    &self.gpu,
                    assets,
                    quality.texture_size(),
                    &mut |_| {},
                )?;
            }
            self.scene_pipelines = pipelines;
            self.icon_pipelines = icon_pipelines;
            self.samplers = samplers;
            self.shadow_map = shadow_map;
            self.scene_kind = kind;
            self.targets = None;
        }
        if settings.vsync != self.settings.vsync
            && let Some(window) = &self.window
        {
            window.set_vsync(settings.vsync)?;
        }
        self.settings = settings;
        Ok(())
    }

    /// Draws the 3D view with a part of the resolution that the settings give,
    /// from 0.6 to 1 in each direction, until the next call. Unlike a change of
    /// the settings this costs nothing, so it may be called for every frame to
    /// keep up with the screen. The interface stays sharp, and icons and
    /// pictures are not affected.
    pub fn set_dynamic_scale(&mut self, scale: f32) {
        self.dynamic_scale = if scale.is_finite() {
            scale.clamp(MIN_DYNAMIC_SCALE, 1.0)
        } else {
            1.0
        };
    }

    /// Draws one frame into the window and returns whether it gets there. Frames
    /// are skipped without an error while the window is minimised or hidden. An
    /// error may pass when the window gets a new surface, so only many in a row
    /// mean that the graphics device is lost.
    pub fn render(&mut self, scene: &Scene, ui: &UiFrame) -> Result<bool> {
        let Some(binding) = &mut self.window else {
            return self.skip_frame(ui).map(|()| false);
        };
        if !binding.is_claimed() || self.failures >= FAILURES_BEFORE_RECLAIM {
            self.failures = 0;
            if let Err(error) = binding
                .reclaim()
                .and_then(|()| binding.set_vsync(self.settings.vsync))
            {
                self.skip_frame(ui)?;
                return Err(error.context("the window is not ready"));
            }
        }
        let window = binding.window().clone();

        let commands = self.device.acquire_command_buffer()?;
        let result = match commands.wait_and_acquire_swapchain_texture(&window) {
            Ok(Some(swapchain)) => {
                self.failures = 0;
                let size = (swapchain.width(), swapchain.height());
                let format = self.device.get_swapchain_texture_format(&window);
                let output = Output {
                    texture: &swapchain,
                    size,
                    viewport: (0, 0),
                    format,
                    load: LoadOp::DONT_CARE,
                    keep_alpha: false,
                };
                self.draw_main_view(&commands, scene, ui, &output)
                    .map(|()| true)
            }
            Ok(None) => self.upload_interface(&commands, ui).map(|()| false),
            Err(error) => {
                self.failures += 1;
                let error = anyhow::Error::from(error).context("cannot get an image to draw to");
                self.upload_interface(&commands, ui).and(Err(error))
            }
        };
        // An acquired image must be submitted even if recording failed.
        if let Err(error) = commands.submit() {
            // Nothing that was recorded reached the GPU.
            self.drawn = None;
            return Err(error.into());
        }
        result
    }

    fn draw_main_view(
        &mut self,
        commands: &CommandBuffer,
        scene: &Scene,
        ui: &UiFrame,
        output: &Output,
    ) -> Result<()> {
        let size = self.settings.scaled(output.size.0, output.size.1);
        let mut targets = match self.targets.take() {
            Some(targets) if targets.size.full == size && targets.kind == self.scene_kind => {
                targets
            }
            // Free the old set before allocating a new one.
            old => {
                drop(old);
                self.drawn = None;
                let quality = self.settings.quality;
                Targets::new(
                    &self.device,
                    &self.formats,
                    quality,
                    self.scene_kind,
                    size,
                    ViewKind::Full,
                )?
            }
        };
        targets.set_scale(self.dynamic_scale);
        // Wraps after an hour, before the noise in the shaders loses precision.
        let time = (self.start.elapsed().as_secs_f64() % 3600.0) as f32;
        let result = self.draw_view(commands, scene, ui, &targets, output, time);
        self.targets = Some(targets);
        result
    }

    /// Keeps the font atlas complete although nothing is drawn.
    fn skip_frame(&mut self, ui: &UiFrame) -> Result<()> {
        if ui.atlas_updates.is_empty() {
            return Ok(());
        }
        let commands = self.device.acquire_command_buffer()?;
        let result = self.upload_interface(&commands, ui);
        commands.submit()?;
        result
    }

    /// Renders `scene` and `ui` into an image of `width` by `height` pixels.
    pub fn capture(
        &mut self,
        scene: &Scene,
        ui: &UiFrame,
        width: u32,
        height: u32,
    ) -> Result<image::RgbaImage> {
        ensure!(
            (1..=8192).contains(&width) && (1..=8192).contains(&height),
            "cannot capture {width}x{height} pixels"
        );
        let format = TextureFormat::R8g8b8a8Unorm;
        let usage = TextureUsage::COLOR_TARGET | TextureUsage::SAMPLER;
        let image = texture_2d(
            &self.device,
            (width, height),
            format,
            usage,
            1,
            SampleCount::NoMultiSampling,
        )?;
        let size = self.settings.scaled(width, height);
        let quality = self.settings.quality;
        let mut targets = Targets::new(
            &self.device,
            &self.formats,
            quality,
            self.scene_kind,
            size,
            ViewKind::Full,
        )?;
        targets.set_scale(self.dynamic_scale);
        let commands = self.device.acquire_command_buffer()?;
        let output = Output {
            texture: &image,
            size: (width, height),
            viewport: (0, 0),
            format,
            load: LoadOp::DONT_CARE,
            keep_alpha: false,
        };
        if let Err(error) = self.draw_still(&commands, scene, ui, &targets, &output) {
            commands.cancel();
            return Err(error);
        }
        if std::env::var_os("PF_GPU_STATS").is_some() {
            log::info!("{}x{}: {:?}", size.0, size.1, self.stats());
        }
        let pixels = raw::download_rgba8(&self.device, commands, &image)?;
        image::RgbaImage::from_raw(width, height, pixels)
            .context("the captured image has the wrong size")
    }

    /// Renders every scene into the icon atlas cell with the same number. The
    /// background stays transparent. Can be called again to replace all icons.
    pub fn render_icons(&mut self, icons: &[Scene]) -> Result<()> {
        let capacity = (ICON_ATLAS_COLUMNS * ICON_ATLAS_COLUMNS) as usize;
        ensure!(
            icons.len() <= capacity,
            "{} icons do not fit into the atlas of {capacity}",
            icons.len()
        );
        let format = TextureFormat::R8g8b8a8Unorm;
        let usage = TextureUsage::COLOR_TARGET | TextureUsage::SAMPLER;
        let side = ICON_CELL * ICON_ATLAS_COLUMNS;
        let single = SampleCount::NoMultiSampling;
        let atlas = texture_2d(
            &self.device,
            (side, side),
            format,
            usage,
            ICON_MIP_LEVELS,
            single,
        )?;
        let cell = ICON_CELL * ICON_SUPERSAMPLING;
        let targets = Targets::new(
            &self.device,
            &self.formats,
            self.settings.quality,
            self.icon_kind(),
            (cell, cell),
            ViewKind::Icon,
        )?;

        self.clear_atlas(&atlas)?;

        let empty_ui = UiFrame::default();
        for (index, scene) in (0..).zip(icons) {
            let output = Output {
                texture: &atlas,
                size: (ICON_CELL, ICON_CELL),
                viewport: (
                    index % ICON_ATLAS_COLUMNS * ICON_CELL,
                    index / ICON_ATLAS_COLUMNS * ICON_CELL,
                ),
                format,
                load: LoadOp::LOAD,
                keep_alpha: true,
            };
            let commands = self.device.acquire_command_buffer()?;
            if let Err(error) = self.draw_still(&commands, scene, &empty_ui, &targets, &output) {
                commands.cancel();
                return Err(error);
            }
            commands.submit()?;
        }
        let commands = self.device.acquire_command_buffer()?;
        raw::generate_mipmaps(&commands, &atlas);
        commands.submit()?;
        self.icon_atlas = Some(atlas);
        Ok(())
    }

    fn icon_kind(&self) -> ColorKind {
        self.icon_pipelines
            .as_ref()
            .map_or(self.scene_kind, |(kind, _)| *kind)
    }

    /// Makes a new atlas transparent; its memory starts undefined.
    fn clear_atlas(&self, atlas: &Texture2d) -> Result<()> {
        let commands = self.device.acquire_command_buffer()?;
        let info = ColorTargetInfo::default()
            .with_texture(atlas)
            .with_load_op(LoadOp::CLEAR)
            .with_clear_color(Color::RGBA(0, 0, 0, 0))
            .with_store_op(StoreOp::STORE);
        match self.device.begin_render_pass(&commands, &[info], None) {
            Ok(pass) => self.device.end_render_pass(pass),
            Err(error) => {
                commands.cancel();
                return Err(error.into());
            }
        }
        commands.submit()?;
        Ok(())
    }

    /// Renders `scene` into a cell of the picture atlas, for thumbnails that
    /// the interface shows with [`pf_scene::UiTexture::Picture`].
    pub fn render_picture(&mut self, index: u32, scene: &Scene) -> Result<()> {
        ensure!(index < PICTURE_COUNT, "there is no picture {index}");
        let format = TextureFormat::R8g8b8a8Unorm;
        let atlas = match self.picture_atlas.take() {
            Some(atlas) => atlas,
            None => {
                let size = (
                    PICTURE_SIZE.0 * PICTURE_ATLAS_COLUMNS,
                    PICTURE_SIZE.1 * PICTURE_ATLAS_ROWS,
                );
                let usage = TextureUsage::COLOR_TARGET | TextureUsage::SAMPLER;
                let single = SampleCount::NoMultiSampling;
                let atlas = texture_2d(&self.device, size, format, usage, 1, single)?;
                self.clear_atlas(&atlas)?;
                atlas
            }
        };
        let result = self.draw_picture(&atlas, format, index, scene);
        self.picture_atlas = Some(atlas);
        result
    }

    fn draw_picture(
        &mut self,
        atlas: &Texture2d,
        format: TextureFormat,
        index: u32,
        scene: &Scene,
    ) -> Result<()> {
        let targets = Targets::new(
            &self.device,
            &self.formats,
            self.settings.quality,
            self.scene_kind,
            (
                PICTURE_SIZE.0 * ICON_SUPERSAMPLING,
                PICTURE_SIZE.1 * ICON_SUPERSAMPLING,
            ),
            ViewKind::Full,
        )?;
        let output = Output {
            texture: atlas,
            size: PICTURE_SIZE,
            viewport: (
                index % PICTURE_ATLAS_COLUMNS * PICTURE_SIZE.0,
                index / PICTURE_ATLAS_COLUMNS * PICTURE_SIZE.1,
            ),
            format,
            load: LoadOp::LOAD,
            keep_alpha: false,
        };
        let commands = self.device.acquire_command_buffer()?;
        let ui = UiFrame::default();
        if let Err(error) = self.draw_still(&commands, scene, &ui, &targets, &output) {
            commands.cancel();
            return Err(error);
        }
        commands.submit()?;
        Ok(())
    }

    /// Records a view that has nothing to do with the last or the next one.
    fn draw_still(
        &mut self,
        commands: &CommandBuffer,
        scene: &Scene,
        ui: &UiFrame,
        targets: &Targets,
        output: &Output,
    ) -> Result<()> {
        self.drawn = None;
        let result = self.draw_view(commands, scene, ui, targets, output, STILL_TIME);
        self.drawn = None;
        result
    }

    /// Records the passes for one view, except for those whose results from the
    /// last view are still right. That needs the same `targets` as before, or
    /// `drawn` has to be reset.
    fn draw_view(
        &mut self,
        commands: &CommandBuffer,
        scene: &Scene,
        ui: &UiFrame,
        targets: &Targets,
        output: &Output,
        time: f32,
    ) -> Result<()> {
        let began = Instant::now();
        self.stats.set(FrameStats::default());
        let data = self.frame_data(scene, targets, time);
        std::mem::swap(&mut self.list, &mut self.drawn_list);
        self.list.build(
            scene,
            &self.meshes.meshes,
            &data.camera.view_projection,
            &data.light.view_projection,
            Detail {
                // Not what is drawn right now, or shapes would keep changing.
                scale: targets.size.full.1 as f32 * 0.5 / data.tangent.1,
                fine_from: self.settings.quality.fine_meshes_from(),
            },
        );
        let exposure = scene.environment.exposure * BASE_EXPOSURE;
        let mut frame = data.frame;
        frame.camera_position[3] = 0.0;
        let drawn = Drawn {
            camera: data.camera.view_projection,
            light: data.light.view_projection,
            size: targets.size,
            frame,
            background: scene.environment.background,
            exposure,
        };
        // Forgotten until all passes are recorded.
        let stale = match self.drawn.take() {
            Some(old) => Stale::since((&old, &self.drawn_list), (&drawn, &self.list)),
            None => Stale::ALL,
        };

        if stale.instances {
            self.instance_buffer
                .write(&self.device, &self.list.instances)?;
        }
        self.sprite_buffer.write(&self.device, &self.list.sprites)?;
        self.ui_buffer.write(&self.device, &ui.quads)?;
        let mut stats = self.stats.get();
        stats.uploaded_bytes = [&self.instance_buffer, &self.sprite_buffer, &self.ui_buffer]
            .iter()
            .map(|b| u64::from(b.pending()))
            .sum();
        self.stats.set(stats);
        self.upload_interface(commands, ui)?;

        if stale.shadow {
            self.shadow_pass(commands, &data)?;
        }
        if stale.prepass
            && let Some(occlusion) = &targets.occlusion
        {
            self.prepass(commands, &data, occlusion)?;
            self.occlusion_passes(commands, &data, occlusion)?;
        }
        let outlined = !output.keep_alpha && !self.list.outlined.is_empty();
        if stale.scene {
            if outlined {
                self.mask_pass(commands, &data, targets)?;
            }
            self.scene_pass(commands, &data, targets, scene.environment.background)?;
            if !targets.bloom.is_empty() {
                self.bloom_passes(commands, targets, exposure)?;
            }
        }
        self.output_pass(commands, scene, ui, targets, output, outlined)?;
        self.drawn = Some(drawn);

        let mut stats = self.stats.get();
        stats.record_micros = began.elapsed().as_micros() as u32;
        self.stats.set(stats);
        Ok(())
    }

    /// What the last view cost: the same scene can be compared at different
    /// qualities without a GPU profiler.
    pub fn stats(&self) -> FrameStats {
        self.stats.get()
    }

    /// Memory in use on the GPU right now.
    pub fn memory(&self) -> MemoryStats {
        let shadow = raw::level_bytes(
            self.formats.shadow,
            self.shadow_map.width(),
            self.shadow_map.height(),
            1,
        );
        MemoryStats {
            textures: self.textures.bytes,
            meshes: self.meshes.bytes(),
            targets: u64::from(shadow) + self.targets.as_ref().map_or(0, |t| t.bytes),
        }
    }

    /// Notes the size of a pass that is about to be recorded.
    fn count_pass(&self, size: (u32, u32), bytes_per_pixel: u32) {
        let mut stats = self.stats.get();
        stats.passes += 1;
        stats.written_bytes += u64::from(size.0) * u64::from(size.1) * u64::from(bytes_per_pixel);
        self.stats.set(stats);
    }

    /// Uploads everything staged for this frame plus changes of the font atlas.
    fn upload_interface(&mut self, commands: &CommandBuffer, ui: &UiFrame) -> Result<()> {
        let streams = [
            &mut self.instance_buffer,
            &mut self.sprite_buffer,
            &mut self.ui_buffer,
        ];
        copy_interface(&self.device, commands, streams, &self.font_atlas, ui)
    }

    fn frame_data(&self, scene: &Scene, targets: &Targets, time: f32) -> FrameData {
        let camera = &scene.camera;
        let aspect = targets.size.full.0 as f32 / targets.size.full.1 as f32;
        let texel = targets.size.texel();
        let view = camera.view();
        let projection = camera.projection(aspect);
        let resolution = self.settings.quality.shadow_resolution();
        let shadow = ShadowFit::new(
            scene.sun.direction,
            scene.shadow_center,
            scene.shadow_extent,
            resolution,
        );
        let forward = (camera.target - camera.eye).normalize_or(Vec3::NEG_Z);
        let to_sun = -scene.sun.direction.normalize_or(Vec3::NEG_Y);
        let env = &scene.environment;
        let (sin, cos) = env.rotation.sin_cos();

        let mut light_position = [[0.0; 4]; MAX_POINT_LIGHTS];
        let mut light_color = [[0.0; 4]; MAX_POINT_LIGHTS];
        let lights = strongest_lights(scene, self.settings.quality.point_lights());
        for (i, light) in lights.iter().enumerate() {
            light_position[i] = light.position.extend(light.radius).into();
            light_color[i] = light.color.extend(0.0).into();
        }
        let prepass = if targets.occlusion.is_some() {
            1.0
        } else {
            0.0
        };
        let frame = FrameUniforms {
            camera_position: camera.eye.extend(time).into(),
            camera_forward: forward.extend(camera.far).into(),
            sun_direction: to_sun.extend(env.ambient).into(),
            sun_color: scene
                .sun
                .color
                .extend((self.environment.mip_count - 1) as f32)
                .into(),
            shadow_matrix: shadow.world_to_uv,
            shadow_size: shadow.uniform(),
            environment: [cos, sin, lights.len() as f32, WALL_Z],
            screen: [texel.0, texel.1, prepass, self.environment.scale],
            half_view: targets.occlusion.as_ref().map_or([1.0; 4], |o| {
                let Extent { full, used } = o.size;
                [
                    used.0 as f32,
                    used.1 as f32,
                    1.0 / full.0 as f32,
                    1.0 / full.1 as f32,
                ]
            }),
            irradiance: self.environment.irradiance.map(|c| c.extend(0.0).into()),
            light_position,
            light_color,
        };
        let tangent_y = (camera.fov_y * 0.5).tan();
        FrameData {
            camera: VertexUniforms {
                view_projection: projection * view,
            },
            light: VertexUniforms {
                view_projection: shadow.view_projection,
            },
            frame,
            view,
            tangent: (tangent_y * aspect, tangent_y),
        }
    }

    fn shadow_pass(&self, commands: &CommandBuffer, data: &FrameData) -> Result<()> {
        self.count_pass((self.shadow_map.width(), self.shadow_map.height()), 2);
        let depth = depth_target(&self.shadow_map, StoreOp::STORE);
        let pass = self.device.begin_render_pass(commands, &[], Some(&depth))?;
        commands.push_vertex_uniform_data(0, &data.light);
        self.bind_geometry(&pass);
        self.draw_casters(&pass, Shading::Opaque, &self.shared.shadow);
        // The dithering pattern only blends into a tint with the wide filters.
        if self.settings.quality > Quality::Low {
            self.draw_casters(&pass, Shading::Glass, &self.shared.shadow_glass);
        }
        self.device.end_render_pass(pass);
        Ok(())
    }

    fn prepass(
        &self,
        commands: &CommandBuffer,
        data: &FrameData,
        targets: &OcclusionTargets,
    ) -> Result<()> {
        self.count_pass(targets.size.used, 8);
        let color = color_target(&targets.prepass, LoadOp::CLEAR);
        let depth = depth_target(&targets.depth, StoreOp::DONT_CARE);
        let pass = self
            .device
            .begin_render_pass(commands, &[color], Some(&depth))?;
        self.set_area(&pass, targets.size);
        commands.push_vertex_uniform_data(0, &data.camera);
        let rows = data.view.transpose();
        commands.push_fragment_uniform_data(
            0,
            &PrepassUniforms {
                view_right: rows.x_axis.into(),
                view_up: rows.y_axis.into(),
                view_back: rows.z_axis.into(),
            },
        );
        self.bind_geometry(&pass);
        self.draw_batches(&pass, &self.list.solid, Shading::Opaque, |b| {
            &self.shared.prepass[b.mirrored as usize]
        });
        self.device.end_render_pass(pass);
        Ok(())
    }

    fn occlusion_passes(
        &self,
        commands: &CommandBuffer,
        data: &FrameData,
        targets: &OcclusionTargets,
    ) -> Result<()> {
        let texel = targets.size.texel();
        let area = targets.size.uniform();
        let uniforms = OcclusionUniforms {
            projection: [
                data.tangent.0,
                data.tangent.1,
                data.frame.camera_forward[3],
                OCCLUSION_RADIUS,
            ],
            target: [
                texel.0,
                texel.1,
                targets.quality.slices as f32,
                targets.quality.steps as f32,
            ],
            area,
        };
        let [first, second] = &targets.occlusion;
        let nearest = &self.samplers.nearest;
        self.filter_pass(
            commands,
            &self.shared.occlusion,
            &uniforms,
            &targets.prepass,
            nearest,
            first,
            targets.size,
            LoadOp::DONT_CARE,
        )?;
        for (source, target, step) in [
            (first, second, [texel.0, 0.0]),
            (second, first, [0.0, texel.1]),
        ] {
            let uniforms = BlurUniforms {
                blur: [step[0], step[1], 200.0, 0.0],
                area,
            };
            let pipeline = &self.shared.occlusion_blur;
            self.filter_pass(
                commands,
                pipeline,
                &uniforms,
                source,
                nearest,
                target,
                targets.size,
                LoadOp::DONT_CARE,
            )?;
        }
        Ok(())
    }

    fn mask_pass(
        &self,
        commands: &CommandBuffer,
        data: &FrameData,
        targets: &Targets,
    ) -> Result<()> {
        self.count_pass(targets.size.used, 4);
        let color = color_target(&targets.mask, LoadOp::CLEAR);
        let pass = self.device.begin_render_pass(commands, &[color], None)?;
        self.set_area(&pass, targets.size);
        commands.push_vertex_uniform_data(0, &data.camera);
        self.bind_geometry(&pass);
        for shading in [Shading::Opaque, Shading::Glass] {
            self.draw_batches(&pass, &self.list.outlined, shading, |_| &self.shared.mask);
        }
        self.device.end_render_pass(pass);
        Ok(())
    }

    fn scene_pass(
        &self,
        commands: &CommandBuffer,
        data: &FrameData,
        targets: &Targets,
        background: Vec3,
    ) -> Result<()> {
        // Icons keep their transparency. The compact format has no alpha, so
        // everything else starts with the background.
        let is_icon = targets.bloom.is_empty();
        let clear = if is_icon {
            Color::RGBA(0, 0, 0, 0)
        } else {
            let [r, g, b] = background
                .to_array()
                .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            Color::RGB(r, g, b)
        };
        let color = match &targets.color_multisampled {
            Some(texture) => color_target(texture, LoadOp::CLEAR)
                .with_resolve_texture(&targets.color)
                .with_store_op(StoreOp::RESOLVE),
            None => color_target(&targets.color, LoadOp::CLEAR),
        }
        .with_clear_color(clear);
        self.count_pass(targets.size.used, texel_bytes(targets.kind.format));
        let depth = depth_target(&targets.depth, StoreOp::DONT_CARE);
        let pass = self
            .device
            .begin_render_pass(commands, &[color], Some(&depth))?;
        self.set_area(&pass, targets.size);
        commands.push_vertex_uniform_data(0, &data.camera);
        commands.push_fragment_uniform_data(0, &data.frame);

        let pipelines = match &self.icon_pipelines {
            Some((kind, pipelines)) if *kind == targets.kind => pipelines,
            _ => &self.scene_pipelines,
        };
        self.bind_geometry(&pass);
        self.bind_surface_maps(&pass, targets);
        self.draw_materials(
            commands,
            &pass,
            &self.list.solid,
            Some(Shading::Opaque),
            |b| &pipelines.solid[b.mirrored as usize],
        );
        for shading in [Shading::Opaque, Shading::Glass] {
            self.draw_batches(&pass, &self.list.ghosts, shading, |b| {
                &pipelines.ghost_depth[b.mirrored as usize]
            });
        }
        self.draw_materials(commands, &pass, &self.list.ghosts, None, |b| {
            &pipelines.ghost[b.mirrored as usize]
        });

        let mut geometry_bound = true;
        for item in &self.list.blended {
            match item {
                Blended::Glass(batch) => {
                    if !geometry_bound {
                        self.bind_geometry(&pass);
                        self.bind_surface_maps(&pass, targets);
                        geometry_bound = true;
                    }
                    let batch = std::slice::from_ref(batch);
                    for side in [&pipelines.glass_back, &pipelines.glass_front] {
                        self.draw_materials(commands, &pass, batch, Some(Shading::Glass), |b| {
                            &side[b.mirrored as usize]
                        });
                    }
                }
                Blended::Sprites { first, count } => {
                    let Some(buffer) = self.sprite_buffer.buffer() else {
                        continue;
                    };
                    if geometry_bound {
                        pass.bind_graphics_pipeline(&pipelines.sprite);
                        pass.bind_vertex_buffers(0, &[BufferBinding::new().with_buffer(buffer)]);
                        let depth = targets
                            .occlusion
                            .as_ref()
                            .map_or(&self.empty, |o| &o.prepass);
                        pass.bind_fragment_samplers(0, &[binding(depth, &self.samplers.nearest)]);
                        geometry_bound = false;
                    }
                    pass.draw_primitives(6, *count as usize, 0, *first as usize);
                }
            }
        }
        self.device.end_render_pass(pass);
        Ok(())
    }

    fn bloom_passes(
        &self,
        commands: &CommandBuffer,
        targets: &Targets,
        exposure: f32,
    ) -> Result<()> {
        let linear = &self.samplers.linear;
        let mut source: (&Texture2d, Extent) = (&targets.color, targets.size);
        for (i, level) in targets.bloom.iter().enumerate() {
            let (x, y) = source.1.texel();
            // Only the first pass applies exposure and threshold.
            let exposure = if i == 0 { exposure.max(1e-4) } else { 0.0 };
            let uniforms = BloomUniforms {
                bloom: [x, y, exposure, BLOOM_THRESHOLD],
                area: source.1.uniform(),
            };
            let pipeline = &self.shared.bloom_down;
            self.filter_pass(
                commands,
                pipeline,
                &uniforms,
                source.0,
                linear,
                &level.texture,
                level.size,
                LoadOp::DONT_CARE,
            )?;
            source = (&level.texture, level.size);
        }
        for pair in targets.bloom.windows(2).rev() {
            let [larger, smaller]: &[BloomLevel; 2] = pair.try_into().expect("windows of two");
            let (x, y) = smaller.size.texel();
            let uniforms = BloomUniforms {
                bloom: [x, y, 0.9, 0.0],
                area: smaller.size.uniform(),
            };
            let pipeline = &self.shared.bloom_up;
            self.filter_pass(
                commands,
                pipeline,
                &uniforms,
                &smaller.texture,
                linear,
                &larger.texture,
                larger.size,
                LoadOp::LOAD,
            )?;
        }
        Ok(())
    }

    fn output_pass(
        &self,
        commands: &CommandBuffer,
        scene: &Scene,
        ui: &UiFrame,
        targets: &Targets,
        output: &Output,
        outlined: bool,
    ) -> Result<()> {
        let pipelines = self
            .outputs
            .iter()
            .find(|p| p.format == output.format)
            .with_context(|| format!("the output format changed to {:?}", output.format))?;
        let color = ColorTargetInfo::default()
            .with_texture(output.texture)
            .with_load_op(output.load)
            .with_store_op(StoreOp::STORE);
        let pass = self.device.begin_render_pass(commands, &[color], None)?;
        let (width, height) = output.size;
        self.count_pass(output.size, 4);
        let (x, y) = output.viewport;
        self.device.set_viewport(
            &pass,
            Viewport::new(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0),
        );

        let env = &scene.environment;
        // The outline keeps its apparent width at every resolution.
        let outline = (height as f32 / 360.0).max(1.5);
        let uniforms = PostUniforms {
            background: env.background.extend(env.exposure * BASE_EXPOSURE).into(),
            grading: [
                BLOOM_STRENGTH,
                env.vignette,
                width as f32 / height as f32,
                if output.keep_alpha { 1.0 } else { 0.0 },
            ],
            outline: [
                outline / width as f32,
                outline / height as f32,
                if outlined { 1.0 } else { 0.0 },
                0.0,
            ],
            scene_area: targets.size.uniform(),
            bloom_area: targets
                .bloom
                .first()
                .map_or([1.0; 4], |level| level.size.uniform()),
        };
        commands.push_fragment_uniform_data(0, &uniforms);
        pass.bind_graphics_pipeline(&pipelines.post);
        let linear = &self.samplers.linear;
        let bloom = targets
            .bloom
            .first()
            .map_or(&self.empty, |level| &level.texture);
        let mask = if outlined { &targets.mask } else { &self.empty };
        pass.bind_fragment_samplers(
            0,
            &[
                binding(&targets.color, linear),
                binding(bloom, linear),
                binding(mask, linear),
            ],
        );
        pass.draw_primitives(3, 1, 0, 0);

        let atlas = |atlas: &Option<Texture2d>| atlas.as_ref().unwrap_or(&self.empty).clone();
        draw_interface(
            commands,
            &pass,
            &pipelines.ui,
            &self.ui_buffer,
            [
                &self.font_atlas,
                &atlas(&self.icon_atlas),
                &atlas(&self.picture_atlas),
            ],
            linear,
            ui,
            output.size,
        );
        self.device.end_render_pass(pass);
        Ok(())
    }

    /// Runs a full screen shader with one input texture. `load` is for the used
    /// part of the target.
    fn filter_pass<U>(
        &self,
        commands: &CommandBuffer,
        pipeline: &GraphicsPipeline,
        uniforms: &U,
        source: &Texture2d,
        sampler: &Sampler,
        target: &Texture2d,
        area: Extent,
        load: LoadOp,
    ) -> Result<()> {
        self.count_pass(area.used, 4);
        // Nothing is drawn to the rest of a target, and its memory may contain
        // anything, even values that are no numbers. A filter at the border
        // touches it, though with a weight of 0, which does not help then.
        let load = if load == LoadOp::DONT_CARE && area.used != area.full {
            LoadOp::CLEAR
        } else {
            load
        };
        let pass = self
            .device
            .begin_render_pass(commands, &[color_target(target, load)], None)?;
        self.set_area(&pass, area);
        commands.push_fragment_uniform_data(0, uniforms);
        pass.bind_graphics_pipeline(pipeline);
        pass.bind_fragment_samplers(0, &[binding(source, sampler)]);
        pass.draw_primitives(3, 1, 0, 0);
        self.device.end_render_pass(pass);
        Ok(())
    }

    /// Limits a pass to the used part of its target.
    fn set_area(&self, pass: &RenderPass, extent: Extent) {
        if extent.used != extent.full {
            let (width, height) = extent.used;
            self.device.set_viewport(
                pass,
                Viewport::new(0.0, 0.0, width as f32, height as f32, 0.0, 1.0),
            );
        }
    }

    fn bind_geometry(&self, pass: &RenderPass) {
        // Without instances nothing is drawn, so nothing needs to be bound.
        let Some(instances) = self.instance_buffer.buffer() else {
            return;
        };
        pass.bind_vertex_buffers(
            0,
            &[
                BufferBinding::new().with_buffer(&self.meshes.positions),
                BufferBinding::new().with_buffer(instances),
                BufferBinding::new().with_buffer(&self.meshes.surfaces),
            ],
        );
        let indices = BufferBinding::new().with_buffer(&self.meshes.indices);
        pass.bind_index_buffer(&indices, self.meshes.index_size);
    }

    fn bind_surface_maps(&self, pass: &RenderPass, targets: &Targets) {
        let occlusion = targets
            .occlusion
            .as_ref()
            .map_or(&self.empty, |o| &o.occlusion[0]);
        pass.bind_fragment_samplers(
            0,
            &[
                binding(&self.textures.albedo, &self.samplers.surface),
                binding(&self.textures.surface, &self.samplers.surface),
                binding(&self.environment_texture, &self.samplers.linear),
                binding(&self.shadow_map, &self.samplers.shadow),
                binding(&self.shadow_map, &self.samplers.nearest),
                binding(occlusion, &self.samplers.nearest),
            ],
        );
    }

    /// Draws all surfaces of one kind that throw a shadow.
    fn draw_casters(&self, pass: &RenderPass, shading: Shading, pipeline: &GraphicsPipeline) {
        let bytes = size_of::<PackedPosition>();
        let casters = &self.list.casters;
        self.draw_ranges(
            pass,
            casters,
            bytes,
            |_| pipeline,
            |mesh| &mesh.shadow,
            shading,
        );
    }

    /// Draws the surfaces with one kind of shading, without materials.
    fn draw_batches<'a>(
        &'a self,
        pass: &RenderPass,
        batches: &[Batch],
        shading: Shading,
        pipeline: impl Fn(&Batch) -> &'a GraphicsPipeline,
    ) {
        self.draw_ranges(
            pass,
            batches,
            VERTEX_BYTES,
            pipeline,
            |mesh| &mesh.surfaces,
            shading,
        );
    }

    fn draw_ranges<'a>(
        &'a self,
        pass: &RenderPass,
        batches: &[Batch],
        vertex_bytes: usize,
        pipeline: impl Fn(&Batch) -> &'a GraphicsPipeline,
        ranges: impl Fn(&MeshInfo) -> &Ranges,
        shading: Shading,
    ) {
        let mut bound = None;
        for batch in batches {
            let mesh = &self.meshes.meshes[batch.mesh as usize];
            let range = ranges(mesh).get(shading);
            if range.count > 0 {
                bind_if_new(pass, &mut bound, pipeline(batch));
                self.draw_range(pass, batch, mesh.vertex_offset, range, vertex_bytes);
            }
        }
    }

    /// Draws sections with their materials; all of them if `shading` is `None`.
    fn draw_materials<'a>(
        &'a self,
        commands: &CommandBuffer,
        pass: &RenderPass,
        batches: &[Batch],
        shading: Option<Shading>,
        pipeline: impl Fn(&Batch) -> &'a GraphicsPipeline,
    ) {
        let mut bound = None;
        for batch in batches {
            let mesh = &self.meshes.meshes[batch.mesh as usize];
            for section in mesh
                .sections
                .iter()
                .filter(|s| shading.is_none_or(|wanted| s.shading == wanted))
            {
                bind_if_new(pass, &mut bound, pipeline(batch));
                commands.push_fragment_uniform_data(1, &section.material);
                self.draw_range(pass, batch, mesh.vertex_offset, section.range, VERTEX_BYTES);
            }
        }
    }

    fn draw_range(
        &self,
        pass: &RenderPass,
        batch: &Batch,
        vertex_offset: i32,
        range: IndexRange,
        vertex_bytes: usize,
    ) {
        let mut stats = self.stats.get();
        let count = u64::from(batch.count);
        stats.draw_calls += 1;
        stats.triangles += u64::from(range.count / 3) * count;
        stats.vertex_bytes += u64::from(range.vertices) * vertex_bytes as u64 * count;
        self.stats.set(stats);
        pass.draw_indexed_primitives(
            range.count,
            batch.count,
            range.first,
            vertex_offset,
            batch.first,
        );
    }
}

fn bind_if_new<'a>(
    pass: &RenderPass,
    bound: &mut Option<&'a GraphicsPipeline>,
    pipeline: &'a GraphicsPipeline,
) {
    if !bound.is_some_and(|b| std::ptr::eq(b, pipeline)) {
        pass.bind_graphics_pipeline(pipeline);
        *bound = Some(pipeline);
    }
}

/// Bytes per pixel of a scene colour format.
fn texel_bytes(format: TextureFormat) -> u32 {
    if format == TextureFormat::R16g16b16a16Float {
        8
    } else {
        4
    }
}

fn binding<'a>(texture: &'a Texture2d, sampler: &'a Sampler) -> TextureSamplerBinding<'a> {
    TextureSamplerBinding::new()
        .with_texture(texture)
        .with_sampler(sampler)
}

fn color_target<'a>(texture: &'a Texture2d, load: LoadOp) -> ColorTargetInfo<'a> {
    ColorTargetInfo::default()
        .with_texture(texture)
        .with_load_op(load)
        .with_clear_color(Color::RGBA(0, 0, 0, 0))
        .with_store_op(StoreOp::STORE)
}

fn depth_target<'a>(texture: &'a Texture2d, store: StoreOp) -> DepthStencilTargetInfo<'a> {
    DepthStencilTargetInfo::new()
        .with_texture(texture)
        .with_clear_depth(1.0)
        .with_load_op(LoadOp::CLEAR)
        .with_store_op(store)
        .with_stencil_load_op(LoadOp::DONT_CARE)
        .with_stencil_store_op(StoreOp::DONT_CARE)
}

/// Picks a format for every purpose. The first choice exists on every GPU known
/// to run the game; the others are for drivers that surprise us.
fn choose_formats(device: &Device) -> Result<Formats> {
    use TextureFormat as F;
    let first = |formats: &[TextureFormat], usage: TextureUsage| {
        formats
            .iter()
            .copied()
            .find(|&f| raw::supports_format(device, f, TextureType::_2D, usage))
    };
    let target = TextureUsage::COLOR_TARGET | TextureUsage::SAMPLER;
    let depth = TextureUsage::DEPTH_STENCIL_TARGET;
    let hdr = first(&[F::R16g16b16a16Float, F::R32g32b32a32Float], target)
        .context("the GPU cannot draw with more than 8 bits per channel")?;
    Ok(Formats {
        hdr,
        compact: first(&[F::R11g11b10Ufloat], target).unwrap_or(hdr),
        depth: first(&[F::D32Float, F::D24Unorm, F::D16Unorm], depth)
            .context("the GPU has no usable depth buffer format")?,
        shadow: first(
            &[F::D16Unorm, F::D24Unorm, F::D32Float],
            depth | TextureUsage::SAMPLER,
        )
        .context("the GPU cannot read depth buffers")?,
        prepass: first(&[F::R32g32Float, F::R32g32b32a32Float], target)
            .context("the GPU cannot draw to float textures")?,
        // Required of every GPU by Vulkan and Direct3D.
        occlusion: F::R8g8b8a8Unorm,
        mask: F::R8g8b8a8Unorm,
    })
}

/// Colour buffer of the scene. Multisampling costs little on the tile-based
/// GPUs of phones as long as the samples stay in the tile memory, which holds
/// a limited number of bytes per pixel.
fn choose_color(device: &Device, formats: &Formats, quality: Quality) -> ColorKind {
    let format = if quality.compact_color() {
        formats.compact
    } else {
        formats.hdr
    };
    let wanted: &[SampleCount] = match quality {
        Quality::Low => &[],
        // Every GPU supports 4x, but not all of them 2x.
        Quality::Medium => &[SampleCount::MSAA2x, SampleCount::MSAA4x],
        Quality::High => &[SampleCount::MSAA4x, SampleCount::MSAA2x],
    };
    ColorKind {
        format,
        samples: choose_samples(device, [format, formats.depth], wanted),
    }
}

fn choose_samples(
    device: &Device,
    formats: [TextureFormat; 2],
    wanted: &[SampleCount],
) -> SampleCount {
    wanted
        .iter()
        .copied()
        .find(|&s| formats.iter().all(|&f| raw::supports_samples(device, f, s)))
        .unwrap_or(SampleCount::NoMultiSampling)
}

/// Pipelines for icons, or `None` if those of the scene have an alpha channel.
/// Icons are drawn only once, so they are smooth at every quality.
fn icon_pipelines_for(
    loader: &ShaderLoader,
    formats: &Formats,
    quality: Quality,
    scene: ColorKind,
) -> Result<Option<(ColorKind, ScenePipelines)>> {
    if scene.format == formats.hdr {
        return Ok(None);
    }
    let kind = ColorKind {
        format: formats.hdr,
        samples: choose_samples(
            loader.device,
            [formats.hdr, formats.depth],
            &[SampleCount::MSAA4x, SampleCount::MSAA2x],
        ),
    };
    let pipelines = ScenePipelines::new(loader, formats, quality, kind)?;
    Ok(Some((kind, pipelines)))
}

/// Uploads everything staged in `streams` plus changes of the font atlas.
fn copy_interface<const N: usize>(
    device: &Device,
    commands: &CommandBuffer,
    streams: [&mut StreamBuffer; N],
    font_atlas: &Texture2d,
    ui: &UiFrame,
) -> Result<()> {
    let mut updates = Vec::new();
    for update in &ui.atlas_updates {
        match atlas_update_pixels(update) {
            Some(pixels) => updates.push((update, raw::upload_buffer_with(device, pixels)?)),
            None => log::warn!(
                "ignoring a font atlas update of {}x{} at {},{} with {} bytes",
                update.w,
                update.h,
                update.x,
                update.y,
                update.pixels.len()
            ),
        }
    }
    let pass = device.begin_copy_pass(commands)?;
    for stream in streams {
        stream.copy(&pass);
    }
    for (update, transfer) in &updates {
        let source = TextureTransferInfo::new()
            .with_transfer_buffer(transfer)
            .with_pixels_per_row(update.w)
            .with_rows_per_layer(update.h);
        let region = TextureRegion::new()
            .with_texture(font_atlas)
            .with_x(update.x)
            .with_y(update.y)
            .with_width(update.w)
            .with_height(update.h)
            .with_depth(1);
        pass.upload_to_gpu_texture(source, region, false);
    }
    device.end_copy_pass(pass);
    Ok(())
}

/// Draws the interface with the font, icon and picture atlases.
fn draw_interface(
    commands: &CommandBuffer,
    pass: &RenderPass,
    pipeline: &GraphicsPipeline,
    quads: &StreamBuffer,
    atlases: [&Texture2d; 3],
    sampler: &Sampler,
    ui: &UiFrame,
    size: (u32, u32),
) {
    let Some(buffer) = quads.buffer().filter(|_| !ui.quads.is_empty()) else {
        return;
    };
    pass.bind_graphics_pipeline(pipeline);
    pass.bind_vertex_buffers(0, &[BufferBinding::new().with_buffer(buffer)]);
    pass.bind_fragment_samplers(0, &atlases.map(|atlas| binding(atlas, sampler)));
    let scale = [2.0 / size.0 as f32, 2.0 / size.1 as f32, 0.0, 0.0];
    commands.push_vertex_uniform_data(0, &UiUniforms { ui_target: scale });
    let available = ui.quads.len() as u32;
    for batch in &ui.batches {
        let first = batch.first_quad.min(available);
        let count = batch.quad_count.min(available - first);
        let Some(clip) = clip_to_target(batch.clip, size) else {
            continue;
        };
        if count > 0 {
            pass.set_scissor(clip);
            pass.draw_primitives(6, count as usize, 0, first as usize);
        }
    }
}

fn samplers_for(device: &Device, quality: Quality, anisotropy_supported: bool) -> Result<Samplers> {
    Samplers::new(
        device,
        if anisotropy_supported {
            quality.anisotropy()
        } else {
            1.0
        },
    )
}

fn shadow_texture(device: &Device, formats: &Formats, quality: Quality) -> Result<Texture2d> {
    let side = quality.shadow_resolution();
    let usage = TextureUsage::DEPTH_STENCIL_TARGET | TextureUsage::SAMPLER;
    texture_2d(
        device,
        (side, side),
        formats.shadow,
        usage,
        1,
        SampleCount::NoMultiSampling,
    )
}

/// The lights that matter most around the machine, at most `limit`.
fn strongest_lights(scene: &Scene, limit: usize) -> Vec<pf_scene::PointLight> {
    let mut lights: Vec<_> = scene
        .lights
        .iter()
        .copied()
        .filter(|l| {
            l.radius > 0.0
                && l.radius.is_finite()
                && l.position.is_finite()
                && l.color.is_finite()
                && l.color != Vec3::ZERO
        })
        .collect();
    if lights.len() > limit {
        let area = scene.shadow_extent.length().max(1.0);
        let weight = |l: &pf_scene::PointLight| {
            let distance = l.position.truncate().distance(scene.shadow_center);
            l.color.max_element() * l.radius / (1.0 + (distance / area).powi(2))
        };
        lights.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
        lights.truncate(limit);
    }
    lights
}

/// Intersects a scissor rectangle with the target. `None` if nothing is left.
fn clip_to_target(clip: Option<ClipRect>, size: (u32, u32)) -> Option<Rect> {
    let (width, height) = (size.0 as i32, size.1 as i32);
    let Some(c) = clip else {
        return Some(Rect::new(0, 0, size.0, size.1));
    };
    let (left, top) = (c.x.clamp(0, width), c.y.clamp(0, height));
    let right = c.x.saturating_add(c.w).clamp(0, width);
    let bottom = c.y.saturating_add(c.h).clamp(0, height);
    (right > left && bottom > top)
        .then(|| Rect::new(left, top, (right - left) as u32, (bottom - top) as u32))
}

/// The pixels of a font atlas update if it is consistent and inside the atlas.
fn atlas_update_pixels(update: &AtlasUpdate) -> Option<&[u8]> {
    let fits = |start: u32, length: u32| {
        length > 0
            && start
                .checked_add(length)
                .is_some_and(|end| end <= FONT_ATLAS_SIZE)
    };
    let size = update.w as usize * update.h as usize;
    (fits(update.x, update.w) && fits(update.y, update.h))
        .then(|| update.pixels.get(..size))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, vec3};
    use pf_scene::assets::DirAssets;
    use pf_scene::{
        Camera, Instance, Material, MeshId, Overlay, Particle, ParticleKind, PointLight, Section,
        Vertex,
    };

    #[test]
    fn scissors_are_clipped_to_the_target() {
        let size = (100, 50);
        let clip = |x, y, w, h| clip_to_target(Some(ClipRect { x, y, w, h }), size);
        assert_eq!(clip_to_target(None, size), Some(Rect::new(0, 0, 100, 50)));
        assert_eq!(clip(-10, -10, 30, 30), Some(Rect::new(0, 0, 20, 20)));
        assert_eq!(
            clip(90, 40, i32::MAX, i32::MAX),
            Some(Rect::new(90, 40, 10, 10))
        );
        assert_eq!(clip(100, 0, 10, 10), None);
        assert_eq!(clip(10, 10, -5, 5), None);
    }

    #[test]
    fn broken_atlas_updates_are_rejected() {
        let update = |x, y, w, h, bytes| AtlasUpdate {
            x,
            y,
            w,
            h,
            pixels: vec![0; bytes],
        };
        assert!(atlas_update_pixels(&update(0, 0, 8, 4, 32)).is_some());
        assert!(atlas_update_pixels(&update(0, 0, 8, 4, 31)).is_none());
        assert!(atlas_update_pixels(&update(FONT_ATLAS_SIZE - 7, 0, 8, 4, 32)).is_none());
        assert!(atlas_update_pixels(&update(u32::MAX, 0, 8, 4, 32)).is_none());
        assert!(atlas_update_pixels(&update(0, 0, 0, 4, 0)).is_none());
    }

    #[test]
    fn surplus_lights_drop_the_weakest() {
        let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 8.0, 0.5));
        for i in 0..40 {
            let color = Vec3::splat(i as f32);
            scene.lights.push(PointLight {
                position: vec3(0.0, 0.0, 0.5),
                color,
                radius: 2.0,
            });
        }
        scene.lights.push(PointLight {
            position: Vec3::NAN,
            color: Vec3::ONE,
            radius: 2.0,
        });
        let lights = strongest_lights(&scene, MAX_POINT_LIGHTS);
        assert_eq!(lights.len(), MAX_POINT_LIGHTS);
        assert!(lights.iter().all(|l| l.color.x >= 24.0));
    }

    /// A square metre facing the viewer.
    fn plate() -> MeshData {
        let corners = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
        MeshData {
            vertices: corners
                .map(|[x, y]| Vertex {
                    position: [x, y, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    tangent: [1.0, 0.0, 0.0, 1.0],
                    uv: [x, -y],
                    color: [255; 4],
                })
                .to_vec(),
            indices: vec![0, 1, 2, 0, 2, 3],
            sections: vec![Section {
                material: Material::default(),
                first_index: 0,
                index_count: 6,
            }],
            coarse: None,
        }
    }

    /// Draws the main view into an image like into the window.
    fn draw(renderer: &mut Renderer, scene: &Scene) -> (FrameStats, Vec<u8>) {
        let size = (200, 120);
        let format = TextureFormat::R8g8b8a8Unorm;
        let usage = TextureUsage::COLOR_TARGET | TextureUsage::SAMPLER;
        let single = SampleCount::NoMultiSampling;
        let image = texture_2d(&renderer.device, size, format, usage, 1, single).unwrap();
        let output = Output {
            texture: &image,
            size,
            viewport: (0, 0),
            format,
            load: LoadOp::DONT_CARE,
            keep_alpha: false,
        };
        let commands = renderer.device.acquire_command_buffer().unwrap();
        renderer
            .draw_main_view(&commands, scene, &UiFrame::default(), &output)
            .unwrap();
        let pixels = raw::download_rgba8(&renderer.device, commands, &image).unwrap();
        (renderer.stats(), pixels)
    }

    /// The only test here that needs a GPU, because SDL stays on one thread.
    /// Passes without checking anything on machines without one.
    #[test]
    fn unchanged_passes_are_not_repeated() {
        sdl3::hint::set("SDL_VIDEO_DRIVER", "offscreen");
        let Ok(video) = sdl3::init().and_then(|sdl| sdl.video()) else {
            eprintln!("skipped: SDL does not start");
            return;
        };
        let assets = DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"));
        let settings = Settings {
            quality: Quality::Low,
            vsync: false,
            render_scale: 1.0,
        };
        let mut renderer = match Renderer::headless(&video, &assets, &[plate()], settings) {
            Ok(renderer) => renderer,
            Err(error) if format!("{error:#}").contains("no usable GPU") => {
                eprintln!("skipped: {error:#}");
                return;
            }
            Err(error) => panic!("{error:#}"),
        };
        let medium = Settings {
            quality: Quality::Medium,
            ..settings
        };
        renderer.set_settings(medium, &assets).unwrap();

        let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 4.0, 0.5));
        let wall =
            Mat4::from_translation(vec3(0.0, 0.0, WALL_Z)) * Mat4::from_scale(Vec3::splat(9.0));
        scene.instances = vec![
            Instance::new(MeshId(0), wall),
            Instance::new(MeshId(0), Mat4::IDENTITY),
        ];
        let (first, picture) = draw(&mut renderer, &scene);
        // Shadow, prepass, three times occlusion, scene, bloom and output.
        assert!(first.passes > 8, "{first:?}");

        // What changes, and which passes may be left out then: the shadow map
        // and the four for the occlusion.
        type Change = fn(&mut Scene);
        let changes: [(&str, Change, u32); 7] = [
            ("nothing", |_| {}, first.passes - 1),
            ("colour", |s| s.instances[1].tint = vec3(1.0, 0.2, 0.1), 5),
            ("place", |s| s.instances[1].transform.w_axis.x = 0.7, 0),
            (
                "light",
                |s| {
                    s.lights.push(PointLight {
                        position: vec3(0.0, 1.0, 0.5),
                        color: Vec3::ONE,
                        radius: 3.0,
                    })
                },
                5,
            ),
            ("camera", |s| s.camera.eye.x = 0.4, 1),
            ("sun", |s| s.sun.direction.x += 0.3, 4),
            (
                "sprites",
                |s| {
                    s.particles.push(Particle {
                        kind: ParticleKind::Spark,
                        position: vec3(-0.8, 0.0, 0.2),
                        velocity: Vec3::X,
                        size: 0.5,
                        rotation: 0.0,
                        color: glam::Vec4::ONE,
                        seed: 0.5,
                    })
                },
                5,
            ),
        ];
        let mut last = picture;
        for (name, change, skipped) in changes {
            change(&mut scene);
            let (stats, picture) = draw(&mut renderer, &scene);
            assert_eq!(stats.passes, first.passes - skipped, "{name}");
            assert_eq!(picture == last, name == "nothing", "{name}");
            // From scratch it looks the same.
            renderer.drawn = None;
            let (stats, expected) = draw(&mut renderer, &scene);
            assert_eq!(stats.passes, first.passes, "{name}");
            assert!(picture == expected, "{name} was drawn wrongly");
            last = picture;
        }

        // Sprites move even if nothing else does.
        assert_eq!(draw(&mut renderer, &scene).0.passes, first.passes - 5);
        scene.particles.clear();
        scene.instances[1].overlay = Overlay::Selected;
        let (stats, outlined) = draw(&mut renderer, &scene);
        assert_eq!(stats.passes, first.passes - 5 + 1);
        let (stats, again) = draw(&mut renderer, &scene);
        assert_eq!((stats.passes, stats.draw_calls), (1, 0));
        assert!(outlined == again);

        // Icons and pictures use the same shadow map.
        renderer.render_picture(0, &scene).unwrap();
        assert_eq!(draw(&mut renderer, &scene).0.passes, first.passes + 1);

        // A smaller part of the targets shows the same, only softer.
        let full = last;
        scene.instances[1].overlay = Overlay::None;
        let (_, full_again) = draw(&mut renderer, &scene);
        assert_ne!(full, full_again, "the particle is gone");
        renderer.set_dynamic_scale(0.7);
        let (small, picture) = draw(&mut renderer, &scene);
        assert_eq!(small.passes, first.passes - 1, "only the shadow map stays");
        assert!(small.written_bytes < first.written_bytes * 4 / 5);
        let error: u64 = picture
            .iter()
            .zip(&full_again)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let error = error as f32 / picture.len() as f32;
        assert!(error < 2.0, "off by {error} on average");
        for (wanted, expected) in [(0.0, 0.6), (f32::NAN, 1.0), (3.0, 1.0)] {
            renderer.set_dynamic_scale(wanted);
            assert_eq!(renderer.dynamic_scale, expected);
        }
        let (_, picture) = draw(&mut renderer, &scene);
        assert!(picture == full_again);
    }
}
