//! Solar station: a wedge of photovoltaic modules on a metal base.

use super::common::{indicator, jack};
use super::{PartModel, Stage};
use crate::kit::{Curve, Extrude, MeshBuilder, Shape, at};
use crate::materials;
use crate::model::{Library, Mesh};
use glam::{Mat4, Vec2, Vec3};
use pf_core::PartKind;
use pf_scene::Material;

/// Top of the base box, which carries the modules.
const DECK: f32 = -0.245;
/// Front of the base, where cables plug in.
const FACE: f32 = 0.375;
/// The sloped edge things roll along, from its low to its high end.
const LOW: Vec2 = Vec2::new(0.69, -0.245);
const HIGH: Vec2 = Vec2::new(-0.50, 0.395);
/// How far the front module leans back per metre of height.
const LEAN: f32 = 0.42;
const FRONT: f32 = 0.27;
const BACK: f32 = -0.36;
const LAMP: Vec3 = Vec3::new(0.52, -0.325, FACE);

pub struct SolarPanel {
    body: Mesh,
    lamp: Mesh,
}

impl SolarPanel {
    pub fn build(library: &mut Library) -> Self {
        Self {
            body: library.mesh(|b| {
                base(b);
                b.place(front_frame(), front_module);
                top_module(b);
            }),
            lamp: library.mesh(|b| {
                b.place(Mat4::from_translation(LAMP), |b| {
                    indicator(b, 0x5BE04A, 0.026)
                });
            }),
        }
    }
}

impl PartModel for SolarPanel {
    fn emit(&self, stage: &mut Stage) {
        let power = stage.view.power.clamp(0.0, 1.0);
        stage.fixed(self.body);
        stage.fixed(self.lamp).glow = power;
        stage.light(LAMP + Vec3::Z * 0.1, Vec3::new(0.12, 0.6, 0.1) * power, 0.6);
    }
}

/// Plane of the front module: `y` still means height, `z` leans back.
fn front_frame() -> Mat4 {
    let mut shear = Mat4::IDENTITY;
    shear.y_axis.z = -LEAN;
    shear.w_axis.z = FRONT + LEAN * DECK;
    shear
}

fn base(b: &mut MeshBuilder) {
    b.material(materials::enamel(0xE9ECEE));
    let height = DECK + 0.385;
    let depth = FACE - BACK;
    b.place(at(0.0, DECK - height * 0.5, (FACE + BACK) * 0.5), |b| {
        b.rounded_box(Vec3::new(1.40, height, depth), 0.022, 2)
    });
    // Rubber feet.
    b.material(materials::matte(0x1E2023));
    for x in [-0.58f32, 0.58] {
        for z in [-0.28f32, 0.29] {
            b.place(at(x, -0.388, z) * crate::kit::along_y(), |b| {
                b.cylinder(0.045, 0.024, 0.005, 16)
            });
        }
    }
    let socket = PartKind::SolarPanel.def().sockets[0].pos;
    // A raised boss carries the socket, which is wider than the base is high.
    b.material(materials::enamel(0x3A4148));
    b.place(at(socket.x, socket.y + 0.02, FACE), |b| {
        b.extrude(
            &Curve::rect(0.21, 0.125, 0.03).into(),
            Extrude::new(0.03, 0.008).front_only(),
        );
    });
    b.place(at(socket.x, socket.y + 0.025, FACE + 0.014), |b| {
        b.place(Mat4::from_scale(Vec3::new(0.86, 0.86, 1.0)), |b| {
            jack(b, true)
        });
    });
    // Cooling slots.
    b.material(materials::matte(0x202327));
    for i in 0..6 {
        b.place(at(-0.56 + 0.052 * i as f32, -0.32, FACE + 0.001), |b| {
            b.plate(&Curve::rect(0.022, 0.072, 0.010).into())
        });
    }
}

fn cell_glass() -> Material {
    Material {
        tint: materials::srgb(0x0F3580),
        metallic: 0.35,
        roughness: 0.55,
        clearcoat: 1.0,
        ..Material::default()
    }
}

/// Cuts a polygon down to the side of a line where `side` is not negative.
fn clip(points: &[Vec2], side: impl Fn(Vec2) -> f32) -> Vec<Vec2> {
    let mut out = Vec::new();
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (da, db) = (side(a), side(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da > 0.0) != (db > 0.0) && (da - db).abs() > 1e-9 {
            out.push(a.lerp(b, da / (da - db)));
        }
    }
    out
}

/// Photovoltaic cells with bright gaps and busbars that fill the area where
/// every one of `sides` is positive. The plane is `z = 0`, facing `+z`.
fn cells(b: &mut MeshBuilder, min: Vec2, max: Vec2, size: Vec2, sides: &[&dyn Fn(Vec2) -> f32]) {
    let gap = 0.009;
    let count = ((max - min) / size).ceil();
    let plate = |b: &mut MeshBuilder, low: Vec2, high: Vec2, z: f32| {
        let mut points = vec![
            low,
            Vec2::new(high.x, low.y),
            high,
            Vec2::new(low.x, high.y),
        ];
        for side in sides {
            points = clip(&points, side);
        }
        if points.len() < 3 {
            return;
        }
        let first = b.mark() as u32;
        for p in &points {
            b.vertex(p.extend(z), Vec3::Z, *p);
        }
        for i in 1..points.len() as u32 - 1 {
            b.triangle(first, first + i, first + i + 1);
        }
    };
    for row in 0..count.y as usize {
        for column in 0..count.x as usize {
            let low = min + size * Vec2::new(column as f32, row as f32);
            let high = (low + size - gap).min(max);
            b.material(cell_glass());
            // Neighbouring wafers never have quite the same blue.
            let shade = 0.82 + 0.18 * ((row * 5 + column * 3) % 7) as f32 / 6.0;
            b.tint(Vec3::new(shade, shade, 0.9 + 0.1 * shade));
            plate(b, low, high, 0.0);
            b.clean();
            b.material(materials::chrome());
            for share in [0.3f32, 0.7] {
                let x = low.x + (size.x - gap) * share;
                plate(
                    b,
                    Vec2::new(x - 0.0022, low.y - gap),
                    Vec2::new(x + 0.0022, high.y),
                    0.0012,
                );
            }
        }
    }
}

