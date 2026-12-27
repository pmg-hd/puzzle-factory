//! User-facing graphics options.

/// Overall cost and fidelity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quality {
    /// Older phones: half resolution textures, a small shadow map with a fixed blur, few
    /// lights, no ambient occlusion and no multisampling.
    Low,
    /// Current phones and integrated graphics: everything, but with cheaper filters and
    /// compact render targets, and at a limited resolution.
    Medium,
    /// Desktop graphics cards.
    High,
}

impl Quality {
    pub(crate) fn texture_size(self) -> u32 {
        // On the screen of a phone the full size only helps when zoomed in very
        // far, and costs four times the memory: 36 instead of 9 MB, or 224
        // instead of 56 MB without compressed textures.
        let phone = cfg!(target_os = "android");
        match self {
            Self::Low => crate::textures::FULL_SIZE / 2,
            Self::Medium if phone => crate::textures::FULL_SIZE / 2,
            Self::Medium | Self::High => crate::textures::FULL_SIZE,
        }
    }

    pub(crate) fn shadow_resolution(self) -> u32 {
        match self {
            Self::Low => 1024,
            Self::Medium => 1536,
            Self::High => 4096,
        }
    }

    /// Most local lights that are added up in every pixel.
    pub(crate) fn point_lights(self) -> usize {
        match self {
            Self::Low => 3,
            Self::Medium => 8,
            Self::High => crate::uniforms::MAX_POINT_LIGHTS,
        }
    }

    /// Whether the scene is drawn with 4 instead of 8 bytes per pixel, which
    /// halves the bandwidth of the most expensive pass.
    pub(crate) fn compact_color(self) -> bool {
        self < Self::High
    }

    /// Pixels per metre from which on the fine version of a mesh makes a
    /// visible difference. The parts are about half a metre large, so the
    /// coarse one deviates by less than half a pixel below that.
    pub(crate) fn fine_meshes_from(self) -> f32 {
        match self {
            Self::Low => 260.0,
            Self::Medium | Self::High => 130.0,
        }
    }

    /// Most pixels of the 3D view. Phones have far more pixels than their GPU
    /// can shade; the interface on top stays sharp.
    pub(crate) fn pixel_budget(self) -> f32 {
        match self {
            Self::Low => 0.95e6,
            Self::Medium => 1.75e6,
            Self::High => f32::INFINITY,
        }
    }

    pub(crate) fn anisotropy(self) -> f32 {
        match self {
            Self::Low => 2.0,
            Self::Medium => 4.0,
            Self::High => 16.0,
        }
    }

    /// Resolution divisor, slices and steps of the ambient occlusion.
    pub(crate) fn occlusion(self) -> Option<OcclusionQuality> {
        match self {
            Self::Low => None,
            Self::Medium => Some(OcclusionQuality {
                divisor: 2,
                slices: 2,
                steps: 3,
            }),
            Self::High => Some(OcclusionQuality {
                divisor: 1,
                slices: 3,
                steps: 5,
            }),
        }
    }

    /// Divisor of the first bloom level and maximum number of levels.
    pub(crate) fn bloom(self) -> (u32, usize) {
        match self {
            Self::Low => (4, 4),
            Self::Medium => (2, 5),
            Self::High => (2, 6),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct OcclusionQuality {
    pub divisor: u32,
    pub slices: u32,
    pub steps: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub quality: Quality,
    pub vsync: bool,
    /// Resolution of the 3D view relative to the window, from 0.25 to 2. The
    /// interface always uses the full resolution. Below [`Quality::High`] the
    /// view is also limited to a number of pixels that suits the hardware.
    pub render_scale: f32,
}

impl Default for Settings {
    fn default() -> Self {
        let quality = if cfg!(target_os = "android") {
            Quality::Medium
        } else {
            Quality::High
        };
        Self {
            quality,
            vsync: true,
            render_scale: 1.0,
        }
    }
}

impl Settings {
    /// Replaces out-of-range values.
    pub fn sanitised(self) -> Self {
        let scale = if self.render_scale.is_finite() {
            self.render_scale
        } else {
            1.0
        };
        Self {
            render_scale: scale.clamp(0.25, 2.0),
            ..self
        }
    }

    /// Size of the 3D view for an output of `width` by `height` pixels.
    pub fn scaled(&self, width: u32, height: u32) -> (u32, u32) {
        let pixels = width as f32 * height as f32 * self.render_scale.powi(2);
        let limit = (self.quality.pixel_budget() / pixels.max(1.0))
            .sqrt()
            .min(1.0);
        let factor = self.render_scale * limit;
        let scale = |v: u32| ((v as f32 * factor).round() as u32).clamp(1, 16384);
        (scale(width), scale(height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_kept_in_range() {
        let with = |render_scale| {
            Settings {
                render_scale,
                ..Settings::default()
            }
            .sanitised()
            .render_scale
        };
        assert_eq!(with(0.0), 0.25);
        assert_eq!(with(9.0), 2.0);
        assert_eq!(with(f32::NAN), 1.0);
        assert_eq!(with(0.75), 0.75);
    }

    #[test]
    fn scaled_size_is_never_empty() {
        let s = Settings {
            render_scale: 0.25,
            quality: Quality::High,
            ..Settings::default()
        };
        assert_eq!(s.scaled(1920, 1080), (480, 270));
        assert_eq!(s.scaled(1, 1), (1, 1));
    }

    #[test]
    fn large_screens_are_limited_below_high_quality() {
        let size = |quality| {
            Settings {
                quality,
                ..Settings::default()
            }
            .scaled(2400, 1080)
        };
        assert_eq!(size(Quality::High), (2400, 1080));
        for quality in [Quality::Low, Quality::Medium] {
            let (w, h) = size(quality);
            assert!((w * h) as f32 <= quality.pixel_budget() * 1.01);
            assert!((w as f32 / h as f32 - 2400.0 / 1080.0).abs() < 0.01);
        }
        let small = Settings {
            quality: Quality::Medium,
            ..Settings::default()
        };
        assert_eq!(small.scaled(1280, 720), (1280, 720));
    }
}
