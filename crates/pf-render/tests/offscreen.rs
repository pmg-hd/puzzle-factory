//! Renders on the real graphics API. Passes without checking anything on
//! machines that have no GPU and no software Vulkan driver.

use glam::{Mat4, Vec2, Vec3, Vec4, vec3};
use pf_render::{Quality, Renderer, Settings};
use pf_scene::assets::DirAssets;
use pf_scene::ui::{AtlasUpdate, UiBatch, icon_uv};
use pf_scene::{
    AssetSource, Beam, Camera, ClipRect, Instance, Material, MeshData, MeshId, Overlay, Particle,
    ParticleKind, PointLight, Scene, Section, Shading, UiFrame, UiQuad, UiTexture, Vertex, WALL_Z,
};

/// The packaged shaders without textures and environment.
struct ShadersOnly(DirAssets);

impl AssetSource for ShadersOnly {
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(path.starts_with("shaders/"), "{path} was left out");
        self.0.read(path)
    }
}

/// A square of `size` metres facing the viewer.
fn square(size: f32, material: Material) -> MeshData {
    let corners = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
    let vertices = corners.map(|[x, y]| Vertex {
        position: [x * size, y * size, 0.0],
        normal: [0.0, 0.0, 1.0],
        tangent: [1.0, 0.0, 0.0, 1.0],
        uv: [x * size, -y * size],
        color: [255; 4],
    });
    MeshData {
        vertices: vertices.to_vec(),
        indices: vec![0, 1, 2, 0, 2, 3],
        sections: vec![Section {
            material,
            first_index: 0,
            index_count: 6,
        }],
        coarse: None,
    }
}

const WALL: MeshId = MeshId(0);
const PLATE: MeshId = MeshId(1);
const PANE: MeshId = MeshId(2);
const EMPTY: MeshId = MeshId(3);

fn meshes() -> Vec<MeshData> {
    let glass = Material {
        shading: Shading::Glass,
        alpha: 0.1,
        ..Material::default()
    };
    vec![
        square(30.0, Material::default()),
        square(1.0, Material::default()),
        square(1.0, glass),
        MeshData::default(),
    ]
}

/// A wall with a plate that hovers in front of the centre.
fn plate_scene() -> Scene {
    let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 6.0, 0.5));
    let at = |position| Mat4::from_translation(position);
    scene.instances = vec![
        Instance::new(WALL, at(vec3(0.0, 0.0, WALL_Z))),
        Instance::new(PLATE, at(Vec3::ZERO)).with_tint(vec3(1.0, 0.1, 0.1)),
    ];
    scene.environment.vignette = 0.0;
    scene
}

/// Scenes with everything a buggy caller could get wrong.
fn hostile_scenes() -> Vec<(Scene, UiFrame)> {
    let mut odd = plate_scene();
    for mesh in [EMPTY, PANE, MeshId(99), MeshId(u32::MAX)] {
        for transform in [
            Mat4::ZERO,
            Mat4::NAN,
            Mat4::from_scale(Vec3::splat(f32::INFINITY)),
        ] {
            odd.instances.push(Instance {
                overlay: Overlay::Selected,
                ..Instance::new(mesh, transform)
            });
        }
    }
    odd.lights = vec![
        PointLight {
            position: Vec3::ZERO,
            color: Vec3::ONE,
            radius: 0.5,
        };
        100
    ];
    odd.particles.push(Particle {
        kind: ParticleKind::Spark,
        position: Vec3::NAN,
        velocity: Vec3::ZERO,
        size: -1.0,
        rotation: f32::NAN,
        color: Vec4::ONE,
        seed: 2.0,
    });
    odd.beams.push(Beam {
        from: Vec3::ZERO,
        to: Vec3::ZERO,
        from_radius: 0.0,
        to_radius: 0.0,
        color: Vec3::ONE,
    });
    let ui = UiFrame {
        quads: vec![UiQuad::default(); 2],
        batches: vec![
            UiBatch {
                clip: None,
                first_quad: 1,
                quad_count: u32::MAX,
            },
            UiBatch {
                clip: Some(ClipRect {
                    x: i32::MAX,
                    y: -9,
                    w: i32::MAX,
                    h: -1,
                }),
                first_quad: u32::MAX,
                quad_count: 3,
            },
        ],
        atlas_updates: vec![AtlasUpdate {
            x: u32::MAX,
            y: 0,
            w: 4,
            h: 4,
            pixels: Vec::new(),
        }],
    };

    let mut blind = Scene::new(Camera::facing(Vec2::ZERO, 6.0, 0.5));
    blind.camera.target = blind.camera.eye;
    blind.sun.direction = Vec3::ZERO;
    blind.shadow_extent = Vec2::ZERO;
    vec![(odd, ui), (blind, UiFrame::default())]
}

