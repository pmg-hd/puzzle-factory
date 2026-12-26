//! Renders test scenes to PNG files without a window.
//!
//! ```text
//! SDL_VIDEODRIVER=offscreen cargo run --release -p pf-render --example gallery -- \
//!     [--out DIR] [--assets DIR] [--quality low|medium|high] [--size WxH] [--scale S] [--only NAME]
//! ```
//!
//! `--window FRAMES` presents that many frames in a real window instead, while
//! resizing, minimising and changing the settings.

use anyhow::{Context, Result, bail};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4, vec2, vec3};
use pf_render::{Quality, Renderer, Settings};
use pf_scene::assets::DirAssets;
use pf_scene::ui::{AtlasUpdate, FONT_ATLAS_SIZE, UiBatch, icon_uv};
use pf_scene::{
    Beam, Camera, ClipRect, Color, Instance, Material, MeshData, MeshId, Overlay, Particle,
    ParticleKind, PointLight, Scene, Section, Shading, TextureId, UiFrame, UiQuad, UiTexture,
    Vertex, WALL_Z,
};
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::time::Instant;

struct Options {
    out: PathBuf,
    assets: PathBuf,
    settings: Settings,
    size: (u32, u32),
    only: Option<String>,
    window_frames: Option<u32>,
}

fn options() -> Result<Options> {
    let mut options = Options {
        out: PathBuf::from("target/gallery"),
        assets: PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets")),
        settings: Settings {
            quality: Quality::High,
            vsync: false,
            render_scale: 1.0,
        },
        size: (960, 540),
        only: None,
        window_frames: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("{arg} needs a value"))?;
        match arg.as_str() {
            "--out" => options.out = value.into(),
            "--assets" => options.assets = value.into(),
            "--only" => options.only = Some(value),
            "--window" => options.window_frames = Some(value.parse().context("bad --window")?),
            "--scale" => options.settings.render_scale = value.parse().context("bad --scale")?,
            "--size" => {
                let (w, h) = value.split_once('x').context("--size is WIDTHxHEIGHT")?;
                options.size = (w.parse()?, h.parse()?);
            }
            "--quality" => {
                options.settings.quality = match value.as_str() {
                    "low" => Quality::Low,
                    "medium" => Quality::Medium,
                    "high" => Quality::High,
                    _ => bail!("unknown quality {value}"),
                }
            }
            _ => bail!("unknown option {arg}"),
        }
    }
    Ok(options)
}

/// Minimal logger so that fallbacks and driver messages are visible.
struct Stderr;
impl log::Log for Stderr {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        eprintln!("[{}] {}", record.level(), record.args());
    }
    fn flush(&self) {}
}

fn main() -> Result<()> {
    log::set_logger(&Stderr).ok();
    log::set_max_level(log::LevelFilter::Info);
    let options = options()?;
    std::fs::create_dir_all(&options.out)?;

    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let mut meshes = Meshes::default();
    let library = Library::new(&mut meshes);
    let start = Instant::now();
    let assets = DirAssets::new(&options.assets);
    if let Some(frames) = options.window_frames {
        return present(&sdl, &video, &assets, &meshes.0, &library, &options, frames);
    }
    let mut renderer = Renderer::headless(&video, &assets, &meshes.0, options.settings)?;
    println!(
        "{} ready after {:.1?}",
        renderer.driver_name(),
        start.elapsed()
    );

    renderer.render_icons(&library.icons())?;
    let scenes: [(&str, Scene, UiFrame); 5] = [
        ("materials", library.materials(), UiFrame::default()),
        ("workshop", library.workshop(), UiFrame::default()),
        ("effects", library.effects(), UiFrame::default()),
        ("overlays", library.overlays(), UiFrame::default()),
        ("interface", library.workshop(), interface(options.size)),
    ];
    for (name, scene, ui) in &scenes {
        if options.only.as_ref().is_some_and(|only| only != name) {
            continue;
        }
        let start = Instant::now();
        let image = renderer.capture(scene, ui, options.size.0, options.size.1)?;
        let path = options.out.join(format!("{name}.png"));
        image.save(&path)?;
        println!("{} in {:.0?}", path.display(), start.elapsed());
    }
    Ok(())
}

