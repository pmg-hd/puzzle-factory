//! Turns the detailed models of the workshop decoration into something small
//! enough for a game: `assets/models/<name>.bin` in the format of
//! [`pf_scene::model_file`] and the texture atlas `assets/textures/props_*`.
//!
//! The sources have more than a million triangles, and their texture is cut
//! into so many pieces that it would hold the reduction up. The reduced models
//! therefore get charts of their own, and the look is baked into them.

mod bake;
mod bvh;
mod glb;
mod reduce;
mod unwrap;

use crate::textures::color;
use crate::{fsutil, workspace_root};
use anyhow::{Context, Result, ensure};
use bake::{Atlas, Detailed, Layout};
use glam::Vec3;
use image::ImageEncoder;
use pf_scene::model_file;
use std::path::{Path, PathBuf};
use unwrap::Chart;

const ATLAS: usize = 1024;

struct Recipe {
    name: &'static str,
    /// Left and upper edge, width and height of its place in the atlas. As
    /// charts lie flat, long things need width rather than height.
    cell: [usize; 4],
    /// Triangles of the fine and the coarse version.
    triangles: [usize; 2],
    /// Decoration is less colourful than the parts of the machines. The
    /// renderer could only make it darker.
    saturation: f32,
    /// See [`Detailed::glows`].
    glows: fn(Vec3, f32) -> bool,
    /// Nobody ever sees the side away from `+z`, so it is left out.
    one_sided: bool,
}

/// A thing in front of a wall that does not shine.
const DECOR: Recipe = Recipe {
    name: "",
    cell: [0; 4],
    triangles: [3500, 900],
    saturation: 0.65,
    glows: |_, _| false,
    one_sided: true,
};

/// A part of a machine, seen from both sides and in full colour.
const PART: Recipe = Recipe {
    saturation: 1.0,
    one_sided: false,
    ..DECOR
};

/// Has to agree with [`model_file::atlas`].
const RECIPES: [Recipe; 17] = [
    Recipe {
        name: "lantern",
        cell: [0, 0, 512, 512],
        triangles: [5000, 1200],
        saturation: 0.6,
        // The frosted glass is light grey and nothing else is.
        glows: |color, metal| {
            metal < 0.5
                && color.min_element() > 0.5
                && color.max_element() - color.min_element() < 0.12
        },
        one_sided: false,
    },
    Recipe {
        name: "bench",
        cell: [512, 0, 512, 512],
        triangles: [6000, 1200],
        saturation: 0.9,
        one_sided: false,
        ..DECOR
    },
    Recipe {
        name: "radio",
        cell: [0, 512, 512, 512],
        // More would only go into the holes of the cloth.
        triangles: [2200, 800],
        saturation: 0.85,
        one_sided: false,
        ..DECOR
    },
    Recipe {
        name: "toolbox",
        cell: [512, 512, 512, 512],
        one_sided: false,
        ..DECOR
    },
    Recipe {
        name: "glove",
        cell: [0, 0, 512, 512],
        triangles: [4000, 1000],
        ..PART
    },
    Recipe {
        name: "hamster",
        cell: [512, 0, 512, 512],
        triangles: [5000, 1500],
        ..PART
    },
    Recipe {
        name: "plant",
        cell: [0, 512, 512, 512],
        triangles: [6000, 1800],
        saturation: 0.7,
        ..DECOR
    },
    Recipe {
        name: "phonograph",
        cell: [512, 512, 512, 256],
        triangles: [5000, 1300],
        saturation: 0.75,
        ..DECOR
    },
    Recipe {
        name: "cat",
        cell: [512, 768, 512, 256],
        triangles: [6000, 1800],
        ..PART
    },
    Recipe {
        name: "guitar",
        cell: [0, 0, 512, 256],
        triangles: [3000, 800],
        saturation: 0.75,
        ..DECOR
    },
    Recipe {
        name: "drum",
        cell: [512, 0, 512, 256],
        triangles: [2200, 700],
        ..DECOR
    },
    Recipe {
        name: "anvil",
        cell: [0, 256, 512, 256],
        triangles: [3000, 800],
        saturation: 0.8,
        ..DECOR
    },
    Recipe {
        name: "telescope",
        cell: [512, 256, 512, 256],
        triangles: [4000, 1100],
        saturation: 0.8,
        ..DECOR
    },
    Recipe {
        name: "handtruck",
        cell: [0, 512, 512, 256],
        triangles: [4000, 1200],
        saturation: 0.6,
        ..DECOR
    },
    Recipe {
        name: "clock",
        cell: [512, 768, 512, 256],
        triangles: [2000, 600],
        saturation: 0.75,
        ..DECOR
    },
    Recipe {
        name: "globe",
        cell: [0, 768, 512, 256],
        saturation: 0.75,
        ..DECOR
    },
    Recipe {
        name: "extinguisher",
        cell: [512, 512, 512, 256],
        triangles: [3000, 800],
        saturation: 0.6,
        ..DECOR
    },
];

