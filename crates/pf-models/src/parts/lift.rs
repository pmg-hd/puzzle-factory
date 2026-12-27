//! Lift: a mast of steel channels with a roller chain that carries a tray up and
//! down on its right side.
//!
//! The belt turns the shaft in the foot, a gear pair hidden there turns the
//! sprocket the other way round, and the chain takes the tray along. Sprockets and
//! chain follow the height of the tray, so nothing ever slips.

use super::common::belt_pulley;
use super::{ByLength, PartModel, Stage};
use crate::kit::{
    Curve, Extrude, GearSpec, MeshBuilder, Shape, along_y, at, gear_outline, rot_y, rot_z,
};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Vec2, Vec3};
use pf_core::PartKind;
use pf_core::shape::{self, LIFT_CROWN, LIFT_MAST, LIFT_TRAY};
use pf_scene::{Material, TextureId};
use std::f32::consts::{PI, TAU};

/// Shaft: distance from the left side and height above the foot.
const SHAFT: (f32, f32) = (0.2, 0.3);
/// Left side and middle of the mast, and half its depth.
const LEFT: f32 = -0.75;
const MIDDLE: f32 = 0.5 * (LEFT + LIFT_MAST);
const DEPTH: f32 = 0.25;
/// Height of the gearbox at the bottom, on whose edge the lower sprocket turns, and
/// of the head, under which the upper one does.
const FOOT: f32 = 0.55;
const HEAD: f32 = 0.2;
/// Width of the steel channels.
const RAIL: f32 = 0.08;

/// Length of a chain link, and teeth and radius of the sprockets it runs on. Pairs
/// of links fit between foot and head for every height of the mast.
const LINK: f32 = 0.0625;
const TEETH: u32 = 10;
const SPROCKET: f32 = LINK * TEETH as f32 / TAU;
/// Depth of the chain.
const CHAIN: f32 = 0.2;

const YELLOW: u32 = 0xE9A51C;
const SLATE: u32 = 0x46515E;

pub struct Lift {
    mast: ByLength,
    /// One side of the chain, from the middle of the lower sprocket to a pair of
    /// links above the upper one.
    chain: ByLength,
    sprocket: Mesh,
    tray: Mesh,
    pulley: Mesh,
}

impl Lift {
    pub fn build(library: &mut Library) -> Self {
        Self {
            mast: ByLength::build(PartKind::Lift, library, |l, h| l.mesh(|b| mast(b, h))),
            chain: ByLength::build(PartKind::Lift, library, |l, h| {
                l.mesh(|b| chain(b, h - FOOT - HEAD))
            }),
            sprocket: library.mesh(sprocket),
            tray: library.mesh(tray),
            pulley: belt_pulley(library, 0.2),
        }
    }
}

impl PartModel for Lift {
    fn emit(&self, stage: &mut Stage) {
        let height = stage.view.length;
        let (bottom, risen) = (-0.5 * height, stage.view.pose);
        stage.fixed(self.mast.get(height));
        let rest = shape::lift_rest(height);
        stage.mesh(self.tray, at(rest.x, rest.y + risen, 0.0));
        // Its right side goes up with the tray, its left side comes down. Every
        // second link looks the same.
        let shift = risen.rem_euclid(2.0 * LINK);
        for (side, shift) in [(1.0, shift), (-1.0, 2.0 * LINK - shift)] {
            let place = at(MIDDLE + side * SPROCKET, bottom + FOOT + shift, 0.0);
            stage.mesh(self.chain.get(height), place);
        }
        let turn = rot_z(risen / SPROCKET);
        for y in [bottom + FOOT, -bottom - HEAD] {
            stage.mesh(self.sprocket, at(MIDDLE, y, 0.0) * turn);
        }
        let spin = rot_z(stage.spin());
        stage.mesh(
            self.pulley,
            at(LEFT + SHAFT.0, bottom + SHAFT.1, 0.0) * spin,
        );
    }
}

