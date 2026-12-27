//! Contact sheet of part models drawn by a tiny software rasteriser. It needs
//! no GPU and no texture files, which makes it handy to check shapes.
//!
//! `cargo run -p pf-models --example cpu_sheet -- out.png [cell] [yaw] [ids...]`

use glam::{Mat4, Vec2, Vec3};
use pf_core::{PartId, PartKind, PartView};
use pf_models::{Emit, Models};
use pf_scene::{Camera, MeshData, Scene, Shading, TextureId};

struct Target {
    size: usize,
    color: Vec<Vec3>,
    depth: Vec<f32>,
}

/// Average albedo and roughness of the texture layers.
fn texture(id: TextureId) -> (Vec3, f32) {
    match id {
        TextureId::WoodLight => (Vec3::new(0.55, 0.33, 0.16), 0.5),
        TextureId::WoodDark => (Vec3::new(0.16, 0.08, 0.04), 0.5),
        TextureId::WoodPlanks => (Vec3::new(0.25, 0.14, 0.07), 0.7),
        TextureId::BrickRed => (Vec3::new(0.35, 0.12, 0.07), 0.9),
        TextureId::BrickPainted => (Vec3::splat(0.6), 0.8),
        TextureId::Concrete => (Vec3::splat(0.35), 0.85),
        TextureId::MetalPlate => (Vec3::splat(0.5), 0.4),
        TextureId::MetalWorn => (Vec3::new(0.4, 0.35, 0.3), 0.6),
        TextureId::MetalBrushed => (Vec3::splat(0.85), 0.35),
        TextureId::Smooth => (Vec3::splat(0.92), 0.4),
        TextureId::Enamel => (Vec3::splat(0.9), 0.4),
        TextureId::Wicker => (Vec3::new(0.45, 0.28, 0.12), 0.8),
        _ => (Vec3::splat(0.85), 0.85),
    }
}

/// A studio: soft box above on the left, bright ceiling, dim floor.
fn studio(d: Vec3, roughness: f32) -> Vec3 {
    let blur = 0.04 + roughness * 0.6;
    let step = |x: f32| (0.5 + x / blur).clamp(0.0, 1.0);
    let sky = Vec3::new(0.35, 0.40, 0.48).lerp(Vec3::new(0.16, 0.12, 0.09), step(-d.y));
    let local = Vec2::new(d.x + 0.45, d.y - 0.65);
    let on_box = step(0.28 - local.x.abs()) * step(0.18 - local.y.abs()) * step(d.z);
    let strip = step(0.05 - (d.x - 0.8).abs()) * step(d.z + 0.2);
    sky + Vec3::splat(6.0 * on_box / (1.0 + 4.0 * roughness)) + Vec3::splat(1.2 * strip)
}