/// Texels of the coarse version for each one of the fine version, per length.
const COARSE_SCALE: f32 = 0.45;

/// Takes GLB files named after the recipes and makes the atlases they belong
/// to. An atlas needs all its models at once.
pub fn run(sources: &[PathBuf]) -> Result<()> {
    let mut wanted = Vec::new();
    for path in sources {
        let recipe = RECIPES
            .iter()
            .find(|recipe| path.file_stem().is_some_and(|stem| stem == recipe.name))
            .with_context(|| format!("there is no recipe for {}", path.display()))?;
        let atlas = model_file::atlas(recipe.name).context("a model without an atlas")?;
        if !wanted.contains(&atlas) {
            wanted.push(atlas);
        }
    }
    ensure!(!wanted.is_empty(), "which models?");
    let assets = workspace_root().join("assets");
    let mut total = 0;
    for texture in wanted {
        let mut atlas = Atlas::new(ATLAS);
        for recipe in &RECIPES {
            if model_file::atlas(recipe.name) != Some(texture) {
                continue;
            }
            let file = sources
                .iter()
                .find(|path| path.file_stem().is_some_and(|stem| stem == recipe.name))
                .with_context(|| format!("{}.glb is missing", recipe.name))?;
            let bytes = reduce_model(recipe, file, &mut atlas)
                .with_context(|| format!("cannot reduce {}", recipe.name))?;
            fsutil::write(&assets.join(format!("models/{}.bin", recipe.name)), &bytes)?;
            total += bytes.len();
        }
        atlas.finish();
        for (name, bytes) in [
            (format!("{}_albedo.jpg", texture.name()), albedo(&atlas)?),
            (format!("{}_surface.png", texture.name()), surface(&atlas)?),
        ] {
            println!("{name} {} KiB", bytes.len() / 1024);
            fsutil::write(&assets.join("textures").join(name), &bytes)?;
            total += bytes.len();
        }
    }
    println!("{} KiB in total", total / 1024);
    Ok(())
}

