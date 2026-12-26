//! Frame orchestration.

use crate::draw_list::{Batch, Blended, DrawList, MeshInfo};
use crate::environment::{self, EnvironmentMap};
use crate::pipelines::{Formats, OutputPipelines, ScenePipelines, ShaderLoader, SharedPipelines};
use crate::raw::{self, WindowBinding};
use crate::resources::{
    BloomLevel, MeshStore, OcclusionTargets, Samplers, StreamBuffer, SurfaceTextures, Targets,
    Texture2d, ViewKind, environment_texture, texture_2d, texture_from_pixels,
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
    Device, GraphicsPipeline, IndexElementSize, LoadOp, RenderPass, SampleCount, Sampler, StoreOp,
    Texture, TextureFormat, TextureRegion, TextureSamplerBinding, TextureTransferInfo, TextureType,
    TextureUsage, Viewport,
};
use sdl3::pixels::Color;
use sdl3::rect::Rect;
use sdl3::video::Window;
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

/// Draws scenes and interfaces. See the crate documentation for units.
pub struct Renderer {
    // Fields are dropped in order and the window must be released first.
    window: Option<WindowBinding>,
    settings: Settings,
    anisotropy_supported: bool,
    formats: Formats,
    samples: SampleCount,
    shared: SharedPipelines,
    scene_pipelines: ScenePipelines,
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
    instance_buffer: StreamBuffer,
    sprite_buffer: StreamBuffer,
    ui_buffer: StreamBuffer,
    start: Instant,
    failures: u32,
    device: Device,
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
        Self::create(video, Some(window), assets, meshes, settings, &mut |_| {})
    }

    /// Like [`Self::new`], but calls `progress` every few milliseconds, so that
    /// the window can stay responsive and show a [`Splash`] meanwhile.
    pub fn with_progress(
        video: &VideoSubsystem,
        window: &Window,
        assets: &dyn AssetSource,
        meshes: &[MeshData],
        settings: Settings,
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
        Self::create(video, None, assets, meshes, settings, &mut |_| {})
    }

    fn create(
        video: &VideoSubsystem,
        window: Option<&Window>,
        assets: &dyn AssetSource,
        meshes: &[MeshData],
        settings: Settings,
        progress: &mut dyn FnMut(&mut Splash),
    ) -> Result<Self> {
        let settings = settings.sanitised();
        let debug = std::env::var_os("PF_GPU_DEBUG").is_some_and(|v| v != "0" && !v.is_empty());
        let (device, anisotropy_supported) = raw::create_device(video, debug)?;
        let window = window.map(|w| WindowBinding::new(&device, w)).transpose()?;
        if let Some(window) = &window {
            window.set_vsync(settings.vsync)?;
        }
        let formats = choose_formats(&device)?;
        let samples = choose_samples(&device, &formats, settings.quality);
        log::info!(
            "rendering with {} at {:?} quality, {samples:?}",
            raw::driver_name(&device),
            settings.quality
        );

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
        let scene_pipelines = ScenePipelines::new(&loader, &formats, settings.quality, samples)?;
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
            assets,
            settings.quality.texture_size(),
            &mut |part| reached(0.35 + 0.65 * part),
        )?;

        Ok(Self {
            window,
            settings,
            anisotropy_supported,
            formats,
            samples,
            shared,
            scene_pipelines,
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
            let samples = choose_samples(&self.device, &self.formats, quality);
            let loader = ShaderLoader {
                device: &self.device,
                assets,
            };
            let pipelines = ScenePipelines::new(&loader, &self.formats, quality, samples)?;
            let samplers = samplers_for(&self.device, quality, self.anisotropy_supported)?;
            let shadow_map = shadow_texture(&self.device, &self.formats, quality)?;
            if self.textures.size != quality.texture_size() {
                self.textures = SurfaceTextures::load(
                    &self.device,
                    assets,
                    quality.texture_size(),
                    &mut |_| {},
                )?;
            }
            self.scene_pipelines = pipelines;
            self.samplers = samplers;
            self.shadow_map = shadow_map;
            self.samples = samples;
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

    /// Draws one frame into the window. Frames are skipped without an error
    /// while the window is minimised, hidden or has lost its surface, which is
    /// normal when an Android app goes to the background.
    pub fn render(&mut self, scene: &Scene, ui: &UiFrame) -> Result<()> {
        let Some(binding) = &mut self.window else {
            return self.skip_frame(ui);
        };
        if !binding.is_claimed() || self.failures >= FAILURES_BEFORE_RECLAIM {
            self.failures = 0;
            if let Err(error) = binding
                .reclaim()
                .and_then(|()| binding.set_vsync(self.settings.vsync))
            {
                log::warn!("the window is not ready: {error:#}");
                return self.skip_frame(ui);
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
            }
            Ok(None) => self.upload_interface(&commands, ui),
            Err(error) => {
                self.failures += 1;
                log::warn!("cannot get an image to draw to: {error}");
                self.upload_interface(&commands, ui)
            }
        };
        // An acquired image must be submitted even if recording failed.
        commands.submit()?;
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
        let targets = match self.targets.take() {
            Some(targets) if targets.size == size && targets.samples == self.samples => targets,
            // Free the old set before allocating a new one.
            old => {
                drop(old);
                let quality = self.settings.quality;
                Targets::new(
                    &self.device,
                    &self.formats,
                    quality,
                    self.samples,
                    size,
                    ViewKind::Full,
                )?
            }
        };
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
        let targets = Targets::new(
            &self.device,
            &self.formats,
            quality,
            self.samples,
            size,
            ViewKind::Full,
        )?;
        let commands = self.device.acquire_command_buffer()?;
        let output = Output {
            texture: &image,
            size: (width, height),
            viewport: (0, 0),
            format,
            load: LoadOp::DONT_CARE,
            keep_alpha: false,
        };
        if let Err(error) = self.draw_view(&commands, scene, ui, &targets, &output, STILL_TIME) {
            commands.cancel();
            return Err(error);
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
            self.samples,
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
            if let Err(error) =
                self.draw_view(&commands, scene, &empty_ui, &targets, &output, STILL_TIME)
            {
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
            self.samples,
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
        if let Err(error) = self.draw_view(&commands, scene, &ui, &targets, &output, STILL_TIME) {
            commands.cancel();
            return Err(error);
        }
        commands.submit()?;
        Ok(())
    }

    /// Records all passes for one view.
    fn draw_view(
        &mut self,
        commands: &CommandBuffer,
        scene: &Scene,
        ui: &UiFrame,
        targets: &Targets,
        output: &Output,
        time: f32,
    ) -> Result<()> {
        let data = self.frame_data(scene, targets, time);
        self.list.build(
            scene,
            &self.meshes.meshes,
            &data.camera.view_projection,
            &data.light.view_projection,
        );
        self.instance_buffer
            .write(&self.device, &self.list.instances)?;
        self.sprite_buffer.write(&self.device, &self.list.sprites)?;
        self.ui_buffer.write(&self.device, &ui.quads)?;
        self.upload_interface(commands, ui)?;

        self.shadow_pass(commands, &data)?;
        if let Some(occlusion) = &targets.occlusion {
            self.prepass(commands, &data, occlusion)?;
            self.occlusion_passes(commands, &data, occlusion)?;
        }
        let outlined = !output.keep_alpha && !self.list.outlined.is_empty();
        if outlined {
            self.mask_pass(commands, &data, targets)?;
        }
        self.scene_pass(commands, &data, targets)?;
        if !targets.bloom.is_empty() {
            let exposure = scene.environment.exposure * BASE_EXPOSURE;
            self.bloom_passes(commands, targets, exposure)?;
        }
        self.output_pass(commands, scene, ui, targets, output, outlined)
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
        let aspect = targets.size.0 as f32 / targets.size.1 as f32;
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
        let lights = strongest_lights(scene);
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
            screen: [
                1.0 / targets.size.0 as f32,
                1.0 / targets.size.1 as f32,
                prepass,
                self.environment.scale,
            ],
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
        let depth = depth_target(&self.shadow_map, StoreOp::STORE);
        let pass = self.device.begin_render_pass(commands, &[], Some(&depth))?;
        commands.push_vertex_uniform_data(0, &data.light);
        self.bind_geometry(&pass);
        self.draw_batches(&pass, &self.list.casters, Shading::Opaque, |_| {
            &self.shared.shadow
        });
        // The dithering pattern only blends into a tint with the wide filters.
        if self.settings.quality > Quality::Low {
            self.draw_batches(&pass, &self.list.casters, Shading::Glass, |_| {
                &self.shared.shadow_glass
            });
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
        let color = color_target(&targets.prepass, LoadOp::CLEAR);
        let depth = depth_target(&targets.depth, StoreOp::DONT_CARE);
        let pass = self
            .device
            .begin_render_pass(commands, &[color], Some(&depth))?;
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
        let texel = (1.0 / targets.size.0 as f32, 1.0 / targets.size.1 as f32);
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
            LoadOp::DONT_CARE,
        )?;
        for (source, target, step) in [
            (first, second, [texel.0, 0.0]),
            (second, first, [0.0, texel.1]),
        ] {
            let uniforms = BlurUniforms {
                blur: [step[0], step[1], 200.0, 0.0],
            };
            let pipeline = &self.shared.occlusion_blur;
            self.filter_pass(
                commands,
                pipeline,
                &uniforms,
                source,
                nearest,
                target,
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
        let color = color_target(&targets.mask, LoadOp::CLEAR);
        let pass = self.device.begin_render_pass(commands, &[color], None)?;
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
    ) -> Result<()> {
        let color = match &targets.color_multisampled {
            Some(texture) => color_target(texture, LoadOp::CLEAR)
                .with_resolve_texture(&targets.color)
                .with_store_op(StoreOp::RESOLVE),
            None => color_target(&targets.color, LoadOp::CLEAR),
        };
        let depth = depth_target(&targets.depth, StoreOp::DONT_CARE);
        let pass = self
            .device
            .begin_render_pass(commands, &[color], Some(&depth))?;
        commands.push_vertex_uniform_data(0, &data.camera);
        commands.push_fragment_uniform_data(0, &data.frame);

        let pipelines = &self.scene_pipelines;
        self.bind_geometry(&pass);
        self.bind_surface_maps(&pass, targets);
        self.draw_materials(
            commands,
            &pass,
            &self.list.solid,
            Some(Shading::Opaque),
            |b| &pipelines.solid[b.mirrored as usize],
        );
        self.draw_materials(commands, &pass, &self.list.ghosts, None, |b| {
            &pipelines.ghost_depth[b.mirrored as usize]
        });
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
        let texel = |size: (u32, u32)| (1.0 / size.0 as f32, 1.0 / size.1 as f32);
        let linear = &self.samplers.linear;
        let mut source: (&Texture2d, (u32, u32)) = (&targets.color, targets.size);
        for (i, level) in targets.bloom.iter().enumerate() {
            let (x, y) = texel(source.1);
            // Only the first pass applies exposure and threshold.
            let exposure = if i == 0 { exposure.max(1e-4) } else { 0.0 };
            let uniforms = BloomUniforms {
                bloom: [x, y, exposure, BLOOM_THRESHOLD],
            };
            let pipeline = &self.shared.bloom_down;
            self.filter_pass(
                commands,
                pipeline,
                &uniforms,
                source.0,
                linear,
                &level.texture,
                LoadOp::DONT_CARE,
            )?;
            source = (&level.texture, level.size);
        }
        for pair in targets.bloom.windows(2).rev() {
            let [larger, smaller]: &[BloomLevel; 2] = pair.try_into().expect("windows of two");
            let (x, y) = texel(smaller.size);
            let uniforms = BloomUniforms {
                bloom: [x, y, 0.9, 0.0],
            };
            let pipeline = &self.shared.bloom_up;
            self.filter_pass(
                commands,
                pipeline,
                &uniforms,
                &smaller.texture,
                linear,
                &larger.texture,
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

    /// Runs a full screen shader with one input texture.
    fn filter_pass<U>(
        &self,
        commands: &CommandBuffer,
        pipeline: &GraphicsPipeline,
        uniforms: &U,
        source: &Texture2d,
        sampler: &Sampler,
        target: &Texture2d,
        load: LoadOp,
    ) -> Result<()> {
        let pass = self
            .device
            .begin_render_pass(commands, &[color_target(target, load)], None)?;
        commands.push_fragment_uniform_data(0, uniforms);
        pass.bind_graphics_pipeline(pipeline);
        pass.bind_fragment_samplers(0, &[binding(source, sampler)]);
        pass.draw_primitives(3, 1, 0, 0);
        self.device.end_render_pass(pass);
        Ok(())
    }

    fn bind_geometry(&self, pass: &RenderPass) {
        // Without instances nothing is drawn, so nothing needs to be bound.
        let Some(instances) = self.instance_buffer.buffer() else {
            return;
        };
        pass.bind_vertex_buffers(
            0,
            &[
                BufferBinding::new().with_buffer(&self.meshes.vertices),
                BufferBinding::new().with_buffer(instances),
            ],
        );
        let indices = BufferBinding::new().with_buffer(&self.meshes.indices);
        pass.bind_index_buffer(&indices, IndexElementSize::_32BIT);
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

    /// Draws the sections with one kind of shading, without materials.
    fn draw_batches<'a>(
        &'a self,
        pass: &RenderPass,
        batches: &[Batch],
        shading: Shading,
        pipeline: impl Fn(&Batch) -> &'a GraphicsPipeline,
    ) {
        self.for_each_section(pass, batches, Some(shading), pipeline, |_| {});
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
        self.for_each_section(pass, batches, shading, pipeline, |material| {
            commands.push_fragment_uniform_data(1, material);
        });
    }

    fn for_each_section<'a>(
        &'a self,
        pass: &RenderPass,
        batches: &[Batch],
        shading: Option<Shading>,
        pipeline: impl Fn(&Batch) -> &'a GraphicsPipeline,
        mut before_draw: impl FnMut(&MaterialUniforms),
    ) {
        let mut bound: Option<*const GraphicsPipeline> = None;
        for batch in batches {
            let mesh: &MeshInfo = &self.meshes.meshes[batch.mesh as usize];
            for section in mesh
                .sections
                .iter()
                .filter(|s| shading.is_none_or(|wanted| s.shading == wanted))
            {
                let pipeline = pipeline(batch);
                if bound != Some(std::ptr::from_ref(pipeline)) {
                    pass.bind_graphics_pipeline(pipeline);
                    bound = Some(pipeline);
                }
                before_draw(&section.material);
                pass.draw_indexed_primitives(
                    section.index_count,
                    batch.count,
                    section.first_index,
                    mesh.vertex_offset,
                    batch.first,
                );
            }
        }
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

fn choose_formats(device: &Device) -> Result<Formats> {
    let supported = |format, usage| raw::supports_format(device, format, TextureType::_2D, usage);
    let depth = [
        TextureFormat::D32Float,
        TextureFormat::D24Unorm,
        TextureFormat::D16Unorm,
    ]
    .into_iter()
    .find(|&f| supported(f, TextureUsage::DEPTH_STENCIL_TARGET))
    .context("the GPU has no usable depth buffer format")?;
    let sampled_target = TextureUsage::COLOR_TARGET | TextureUsage::SAMPLER;
    let compact = TextureFormat::R11g11b10Ufloat;
    // All fixed choices below are guaranteed by SDL.
    Ok(Formats {
        hdr: TextureFormat::R16g16b16a16Float,
        bloom: if supported(compact, sampled_target) {
            compact
        } else {
            TextureFormat::R16g16b16a16Float
        },
        depth,
        shadow: TextureFormat::D16Unorm,
        prepass: TextureFormat::R32g32Float,
        occlusion: TextureFormat::R8g8b8a8Unorm,
        mask: TextureFormat::R8g8b8a8Unorm,
    })
}

fn choose_samples(device: &Device, formats: &Formats, quality: Quality) -> SampleCount {
    let wanted: &[SampleCount] = match quality {
        Quality::Low => &[SampleCount::MSAA2x],
        // Every GPU supports 4x, but not all of them 2x.
        Quality::Medium => &[SampleCount::MSAA2x, SampleCount::MSAA4x],
        Quality::High => &[SampleCount::MSAA4x, SampleCount::MSAA2x],
    };
    wanted
        .iter()
        .copied()
        .find(|&s| {
            [formats.hdr, formats.depth]
                .iter()
                .all(|&f| raw::supports_samples(device, f, s))
        })
        .unwrap_or(SampleCount::NoMultiSampling)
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

/// The lights that matter most around the machine, at most
/// [`MAX_POINT_LIGHTS`].
fn strongest_lights(scene: &Scene) -> Vec<pf_scene::PointLight> {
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
    if lights.len() > MAX_POINT_LIGHTS {
        let area = scene.shadow_extent.length().max(1.0);
        let weight = |l: &pf_scene::PointLight| {
            let distance = l.position.truncate().distance(scene.shadow_center);
            l.color.max_element() * l.radius / (1.0 + (distance / area).powi(2))
        };
        lights.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
        lights.truncate(MAX_POINT_LIGHTS);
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
    use pf_scene::{Camera, PointLight};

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
        let lights = strongest_lights(&scene);
        assert_eq!(lights.len(), MAX_POINT_LIGHTS);
        assert!(lights.iter().all(|l| l.color.x >= 24.0));
    }
}