/// Exercises everything that only happens with a swapchain.
fn present(
    sdl: &sdl3::Sdl,
    video: &sdl3::VideoSubsystem,
    assets: &DirAssets,
    meshes: &[MeshData],
    library: &Library,
    options: &Options,
    frames: u32,
) -> Result<()> {
    let (width, height) = options.size;
    let mut window = video
        .window("Gallery", width, height)
        .position_centered()
        .resizable()
        .build()?;
    let mut events = sdl.event_pump()?;
    let mut renderer = Renderer::new(video, &window, assets, meshes, options.settings)?;
    renderer.render_icons(&library.icons())?;
    let mut scene = library.workshop();
    let start = Instant::now();
    for frame in 0..frames {
        if events
            .poll_iter()
            .any(|e| matches!(e, sdl3::event::Event::Quit { .. }))
        {
            break;
        }
        let step = frames / 6;
        if step > 0 && frame % step == 0 {
            match frame / step {
                1 => window.set_size(width * 3 / 4, height)?,
                2 => _ = window.minimize(),
                3 => _ = window.restore(),
                4 => {
                    let settings = Settings {
                        quality: Quality::Low,
                        vsync: true,
                        render_scale: 0.7,
                    };
                    renderer.set_settings(settings, assets)?;
                }
                5 => {
                    renderer.set_settings(options.settings, assets)?;
                    window.set_size(width, height)?;
                }
                _ => {}
            }
        }
        scene.camera.eye.x = (frame as f32 * 0.05).sin() * 0.3;
        renderer.render(&scene, &interface(window.size_in_pixels()))?;
    }
    println!("{frames} frames in {:.1?}", start.elapsed());
    Ok(())
}

#[derive(Default)]
struct Meshes(Vec<MeshData>);

impl Meshes {
    fn add(&mut self, parts: Vec<(Material, Geometry)>) -> MeshId {
        let mut mesh = MeshData::default();
        for (material, geometry) in parts {
            let base = mesh.vertices.len() as u32;
            let first_index = mesh.indices.len() as u32;
            mesh.vertices.extend(geometry.vertices);
            mesh.indices
                .extend(geometry.indices.iter().map(|i| i + base));
            mesh.sections.push(Section {
                material,
                first_index,
                index_count: geometry.indices.len() as u32,
            });
        }
        self.0.push(mesh);
        MeshId(self.0.len() as u32 - 1)
    }
}