/// The large module that faces the viewer, cut to the slope.
fn front_module(b: &mut MeshBuilder) {
    let outline = |inset: f32| {
        // Offset of the slope along its normal.
        let normal = (LOW - HIGH).perp().normalize().abs();
        let slope = |x: f32| {
            let t = (x - HIGH.x) / (LOW.x - HIGH.x);
            HIGH.y + (LOW.y - HIGH.y) * t - inset / normal.y
        };
        let left = -0.69 + inset;
        let bottom = DECK + inset;
        let top = HIGH.y - inset;
        let tip = LOW.x - (inset + inset / normal.y) * (LOW.x - HIGH.x) / (HIGH.y - LOW.y);
        let shoulder = HIGH.x - (top - slope(HIGH.x)) * (LOW.x - HIGH.x) / (LOW.y - HIGH.y).abs();
        [
            Vec2::new(left, bottom),
            Vec2::new(tip, bottom),
            Vec2::new(shoulder, top),
            Vec2::new(left, top),
        ]
    };
    let curve =
        |inset: f32, radius: f32| Curve::polygon(&outline(inset).map(|p| (p.x, p.y, radius)));
    // White backing sheet and aluminium frame.
    b.material(materials::plastic(0x9DB2C6));
    b.place(at(0.0, 0.0, -0.004), |b| b.plate(&curve(0.03, 0.0).into()));
    b.material(Material {
        roughness: 0.6,
        ..materials::steel()
    });
    let frame = Shape::new(curve(0.0, 0.012)).hole(curve(0.042, 0.0));
    b.extrude(&frame, Extrude::new(0.05, 0.008));
    // Closed housing behind it.
    b.material(materials::enamel(0x3A4148));
    b.place(at(0.0, 0.0, -0.03), |b| {
        b.extrude(&curve(0.010, 0.012).into(), Extrude::new(0.02, 0.004));
    });
    let [low, tip, shoulder, high] = outline(0.054);
    let along = (tip - shoulder).perp().normalize();
    let inward = if along.y < 0.0 { along } else { -along };
    let slope = move |p: Vec2| (p - shoulder).dot(inward);
    cells(
        b,
        low,
        Vec2::new(tip.x, high.y),
        Vec2::new(0.182, 0.182),
        &[&slope],
    );
}

/// The module on the slope that catches the light from the right and above.
fn top_module(b: &mut MeshBuilder) {
    let along = (LOW - HIGH).normalize();
    let length = LOW.distance(HIGH);
    let normal = Vec2::new(-along.y, along.x);
    let middle = (LOW + HIGH) * 0.5;
    // The front module leans back, so the slab narrows towards its high end;
    // `u` runs down the slope and `v` away from the viewer.
    let front_z = |u: f32| {
        let y = middle.y + along.y * u;
        FRONT - LEAN * (y - DECK) + 0.02
    };
    let basis = Mat4::from_cols(
        along.extend(0.0).extend(0.0),
        Vec3::NEG_Z.extend(0.0),
        normal.extend(0.0).extend(0.0),
        middle.extend(0.0).extend(1.0),
    );
    let half = length * 0.5;
    let outline = |inset: f32| {
        let (a, c) = (-half + inset, half - inset);
        [
            Vec2::new(a, -front_z(a) + inset),
            Vec2::new(c, -front_z(c) + inset),
            Vec2::new(c, -BACK - inset),
            Vec2::new(a, -BACK - inset),
        ]
    };
    let curve =
        |inset: f32, radius: f32| Curve::polygon(&outline(inset).map(|p| (p.x, p.y, radius)));
    b.place(basis * at(0.0, 0.0, -0.022), |b| {
        b.material(Material {
            roughness: 0.6,
            ..materials::steel()
        });
        let frame = Shape::new(curve(0.0, 0.012)).hole(curve(0.036, 0.0));
        b.extrude(&frame, Extrude::new(0.05, 0.008));
        b.material(materials::plastic(0x9DB2C6));
        b.extrude(&curve(0.012, 0.012).into(), Extrude::new(0.034, 0.004));
        let [a, c, d, _] = outline(0.046);
        let edge = move |p: Vec2| (c - a).perp_dot(p - a);
        b.place(at(0.0, 0.0, 0.0185), |b| {
            cells(
                b,
                Vec2::new(a.x, a.y.min(c.y)),
                d,
                Vec2::new(0.182, 0.18),
                &[&edge],
            );
        });
    });
    // Flat shoulder at the high end.
    b.material(Material {
        roughness: 0.6,
        ..materials::steel()
    });
    let (left, right) = (-0.69, HIGH.x + 0.012);
    let depth = front_z(-half) - BACK;
    b.place(
        at(
            (left + right) * 0.5,
            HIGH.y - 0.02,
            BACK + depth * 0.5 - 0.004,
        ),
        |b| b.rounded_box(Vec3::new(right - left, 0.04, depth), 0.008, 1),
    );
    // Rear and side walls.
    b.material(materials::enamel(0x3A4148));
    b.place(at(-0.672, (DECK + HIGH.y) * 0.5, -0.12), |b| {
        b.rounded_box(Vec3::new(0.03, HIGH.y - DECK - 0.02, 0.40), 0.006, 1)
    });
}
