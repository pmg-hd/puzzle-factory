//! Riveted steel I-beam.

use super::ByLength;
use crate::kit::{Curve, Extrude, Shape, along_x, at, rot_x, smoothstep};
use crate::materials;
use crate::model::Library;
use glam::Vec3;
use pf_core::PartKind;

pub fn steel_beam(library: &mut Library) -> ByLength {
    const FLANGE: f32 = 0.04;
    const WEB: f32 = 0.05;
    const DEPTH: f32 = 0.6;
    ByLength::build(PartKind::SteelBeam, library, |library, length| {
        library.mesh(|b| {
            // Painted like bridge girders, which also sets it off from the wall.
            b.material(materials::enamel(0x86A9C0));
            for side in [-1.0f32, 1.0] {
                b.place(at(0.0, side * (0.15 - FLANGE * 0.5), 0.0), |b| {
                    b.rounded_box(Vec3::new(length, FLANGE, DEPTH), 0.012, 2);
                });
            }
            // Web with round lightening holes, one every half metre.
            let height = 0.3 - 2.0 * FLANGE + 0.004;
            let bays = (length / 0.5).round() as usize;
            let bay = |i: usize| (i as f32 + 0.5) * 0.5 - length * 0.5;
            let web = Shape::new(Curve::rect(length - 0.02, height, 0.0))
                .holes((0..bays).map(|i| Curve::circle(0.062, 20).moved(bay(i), 0.0)));
            let mark = b.mark();
            b.extrude(&web, Extrude::new(WEB, 0.0));
            // Rolled collar around every hole.
            for i in 0..bays {
                b.place(at(bay(i), 0.0, WEB * 0.5), |b| b.torus(0.066, 0.012, 20, 8));
            }
            b.repaint(mark, |p, n, paint| {
                let flat = if n.z > 0.5 { 1.0 } else { 0.8 };
                paint.light = flat * (0.45 + 0.4 * smoothstep(0.112, 0.05, p.y.abs()));
            });
            // Angle sections joining web and flanges, with their rivets.
            for side in [-1.0f32, 1.0] {
                let angle = Curve::polygon(&[
                    (WEB * 0.5 - 0.002, 0.112, 0.0),
                    (WEB * 0.5 - 0.002, 0.066, 0.0),
                    (WEB * 0.5 + 0.014, 0.066, 0.005),
                    (WEB * 0.5 + 0.014, 0.096, 0.01),
                    (WEB * 0.5 + 0.09, 0.096, 0.005),
                    (WEB * 0.5 + 0.09, 0.112, 0.0),
                ]);
                let mark = b.mark();
                // The profile's x axis points at the wall once laid along x.
                let turn = if side > 0.0 {
                    glam::Mat4::IDENTITY
                } else {
                    rot_x(std::f32::consts::PI)
                };
                for face in [0.0, std::f32::consts::PI] {
                    let place = turn * crate::kit::rot_y(face) * along_x();
                    b.place(place, |b| {
                        b.extrude(&angle.clone().into(), Extrude::new(length - 0.02, 0.0));
                    });
                }
                b.repaint(mark, |_, _, paint| paint.light = 0.75);
                for i in 0..bays * 4 {
                    let x = (i as f32 + 0.5) * 0.125 - length * 0.5;
                    b.place(at(x, side * 0.081, WEB * 0.5 + 0.013), |b| b.rivet(0.011));
                }
            }
            // Rivets on top of the flanges.
            for side in [-1.0f32, 1.0] {
                for i in 0..bays * 2 {
                    let x = (i as f32 + 0.5) * 0.25 - length * 0.5;
                    let turn = rot_x(-side * std::f32::consts::FRAC_PI_2);
                    b.place(at(x, side * 0.1495, 0.2) * turn, |b| {
                        b.dome(0.016, 0.004, 2, 8)
                    });
                }
            }
            // End plates.
            b.light(0.95);
            for side in [-1.0f32, 1.0] {
                b.place(at(side * (length * 0.5 - 0.02), 0.0, 0.0), |b| {
                    b.rounded_box(Vec3::new(0.035, height + 0.01, DEPTH - 0.05), 0.008, 1);
                });
            }
            b.clean();
        })
    })
}