fn brightness(image: &image::RgbaImage, x: u32, y: u32) -> u32 {
    let mut sum = 0;
    for dy in 0..4 {
        for dx in 0..4 {
            sum += image.get_pixel(x + dx, y + dy).0[..3]
                .iter()
                .map(|c| u32::from(*c))
                .sum::<u32>();
        }
    }
    sum / 16
}

// One function because SDL has to stay on one thread.
#[test]
fn renders_offscreen() {
    sdl3::hint::set("SDL_VIDEO_DRIVER", "offscreen");
    let Ok(sdl) = sdl3::init() else {
        eprintln!("skipped: SDL does not start");
        return;
    };
    let Ok(video) = sdl.video() else {
        eprintln!("skipped: no offscreen video driver");
        return;
    };
    let assets = ShadersOnly(DirAssets::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets"
    )));
    let settings = |quality| Settings {
        quality,
        vsync: false,
        render_scale: 1.0,
    };
    let mut renderer =
        match Renderer::headless(&video, &assets, &meshes(), settings(Quality::Medium)) {
            Ok(renderer) => renderer,
            Err(error) if format!("{error:#}").contains("no usable GPU") => {
                eprintln!("skipped: {error:#}");
                return;
            }
            Err(error) => panic!("{error:#}"),
        };

    // Every quality shows a red plate and its shadow on the lower right.
    let scene = plate_scene();
    let (width, height) = (160, 120);
    for quality in [Quality::High, Quality::Low, Quality::Medium] {
        renderer.set_settings(settings(quality), &assets).unwrap();
        let image = renderer
            .capture(&scene, &UiFrame::default(), width, height)
            .unwrap();
        let [r, g, b, a] = image.get_pixel(width / 2, height / 2).0;
        assert!(
            r > 90 && g < r / 2 && b < r / 2 && a == 255,
            "{quality:?}: plate is {r},{g},{b},{a}"
        );
        let shadow = scene.sun.direction * (WALL_Z / scene.sun.direction.z);
        let spot = scene.camera.project(
            vec3(shadow.x, shadow.y, WALL_Z),
            width as f32 / height as f32,
        );
        let x = ((spot.x * 0.5 + 0.5) * width as f32) as u32;
        let y = ((0.5 - spot.y * 0.5) * height as f32) as u32;
        let dark = brightness(&image, x, y);
        let lit = brightness(&image, width - x, y);
        assert!(
            dark * 10 < lit * 9,
            "{quality:?}: shadow {dark} on a wall of {lit}"
        );
    }

    // Icons have an opaque part in the middle and transparent corners.
    let mut icon = Scene::new(Camera::facing(Vec2::ZERO, 2.0, 0.5));
    icon.instances.push(Instance::new(PLATE, Mat4::IDENTITY));
    renderer
        .render_icons(&[Scene::new(icon.camera), icon])
        .unwrap();
    let quad = |rect, uv, color, texture: UiTexture| UiQuad {
        rect,
        uv,
        color,
        color2: color,
        texture: texture as u32,
        ..UiQuad::default()
    };
    let blue = [0.0, 0.0, 1.0, 1.0];
    let ui = UiFrame {
        quads: vec![
            quad([0.0, 0.0, 96.0, 96.0], [0.0; 4], blue, UiTexture::Solid),
            quad(
                [0.0, 0.0, 96.0, 96.0],
                icon_uv(1),
                [1.0; 4],
                UiTexture::Icon,
            ),
        ],
        batches: vec![UiBatch {
            clip: Some(ClipRect {
                x: 0,
                y: 0,
                w: 80,
                h: 96,
            }),
            first_quad: 0,
            quad_count: 2,
        }],
        atlas_updates: Vec::new(),
    };
    let image = renderer.capture(&scene, &ui, 96, 96).unwrap();
    assert_eq!(image.get_pixel(3, 3).0, [0, 0, 255, 255]);
    let [r, g, _, _] = image.get_pixel(48, 48).0;
    assert!(r > 90 && g > 90, "the icon is {r},{g}");
    assert_ne!(
        image.get_pixel(90, 3).0,
        [0, 0, 255, 255],
        "the scissor was ignored"
    );

    for (scene, ui) in hostile_scenes() {
        renderer.capture(&scene, &ui, 33, 17).unwrap();
    }
    assert!(
        renderer
            .capture(&scene, &UiFrame::default(), 0, 10)
            .is_err()
    );
    assert!(renderer.render_icons(&vec![scene; 65]).is_err());
}
