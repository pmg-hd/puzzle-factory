//! Fits the sun's orthographic shadow projection to the machine area.

use glam::{Mat4, Vec2, Vec3};
use pf_scene::WALL_Z;

/// Depth of the workshop that receives and casts shadows.
const NEAREST_Z: f32 = 1.4;
const FURTHEST_Z: f32 = WALL_Z - 0.2;
/// Distance towards the light within which objects outside the area still
/// cast shadows into it.
const CASTER_MARGIN: f32 = 4.0;
/// The covered area grows in steps so that zooming does not make edges crawl.
const SIZE_STEP: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
pub struct ShadowFit {
    pub view_projection: Mat4,
    /// World space to shadow map uv (origin top left) and depth.
    pub world_to_uv: Mat4,
    /// Side of the covered square in metres.
    pub size: f32,
    /// Distance between the near and far planes in metres.
    pub depth_range: f32,
    pub resolution: u32,
}

impl ShadowFit {
    /// `direction` is where the light travels to; `extent` is the full width
    /// and height of the area around `center`.
    pub fn new(direction: Vec3, center: Vec2, extent: Vec2, resolution: u32) -> Self {
        let forward = direction.try_normalize().unwrap_or(Vec3::NEG_Y);
        let right = forward.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        let up = right.cross(forward);
        let half = (extent.abs() * 0.5).clamp(Vec2::splat(0.05), Vec2::splat(200.0));

        let mut min = Vec3::INFINITY;
        let mut max = Vec3::NEG_INFINITY;
        for i in 0..8 {
            let corner = Vec3::new(
                center.x + if i & 1 == 0 { -half.x } else { half.x },
                center.y + if i & 2 == 0 { -half.y } else { half.y },
                if i & 4 == 0 { FURTHEST_Z } else { NEAREST_Z },
            );
            let p = Vec3::new(corner.dot(right), corner.dot(up), corner.dot(forward));
            min = min.min(p);
            max = max.max(p);
        }

        let span = (max - min).truncate().max_element();
        let size = (span / SIZE_STEP).ceil().max(1.0) * SIZE_STEP;
        // Whole-texel steps keep the edges stable while the camera pans.
        let texel = size / resolution as f32;
        let middle = ((min + max).truncate() * 0.5 / texel).round() * texel;
        let near = min.z - CASTER_MARGIN;
        let depth_range = max.z - near;

        let view = Mat4::from_cols(
            Vec3::new(right.x, up.x, forward.x).extend(0.0),
            Vec3::new(right.y, up.y, forward.y).extend(0.0),
            Vec3::new(right.z, up.z, forward.z).extend(0.0),
            Vec3::new(-middle.x, -middle.y, -near).extend(1.0),
        );
        let scale = Mat4::from_scale(Vec3::new(2.0 / size, 2.0 / size, 1.0 / depth_range));
        let view_projection = scale * view;
        let to_uv = Mat4::from_translation(Vec3::new(0.5, 0.5, 0.0))
            * Mat4::from_scale(Vec3::new(0.5, -0.5, 1.0));
        Self {
            view_projection,
            world_to_uv: to_uv * view_projection,
            size,
            depth_range,
            resolution,
        }
    }

    /// `shadow_size` in the frame uniforms.
    pub fn uniform(&self) -> [f32; 4] {
        let texel = 1.0 / self.resolution as f32;
        [texel, self.size * texel, self.depth_range, 1.0 / self.size]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUN: Vec3 = Vec3::new(0.45, -0.75, -0.6);

    #[test]
    fn covers_the_whole_area_from_wall_to_front() {
        let (center, extent) = (Vec2::new(3.0, -2.0), Vec2::new(12.0, 8.0));
        let fit = ShadowFit::new(SUN, center, extent, 2048);
        for x in [-0.5, 0.0, 0.5] {
            for y in [-0.5, 0.0, 0.5] {
                for z in [WALL_Z, 0.0, 1.0] {
                    let p = (center + extent * Vec2::new(x, y)).extend(z);
                    let uv = fit.world_to_uv.project_point3(p);
                    assert!(
                        uv.cmpge(Vec3::ZERO).all() && uv.cmple(Vec3::ONE).all(),
                        "{p} -> {uv}"
                    );
                }
            }
        }
    }

    #[test]
    fn depth_grows_along_the_light_and_v_points_down() {
        let fit = ShadowFit::new(SUN, Vec2::ZERO, Vec2::new(6.0, 4.0), 1024);
        let a = fit.world_to_uv.project_point3(Vec3::ZERO);
        let b = fit.world_to_uv.project_point3(SUN.normalize() * 0.5);
        assert!(((b.z - a.z) * fit.depth_range - 0.5).abs() < 1e-4);
        assert!((b - a).truncate().length() < 1e-5);
        let up = fit.world_to_uv.project_point3(Vec3::Y * 0.5);
        assert!(up.y < a.y);
    }

    #[test]
    fn panning_moves_by_whole_texels() {
        let at = |x: f32| {
            let fit = ShadowFit::new(SUN, Vec2::new(x, 0.0), Vec2::new(12.0, 8.0), 1024);
            fit.world_to_uv.project_point3(Vec3::ZERO).truncate() * 1024.0
        };
        let base = at(0.0);
        for i in 1..20 {
            let moved = at(i as f32 * 0.0137) - base;
            assert!(
                (moved - moved.round()).abs().max_element() < 0.02,
                "{moved}"
            );
        }
    }

    #[test]
    fn degenerate_input_stays_finite() {
        for direction in [Vec3::ZERO, Vec3::Y, Vec3::NEG_Y, Vec3::NAN] {
            let fit = ShadowFit::new(direction, Vec2::ZERO, Vec2::ZERO, 1024);
            assert!(fit.view_projection.is_finite(), "{direction}");
        }
    }
}