fn mast(b: &mut MeshBuilder, height: f32) {
    let half = 0.5 * height;
    let slate = materials::enamel(SLATE);
    // Channels that are open towards each other.
    let (low, high) = (-half + FOOT - 0.02, half - HEAD + 0.02);
    let (web, lip) = (0.022, 0.03);
    let channel = Curve::with_quality(
        &[
            (LEFT, -DEPTH, 0.008),
            (LEFT + RAIL, -DEPTH, 0.005),
            (LEFT + RAIL, -DEPTH + lip, 0.0),
            (LEFT + web, -DEPTH + lip, 0.0),
            (LEFT + web, DEPTH - lip, 0.0),
            (LEFT + RAIL, DEPTH - lip, 0.0),
            (LEFT + RAIL, DEPTH, 0.005),
            (LEFT, DEPTH, 0.008),
        ],
        true,
        1,
    );
    b.material(slate);
    let place = at(0.0, 0.5 * (low + high), 0.0) * along_y();
    for turn in [0.0, PI] {
        let mark = b.mark();
        // Turned about the middle of the mast, the left one becomes the right one.
        let turn = at(MIDDLE, 0.0, 0.0) * rot_z(turn) * at(-MIDDLE, 0.0, 0.0);
        b.place(place * turn, |b| {
            b.extrude(&channel.clone().into(), Extrude::new(high - low, 0.0))
        });
        b.repaint(mark, |p, n, paint| {
            let inside = (MIDDLE - p.x) * n.x > 0.0 || p.z.abs() < DEPTH - 0.5 * lip;
            paint.light = if inside { 0.6 } else { 1.0 };
        });
    }
    // Braces at the back: a zigzag between crossbars.
    let count = ((high - low) / 0.42).round().max(1.0) as usize;
    let step = (high - low) / count as f32;
    let width = LIFT_MAST - LEFT - 2.0 * web;
    b.light(0.8);
    for i in 0..count {
        let middle = at(MIDDLE, low + (i as f32 + 0.5) * step, -DEPTH + 0.045);
        let lean = (step - 0.05).atan2(width) * if i % 2 == 0 { 1.0 } else { -1.0 };
        let length = width.hypot(step - 0.05);
        b.place(middle * rot_z(lean), |b| {
            b.rounded_box(Vec3::new(length, 0.045, 0.014), 0.003, 1)
        });
        if i > 0 {
            b.place(middle * at(0.0, -0.5 * step, 0.01), |b| {
                b.rounded_box(Vec3::new(width, 0.05, 0.014), 0.003, 1)
            });
        }
    }
    b.light(1.0);
    // Marks every quarter of a metre, longer ones at each half.
    b.material(materials::plastic(0xF1EDE0));
    let marks = ((height / 0.25).round() as usize).saturating_sub(1);
    for i in 1..=marks {
        let y = -half + 0.25 * i as f32;
        if y > low + 0.06 && y < high - 0.04 {
            let length = if i % 2 == 0 { 0.05 } else { 0.028 };
            b.place(at(LEFT + 0.014 + 0.5 * length, y, DEPTH + 0.0015), |b| {
                b.plate(&Curve::rect(length, 0.012, 0.0).into())
            });
        }
    }
    b.place(at(MIDDLE, -half, 0.0), foot);
    b.place(at(MIDDLE, half, 0.0), head);
}

/// Gearbox around the shaft, standing on `y = 0`.
fn foot(b: &mut MeshBuilder) {
    let wide = LIFT_MAST - LEFT;
    b.material(materials::enamel(YELLOW));
    let mark = b.mark();
    b.place(at(0.0, 0.5 * FOOT, 0.0), |b| {
        let outline = Curve::rect(wide, FOOT, 0.02);
        b.extrude(&outline.into(), Extrude::new(0.54, 0.014));
    });
    b.repaint(mark, |p, n, paint| {
        // The chain runs through the opening in its top.
        if n.y > 0.9 && (p.z - CHAIN).abs() < 0.08 {
            paint.light = 0.5;
        }
    });
    // Cover plate with its bolts, and the bearing of the shaft.
    let shaft = at(LEFT + SHAFT.0 - MIDDLE, SHAFT.1, 0.27);
    b.material(materials::enamel(SLATE));
    b.place(at(0.0, 0.27, 0.27), |b| {
        let plate = Curve::rect(wide - 0.05, 0.47, 0.05);
        b.extrude(&plate.into(), Extrude::new(0.02, 0.005).front_only());
    });
    b.material(materials::steel());
    b.place(shaft, |b| b.cone(0.085, 0.06, 0.05, 0.008, 24));
    for x in [-1.0f32, 1.0] {
        for y in [0.065, 0.475] {
            b.place(at(x * (0.5 * wide - 0.05), y, 0.28), |b| b.hex_bolt(0.016));
        }
    }
}