/// Bakes one model into its cell of the atlas and returns its file.
fn reduce_model(recipe: &Recipe, file: &Path, atlas: &mut Atlas) -> Result<Vec<u8>> {
    let [left, upper, width, height] = recipe.cell;
    let source = glb::read(file)?;
    let bvh = bvh::Bvh::new(
        source
            .triangles
            .iter()
            .map(|t| t.map(|i| source.positions[i as usize])),
    );
    let detailed = Detailed {
        source: &source,
        bvh: &bvh,
        glows: recipe.glows,
    };
    let welded = reduce::weld(&source);
    let shapes = recipe.triangles.map(|target| {
        // Aims higher where a part of the triangles is thrown away.
        let whole = welded.reduced(target);
        if !recipe.one_sided {
            return whole;
        }
        let share = whole.front().triangles.len() as f32 / whole.triangles.len().max(1) as f32;
        welded
            .reduced((target as f32 / share.max(0.5)) as usize)
            .front()
    });
    let smooth = [shapes[0].smooth(), shapes[1].smooth()];
    let charts = [0, 1].map(|i| unwrap::charts(&shapes[i], &smooth[i]));

    // The largest scale at which everything still fits. More than the area of
    // the triangles is never needed, and about half of it is lost.
    let shares = [1.0, COARSE_SCALE];
    let try_scale = |scale: f32| {
        let all: Vec<_> = [0, 1]
            .into_iter()
            .flat_map(|i| charts[i].iter().map(move |c| (c, scale * shares[i])))
            .collect();
        unwrap::pack(&all, [width, height])
    };
    let area: f32 = [0, 1]
        .into_iter()
        .map(|i| charts[i].iter().map(Chart::area).sum::<f32>() * shares[i] * shares[i])
        .sum();
    let mut high = ((width * height) as f32 / area.max(1e-6)).sqrt();
    let mut low = high * 0.5;
    let mut places = loop {
        ensure!(low > 1.0, "there are too many charts");
        match try_scale(low) {
            Some(places) => break places,
            None => (low, high) = (low * 0.6, low),
        }
    };
    while high / low > 1.03 {
        let middle = f32::sqrt(low * high);
        match try_scale(middle) {
            Some(better) => (low, places) = (middle, better),
            None => high = middle,
        }
    }
    for place in &mut places {
        *place = [place[0] + left, place[1] + upper];
    }

    let (fine, coarse) = places.split_at(charts[0].len());
    let levels = [(0, fine), (1, coarse)].map(|(i, places)| {
        let layout = Layout {
            charts: &charts[i],
            places,
            scale: low * shares[i],
        };
        bake::bake(&detailed, &shapes[i], &smooth[i], &layout, atlas)
    });
    grade(atlas, recipe);
    let bytes = model_file::encode(&levels)?;
    println!(
        "{:12} {} triangles to {} and {}, {} and {} vertices, {} and {} charts at {:.0} texels per \
         metre, {} KiB",
        recipe.name,
        source.triangles.len(),
        levels[0].indices.len() / 3,
        levels[1].indices.len() / 3,
        levels[0].vertices.len(),
        levels[1].vertices.len(),
        charts[0].len(),
        charts[1].len(),
        low,
        bytes.len() / 1024,
    );
    Ok(bytes)
}

fn grade(atlas: &mut Atlas, recipe: &Recipe) {
    let [left, upper, width, height] = recipe.cell;
    for y in upper..upper + height {
        for t in &mut atlas.texels[y * ATLAS + left..][..width] {
            let grey = Vec3::splat(color::luminance(t.color.into()));
            t.color = grey.lerp(t.color, recipe.saturation);
        }
    }
}

fn byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn albedo(atlas: &Atlas) -> Result<Vec<u8>> {
    let pixels: Vec<u8> = atlas
        .texels
        .iter()
        .flat_map(|t| t.color.to_array())
        .map(|c| byte(color::linear_to_srgb(c)))
        .collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).write_image(
        &pixels,
        atlas.size as u32,
        atlas.size as u32,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}

/// Normal, roughness and occlusion, in steps that compress well.
fn surface(atlas: &Atlas) -> Result<Vec<u8>> {
    let step = |value: f32, levels: f32| byte((value * levels).round() / levels);
    let normal = |value: f32| ((value * 32.0).round() / 32.0 * 127.0 + 128.0) as u8;
    let pixels: Vec<u8> = atlas
        .texels
        .iter()
        .flat_map(|t| {
            let n = t.normal.normalize_or(Vec3::Z);
            [
                normal(n.x),
                normal(n.y),
                step(t.roughness, 16.0),
                step(t.light, 16.0),
            ]
        })
        .collect();
    crate::textures::encode_png(atlas.size, &pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_scene::TextureId;

    #[test]
    fn every_model_has_a_place_of_its_own() {
        for (i, a) in RECIPES.iter().enumerate() {
            let atlas = model_file::atlas(a.name).expect(a.name);
            assert!(a.cell[0] + a.cell[2] <= ATLAS && a.cell[1] + a.cell[3] <= ATLAS);
            for b in &RECIPES[..i] {
                let apart = |k: usize| {
                    a.cell[k] + a.cell[k + 2] <= b.cell[k] || b.cell[k] + b.cell[k + 2] <= a.cell[k]
                };
                let same = model_file::atlas(b.name) == Some(atlas);
                assert!(!same || apart(0) || apart(1), "{} and {}", a.name, b.name);
            }
        }
        assert_eq!(model_file::atlas("smooth"), None::<TextureId>);
    }
}
