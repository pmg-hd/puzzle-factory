//! User-facing graphics options.

/// Overall cost and fidelity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Quality {
    /// Older phones: half resolution textures, a small shadow map with a fixed blur, no
    /// ambient occlusion.
    Low,
    /// Current phones and integrated graphics.
    Medium,
    /// Desktop graphics cards.
    High,
}

impl Quality {
    pub(crate) fn texture_size(self) -> u32 {
        match self {
            Self::Low => crate::textures::FULL_SIZE / 2,
            Self::Medium | Self::High => crate::textures::FULL_SIZE,
        }
    }

    pub(crate) fn shadow_resolution(self) -> u32 {
        match self {
            Self::Low => 1024,
            Self::Medium => 2048,
            Self::High => 4096,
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
    /// interface always uses the full resolution.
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
    pub(crate) fn scaled(&self, width: u32, height: u32) -> (u32, u32) {
        let scale = |v: u32| ((v as f32 * self.render_scale).round() as u32).clamp(1, 16384);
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
            ..Settings::default()
        };
        assert_eq!(s.scaled(1920, 1080), (480, 270));
        assert_eq!(s.scaled(1, 1), (1, 1));
    }
}
