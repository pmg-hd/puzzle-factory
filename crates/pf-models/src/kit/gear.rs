//! Gear tooth profiles and spoked wheels.

use super::curve::Curve;
use glam::Vec2;
use std::f32::consts::{PI, TAU};

/// Spur gear proportions. A tooth is centred on the `+x` axis.
#[derive(Clone, Copy, Debug)]
pub struct GearSpec {
    pub teeth: u32,
    /// Radius of the rolling circle; meshed gears touch there.
    pub pitch_radius: f32,
    /// Tooth height above the rolling circle.
    pub addendum: f32,
    /// Gap depth below it.
    pub dedendum: f32,
}

/// Closed tooth outline with rounded tips and roots.
pub fn gear_outline(spec: &GearSpec) -> Curve {
    let step = TAU / spec.teeth as f32;
    let root = spec.pitch_radius - spec.dedendum;
    let tip = spec.pitch_radius + spec.addendum;
    // Half widths as fractions of the tooth pitch, with a little backlash.
    let flank = [(root, 0.345), (spec.pitch_radius, 0.235), (tip, 0.125)];
    let round = [
        spec.dedendum * 0.55,
        spec.pitch_radius,
        spec.addendum * 0.45,
    ];
    let mut corners = Vec::with_capacity(spec.teeth as usize * 6);
    for tooth in 0..spec.teeth {
        let middle = tooth as f32 * step;
        for side in [-1.0f32, 1.0] {
            for k in 0..3 {
                let k = if side < 0.0 { k } else { 2 - k };
                let (r, half) = flank[k];
                let p = Vec2::from_angle(middle + side * half * step) * r;
                corners.push((p.x, p.y, round[k]));
            }
        }
    }
    Curve::with_quality(&corners, true, 2)
}

/// Rounded openings between the `count` spokes of a wheel. `web` is the spoke
/// width; the first spoke lies on the `+x` axis.
pub fn spoke_holes(inner: f32, outer: f32, count: u32, web: f32, corner: f32) -> Vec<Curve> {
    let step = TAU / count as f32;
    (0..count)
        .map(|i| {
            let half = |r: f32| step * 0.5 - (web * 0.5 / r).asin();
            let mut corners = Vec::new();
            let mut arc = |r: f32, direction: f32| {
                let h = half(r);
                let steps = ((h * 2.0 / (PI / 14.0)).ceil() as usize).max(2);
                for k in 0..=steps {
                    let a = direction * h * (2.0 * k as f32 / steps as f32 - 1.0);
                    let p = Vec2::from_angle((i as f32 + 0.5) * step + a) * r;
                    // Points along the arc are blended into a smooth curve.
                    let end = k == 0 || k == steps;
                    corners.push((p.x, p.y, if end { corner } else { 10.0 }));
                }
            };
            arc(outer, 1.0);
            arc(inner, -1.0);
            Curve::polygon(&corners)
        })
        .collect()
}