/// Head around the upper sprocket, hanging from `y = 0`. Loads slide over its top.
fn head(b: &mut MeshBuilder) {
    let half = 0.5 * (LIFT_MAST - LEFT);
    b.material(materials::enamel(YELLOW));
    let roof = |drop: f32| {
        [
            (-half, -HEAD, 0.012),
            (half, -HEAD, 0.012),
            (half, LIFT_CROWN - drop, 0.014),
            (-half, -drop, 0.014),
        ]
    };
    b.extrude(
        &Curve::polygon(&roof(0.006)).into(),
        Extrude::new(0.54, 0.012),
    );
    // Polished strip that things slide over.
    b.material(materials::steel());
    let slope = LIFT_CROWN.atan2(2.0 * half);
    b.place(at(0.0, 0.5 * LIFT_CROWN - 0.005, 0.0) * rot_z(slope), |b| {
        b.rounded_box(Vec3::new(2.0 * half - 0.03, 0.01, 0.42), 0.003, 1)
    });
    // Bearing of the sprocket and bolts.
    b.place(at(0.0, -0.115, 0.27), |b| {
        for x in [-0.15f32, 0.15] {
            b.place(at(x, 0.0, 0.0), |b| b.hex_bolt(0.016));
        }
    });
    b.material(materials::matte(0x1B1B1D));
    b.place(at(0.0, -0.115, 0.2715), |b| {
        // Up and down.
        for turn in [0.0, PI] {
            let arrow = [(-0.028, 0.012, 0.0), (0.028, 0.012, 0.0), (0.0, 0.05, 0.0)];
            b.place(rot_z(turn), |b| b.plate(&Curve::polygon(&arrow).into()));
        }
    });
}

/// Plates of the chain in pairs, starting at the origin and going up.
fn chain(b: &mut MeshBuilder, length: f32) {
    b.material(Material {
        tint: materials::srgb(0xC4C9D0),
        ..materials::dark_steel()
    });
    // The outline of a link has a waist.
    let link = |r: f32| {
        Curve::polygon(&[
            (-r, -0.6 * r, 0.0),
            (0.0, -1.1 * r, 0.0),
            (r, -0.6 * r, 0.0),
            (0.62 * r, 0.5 * LINK, 0.0),
            (r, LINK + 0.6 * r, 0.0),
            (0.0, LINK + 1.1 * r, 0.0),
            (-r, LINK + 0.6 * r, 0.0),
            (-0.62 * r, 0.5 * LINK, 0.0),
        ])
    };
    // One pair more, as it moves up by that much. The head hides it.
    let pairs = (length / (2.0 * LINK)).round() as usize + 1;
    for pair in 0..pairs {
        let y = 2.0 * LINK * (pair as f32 - 1.0);
        b.place(at(0.0, y, CHAIN + 0.016), |b| {
            b.extrude(&link(0.021).into(), Extrude::new(0.012, 0.0).front_only());
        });
        b.light(0.6);
        b.place(at(0.0, y + LINK, CHAIN + 0.004), |b| {
            b.extrude(&link(0.019).into(), Extrude::new(0.012, 0.0).front_only());
        });
        b.light(1.0).tint(Vec3::splat(0.35));
        for pin in [0.0, LINK] {
            b.place(at(0.0, y + pin, CHAIN + 0.0235), |b| {
                b.plate(&Curve::circle(0.0085, 6).into())
            });
        }
        b.clean();
    }
}

