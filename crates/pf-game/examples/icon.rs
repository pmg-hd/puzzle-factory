//! Renders the program icon for Windows and Android with the game's own parts:
//!
//! ```text
//! cargo run --release -p pf-game --example icon
//! ```

use anyhow::{Context as _, Result};
use glam::{Mat4, Vec2, Vec3, vec2, vec3};
use image::{Rgba, RgbaImage, imageops};
use pf_core::{Machine, PartKind, Placed};
use pf_models::{Emit, Models};
use pf_render::{Quality, Renderer, Settings};
use pf_scene::{Camera, PointLight, Scene, UiFrame};
use std::path::Path;

/// Rendered larger and scaled down for smooth edges.
const SIZE: u32 = 1024;

fn scene(models: &Models, background: Vec3) -> Scene {
    let mut camera = Camera::facing(vec2(0.0, 0.0), 2.75, 0.3);
    let tilt = Mat4::from_rotation_y(-0.42) * Mat4::from_rotation_x(-0.2);
    camera.eye = tilt.transform_point3(camera.eye);
    let mut scene = Scene::new(camera);
    scene.shadow_extent = Vec2::splat(5.0);
    scene.environment.background = background;
    scene.environment.vignette = 0.0;
    scene.environment.exposure *= 1.25;
    scene.lights.push(PointLight {
        position: vec3(-2.0, 1.5, 3.0),
        color: vec3(1.0, 0.75, 0.5) * 9.0,
        radius: 9.0,
    });
    let machine = Machine {
        parts: vec![Placed::new(1, PartKind::LargeGear, -0.16, 0.16)],
        links: Vec::new(),
    };
    let ball = Machine {
        parts: vec![Placed::new(2, PartKind::BowlingBall, 0.0, 0.0)],
        links: Vec::new(),
    };
    let mut out = Emit::new(&mut scene, 0.0);
    let mut gear = pf_core::sim::rest_views(&machine).0;
    gear[0].spin = 0.12;
    models.emit_parts(&gear, &mut out);
    // The ball lies in front of the gear, a little larger than life, with its
    // finger holes towards the viewer.
    let first = out.instances.len();
    let mut view = pf_core::sim::rest_views(&ball).0;
    view[0].angle = -0.5;
    models.emit_parts(&view, &mut out);
    let place = Mat4::from_translation(vec3(0.16, -0.40, 0.85))
        * Mat4::from_rotation_y(-0.6)
        * Mat4::from_scale(Vec3::splat(1.42));
    for instance in &mut out.instances[first..] {
        instance.transform = place * instance.transform;
    }
    scene
}

/// Pictures on black and on white tell how transparent every pixel is.
fn cut_out(renderer: &mut Renderer, models: &Models) -> Result<RgbaImage> {
    let mut shoot =
        |color| renderer.capture(&scene(models, color), &UiFrame::default(), SIZE, SIZE);
    let (black, white) = (shoot(Vec3::ZERO)?, shoot(Vec3::ONE)?);
    let span = f32::from(white.get_pixel(0, 0)[1]) - f32::from(black.get_pixel(0, 0)[1]);
    Ok(RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let (dark, light) = (black.get_pixel(x, y), white.get_pixel(x, y));
        let through = (f32::from(light[1]) - f32::from(dark[1])) / span;
        let alpha = (1.0 - through).clamp(0.0, 1.0);
        let color = |i: usize| (f32::from(dark[i]) / alpha.max(0.05)).min(255.0) as u8;
        Rgba([color(0), color(1), color(2), (alpha * 255.0).round() as u8])
    }))
}

/// Warm light from above, as in the workshop.
fn backdrop(size: u32, corner: f32) -> RgbaImage {
    let s = size as f32;
    RgbaImage::from_fn(size, size, |x, y| {
        let p = vec2(x as f32 + 0.5, y as f32 + 0.5) / s;
        let glow = (1.0 - p.distance(vec2(0.4, 0.32)) / 0.85)
            .clamp(0.0, 1.0)
            .powf(1.3);
        let color = vec3(92.0, 44.0, 22.0).lerp(vec3(255.0, 196.0, 96.0), glow);
        let q = ((p - 0.5).abs() - (0.5 - corner)).max(Vec2::ZERO);
        let alpha = if corner > 0.0 {
            ((corner - q.length()) * s + 0.5).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let [r, g, b] = color.to_array().map(|c| c as u8);
        Rgba([r, g, b, (alpha * 255.0) as u8])
    })
}

fn composed(cut_out: &RgbaImage, size: u32) -> RgbaImage {
    let mut icon = backdrop(size, 0.2);
    let inner = (size as f32 * 0.98) as u32;
    let parts = imageops::resize(cut_out, inner, inner, imageops::FilterType::Lanczos3);
    let at = i64::from((size - inner) / 2);
    imageops::overlay(&mut icon, &parts, at, at);
    icon
}

/// An icon file is a list of PNG pictures.
fn save_ico(path: &Path, images: &[RgbaImage]) -> Result<()> {
    let mut pictures = Vec::new();
    for image in images {
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png)?;
        pictures.push(png.into_inner());
    }
    let mut file = vec![0, 0, 1, 0];
    file.extend((images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (image, png) in images.iter().zip(&pictures) {
        // 256 is written as 0.
        file.extend([image.width() as u8, image.height() as u8, 0, 0, 1, 0, 32, 0]);
        file.extend((png.len() as u32).to_le_bytes());
        file.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    file.extend(pictures.concat());
    std::fs::write(path, file).with_context(|| path.display().to_string())
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let models = Models::build();
    if std::env::var_os("SDL_VIDEODRIVER").is_none() {
        sdl3::hint::set("SDL_VIDEO_DRIVER", "offscreen");
    }
    let sdl = sdl3::init()?;
    let settings = Settings {
        quality: Quality::High,
        ..Settings::default()
    };
    let assets = main::assets::GameAssets;
    let mut renderer = Renderer::headless(&sdl.video()?, &assets, models.meshes(), settings)?;
    let parts = cut_out(&mut renderer, &models)?;

    std::fs::create_dir_all(root.join("windows"))?;
    let sizes = [256, 128, 64, 48, 32, 24, 16];
    let icons = sizes.map(|size| composed(&parts, size));
    save_ico(&root.join("windows/icon.ico"), &icons)?;

    // Launchers cut any shape out of the middle two thirds of 108 dp.
    let res = root.join("android/app/src/main/res/mipmap-xxxhdpi");
    std::fs::create_dir_all(&res)?;
    let mut foreground = RgbaImage::new(432, 432);
    let inner = 276;
    let small = imageops::resize(&parts, inner, inner, imageops::FilterType::Lanczos3);
    let at = i64::from((432 - inner) / 2);
    imageops::overlay(&mut foreground, &small, at, at);
    foreground.save(res.join("ic_launcher_foreground.png"))?;
    backdrop(432, 0.0).save(res.join("ic_launcher_background.png"))?;
    Ok(())
}