fn draw(
    target: &mut Target,
    mesh: &MeshData,
    transform: Mat4,
    tint: Vec3,
    glow: f32,
    camera: &Camera,
    glass: bool,
) {
    let sun = Vec3::new(-0.45, 0.75, 0.6).normalize();
    let size = target.size as f32;
    let clip = camera.projection(1.0) * camera.view() * transform;
    let normal_matrix = glam::Mat3::from_mat4(transform).inverse().transpose();
    for section in &mesh.sections {
        let m = &section.material;
        if (m.shading == Shading::Glass) != glass {
            continue;
        }
        let (albedo, texture_roughness) = texture(m.texture);
        let base = albedo * Vec3::from(m.tint) * tint;
        let roughness = (texture_roughness * m.roughness).clamp(0.04, 1.0);
        let range =
            section.first_index as usize..(section.first_index + section.index_count) as usize;
        for t in mesh.indices[range].as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|k| &mesh.vertices[t[k] as usize]);
            let s = v.map(|v| {
                let p = clip.project_point3(v.position.into());
                Vec3::new((p.x * 0.5 + 0.5) * size, (0.5 - p.y * 0.5) * size, p.z)
            });
            let area = (s[1] - s[0]).truncate().perp_dot((s[2] - s[0]).truncate());
            // Counter-clockwise in the world is clockwise on a y-down raster.
            if area >= 0.0 {
                continue;
            }
            let min = s[0].min(s[1]).min(s[2]).max(Vec3::ZERO);
            let max = s[0].max(s[1]).max(s[2]).min(Vec3::splat(size - 1.0));
            for y in min.y as usize..=(max.y.max(0.0)) as usize {
                for x in min.x as usize..=(max.x.max(0.0)) as usize {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let e = |a: Vec3, b: Vec3| (b - a).truncate().perp_dot(p - a.truncate()) / area;
                    let w = [e(s[1], s[2]), e(s[2], s[0]), e(s[0], s[1])];
                    if w.iter().any(|&w| w < 0.0) {
                        continue;
                    }
                    let z = w[0] * s[0].z + w[1] * s[1].z + w[2] * s[2].z;
                    let i = y * target.size + x;
                    if z >= target.depth[i] {
                        continue;
                    }
                    if !glass {
                        target.depth[i] = z;
                    }
                    let mix = |f: &dyn Fn(usize) -> Vec3| (0..3).map(|k| f(k) * w[k]).sum::<Vec3>();
                    let n = (normal_matrix * mix(&|k| v[k].normal.into())).normalize();
                    let color = mix(&|k| {
                        let c = v[k].color;
                        Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) / 255.0
                    });
                    let ao: f32 = (0..3).map(|k| v[k].color[3] as f32 / 255.0 * w[k]).sum();
                    let world = transform.transform_point3(mix(&|k| v[k].position.into()));
                    let to_eye = (camera.eye - world).normalize();
                    let base = base * color;
                    let diffuse = base * (1.0 - m.metallic);
                    let f0 = Vec3::splat(0.04).lerp(base, m.metallic);
                    let facing = n.dot(to_eye).clamp(0.0, 1.0);
                    let fresnel =
                        f0 + (Vec3::splat(1.0 - roughness).max(f0) - f0) * (1.0 - facing).powi(5);
                    let r = (2.0 * n.dot(to_eye) * n - to_eye).normalize();
                    let ambient = Vec3::new(0.16, 0.12, 0.09)
                        .lerp(Vec3::new(0.42, 0.46, 0.52), n.y * 0.5 + 0.5);
                    let mut lit =
                        diffuse * (ambient * ao + 1.6 * n.dot(sun).max(0.0) * (0.4 + 0.6 * ao));
                    lit += fresnel * studio(r, roughness) * ao;
                    let coat = m.clearcoat * (0.04 + 0.96 * (1.0 - facing).powi(5));
                    lit = lit * (1.0 - coat) + studio(r, 0.05) * coat * ao;
                    lit += Vec3::from(m.emissive) * glow * color;
                    let old = target.color[i];
                    target.color[i] = if glass {
                        let a = m.alpha + (1.0 - m.alpha) * (1.0 - facing).powi(4);
                        old.lerp(lit, a.clamp(0.0, 1.0))
                    } else {
                        lit
                    };
                }
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "sheet.png".into());
    let cell: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(256);
    let yaw: f32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(0.0);
    let ids: Vec<String> = args.collect();
    let kinds: Vec<PartKind> = PartKind::all()
        .filter(|k| ids.is_empty() || ids.iter().any(|id| id == k.def().id))
        .collect();
    let start = std::time::Instant::now();
    let models = Models::build();
    println!(
        "built {} meshes in {:?}",
        models.meshes().len(),
        start.elapsed()
    );
    let columns = (kinds.len() as f32).sqrt().ceil() as usize;
    let rows = kinds.len().div_ceil(columns);
    let mut sheet = image::RgbImage::new((columns * cell) as u32, (rows * cell) as u32);
    for (index, &kind) in kinds.iter().enumerate() {
        let size = kind.def().size;
        let mut camera = Camera::facing(Vec2::ZERO, size.max_element() * 1.18 + 0.05, 0.5);
        camera.eye = Mat4::from_rotation_y(yaw).transform_point3(camera.eye);
        let mut scene = Scene::new(camera);
        let view = PartView {
            id: PartId(0),
            kind,
            pos: Vec2::ZERO,
            angle: 0.0,
            flip: false,
            length: kind.extent_for(0.0),
            spin: 0.3,
            power: 1.0,
            pose: 0.0,
            burning: false,
        };
        models.emit_part(&view, &mut Emit::new(&mut scene, 0.0));
        let big = cell * 2;
        let mut target = Target {
            size: big,
            color: vec![Vec3::new(0.12, 0.10, 0.085); big * big],
            depth: vec![1.0; big * big],
        };
        let mut triangles = 0;
        for glass in [false, true] {
            for i in &scene.instances {
                let mesh = &models.meshes()[i.mesh.0 as usize];
                triangles += if glass { 0 } else { mesh.indices.len() / 3 };
                draw(
                    &mut target,
                    mesh,
                    i.transform,
                    i.tint,
                    i.glow,
                    &camera,
                    glass,
                );
            }
        }
        println!(
            "{:14} {:6} triangles, {} instances",
            kind.def().id,
            triangles,
            scene.instances.len()
        );
        for y in 0..cell {
            for x in 0..cell {
                let c = [(0, 0), (1, 0), (0, 1), (1, 1)]
                    .iter()
                    .map(|(dx, dy)| target.color[(2 * y + dy) * big + 2 * x + dx])
                    .map(|c| c / (c + 0.6) * 1.35)
                    .sum::<Vec3>()
                    * 0.25;
                let b = c
                    .to_array()
                    .map(|c| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
                let (px, py) = (index % columns * cell + x, index / columns * cell + y);
                sheet.put_pixel(px as u32, py as u32, image::Rgb(b));
            }
        }
    }
    sheet.save(&out).expect("cannot write the image");
}
