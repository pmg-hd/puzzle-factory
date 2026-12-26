//! Cast spur gears with machined teeth.

use super::common::belt_pulley;
use super::{PartModel, Stage};
use crate::kit::{
    Curve, Extrude, GearSpec, Shape, at, gear_outline, rot_z, smoothstep, spoke_holes,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::Vec3;
use pf_core::PartKind;
use pf_core::shape::{LARGE_GEAR_RADIUS, SMALL_GEAR_RADIUS, gear_radius};
use std::f32::consts::TAU;

/// Teeth per metre of pitch radius; both sizes must share it to mesh.
const TEETH_PER_RADIUS: f32 = 14.0 / SMALL_GEAR_RADIUS;
const RIM: f32 = 0.24;

/// Number of teeth of a gear, 0 for other parts.
pub fn teeth(kind: PartKind) -> u32 {
    gear_radius(kind).map_or(0, |r| (r * TEETH_PER_RADIUS).round() as u32)
}

pub struct Gear {
    wheel: Mesh,
    pulley: Mesh,
    axle: Mesh,
}

impl Gear {
    pub fn small(library: &mut Library) -> Self {
        Self::build(library, PartKind::SmallGear, SMALL_GEAR_RADIUS, 5, 0xB4331F)
    }

    pub fn large(library: &mut Library) -> Self {
        Self::build(library, PartKind::LargeGear, LARGE_GEAR_RADIUS, 6, 0x24603F)
    }

    fn build(library: &mut Library, kind: PartKind, radius: f32, spokes: u32, color: u32) -> Self {
        let spec = GearSpec {
            teeth: teeth(kind),
            pitch_radius: radius,
            addendum: 0.048,
            dedendum: 0.062,
        };
        let root = radius - spec.dedendum;
        let paint = materials::enamel(color);
        let wheel = library.mesh(|b| {
            // Machined toothed ring.
            b.material(materials::steel());
            let inner = root - 0.055;
            let ring = Shape::new(gear_outline(&spec)).hole(Curve::circle(inner, 64));
            b.extrude(&ring, Extrude::new(RIM, 0.011).front_only());
            b.repaint(0, |p, n, light| {
                // Grease and shade between the teeth, wear on the tips.
                let r = p.truncate().length();
                let depth = smoothstep(root, radius + 0.03, r);
                if n.z.abs() < 0.9 {
                    light.light = 0.45 + 0.55 * depth;
                    light.tint = Vec3::new(0.72, 0.68, 0.62).lerp(Vec3::ONE, depth);
                }
            });
            // Painted wheel body: rim band, spokes, hub.
            b.material(paint);
            b.ring(inner + 0.008, inner - 0.05, RIM - 0.035, 0.012, 64);
            let hub = 0.15;
            let holes = spoke_holes(hub + 0.012, inner - 0.055, spokes, radius * 0.16, 0.045);
            let web = Shape::new(Curve::circle(inner, 64)).holes(holes);
            let mark = b.mark();
            b.extrude(&web, Extrude::new(0.10, 0.016).front_only());
            b.repaint(mark, |p, n, light| {
                // Soft shade where the web meets hub and rim.
                let r = p.truncate().length();
                let shade =
                    smoothstep(inner - 0.05, inner - 0.11, r) * smoothstep(hub, hub + 0.05, r);
                light.light = if n.z.abs() > 0.5 {
                    0.6 + 0.4 * shade
                } else {
                    0.6
                };
            });
            b.place(at(0.0, 0.0, 0.0), |b| {
                b.cylinder(hub, RIM + 0.03, 0.018, 36)
            });
            // Balance weights and web bolts make the rotation easy to read.
            b.material(materials::steel());
            let bolts = spokes as usize;
            let bolt_radius = (hub + inner - 0.03) * 0.5;
            for i in 0..bolts {
                let turn = rot_z(TAU * i as f32 / bolts as f32);
                b.place(turn * at(bolt_radius, 0.0, 0.049), |b| b.hex_bolt(0.024));
            }
            // One marked tooth, as fitters do for timing.
            b.material(materials::enamel(0xF3EFE4));
            b.place(at(root - 0.02, 0.0, RIM * 0.5 - 0.001), |b| {
                b.dome(0.017, 0.005, 2, 14)
            });
        });
        let pulley = belt_pulley(library, RIM * 0.5);
        // Fixed axle bracket behind the wheel, back to the wall.
        let axle = library.mesh(|b| {
            b.material(materials::cast_iron());
            b.place(at(0.0, 0.0, -0.26), |b| b.cone(0.17, 0.09, 0.24, 0.02, 28));
            b.place(at(0.0, 0.0, -0.40), |b| b.cylinder(0.24, 0.05, 0.014, 32));
        });
        Self {
            wheel,
            pulley,
            axle,
        }
    }
}

impl PartModel for Gear {
    fn emit(&self, stage: &mut Stage) {
        let spin = rot_z(stage.spin());
        stage.fixed(self.axle);
        stage.mesh(self.wheel, spin);
        stage.mesh(self.pulley, spin);
    }
}