#[derive(Default)]
struct Geometry {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Geometry {
    /// Rows of a deformed plane. `at` returns position and normal for
    /// parameters from 0 to 1; `size` converts them to metres of texture.
    fn grid(columns: u32, rows: u32, size: Vec2, at: impl Fn(f32, f32) -> (Vec3, Vec3)) -> Self {
        let mut g = Self::default();
        for j in 0..=rows {
            for i in 0..=columns {
                let (u, v) = (i as f32 / columns as f32, j as f32 / rows as f32);
                let (p, n) = at(u, v);
                let step = 1e-3;
                let tangent = (at(u + step, v).0 - at(u - step, v).0).normalize_or(Vec3::X);
                let along_v = at(u, v + step).0 - at(u, v - step).0;
                let sign = if n.cross(tangent).dot(along_v) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                g.vertices.push(Vertex {
                    position: p.into(),
                    normal: n.into(),
                    tangent: tangent.extend(sign).into(),
                    uv: (vec2(u, v) * size).into(),
                    color: [255; 4],
                });
            }
        }
        for j in 0..rows {
            for i in 0..columns {
                let a = j * (columns + 1) + i;
                let b = a + columns + 1;
                g.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        // Make sure that the front faces look along the normals.
        if let [a, b, c, ..] = g.indices[g.indices.len() / 2 / 6 * 6..] {
            let p = |i: u32| Vec3::from(g.vertices[i as usize].position);
            let face = (p(b) - p(a)).cross(p(c) - p(a));
            if face.dot(g.vertices[a as usize].normal.into()) < 0.0 {
                g.indices
                    .as_chunks_mut::<3>()
                    .0
                    .iter_mut()
                    .for_each(|t| t.swap(1, 2));
            }
        }
        g
    }

    fn join(parts: impl IntoIterator<Item = Self>) -> Self {
        let mut all = Self::default();
        for part in parts {
            let base = all.vertices.len() as u32;
            all.vertices.extend(part.vertices);
            all.indices.extend(part.indices.iter().map(|i| i + base));
        }
        all
    }

    fn sphere(radius: f32) -> Self {
        Self::grid(64, 32, vec2(TAU * radius, PI * radius), |u, v| {
            let (s, c) = (u * TAU).sin_cos();
            let (sv, cv) = (v * PI).sin_cos();
            let n = vec3(c * sv, cv, s * sv);
            (n * radius, n)
        })
    }

    /// Box with rounded edges made of six bent faces.
    fn rounded_box(size: Vec3, radius: f32) -> Self {
        let inner = size * 0.5 - radius;
        Self::join(
            [
                Vec3::X,
                Vec3::NEG_X,
                Vec3::Y,
                Vec3::NEG_Y,
                Vec3::Z,
                Vec3::NEG_Z,
            ]
            .map(|n| {
                let u_axis = if n.y == 0.0 {
                    Vec3::Y.cross(n)
                } else {
                    Vec3::X
                };
                let v_axis = u_axis.cross(n);
                let extent = vec2(size.dot(u_axis.abs()), size.dot(v_axis.abs()));
                // Spend the vertices on the rounded borders.
                let spread = |t: f32, length: f32| {
                    let r = radius / length;
                    let k = (t * 12.0).clamp(0.0, 12.0);
                    let x = if k <= 5.0 {
                        r * k / 5.0
                    } else if k >= 7.0 {
                        1.0 - r * (12.0 - k) / 5.0
                    } else {
                        r + (1.0 - 2.0 * r) * (k - 5.0) / 2.0
                    };
                    (x - 0.5) * length
                };
                Self::grid(12, 12, extent, |u, v| {
                    let p = n * size.dot(n.abs()) * 0.5
                        + u_axis * spread(u, extent.x)
                        + v_axis * spread(v, extent.y);
                    let core = p.clamp(-inner, inner);
                    let normal = (p - core).normalize();
                    (core + normal * radius, normal)
                })
            }),
        )
    }

    /// Surface of revolution around y through `(radius, height)` points.
    fn lathe(profile: &[Vec2]) -> Self {
        Self::join(profile.windows(2).map(|w| {
            let (a, b) = (w[0], w[1]);
            let slope = (b - a).normalize();
            Self::grid(64, 1, vec2(TAU * a.x.max(b.x), a.distance(b)), |u, v| {
                let (s, c) = (u * TAU).sin_cos();
                let p = a.lerp(b, v);
                (
                    vec3(c * p.x, p.y, s * p.x),
                    vec3(c * slope.y, -slope.x, s * slope.y),
                )
            })
        }))
    }

    fn torus(major: f32, minor: f32) -> Self {
        Self::grid(72, 24, vec2(TAU * major, TAU * minor), |u, v| {
            let (s, c) = (u * TAU).sin_cos();
            let (sv, cv) = (v * TAU).sin_cos();
            let n = vec3(c * cv, s * cv, sv);
            (vec3(c, s, 0.0) * major + n * minor, n)
        })
    }
}

fn matte(texture: TextureId, tint: Vec3) -> Material {
    Material {
        texture,
        tint: tint.into(),
        ..Default::default()
    }
}

struct Library {
    room: MeshId,
    grid: Vec<MeshId>,
    materials: Vec<MeshId>,
    plank: MeshId,
    crate_box: MeshId,
    toy_ball: MeshId,
    chrome_ball: MeshId,
    ring: MeshId,
    jar: MeshId,
    bulb: MeshId,
    candle: MeshId,
    paint_box: MeshId,
}

impl Library {
    fn new(meshes: &mut Meshes) -> Self {
        let wall = Geometry::grid(1, 1, vec2(14.0, 8.0), |u, v| {
            (vec3(u * 14.0 - 7.0, 5.0 - v * 8.0, WALL_Z), Vec3::Z)
        });
        let floor = Geometry::grid(1, 1, vec2(14.0, 6.0), |u, v| {
            (vec3(u * 14.0 - 7.0, -1.5, WALL_Z + v * 6.0), Vec3::Y)
        });
        let room = meshes.add(vec![
            (
                Material {
                    uv_scale: 0.6,
                    ..matte(TextureId::Plaster, vec3(0.62, 0.56, 0.47))
                },
                wall,
            ),
            (
                Material {
                    uv_scale: 0.7,
                    clearcoat: 0.25,
                    ..matte(TextureId::WoodPlanks, Vec3::ONE)
                },
                floor,
            ),
        ]);
        let grid = [false, true]
            .into_iter()
            .flat_map(|metal| (0..7).map(move |i| (metal, i as f32 / 6.0)))
            .map(|(metal, roughness)| {
                let tint = if metal {
                    vec3(0.95, 0.70, 0.36)
                } else {
                    vec3(0.55, 0.05, 0.04)
                };
                let material = Material {
                    metallic: if metal { 1.0 } else { 0.0 },
                    // The smooth texture has a roughness of its own.
                    roughness: roughness * 1.15,
                    normal_strength: 0.0,
                    ..matte(TextureId::Smooth, tint)
                };
                meshes.add(vec![(material, Geometry::sphere(0.2))])
            })
            .collect();
        let materials = TextureId::ALL
            .into_iter()
            .map(|t| {
                let metal = matches!(
                    t,
                    TextureId::MetalBrushed | TextureId::MetalPlate | TextureId::MetalWorn
                );
                let tint = match t {
                    TextureId::Leather => vec3(0.75, 0.25, 0.08),
                    TextureId::Felt => vec3(0.08, 0.28, 0.14),
                    TextureId::Rubber => vec3(0.05, 0.05, 0.055),
                    TextureId::Enamel => vec3(0.05, 0.22, 0.55),
                    TextureId::Rope => vec3(0.75, 0.56, 0.34),
                    _ => Vec3::ONE,
                };
                let material = Material {
                    metallic: if metal { 1.0 } else { 0.0 },
                    clearcoat: if matches!(t, TextureId::WoodLight | TextureId::Enamel) {
                        0.8
                    } else {
                        0.0
                    },
                    uv_scale: 2.0,
                    ..matte(t, tint)
                };
                meshes.add(vec![(
                    material,
                    Geometry::rounded_box(Vec3::splat(0.42), 0.05),
                )])
            })
            .collect();
        let varnish = Material {
            clearcoat: 0.6,
            uv_scale: 1.2,
            ..matte(TextureId::WoodLight, Vec3::ONE)
        };
        let steel = Material {
            metallic: 1.0,
            uv_scale: 2.0,
            ..matte(TextureId::MetalBrushed, Vec3::splat(0.95))
        };
        let glass = Material {
            shading: Shading::Glass,
            alpha: 0.06,
            roughness: 0.1,
            ..matte(TextureId::Smooth, vec3(0.85, 0.95, 0.92))
        };
        let wax = Material {
            roughness: 1.3,
            ..matte(TextureId::Smooth, vec3(0.90, 0.84, 0.70))
        };
        let bulb_profile: Vec<Vec2> = (0..=24)
            .map(|i| {
                let t = i as f32 / 24.0;
                let a = t * 2.55;
                vec2(
                    (a.sin() * 0.16).max(if i == 0 { 0.0 } else { 0.05 }),
                    a.cos() * 0.16,
                )
            })
            .rev()
            .collect();
        let jar_profile = [
            vec2(0.0, -0.28),
            vec2(0.20, -0.28),
            vec2(0.24, -0.24),
            vec2(0.24, 0.2),
            vec2(0.19, 0.27),
            vec2(0.19, 0.32),
        ];
        Self {
            room,
            grid,
            materials,
            plank: meshes.add(vec![(
                varnish,
                Geometry::rounded_box(vec3(2.0, 0.12, 0.5), 0.015),
            )]),
            crate_box: meshes.add(vec![(
                Material {
                    uv_scale: 1.5,
                    ..matte(TextureId::WoodDark, Vec3::splat(1.6))
                },
                Geometry::rounded_box(Vec3::splat(0.6), 0.02),
            )]),
            toy_ball: meshes.add(vec![(
                Material {
                    clearcoat: 1.0,
                    ..matte(TextureId::Enamel, vec3(0.85, 0.06, 0.03))
                },
                Geometry::sphere(0.22),
            )]),
            chrome_ball: meshes.add(vec![(
                Material {
                    metallic: 1.0,
                    roughness: 0.15,
                    ..matte(TextureId::Smooth, Vec3::splat(0.95))
                },
                Geometry::sphere(0.18),
            )]),
            ring: meshes.add(vec![(steel, Geometry::torus(0.28, 0.05))]),
            jar: meshes.add(vec![(glass, Geometry::lathe(&jar_profile))]),
            bulb: meshes.add(vec![
                (
                    Material {
                        emissive: [9.0, 6.6, 3.6],
                        ..matte(TextureId::Smooth, Vec3::ONE)
                    },
                    Geometry::sphere(0.045),
                ),
                (
                    Material {
                        alpha: 0.04,
                        ..glass
                    },
                    Geometry::lathe(&bulb_profile),
                ),
                (steel, {
                    let mut g = Geometry::lathe(&[
                        vec2(0.0, -0.27),
                        vec2(0.06, -0.26),
                        vec2(0.075, -0.13),
                        vec2(0.075, -0.11),
                    ]);
                    g.vertices.iter_mut().for_each(|v| v.uv[0] *= 3.0);
                    g
                }),
            ]),
            candle: meshes.add(vec![
                (
                    wax,
                    Geometry::lathe(&[
                        vec2(0.09, -0.25),
                        vec2(0.09, 0.13),
                        vec2(0.075, 0.15),
                        vec2(0.0, 0.12),
                    ]),
                ),
                (
                    matte(TextureId::Smooth, Vec3::splat(0.03)),
                    Geometry::lathe(&[vec2(0.008, 0.12), vec2(0.006, 0.18)]),
                ),
            ]),
            paint_box: meshes.add(vec![(
                Material {
                    clearcoat: 0.7,
                    ..matte(TextureId::Enamel, vec3(0.03, 0.32, 0.42))
                },
                Geometry::rounded_box(vec3(0.5, 0.9, 0.5), 0.05),
            )]),
        }
    }

    fn base(&self, height: f32) -> Scene {
        let mut scene = Scene::new(Camera {
            eye: vec3(0.0, 0.35, 7.0),
            target: vec3(0.0, -0.1, 0.0),
            up: Vec3::Y,
            fov_y: (height * 0.5 / 7.0f32).atan() * 2.0,
            near: 0.5,
            far: 40.0,
        });
        scene.shadow_extent = vec2(8.0, 5.0);
        scene
            .instances
            .push(Instance::new(self.room, Mat4::IDENTITY));
        scene
    }

    fn materials(&self) -> Scene {
        let mut scene = self.base(3.8);
        for (i, mesh) in self.grid.iter().enumerate() {
            let position = vec3(
                (i % 7) as f32 * 0.52 - 3.0 + 0.1,
                1.15 - (i / 7) as f32 * 0.52,
                0.0,
            );
            scene
                .instances
                .push(Instance::new(*mesh, Mat4::from_translation(position)));
        }
        for (i, mesh) in self.materials.iter().enumerate() {
            let position = vec3(
                (i % 9) as f32 * 0.68 - 2.72,
                -0.3 - (i / 9) as f32 * 0.88,
                0.1,
            );
            let turn = Quat::from_rotation_x(0.35) * Quat::from_rotation_y(0.6);
            scene.instances.push(Instance::new(
                *mesh,
                Mat4::from_rotation_translation(turn, position),
            ));
        }
        scene.instances.push(Instance::new(
            self.chrome_ball,
            Mat4::from_translation(vec3(1.2, 0.9, 0.0)),
        ));
        scene.instances.push(Instance::new(
            self.toy_ball,
            Mat4::from_translation(vec3(1.8, 0.9, 0.0)),
        ));
        scene.instances.push(Instance::new(
            self.jar,
            Mat4::from_translation(vec3(2.5, 0.9, 0.0)),
        ));
        scene
    }

    fn workshop(&self) -> Scene {
        let mut scene = self.base(3.6);
        let mut put = |mesh: MeshId, position: Vec3, angle: f32| {
            let transform = Mat4::from_rotation_translation(Quat::from_rotation_z(angle), position);
            scene.instances.push(Instance::new(mesh, transform));
        };
        put(self.plank, vec3(-1.3, 0.35, 0.0), -0.22);
        put(self.toy_ball, vec3(-1.95, 0.77, 0.0), 0.4);
        put(self.plank, vec3(0.9, -0.35, 0.0), 0.12);
        put(self.chrome_ball, vec3(0.55, -0.14, 0.0), 0.0);
        put(self.crate_box, vec3(-2.3, -1.2, 0.0), 0.0);
        put(self.crate_box, vec3(-1.6, -1.2, 0.35), 0.0);
        put(self.crate_box, vec3(-1.95, -0.6, 0.1), 0.0);
        put(self.ring, vec3(0.1, 1.05, 0.0), 0.0);
        put(self.jar, vec3(1.35, -0.0, 0.0), 0.12);
        put(self.paint_box, vec3(2.35, -1.05, 0.0), 0.0);
        put(self.candle, vec3(0.1, -1.25, 0.2), 0.0);
        put(self.bulb, vec3(2.35, -0.33, 0.0), 0.0);
        // The bulb glows.
        if let Some(bulb) = scene.instances.last_mut() {
            bulb.glow = 1.0;
        }
        scene.lights.push(PointLight {
            position: vec3(2.35, -0.33, 0.1),
            color: vec3(1.5, 1.05, 0.55),
            radius: 3.0,
        });
        self.flame(&mut scene, vec3(0.1, -0.93, 0.2));
        scene
    }

    fn flame(&self, scene: &mut Scene, position: Vec3) {
        scene.particles.push(particle(
            ParticleKind::Fire,
            position,
            0.17,
            Vec4::new(1.6, 1.5, 1.4, 1.0),
            0.37,
        ));
        scene.lights.push(PointLight {
            position: position + vec3(0.0, 0.05, 0.12),
            color: vec3(1.4, 0.72, 0.24),
            radius: 3.5,
        });
    }

    fn effects(&self) -> Scene {
        let mut scene = self.base(3.6);
        scene.sun.color *= 0.35;
        scene.environment.ambient = 0.4;
        let at = |p: Vec3| Mat4::from_translation(p);
        scene
            .instances
            .push(Instance::new(self.candle, at(vec3(-2.6, -1.25, 0.2))));
        self.flame(&mut scene, vec3(-2.6, -0.93, 0.2));
        // Campfire made of many tongues.
        for i in 0..14 {
            let seed = i as f32 / 14.0;
            let offset = vec3(
                (seed * 41.0).sin() * 0.22,
                (seed * 17.0).sin().abs() * 0.25 - 1.1,
                (seed * 29.0).cos() * 0.12,
            );
            let size = 0.24 + 0.22 * (seed * 7.0).fract();
            scene.particles.push(particle(
                ParticleKind::Fire,
                vec3(-1.3, 0.0, 0.0) + offset,
                size,
                Vec4::new(1.0, 0.95, 0.9, 0.6),
                seed,
            ));
        }
        scene.lights.push(PointLight {
            position: vec3(-1.3, -0.8, 0.3),
            color: vec3(4.5, 1.9, 0.5),
            radius: 4.0,
        });
        for i in 0..16 {
            let t = i as f32 / 16.0;
            let position = vec3(
                -1.25 + (t * 9.0).sin() * 0.12 + t * 0.25,
                -0.5 + t * 1.9,
                -0.05,
            );
            let grey = 0.25 + 0.2 * t;
            let color = Vec4::new(grey, grey * 0.97, grey * 0.95, 0.55 * (1.0 - t) + 0.05);
            scene.particles.push(Particle {
                rotation: t * 11.0,
                ..particle(
                    ParticleKind::Smoke,
                    position,
                    0.35 + t * 0.6,
                    color,
                    (t * 13.7).fract(),
                )
            });
        }
        // Explosion of sparks and chips.
        for i in 0..40 {
            let seed = (i as f32 * 0.618_034).fract();
            let angle = seed * TAU;
            let speed = 2.0 + 5.0 * (seed * 13.0).fract();
            let velocity = vec3(angle.cos(), angle.sin(), (seed * 31.0).sin() * 0.3) * speed;
            let position = vec3(0.75, 0.2, 0.0) + velocity * 0.09;
            let spark = particle(
                ParticleKind::Spark,
                position,
                0.03,
                Vec4::new(9.0, 4.5, 1.2, 1.0),
                seed,
            );
            scene.particles.push(Particle { velocity, ..spark });
            if i % 2 == 0 {
                let hue = vec3(
                    (angle).sin() * 0.5 + 0.5,
                    (angle + 2.1).sin() * 0.5 + 0.5,
                    (angle + 4.2).sin() * 0.5 + 0.5,
                );
                let chip = particle(
                    ParticleKind::Debris,
                    position * 0.9 + vec3(0.1, 0.35, 0.2),
                    0.07,
                    (hue * 0.8).extend(1.0),
                    seed,
                );
                scene.particles.push(Particle {
                    rotation: seed * 9.0,
                    ..chip
                });
            }
        }
        scene.particles.push(particle(
            ParticleKind::Glow,
            vec3(0.75, 0.2, 0.0),
            1.2,
            Vec4::new(3.0, 1.6, 0.6, 1.0),
            0.0,
        ));
        scene
            .instances
            .push(Instance::new(self.paint_box, at(vec3(2.4, -1.05, 0.0))));
        scene.beams.push(Beam {
            from: vec3(1.2, 1.3, 0.0),
            to: vec3(2.9, 0.1, 0.0),
            from_radius: 0.07,
            to_radius: 0.45,
            color: vec3(2.4, 2.2, 1.6),
        });
        scene
            .instances
            .push(Instance::new(self.jar, at(vec3(0.5, -1.2, 0.3))));
        scene
            .instances
            .push(Instance::new(self.chrome_ball, at(vec3(0.0, -1.32, 0.5))));
        scene
    }

    fn overlays(&self) -> Scene {
        let mut scene = self.base(3.6);
        let kinds = [
            Overlay::None,
            Overlay::Hover,
            Overlay::Selected,
            Overlay::GhostValid,
            Overlay::GhostInvalid,
        ];
        for (i, overlay) in kinds.into_iter().enumerate() {
            let x = i as f32 * 1.15 - 2.3;
            for (mesh, y) in [
                (self.toy_ball, 0.8),
                (self.jar, 0.05),
                (self.paint_box, -1.05),
            ] {
                // Mirrored on purpose: culling and lighting must not change.
                let flip = if i % 2 == 1 {
                    vec3(-1.0, 1.0, 1.0)
                } else {
                    Vec3::ONE
                };
                let transform = Mat4::from_translation(vec3(x, y, 0.0)) * Mat4::from_scale(flip);
                scene.instances.push(Instance {
                    overlay,
                    ..Instance::new(mesh, transform)
                });
            }
        }
        scene
    }

    fn icons(&self) -> Vec<Scene> {
        [
            self.toy_ball,
            self.plank,
            self.jar,
            self.bulb,
            self.ring,
            self.crate_box,
            self.candle,
            self.paint_box,
        ]
        .into_iter()
        .map(|mesh| {
            let height = if mesh == self.plank { 2.2 } else { 1.0 };
            let mut camera = Camera::facing(Vec2::ZERO, height, 0.4);
            camera.eye += vec3(-0.4, 0.5, 0.0);
            let mut scene = Scene::new(camera);
            scene.shadow_extent = Vec2::splat(2.2);
            let turn = Quat::from_rotation_y(0.5);
            scene
                .instances
                .push(Instance::new(mesh, Mat4::from_quat(turn)).with_glow(1.0));
            scene
        })
        .collect()
    }
}

fn particle(kind: ParticleKind, position: Vec3, size: f32, color: Vec4, seed: f32) -> Particle {
    Particle {
        kind,
        position,
        velocity: Vec3::ZERO,
        size,
        rotation: 0.0,
        color,
        seed,
    }
}

/// Coverage of a thick polyline, standing in for a rasterised glyph.
fn glyph(size: u32, strokes: &[(Vec2, Vec2)]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let p = vec2(x as f32 + 0.5, y as f32 + 0.5) / size as f32;
            let distance = strokes
                .iter()
                .map(|(a, b)| {
                    let ab = *b - *a;
                    let t = ((p - *a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
                    p.distance(*a + ab * t)
                })
                .fold(f32::MAX, f32::min);
            let coverage = (0.5 - (distance - 0.06) * size as f32).clamp(0.0, 1.0);
            pixels.push((coverage * 255.0) as u8);
        }
    }
    pixels
}

fn interface(size: (u32, u32)) -> UiFrame {
    let mut ui = UiFrame::default();
    let (w, h) = (size.0 as f32, size.1 as f32);
    let quad = |rect: [f32; 4], top: Color, bottom: Color| UiQuad {
        rect,
        color: bytemuck::cast(top),
        color2: bytemuck::cast(bottom),
        ..Default::default()
    };
    let panel = [w * 0.03, h * 0.06, w * 0.40, h * 0.62];
    let shadow = [
        panel[0] - 14.0,
        panel[1] - 8.0,
        panel[2] + 28.0,
        panel[3] + 28.0,
    ];
    ui.quads.push(UiQuad {
        softness: 22.0,
        radius: 24.0,
        ..quad(shadow, Color::BLACK.alpha(0.5), Color::BLACK.alpha(0.5))
    });
    ui.quads.push(UiQuad {
        radius: 16.0,
        border: 1.5,
        border_color: bytemuck::cast(Color::WHITE.alpha(0.25)),
        ..quad(
            panel,
            Color::hex(0x2b3340).alpha(0.94),
            Color::hex(0x171b22).alpha(0.94),
        )
    });
    // Letters A V N, uploaded as an atlas update.
    let letters: [&[(Vec2, Vec2)]; 3] = [
        &[
            (vec2(0.15, 0.9), vec2(0.5, 0.1)),
            (vec2(0.5, 0.1), vec2(0.85, 0.9)),
            (vec2(0.3, 0.62), vec2(0.7, 0.62)),
        ],
        &[
            (vec2(0.15, 0.1), vec2(0.5, 0.9)),
            (vec2(0.5, 0.9), vec2(0.85, 0.1)),
        ],
        &[
            (vec2(0.2, 0.9), vec2(0.2, 0.1)),
            (vec2(0.2, 0.1), vec2(0.8, 0.9)),
            (vec2(0.8, 0.9), vec2(0.8, 0.1)),
        ],
    ];
    for (i, strokes) in (0..).zip(letters) {
        let x = 3 + i * 40;
        ui.atlas_updates.push(AtlasUpdate {
            x,
            y: 5,
            w: 32,
            h: 32,
            pixels: glyph(32, strokes),
        });
        let atlas = FONT_ATLAS_SIZE as f32;
        let uv = [
            x as f32 / atlas,
            5.0 / atlas,
            (x + 32) as f32 / atlas,
            37.0 / atlas,
        ];
        let rect = [
            panel[0] + 20.0 + i as f32 * 34.0,
            panel[1] + 14.0,
            32.0,
            32.0,
        ];
        let color = Color::hex(0xffd36b);
        ui.quads.push(UiQuad {
            uv,
            texture: UiTexture::Font as u32,
            ..quad(rect, color, color)
        });
    }
    let slot = (panel[2] - 60.0) / 4.0;
    for i in 0..8u32 {
        let (x, y) = (
            panel[0] + 20.0 + (i % 4) as f32 * (slot + 7.0),
            panel[1] + 62.0 + (i / 4) as f32 * (slot + 9.0),
        );
        let rect = [x, y, slot, slot];
        ui.quads.push(UiQuad {
            radius: 10.0,
            border: if i == 2 { 2.5 } else { 1.0 },
            border_color: bytemuck::cast(if i == 2 {
                Color::hex(0xffb340)
            } else {
                Color::WHITE.alpha(0.12)
            }),
            ..quad(rect, Color::hex(0x4a5568), Color::hex(0x323b49))
        });
        ui.quads.push(UiQuad {
            uv: icon_uv(i),
            texture: UiTexture::Icon as u32,
            rotation: if i == 5 { 0.4 } else { 0.0 },
            ..quad(rect, Color::WHITE, Color::WHITE)
        });
    }
    let button = [w * 0.62, h * 0.85, w * 0.17, h * 0.09];
    ui.quads.push(UiQuad {
        radius: 100.0,
        border: 2.0,
        border_color: bytemuck::cast(Color::hex(0xd8ffd9)),
        ..quad(button, Color::hex(0x5fce6a), Color::hex(0x2c8a3b))
    });
    let red = Color::hex(0xe2543f);
    ui.quads.push(UiQuad {
        radius: 6.0,
        rotation: 0.3,
        ..quad([w * 0.86, h * 0.82, 60.0, 60.0], red, red)
    });
    let all = ui.quads.len() as u32;
    ui.batches.push(UiBatch {
        clip: None,
        first_quad: 0,
        quad_count: all,
    });
    // Only the left half of this disc may be visible.
    ui.quads.push(UiQuad {
        radius: 40.0,
        ..quad(
            [w * 0.5, h * 0.1, 80.0, 80.0],
            Color::WHITE,
            Color::hex(0x6aa8ff),
        )
    });
    let clip = ClipRect {
        x: (w * 0.5) as i32,
        y: 0,
        w: 40,
        h: h as i32,
    };
    ui.batches.push(UiBatch {
        clip: Some(clip),
        first_quad: all,
        quad_count: 1,
    });
    ui
}
