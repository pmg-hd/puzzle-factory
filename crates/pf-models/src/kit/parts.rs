//! Small hardware shared by many models.

use super::curve::{Curve, Shape};
use super::gear::spoke_holes;
use super::mesh::MeshBuilder;
use super::solids::Extrude;
use super::{at, rot_z};
use std::f32::consts::{FRAC_PI_2, TAU};

/// Dimensions of a belt pulley, see [`MeshBuilder::pulley`].
#[derive(Clone, Copy, Debug)]
pub struct Drive {
    /// Radius at which the belt runs.
    pub radius: f32,
    pub width: f32,
    /// Shaft radius.
    pub shaft: f32,
}

impl MeshBuilder {
    /// Round-headed rivet standing on `z = 0`.
    pub fn rivet(&mut self, radius: f32) {
        self.dome(radius, radius * 0.62, 3, 10);
    }

    /// Hexagon bolt head with a washer, standing on `z = 0`.
    pub fn hex_bolt(&mut self, radius: f32) {
        let washer = radius * 1.35;
        self.lathe(
            &Curve::open(&[
                (washer, 0.0, 0.0),
                (washer, radius * 0.18, radius * 0.08),
                (radius * 0.6, radius * 0.18, 0.0),
            ]),
            16,
        );
        let head = Curve::polygon(&std::array::from_fn::<_, 6, _>(|i| {
            let (s, c) = (TAU * (i as f32 + 0.5) / 6.0).sin_cos();
            (c * radius, s * radius, radius * 0.12)
        }));
        let depth = radius * 0.8;
        self.place(at(0.0, 0.0, radius * 0.18 + depth * 0.5), |b| {
            b.extrude(
                &head.into(),
                Extrude::new(depth, radius * 0.12).steps(1).front_only(),
            );
        });
    }

    /// Pan-head screw with a cross recess, standing on `z = 0`.
    pub fn screw(&mut self, radius: f32) {
        let (long, wide) = (radius * 0.62, radius * 0.14);
        let mut cross = Vec::with_capacity(12);
        for quarter in 0..4 {
            let (s, c) = (quarter as f32 * FRAC_PI_2).sin_cos();
            for (x, y) in [(wide, -wide), (long, -wide), (long, wide)] {
                cross.push((x * c - y * s, x * s + y * c, 0.0));
            }
        }
        let head = Shape::new(Curve::circle(radius, 14)).hole(Curve::polygon(&cross));
        let depth = radius * 0.5;
        self.place(at(0.0, 0.0, depth * 0.5), |b| {
            b.extrude(
                &head,
                Extrude::new(depth, radius * 0.1).steps(2).front_only(),
            );
        });
        let mark = self.mark();
        self.place(at(0.0, 0.0, depth * 0.35), |b| {
            b.plate(&Curve::circle(radius * 0.7, 8).into())
        });
        self.repaint(mark, |_, _, paint| paint.light = 0.12);
    }

    /// Belt pulley around `z`, centred: a flat-bottomed groove between two
    /// flanges, a hub with a grub screw and lightening holes that make the
    /// rotation visible.
    pub fn pulley(&mut self, drive: Drive) {
        let Drive {
            radius,
            width,
            shaft,
        } = drive;
        let flange = radius + width * 0.22;
        let half = width * 0.5;
        let lip = width * 0.16;
        let web = radius * 0.8;
        let bevel = lip * 0.3;
        // Rim with the belt groove.
        self.lathe(
            &Curve::with_quality(
                &[
                    (web, -half, bevel),
                    (flange, -half, bevel),
                    (flange, -half + lip, bevel),
                    (radius, -half + lip * 1.8, 0.0),
                    (radius, half - lip * 1.8, 0.0),
                    (flange, half - lip, bevel),
                    (flange, half, bevel),
                    (web, half, bevel),
                ],
                true,
                1,
            ),
            36,
        );
        // Web with round-cornered openings, recessed between rim and hub.
        let hub = (shaft * 1.9).min(web * 0.6);
        let web_outer = web + bevel;
        let disc = Shape::new(Curve::circle(web_outer, 32)).holes(spoke_holes(
            hub * 1.15,
            web * 0.93,
            5,
            radius * 0.2,
            radius * 0.06,
        ));
        self.light(0.8);
        self.extrude(
            &disc,
            Extrude::new(width * 0.4, width * 0.05)
                .steps(1)
                .front_only(),
        );
        self.light(1.0);
        self.ring(hub, shaft * 0.9, width * 1.1, width * 0.08, 20);
    }

    /// Repeats a piece `count` times around `z`, starting on `+x`.
    pub fn around(&mut self, count: usize, mut piece: impl FnMut(&mut Self, usize)) {
        for i in 0..count {
            self.place(rot_z(TAU * i as f32 / count as f32), |b| piece(b, i));
        }
    }
}