fn sprocket(b: &mut MeshBuilder) {
    b.material(materials::steel());
    let teeth = gear_outline(&GearSpec {
        teeth: TEETH,
        pitch_radius: SPROCKET,
        addendum: 0.018,
        dedendum: 0.016,
    });
    // The holes show that it turns.
    let holes = (0..4).map(|i| {
        let p = Vec2::from_angle(TAU * (i as f32 + 0.5) / 4.0) * 0.053;
        Curve::circle(0.015, 10).moved(p.x, p.y)
    });
    b.place(at(0.0, 0.0, CHAIN - 0.006), |b| {
        let disc = Shape::new(teeth).holes(holes);
        b.extrude(&disc, Extrude::new(0.016, 0.0));
    });
    b.material(materials::enamel(YELLOW));
    b.place(at(0.0, 0.0, CHAIN), |b| b.cylinder(0.026, 0.05, 0.006, 14));
}

/// Relative to the point given by [`shape::lift_rest`].
fn tray(b: &mut MeshBuilder) {
    let pf_core::Shape::Polygon(points) = shape::lift_tray() else {
        return;
    };
    const HALF: f32 = 0.31;
    let steel = Material {
        texture: TextureId::MetalPlate,
        tint: materials::srgb(0xC9CED6),
        metallic: 1.0,
        roughness: 0.8,
        uv_scale: 1.6,
        ..Material::default()
    };
    // The body stays just below the plates on top of it.
    let thick = 0.004;
    b.material(materials::enamel(SLATE));
    let body: Vec<_> = (points.iter().enumerate())
        .map(|(i, p)| (p.x, if i < 2 { p.y } else { p.y - thick }, 0.0))
        .collect();
    b.extrude(&Curve::polygon(&body).into(), Extrude::new(2.0 * HALF, 0.0));
    // Checker plate on the ramp and on the floor.
    b.material(steel);
    for (from, to) in [(points[2], points[3]), (points[3], points[4])] {
        let way = (from - to).normalize();
        let normal = Vec2::new(-way.y, way.x);
        b.grid(2, 2, |row, column| {
            let p = from.lerp(to, column as f32);
            let z = HALF * (1.0 - 2.0 * row as f32);
            (p.extend(z), normal.extend(0.0), Vec2::new(p.x, z))
        });
    }
    // Side frames with ears around the mast, which carry the guide rollers.
    let frame = Curve::with_quality(
        &[
            (-0.125, -LIFT_TRAY, 0.012),
            (1.03, -LIFT_TRAY, 0.004),
            (1.03, -0.02, 0.004),
            (0.86, 0.066, 0.02),
            (0.2, 0.012, 0.05),
            (0.03, 0.112, 0.03),
            (-0.125, 0.112, 0.025),
        ],
        true,
        2,
    );
    for turn in [0.0, PI] {
        b.material(materials::enamel(YELLOW));
        let side = if turn == 0.0 { 1.0 } else { -1.0 };
        b.place(at(0.0, 0.0, side * (HALF - 0.009)), |b| {
            b.extrude(&frame.clone().into(), Extrude::new(0.022, 0.004).steps(1))
        });
        b.material(materials::steel());
        for y in [-0.012f32, 0.072] {
            b.place(at(-0.085, y, side * (HALF + 0.002)) * rot_y(turn), |b| {
                b.hex_bolt(0.017)
            });
        }
    }
    // Warning stripes towards the player.
    b.material(materials::matte(0x1B1B1D));
    b.place(at(0.0, 0.0, HALF + 0.0035), |b| {
        for i in 0..8 {
            let x = 0.16 + 0.1 * i as f32;
            let stripe = [
                (x, -0.044, 0.0),
                (x + 0.045, -0.044, 0.0),
                (x + 0.085, 0.004, 0.0),
                (x + 0.04, 0.004, 0.0),
            ];
            b.plate(&Curve::polygon(&stripe).into());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_stays_between_foot_and_head() {
        for height in super::super::lengths(PartKind::Lift) {
            let mut b = MeshBuilder::new();
            chain(&mut b, height - FOOT - HEAD);
            let mesh = b.finish();
            let (low, high) = mesh
                .vertices
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                    (lo.min(v.position[1]), hi.max(v.position[1]))
                });
            // It is shifted by up to two links.
            assert!(low > -FOOT && low + 2.0 * LINK < 0.0, "{height}: {low}");
            let end = height - FOOT - HEAD;
            assert!(high > end, "{height}: {high}");
            assert!(high + 2.0 * LINK < end + HEAD, "{height}: {high}");
        }
    }
}
