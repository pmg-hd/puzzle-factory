//! Loading of photoscanned material sets with ambientCG's file naming.

use super::color::{mix3, smoothstep, srgb_to_linear};
use super::maps::{Field, Maps, WORK_SIZE, normalize};
use anyhow::{Context, Result, bail};
use image::RgbImage;
use std::path::{Path, PathBuf};

/// How a panoramic (2:1) scan fills a square tile: it is laid out twice, and the
/// second copy is shifted so the repetition is less obvious.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stacking {
    /// Horizontal shift of the second copy, as a fraction of the width.
    pub shift: f32,
    /// Row where the copies meet, as a fraction of the scan's height.
    pub cut: f32,
    /// Height of the cross-fade between the copies, in texels.
    pub fade: f32,
}

/// Reads scans from the directory passed to `cargo xtask textures`.
pub struct Scans<'a> {
    pub dir: &'a Path,
}

impl Scans<'_> {
    /// Loads a set such as `Wood095` as a tile of [`WORK_SIZE`] texels.
    pub fn load(&self, set: &str, stacking: Stacking) -> Result<Maps> {
        let color = self.image(set, "Color")?;
        let normal = self.image(set, "NormalGL")?;
        let roughness = self.image(set, "Roughness")?;
        // Smooth materials have no occlusion map, but the height is always there.
        let (occlusion, from_height) = match self.find(set, "AmbientOcclusion") {
            Some(path) => (open(&path)?, false),
            None => (self.image(set, "Displacement")?, true),
        };
        let layout = Layout::new(color.dimensions(), stacking)
            .with_context(|| format!("scan {set} cannot be used"))?;
        for (map, image) in [
            ("NormalGL", &normal),
            ("Roughness", &roughness),
            ("AmbientOcclusion", &occlusion),
        ] {
            if image.dimensions() != color.dimensions() {
                bail!("the {map} map of {set} has a different size than its colour map");
            }
        }

        let grey = |image: &RgbImage| {
            Field::from_fn(WORK_SIZE, |x, y| {
                layout.blend(x, y, |x, y| [unorm(image, x, y, 0); 3])[0]
            })
        };
        let texels = |f: &dyn Fn(u32, u32) -> [f32; 3]| -> Vec<[f32; 3]> {
            (0..WORK_SIZE * WORK_SIZE)
                .map(|i| layout.blend(i % WORK_SIZE, i / WORK_SIZE, f))
                .collect()
        };
        let occlusion = grey(&occlusion);
        Ok(Maps {
            size: WORK_SIZE,
            albedo: texels(&|x, y| std::array::from_fn(|c| srgb_to_linear(unorm(&color, x, y, c)))),
            normal: texels(&|x, y| std::array::from_fn(|c| unorm(&normal, x, y, c) * 2.0 - 1.0))
                .into_iter()
                .map(normalize)
                .collect(),
            roughness: grey(&roughness),
            occlusion: if from_height {
                occlusion.map(|h| h * 24.0).occlusion(1.0)
            } else {
                occlusion
            },
        })
    }

    fn image(&self, set: &str, map: &str) -> Result<RgbImage> {
        let path = self.find(set, map).with_context(|| {
            format!(
                "missing {} in {}; docs/ASSETS.md explains where to get it",
                file_name(set, map),
                self.dir.display()
            )
        })?;
        open(&path)
    }

    /// Maps may sit in the directory itself or in one subdirectory per set.
    fn find(&self, set: &str, map: &str) -> Option<PathBuf> {
        let name = file_name(set, map);
        [self.dir.join(&name), self.dir.join(set).join(&name)]
            .into_iter()
            .find(|path| path.is_file())
    }
}

fn file_name(set: &str, map: &str) -> String {
    format!("{set}_2K-JPG_{map}.jpg")
}

fn open(path: &Path) -> Result<RgbImage> {
    Ok(image::open(path)
        .with_context(|| format!("cannot read {}", path.display()))?
        .into_rgb8())
}

fn unorm(image: &RgbImage, x: u32, y: u32, channel: usize) -> f32 {
    f32::from(image.get_pixel(x, y).0[channel]) / 255.0
}

/// Maps texels of the square tile to texels of the scan.
struct Layout {
    height: usize,
    shift: usize,
    cut: usize,
    fade: f32,
}

impl Layout {
    fn new((width, height): (u32, u32), stacking: Stacking) -> Result<Self> {
        let (width, height) = (width as usize, height as usize);
        if width != WORK_SIZE || (height != WORK_SIZE && height * 2 != WORK_SIZE) {
            bail!(
                "it is {width}x{height} instead of {WORK_SIZE}x{WORK_SIZE} or {WORK_SIZE}x{}",
                WORK_SIZE / 2
            );
        }
        let share = |fraction: f32, of: usize| (fraction * of as f32) as usize % of;
        Ok(Self {
            height,
            shift: share(stacking.shift, width),
            cut: share(stacking.cut, height),
            fade: stacking.fade,
        })
    }

    fn blend(&self, x: usize, y: usize, texel: impl Fn(u32, u32) -> [f32; 3]) -> [f32; 3] {
        let source_y = ((y + self.cut) % self.height) as u32;
        let first = |x: usize| texel((x % WORK_SIZE) as u32, source_y);
        if self.height == WORK_SIZE {
            return first(x);
        }
        // Distance to the nearest line where the copies meet, negative in the
        // first copy.
        let half = self.height as f32;
        let row = y as f32 + 0.5;
        let distance = if row < half {
            -row.min(half - row)
        } else {
            (row - half).min(2.0 * half - row)
        };
        let weight = if self.fade > 0.0 {
            smoothstep(-0.5 * self.fade, 0.5 * self.fade, distance)
        } else {
            f32::from(distance > 0.0)
        };
        if weight <= 0.0 {
            first(x)
        } else if weight >= 1.0 {
            first(x + self.shift)
        } else {
            mix3(first(x), first(x + self.shift), weight)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacked_scans_stay_seamless() {
        let stacking = Stacking {
            shift: 0.25,
            cut: 0.0,
            fade: 64.0,
        };
        let layout = Layout::new((2048, 1024), stacking).unwrap();
        // The scan itself tiles, so its value may only depend on wrapped angles.
        let texel = |x: u32, y: u32| {
            let angle = |v: u32, period: f32| v as f32 / period * std::f32::consts::TAU;
            [angle(x, 2048.0).sin(), angle(y, 1024.0).cos(), 0.0]
        };
        for x in (0..WORK_SIZE).step_by(97) {
            for y in [0, 511, 1023, 1024, 1500, 2047] {
                let here = layout.blend(x, y, texel);
                let below = layout.blend(x, (y + 1) % WORK_SIZE, texel);
                assert!((here[0] - below[0]).abs() < 0.06);
                assert!((here[1] - below[1]).abs() < 0.02);
            }
        }
    }

    #[test]
    fn unexpected_sizes_are_rejected() {
        assert!(Layout::new((1024, 1024), Stacking::default()).is_err());
        assert!(Layout::new((2048, 700), Stacking::default()).is_err());
    }

    #[test]
    fn missing_scans_name_the_file() {
        let scans = Scans {
            dir: Path::new("/nonexistent"),
        };
        let error = scans.load("Wood095", Stacking::default()).unwrap_err();
        assert!(format!("{error:#}").contains("Wood095_2K-JPG_Color.jpg"));
    }
}
