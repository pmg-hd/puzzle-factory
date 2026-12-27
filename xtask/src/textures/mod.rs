//! Builds `assets/textures` from CC0 scans and procedural recipes.
//!
//! Recipes work on tiles of twice the final resolution; see
//! [`pf_scene::TextureId`] for the format of the files.

pub mod color;
mod maps;
mod noise;
mod procedural;
mod scan;
mod scanned;

use crate::{fsutil, workspace_root};
use anyhow::{Context, Result, bail};
pub use maps::encode_png;
use maps::{Maps, TEXTURE_SIZE};
use pf_scene::TextureId;
use scan::Scans;
use std::path::Path;

/// Rebuilds all textures, or only the comma separated names in `only`.
pub fn run(raw_dir: &Path, only: Option<&str>, preview: Option<&Path>) -> Result<()> {
    if !raw_dir.is_dir() {
        bail!("{} is not a directory", raw_dir.display());
    }
    let scans = Scans { dir: raw_dir };
    let output = workspace_root().join("assets/textures");
    let mut total = 0;
    for texture in select(recipes(), only)? {
        let name = texture.name();
        let maps = build(texture, &scans)
            .with_context(|| format!("cannot build texture {name}"))?
            .halved();
        debug_assert_eq!(maps.size, TEXTURE_SIZE);
        let albedo = maps.albedo_pixels();
        let jpeg = maps::encode_jpeg(maps.size, &albedo)?;
        let surface = maps.surface_pixels(normal_levels(texture));
        let png = maps::encode_png(maps.size, &surface)?;
        fsutil::write(&output.join(format!("{name}_albedo.jpg")), &jpeg)?;
        fsutil::write(&output.join(format!("{name}_surface.png")), &png)?;
        if let Some(dir) = preview {
            write_preview(&dir.join(format!("{name}.png")), &maps)?;
        }
        total += jpeg.len() + png.len();

        let mean = maps.mean_albedo();
        println!(
            "{name:14} albedo {:4} KiB, surface {:4} KiB, mean albedo [{:.2} {:.2} {:.2}], \
             roughness {:.2}",
            jpeg.len() / 1024,
            png.len() / 1024,
            mean[0],
            mean[1],
            mean[2],
            maps.roughness.mean(),
        );
    }
    println!(
        "{:.1} MiB written to {}",
        total as f64 / 1048576.0,
        output.display()
    );
    Ok(())
}

const ATLASES: [TextureId; 3] = [TextureId::Props, TextureId::Props2, TextureId::Props3];

/// All textures but the atlases of the models, which `cargo xtask models` makes.
fn recipes() -> Vec<TextureId> {
    let mut known = TextureId::ALL.to_vec();
    known.retain(|texture| !ATLASES.contains(texture));
    known
}

/// Finds the comma separated names in `only` among `known`, or takes them all.
pub fn select(known: Vec<TextureId>, only: Option<&str>) -> Result<Vec<TextureId>> {
    let Some(only) = only else {
        return Ok(known);
    };
    only.split(',')
        .map(|name| {
            known
                .iter()
                .copied()
                .find(|texture| texture.name() == name)
                .with_context(|| {
                    let known: Vec<_> = known.iter().map(|texture| texture.name()).collect();
                    let known = known.join(", ");
                    format!("unknown texture `{name}`; expected one of: {known}")
                })
        })
        .collect()
}

fn build(texture: TextureId, scans: &Scans) -> Result<Maps> {
    Ok(match texture {
        TextureId::Smooth => procedural::smooth(),
        TextureId::WoodLight => scanned::wood_light(scans)?,
        TextureId::WoodDark => scanned::wood_dark(scans)?,
        TextureId::WoodPlanks => scanned::wood_planks(scans)?,
        TextureId::BrickRed => scanned::brick_red(scans)?,
        TextureId::BrickPainted => scanned::brick_painted(scans)?,
        TextureId::Concrete => scanned::concrete(scans)?,
        TextureId::Plaster => scanned::plaster(scans)?,
        TextureId::MetalBrushed => procedural::metal_brushed(),
        TextureId::MetalPlate => procedural::metal_plate(),
        TextureId::MetalWorn => scanned::metal_worn(scans)?,
        TextureId::Leather => procedural::leather(),
        TextureId::Felt => procedural::felt(),
        TextureId::Rubber => procedural::rubber(),
        TextureId::Rope => procedural::rope(),
        TextureId::Enamel => procedural::enamel(),
        TextureId::Wicker => procedural::wicker(),
        TextureId::Props | TextureId::Props2 | TextureId::Props3 => {
            bail!("this atlas is made by `cargo xtask models`")
        }
    })
}

/// Steps per unit of the stored normals. Glossy materials need all 8 bits to
/// avoid banding in reflections; on matte ones coarser steps save a lot of
/// space.
fn normal_levels(texture: TextureId) -> u32 {
    match texture {
        TextureId::Smooth
        | TextureId::Enamel
        | TextureId::MetalBrushed
        | TextureId::MetalPlate
        | TextureId::MetalWorn => 127,
        _ => 42,
    }
}

/// Writes a 2x2 repeat of the tile lit from the upper left, to check seams and
/// repetition.
fn write_preview(path: &Path, maps: &Maps) -> Result<()> {
    let size = maps.size;
    let light = maps::normalize([-0.55, 0.55, 0.62]);
    let half = maps::normalize([light[0], light[1], light[2] + 1.0]);
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let image = image::RgbImage::from_fn(2 * size as u32, 2 * size as u32, |x, y| {
        let i = (y as usize % size) * size + x as usize % size;
        let normal = maps.normal[i];
        let occlusion = maps.occlusion.data[i];
        let diffuse = 0.85 * dot(normal, light).max(0.0) + 0.22 * occlusion;
        let shininess = 2.0 / maps.roughness.data[i].max(0.1).powi(4);
        let specular = 0.04 * (shininess + 2.0) / 8.0 * dot(normal, half).max(0.0).powf(shininess);
        image::Rgb(maps.albedo[i].map(|albedo| {
            let value = color::linear_to_srgb((albedo * diffuse + specular).clamp(0.0, 1.0));
            (value * 255.0).round() as u8
        }))
    });
    if let Some(parent) = path.parent() {
        fsutil::create_dir(parent)?;
    }
    image
        .save(path)
        .with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_are_selected_by_name() {
        assert_eq!(
            select(recipes(), None).unwrap().len(),
            TextureId::ALL.len() - ATLASES.len()
        );
        assert_eq!(
            select(recipes(), Some("rope,smooth")).unwrap(),
            [TextureId::Rope, TextureId::Smooth]
        );
        let error = select(recipes(), Some("marble")).unwrap_err().to_string();
        assert!(error.contains("marble") && error.contains("wood_planks"));
    }

    /// The renderer loads every layer into one array, so all files must exist
    /// and share the same format.
    #[test]
    fn shipped_textures_match_the_contract() {
        let dir = workspace_root().join("assets/textures");
        for texture in TextureId::ALL {
            let name = texture.name();
            let albedo = image::open(dir.join(format!("{name}_albedo.jpg"))).unwrap();
            let surface = image::open(dir.join(format!("{name}_surface.png"))).unwrap();
            for image in [&albedo, &surface] {
                assert_eq!(image.width() as usize, TEXTURE_SIZE, "{name}");
                assert_eq!(image.height() as usize, TEXTURE_SIZE, "{name}");
            }
            assert_eq!(albedo.color(), image::ColorType::Rgb8, "{name}");
            assert_eq!(surface.color(), image::ColorType::Rgba8, "{name}");
        }
    }
}
