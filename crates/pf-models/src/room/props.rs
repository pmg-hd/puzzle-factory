//! Things that hang on the back wall. Their origin is in the middle of the
//! mounting face; colours are muted on purpose.

use super::Prop;
use super::decor::{Item, Placed};
use crate::kit::{Curve, Extrude, MeshBuilder, Path, Rng, Shape, along_y, at, rot_x, rot_y, rot_z};
use crate::materials;
use crate::model::Library;
use glam::{Vec2, Vec3};
use pf_core::level::Theme;
use pf_scene::Material;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

type Build = fn(&mut MeshBuilder);
type Entry = (Build, [f32; 2], &'static [Placed]);

/// Shared by all windows.
const WINDOW: [f32; 2] = [2.3, 1.75];
/// Height of the board of the shelves.
const SHELF_TOP: f32 = -0.25;
/// Where lanterns hang beside a window.
const HOOK: Vec3 = Vec3::new(1.47, 0.86, 0.24);

const fn item(item: Item, x: f32, y: f32, z: f32, turn: f32, lit: bool) -> Placed {
    Placed {
        item,
        at: Vec3::new(x, y, z),
        turn,
        lit,
    }
}

/// A lantern on the hook, its handle just below the arm.
const fn hanging(lit: bool) -> Placed {
    item(Item::Lantern, HOOK.x, HOOK.y - 0.755, HOOK.z, 0.35, lit)
}

const TOOLS: Entry = (tool_board, [1.9, 1.15], &[]);
const FRAMES: Entry = (blueprints, [1.6, 1.0], &[]);
const SIGNS: Entry = (signs, [1.9, 0.9], &[]);
const DAY: Entry = (day_window, WINDOW, &[]);
const DAY_AND_LANTERN: Entry = (day_window_with_hook, WINDOW, &[hanging(false)]);
const LOFT: Entry = (loft_window, WINDOW, &[]);
const GUITAR: Entry = (
    guitar_hook,
    [0.55, 1.30],
    &[item(Item::Guitar, 0.0, -0.64, 0.07, 0.0, false)],
);
const CLOCK: Entry = (
    clock_nail,
    [0.60, 0.76],
    &[item(Item::Clock, 0.0, -0.36, 0.05, 0.0, false)],
);
const RECORDS: Entry = (
    record_shelf,
    [1.9, 1.06],
    &[item(Item::Phonograph, 0.34, SHELF_TOP, 0.21, -0.12, false)],
);
const STEEL: Entry = (steel_window, WINDOW, &[]);
const MOON: Entry = (moon_window, WINDOW, &[]);
const MOON_AND_LANTERN: Entry = (moon_window_with_hook, WINDOW, &[hanging(true)]);
const TOOL_SHELF: Entry = (
    tool_shelf,
    [1.9, 0.75],
    &[item(Item::Toolbox, 0.10, SHELF_TOP, 0.15, 0.12, false)],
);
const BOOK_SHELF: Entry = (
    book_shelf,
    [1.9, 0.75],
    &[item(Item::Radio, -0.30, SHELF_TOP, 0.15, 0.15, false)],
);
const NIGHT_SHELF: Entry = (
    night_shelf,
    [1.9, 0.75],
    &[
        item(Item::Lantern, 0.48, SHELF_TOP, 0.16, -0.3, true),
        item(Item::Radio, -0.22, SHELF_TOP, 0.15, 0.12, false),
    ],
);
const CABINET: Entry = (
    cabinet,
    [1.0, 1.75],
    &[item(Item::Toolbox, 0.0, CABINET_TOP, 0.14, -0.10, false)],
);

const EXTINGUISHER: Entry = (
    extinguisher_bracket,
    [0.62, 1.30],
    &[item(Item::Extinguisher, 0.0, -0.62, 0.10, 0.10, false)],
);
const GLOBE_SHELF: Entry = (
    globe_shelf,
    [1.9, 0.80],
    &[item(Item::Globe, 0.05, SHELF_TOP, 0.15, 0.1, false)],
);

/// What hangs in the bays of a theme. Hardly anything here is round, because
/// gears, wheels and pulleys are.
fn windows(theme: Theme) -> &'static [Entry] {
    match theme {
        Theme::Workshop => &[DAY_AND_LANTERN, DAY],
        Theme::Loft => &[LOFT],
        Theme::Factory => &[STEEL],
        Theme::Night => &[MOON_AND_LANTERN, MOON],
    }
}

fn things(theme: Theme) -> &'static [Entry] {
    match theme {
        Theme::Workshop => &[TOOL_SHELF, TOOLS, FRAMES],
        Theme::Loft => &[RECORDS, GUITAR, BOOK_SHELF, CLOCK, FRAMES],
        Theme::Factory => &[CABINET, SIGNS, EXTINGUISHER],
        Theme::Night => &[NIGHT_SHELF, GLOBE_SHELF, TOOLS, FRAMES],
    }
}

/// Brightness of the solid things; windows are designed as they are.
const TONE: f32 = 0.8;

/// Windows and other things for the walls of a theme.
pub fn build(library: &mut Library, theme: Theme) -> [Vec<Prop>; 2] {
    [(windows(theme), 1.0), (things(theme), TONE)].map(|(entries, tone)| {
        entries
            .iter()
            .map(|&(build, size, items)| Prop {
                mesh: library.mesh(build),
                size: Vec2::from(size),
                tone,
                items,
            })
            .collect()
    })
}

/// A material of the parts, toned down for the background.
fn dull(material: Material, share: f32) -> Material {
    Material {
        tint: material.tint.map(|c| c * share),
        clearcoat: 0.0,
        ..material
    }
}

fn slab(b: &mut MeshBuilder, outline: Curve, depth: f32, z: f32) {
    b.place(at(0.0, 0.0, z + depth * 0.5), |b| {
        b.extrude(
            &outline.into(),
            Extrude::new(depth, 0.005).steps(1).front_only(),
        );
    });
}

/// Frame of four mitred-looking bars around an opening.
fn frame(b: &mut MeshBuilder, size: Vec2, width: f32, depth: f32) {
    let outer = Curve::rect(size.x, size.y, 0.01);
    let inner = Curve::rect(size.x - 2.0 * width, size.y - 2.0 * width, 0.01);
    b.place(at(0.0, 0.0, depth * 0.5), |b| {
        let shape = Shape::new(outer).hole(inner);
        b.extrude(&shape, Extrude::new(depth, 0.008).steps(2).front_only());
    });
}

/// Pegboard with a hammer, a spanner, a saw and screwdrivers.
fn tool_board(b: &mut MeshBuilder) {
    let size = Vec2::new(1.9, 1.15);
    b.material(dull(materials::dark_wood(), 0.8));
    frame(b, size, 0.05, 0.06);
    b.material(dull(materials::matte(0x8A7A62), 0.5));
    slab(
        b,
        Curve::rect(size.x - 0.08, size.y - 0.08, 0.0),
        0.02,
        0.012,
    );
    b.material(materials::matte(0x0C0B0A));
    for row in 0..8 {
        for column in 0..14 {
            let x = (column as f32 - 6.5) * 0.125;
            let y = (row as f32 - 3.5) * 0.125;
            b.place(at(x, y, 0.0325), |b| {
                b.plate(&Curve::circle(0.010, 6).into())
            });
        }
    }
    let steel = dull(materials::steel(), 0.45);
    let handle = dull(materials::wood(), 0.40);
    let z = 0.045;
    // Hammer.
    b.place(at(-0.62, 0.02, 0.0) * rot_z(0.05), |b| {
        b.material(handle);
        let shaft = [
            (-0.024, -0.36, 0.02),
            (0.024, -0.36, 0.02),
            (0.016, 0.24, 0.0),
            (-0.016, 0.24, 0.0),
        ];
        slab(b, Curve::polygon(&shaft), 0.035, z);
        b.material(steel);
        let head = [
            (-0.13, 0.225, 0.03),
            (-0.03, 0.205, 0.02),
            (0.06, 0.205, 0.0),
            (0.075, 0.195, 0.008),
            (0.115, 0.195, 0.008),
            (0.115, 0.285, 0.008),
            (0.075, 0.285, 0.008),
            (0.06, 0.275, 0.0),
            (-0.03, 0.275, 0.03),
            (-0.14, 0.24, 0.0),
        ];
        slab(b, Curve::polygon(&head), 0.055, z - 0.008);
    });
    // Open-ended spanners in three sizes.
    b.material(steel);
    for (i, scale) in [1.0f32, 0.82, 0.68].into_iter().enumerate() {
        let x = -0.34 + 0.13 * i as f32;
        b.place(
            at(x, 0.30 - 0.30 * scale, 0.0) * glam::Mat4::from_scale(Vec3::new(scale, scale, 1.0)),
            |b| {
                slab(b, spanner(), 0.022, z);
            },
        );
    }
    // Saw.
    b.place(at(0.47, 0.17, 0.0) * rot_z(-0.10), |b| {
        b.material(steel);
        let mut blade = vec![
            (-0.40, 0.03, 0.0),
            (0.22, -0.10, 0.0),
            (0.22, 0.12, 0.0),
            (-0.40, 0.09, 0.01),
        ];
        let teeth = 26;
        for i in (1..teeth).rev() {
            let t = i as f32 / teeth as f32;
            let y = if i % 2 == 0 { 0.0 } else { 0.012 };
            blade.insert(1, (-0.40 + 0.62 * t, 0.03 - 0.13 * t + y, 0.0));
        }
        slab(b, Curve::polygon(&blade), 0.008, z);
        b.material(handle);
        let grip = Curve::polygon(&[
            (0.18, -0.12, 0.03),
            (0.33, -0.14, 0.05),
            (0.38, 0.10, 0.05),
            (0.17, 0.14, 0.03),
        ]);
        let hole = Curve::polygon(&[
            (0.235, -0.07, 0.025),
            (0.30, -0.08, 0.025),
            (0.32, 0.05, 0.025),
            (0.24, 0.07, 0.025),
        ]);
        b.place(at(0.0, 0.0, z + 0.008), |b| {
            b.extrude(
                &Shape::new(grip).hole(hole),
                Extrude::new(0.036, 0.008).steps(2).front_only(),
            );
        });
    });
    // Screwdrivers and chisels in a rack.
    b.material(dull(materials::dark_wood(), 0.9));
    b.place(at(0.50, -0.20, 0.065), |b| {
        b.rounded_box(Vec3::new(0.66, 0.035, 0.09), 0.008, 1)
    });
    for i in 0..6 {
        let x = 0.24 + 0.104 * i as f32;
        let long = 0.12 + 0.035 * ((i * 5) % 4) as f32;
        b.place(at(x, -0.20, 0.07) * along_y(), |b| {
            b.material(steel);
            b.place(at(0.0, 0.0, -long * 0.5), |b| {
                b.cylinder(0.009, long, 0.002, 8)
            });
            let colors = [0x6E2A20, 0x5C4A20, 0x27424F];
            b.material(dull(materials::plastic(colors[i % 3]), 0.7));
            let grip = Curve::open(&[
                (0.014, 0.015, 0.0),
                (0.022, 0.030, 0.008),
                (0.019, 0.075, 0.02),
                (0.022, 0.120, 0.012),
                (0.0, 0.128, 0.0),
            ]);
            b.lathe(&grip, 12);
        });
    }
}

fn spanner() -> Curve {
    // Two jaws at the top, a ring-like round end below.
    Curve::polygon(&[
        (0.0, -0.34, 0.045),
        (0.055, -0.30, 0.03),
        (0.018, -0.20, 0.04),
        (0.018, 0.12, 0.04),
        (0.062, 0.19, 0.03),
        (0.048, 0.29, 0.006),
        (0.024, 0.29, 0.004),
        (0.024, 0.215, 0.012),
        (-0.024, 0.215, 0.012),
        (-0.024, 0.29, 0.004),
        (-0.048, 0.29, 0.006),
        (-0.062, 0.19, 0.03),
        (-0.018, 0.12, 0.04),
        (-0.018, -0.20, 0.04),
        (-0.055, -0.30, 0.03),
    ])
}

/// Board on iron brackets, empty.
fn shelf_board(b: &mut MeshBuilder) {
    let top = SHELF_TOP;
    b.material(dull(materials::dark_wood(), 0.9));
    b.place(at(0.0, top - 0.0225, 0.15), |b| {
        b.rounded_box(Vec3::new(1.9, 0.045, 0.30), 0.008, 2)
    });
    b.material(dull(materials::cast_iron(), 0.6));
    for x in [-0.72f32, 0.72] {
        b.place(at(x, top - 0.12, 0.008), |b| {
            b.rounded_box(Vec3::new(0.03, 0.17, 0.016), 0.004, 1)
        });
        let strut = Path::bent(
            &[
                (Vec3::new(x, top - 0.19, 0.012), 0.0),
                (Vec3::new(x, top - 0.13, 0.12), 0.08),
                (Vec3::new(x, top - 0.05, 0.24), 0.0),
            ],
            false,
            5,
        );
        b.tube(&strut, 0.010, 8);
    }
}

/// Paint tin on a shelf.
fn tin(b: &mut MeshBuilder, x: f32, radius: f32, height: f32, color: u32) {
    b.place(at(x, SHELF_TOP + height * 0.5, 0.15) * along_y(), |b| {
        b.material(dull(materials::plastic(color), 0.45));
        b.cylinder(radius, height * 0.86, 0.004, 24);
        b.material(dull(materials::steel(), 0.45));
        for side in [-1.0f32, 1.0] {
            b.place(at(0.0, 0.0, side * height * 0.46), |b| {
                b.ring(radius + 0.005, radius - 0.02, height * 0.08, 0.005, 24);
            });
        }
        b.place(at(0.0, 0.0, height * 0.44), |b| {
            b.cylinder(radius - 0.01, 0.01, 0.003, 20)
        });
    });
}

/// Cardboard box with a lid and a label.
fn carton(b: &mut MeshBuilder, x: f32, w: f32, h: f32, turn: f32) {
    b.place(at(x, SHELF_TOP + h * 0.5, 0.145) * rot_y(turn), |b| {
        b.material(dull(materials::matte(0x8B6B45), 0.42));
        b.rounded_box(Vec3::new(w, h, 0.22), 0.008, 2);
        b.place(at(0.0, h * 0.5 - 0.03, 0.0), |b| {
            b.rounded_box(Vec3::new(w + 0.015, 0.06, 0.235), 0.006, 1);
        });
        b.material(dull(materials::matte(0xD8CFB8), 0.4));
        b.place(at(0.0, -0.03, 0.1115), |b| {
            b.plate(&Curve::rect(w * 0.45, h * 0.28, 0.004).into());
        });
    });
}

/// Books that stand in a row from `x` on.
fn books(b: &mut MeshBuilder, x: f32, colors: &[u32]) {
    for (i, &color) in colors.iter().enumerate() {
        let height = 0.25 + 0.02 * ((i * 2) % 3) as f32;
        b.material(dull(materials::matte(color), 0.6));
        b.place(
            at(x + 0.055 * i as f32, SHELF_TOP + height * 0.5, 0.14),
            |b| {
                b.rounded_box(Vec3::new(0.048, height, 0.19), 0.008, 2);
            },
        );
    }
}

/// Coil of rope that lies on a shelf.
fn coil(b: &mut MeshBuilder, x: f32) {
    b.material(dull(materials::rope(0xA58D66), 0.45));
    for i in 0..3 {
        b.place(
            at(x, SHELF_TOP + 0.022 + 0.036 * i as f32, 0.15) * rot_x(FRAC_PI_2),
            |b| {
                b.torus(0.078 - 0.006 * (i % 2) as f32, 0.02, 22, 8);
            },
        );
    }
}

/// Shelf with room for the toolbox in the middle.
fn tool_shelf(b: &mut MeshBuilder) {
    shelf_board(b);
    tin(b, -0.80, 0.085, 0.24, 0x5C2F24);
    tin(b, -0.60, 0.085, 0.21, 0x2F4A50);
    tin(b, -0.42, 0.065, 0.17, 0x6B5A2C);
    carton(b, 0.66, 0.26, 0.24, -0.08);
    coil(b, 0.86);
}

/// Shelf with room for the radio left of the middle.
fn book_shelf(b: &mut MeshBuilder) {
    shelf_board(b);
    books(b, -0.86, &[0x3A4632, 0x4C2C2A, 0x2E3648]);
    books(b, 0.14, &[0x4C3A22, 0x2E3648, 0x4C2C2A, 0x3A4632, 0x44402F]);
    carton(b, 0.68, 0.36, 0.22, 0.06);
}

/// Shelf with room for the radio and, on the right, the lantern.
fn night_shelf(b: &mut MeshBuilder) {
    shelf_board(b);
    tin(b, -0.80, 0.085, 0.24, 0x5C2F24);
    tin(b, -0.62, 0.065, 0.17, 0x2F4A50);
    coil(b, 0.18);
    books(b, 0.75, &[0x3A4632, 0x4C2C2A, 0x2E3648]);
}

/// Shelf with room for the phonograph on the right and a row of records.
fn record_shelf(b: &mut MeshBuilder) {
    shelf_board(b);
    books(
        b,
        -0.86,
        &[0x4C3A22, 0x2E3648, 0x4C2C2A, 0x3A4632, 0x44402F],
    );
    carton(b, -0.36, 0.34, 0.30, 0.05);
}

/// Shelf with room for the globe in the middle.
fn globe_shelf(b: &mut MeshBuilder) {
    shelf_board(b);
    books(b, -0.86, &[0x2E3648, 0x4C2C2A, 0x3A4632, 0x4C3A22]);
    carton(b, -0.40, 0.32, 0.20, -0.06);
    books(b, 0.42, &[0x4C2C2A, 0x44402F, 0x2E3648]);
    tin(b, 0.78, 0.085, 0.21, 0x2F4A50);
}

/// Two padded prongs that hold the head of the guitar.
fn guitar_hook(b: &mut MeshBuilder) {
    b.material(dull(materials::dark_wood(), 0.7));
    b.place(at(0.0, 0.42, 0.012), |b| {
        b.rounded_box(Vec3::new(0.11, 0.17, 0.024), 0.008, 2)
    });
    b.material(dull(materials::cast_iron(), 0.6));
    for x in [-0.035f32, 0.035] {
        let prong = [
            (Vec3::new(x * 0.4, 0.40, 0.02), 0.0),
            (Vec3::new(x, 0.385, 0.06), 0.02),
            (Vec3::new(x, 0.385, 0.13), 0.015),
            (Vec3::new(x, 0.41, 0.14), 0.0),
        ];
        b.tube(&Path::bent(&prong, false, 4), 0.008, 8);
    }
}

fn clock_nail(b: &mut MeshBuilder) {
    b.material(dull(materials::cast_iron(), 0.6));
    b.place(at(0.0, 0.305, 0.05), |b| b.cylinder(0.012, 0.10, 0.003, 10));
}

/// Backing board with a strap for the extinguisher and a sign above it.
fn extinguisher_bracket(b: &mut MeshBuilder) {
    let paint = |hex: u32, share: f32| dull(materials::enamel(hex), share);
    b.material(paint(0x5E6B66, 0.45));
    slab(b, Curve::rect(0.26, 0.62, 0.02), 0.016, 0.0);
    b.material(dull(materials::steel(), 0.4));
    b.place(at(0.03, -0.22, 0.10), |b| {
        b.rounded_box(Vec3::new(0.20, 0.030, 0.19), 0.006, 1)
    });
    // A flame instead of text.
    b.material(paint(0xB23A2A, 0.36));
    b.place(at(0.0, 0.46, 0.0), |b| {
        slab(b, Curve::rect(0.36, 0.36, 0.03), 0.014, 0.010);
        b.material(paint(0xE9E4D6, 0.36));
        let flame = Curve::smooth(
            &[
                (0.0, -0.12),
                (0.075, -0.075),
                (0.070, 0.010),
                (0.030, 0.045),
                (0.020, 0.130),
                (-0.040, 0.060),
                (-0.080, -0.010),
                (-0.070, -0.080),
            ],
            true,
            4,
        );
        b.place(at(0.0, 0.0, 0.0255), |b| b.plate(&flame.into()));
    });
}

/// Wrought iron arm to hang something on. Its tip is at [`HOOK`].
fn hook(b: &mut MeshBuilder) {
    b.material(dull(materials::cast_iron(), 0.5));
    let foot = HOOK.with_z(0.0);
    b.place(at(foot.x, foot.y - 0.02, 0.006), |b| {
        b.rounded_box(Vec3::new(0.045, 0.24, 0.012), 0.004, 1)
    });
    let arm = [
        (foot + Vec3::new(0.0, 0.06, 0.01), 0.0),
        (HOOK + Vec3::new(0.0, 0.06, -0.02), 0.03),
        (HOOK + Vec3::new(0.0, -0.012, 0.0), 0.012),
        (HOOK + Vec3::new(0.0, -0.012, 0.03), 0.01),
        (HOOK + Vec3::new(0.0, 0.03, 0.04), 0.0),
    ];
    b.tube(&Path::bent(&arm, false, 5), 0.010, 8);
    let brace = [
        (foot + Vec3::new(0.0, -0.11, 0.01), 0.0),
        (foot + Vec3::new(0.0, -0.05, 0.10), 0.06),
        (HOOK + Vec3::new(0.0, 0.055, -0.08), 0.0),
    ];
    b.tube(&Path::bent(&brace, false, 5), 0.007, 8);
}

fn day_window_with_hook(b: &mut MeshBuilder) {
    day_window(b);
    hook(b);
}

fn moon_window_with_hook(b: &mut MeshBuilder) {
    moon_window(b);
    hook(b);
}

/// Enamelled signs with a lightning bolt and an arrow instead of text.
fn signs(b: &mut MeshBuilder) {
    let paint = |hex: u32, share: f32| dull(materials::enamel(hex), share);
    let bolt = Curve::polygon(&[
        (0.05, 0.20, 0.0),
        (-0.10, -0.03, 0.0),
        (-0.01, -0.03, 0.0),
        (-0.06, -0.20, 0.0),
        (0.10, 0.05, 0.0),
        (0.01, 0.05, 0.0),
    ]);
    let arrow = Curve::polygon(&[
        (0.24, 0.0, 0.0),
        (0.06, 0.16, 0.0),
        (0.06, 0.065, 0.0),
        (-0.22, 0.065, 0.0),
        (-0.22, -0.065, 0.0),
        (0.06, -0.065, 0.0),
        (0.06, -0.16, 0.0),
    ]);
    // Triangle with a dark border.
    b.place(at(-0.52, 0.0, 0.0), |b| {
        let triangle = |size: f32, radius: f32| {
            let (s, c) = (FRAC_PI_2 + TAU / 3.0).sin_cos();
            Curve::polygon(&[
                (0.0, size, radius),
                (c * size, s * size, radius),
                (-c * size, s * size, radius),
            ])
        };
        b.place(at(0.0, -0.10, 0.0), |b| {
            b.material(paint(0x1B1A18, 1.0));
            slab(b, triangle(0.55, 0.06), 0.018, 0.012);
            b.material(paint(0xE2A91C, 0.30));
            b.place(at(0.0, 0.0, 0.0315), |b| {
                b.plate(&triangle(0.46, 0.04).into())
            });
            b.material(paint(0x1B1A18, 1.0));
            b.place(at(0.0, 0.0, 0.033) * rot_z(-0.1), |b| b.plate(&bolt.into()));
        });
    });
    // Way out: arrow on a green board.
    b.place(at(0.48, 0.0, 0.0), |b| {
        b.material(paint(0x2F7A55, 0.42));
        slab(b, Curve::rect(0.86, 0.56, 0.04), 0.018, 0.012);
        b.material(paint(0xE9E4D6, 0.40));
        b.place(at(0.0, 0.0, 0.0315), |b| {
            let border =
                Shape::new(Curve::rect(0.80, 0.50, 0.03)).hole(Curve::rect(0.775, 0.475, 0.02));
            b.plate(&border);
            b.plate(&arrow.into());
        });
    });
    b.material(dull(materials::steel(), 0.4));
    for (x, y) in [(0.09, 0.24), (0.87, 0.24), (0.09, -0.24), (0.87, -0.24)] {
        b.place(at(x, y, 0.030), |b| b.rivet(0.012));
    }
}

/// Framed machine drawings: thin lines only.
fn blueprints(b: &mut MeshBuilder) {
    for (x, y, w, h, kind) in [
        (-0.38f32, 0.0f32, 0.80f32, 1.0f32, 0),
        (0.45, 0.14, 0.66, 0.70, 1),
    ] {
        b.place(at(x, y, 0.0), |b| {
            b.material(dull(materials::dark_wood(), 0.5));
            frame(b, Vec2::new(w, h), 0.035, 0.035);
            b.material(dull(materials::matte(0x35506B), 0.55));
            b.place(at(0.0, 0.0, 0.018), |b| {
                b.plate(&Curve::rect(w - 0.06, h - 0.06, 0.0).into());
            });
            b.material(dull(materials::matte(0xB9C8D4), 0.45));
            let line = |b: &mut MeshBuilder, x0: f32, y0: f32, x1: f32, y1: f32| {
                let d = Vec2::new(x1 - x0, y1 - y0);
                b.place(
                    at((x0 + x1) * 0.5, (y0 + y1) * 0.5, 0.0195) * rot_z(d.to_angle()),
                    |b| {
                        b.plate(&Curve::rect(d.length(), 0.006, 0.0).into());
                    },
                );
            };
            let circle = |b: &mut MeshBuilder, x: f32, y: f32, r: f32| {
                let ring = Shape::new(Curve::circle(r, 36)).hole(Curve::circle(r - 0.006, 36));
                b.place(at(x, y, 0.0195), |b| b.plate(&ring));
            };
            if kind == 0 {
                for r in [0.24, 0.20, 0.07, 0.03] {
                    circle(b, 0.0, 0.12, r);
                }
                for i in 0..6 {
                    let d = Vec2::from_angle(TAU * i as f32 / 6.0);
                    line(
                        b,
                        d.x * 0.07,
                        0.12 + d.y * 0.07,
                        d.x * 0.20,
                        0.12 + d.y * 0.20,
                    );
                }
                line(b, -0.28, -0.22, 0.28, -0.22);
                line(b, -0.28, -0.30, 0.28, -0.30);
                line(b, -0.28, -0.30, -0.28, -0.22);
                line(b, 0.28, -0.30, 0.28, -0.22);
                line(b, -0.28, -0.38, 0.05, -0.38);
            } else {
                circle(b, -0.12, 0.05, 0.10);
                circle(b, 0.15, 0.10, 0.05);
                line(b, -0.13, 0.15, 0.145, 0.15);
                line(b, -0.10, -0.048, 0.16, 0.052);
                line(b, -0.22, -0.18, 0.22, -0.18);
                line(b, -0.22, -0.23, 0.05, -0.23);
            }
        });
    }
}

/// Upper side of the switch cabinet.
const CABINET_TOP: f32 = 0.35;

/// Grey switch cabinet with vents and handles. Something may stand on it.
fn cabinet(b: &mut MeshBuilder) {
    b.place(at(0.0, CABINET_TOP - 0.55, 0.0), switch_cabinet);
}

fn switch_cabinet(b: &mut MeshBuilder) {
    let paint = dull(materials::enamel(0x5E6B66), 0.55);
    b.material(paint);
    b.place(at(0.0, -0.05, 0.12), |b| {
        b.rounded_box(Vec3::new(0.95, 1.2, 0.24), 0.02, 3)
    });
    for x in [-0.232f32, 0.232] {
        b.place(at(x, -0.05, 0.245), |b| {
            b.rounded_box(Vec3::new(0.445, 1.12, 0.03), 0.010, 2)
        });
        // Louvres.
        b.light(0.55);
        for i in 0..6 {
            let y = -0.42 + 0.04 * i as f32;
            b.place(at(x, y, 0.262) * rot_x(0.5), |b| {
                b.rounded_box(Vec3::new(0.28, 0.022, 0.012), 0.004, 1);
            });
        }
        b.light(1.0);
    }
    b.material(dull(materials::steel(), 0.5));
    for x in [-0.05f32, 0.05] {
        b.place(at(x, 0.05, 0.272), |b| {
            b.rounded_box(Vec3::new(0.022, 0.13, 0.03), 0.008, 2)
        });
    }
    for (x, y) in [
        (-0.44f32, 0.35f32),
        (-0.44, -0.45),
        (0.44, 0.35),
        (0.44, -0.45),
    ] {
        b.place(at(x, y, 0.262) * along_y(), |b| {
            b.cylinder(0.012, 0.09, 0.003, 10)
        });
    }
    // Meters.
    for x in [-0.232f32, 0.232] {
        b.material(materials::matte(0x141414));
        b.place(at(x, 0.32, 0.262), |b| {
            b.ring(0.085, 0.068, 0.03, 0.006, 28)
        });
        b.material(dull(materials::matte(0xE8E0CC), 0.40));
        b.place(at(x, 0.32, 0.2655), |b| {
            b.plate(&Curve::circle(0.07, 28).into())
        });
        b.material(materials::matte(0x141414));
        b.place(
            at(x, 0.29, 0.267) * rot_z(PI * 0.62) * at(0.035, 0.0, 0.0),
            |b| {
                b.plate(&Curve::rect(0.08, 0.006, 0.0).into());
            },
        );
    }
}

/// Frame, glazing bars and colours of a window.
struct Glazing {
    frame: Material,
    frame_width: f32,
    bars: [usize; 2],
    bar_width: f32,
    /// Radiance at the lower and upper edge of the panes.
    sky: [Vec3; 2],
    /// Centre of a brighter spot relative to the middle, and its strength.
    spot: (Vec2, f32),
}

fn day_window(b: &mut MeshBuilder) {
    glazed(
        b,
        &Glazing {
            frame: dull(materials::dark_wood(), 0.75),
            frame_width: 0.09,
            bars: [4, 3],
            bar_width: 0.035,
            sky: [Vec3::new(0.27, 0.23, 0.16), Vec3::new(0.15, 0.18, 0.21)],
            spot: (Vec2::new(-0.5, -0.3), 0.6),
        },
    );
}

fn loft_window(b: &mut MeshBuilder) {
    glazed(
        b,
        &Glazing {
            frame: dull(materials::enamel(0x24272B), 1.0),
            frame_width: 0.06,
            bars: [5, 3],
            bar_width: 0.024,
            sky: [Vec3::new(0.42, 0.29, 0.21), Vec3::new(0.16, 0.25, 0.37)],
            spot: (Vec2::new(0.6, -0.5), 0.5),
        },
    );
}

fn steel_window(b: &mut MeshBuilder) {
    glazed(
        b,
        &Glazing {
            frame: dull(materials::enamel(0x3E5458), 0.45),
            frame_width: 0.06,
            bars: [6, 4],
            bar_width: 0.022,
            sky: [Vec3::new(0.14, 0.20, 0.21), Vec3::new(0.20, 0.28, 0.32)],
            spot: (Vec2::new(0.3, 0.5), 0.35),
        },
    );
}

fn moon_window(b: &mut MeshBuilder) {
    glazed(
        b,
        &Glazing {
            frame: dull(materials::dark_wood(), 0.6),
            frame_width: 0.09,
            bars: [4, 3],
            bar_width: 0.035,
            sky: [
                Vec3::new(0.045, 0.075, 0.14),
                Vec3::new(0.022, 0.045, 0.115),
            ],
            spot: (Vec2::new(0.55, 0.35), 2.6),
        },
    );
}

/// Window with frosted panes. They shine when the instance glows.
fn glazed(b: &mut MeshBuilder, look: &Glazing) {
    let size = Vec2::from(WINDOW);
    b.material(look.frame);
    frame(b, size, look.frame_width, 0.08);
    let [columns, rows] = look.bars;
    let inner = size - Vec2::splat(look.frame_width * 1.8);
    for i in 1..columns {
        let x = (i as f32 / columns as f32 - 0.5) * inner.x;
        b.place(at(x, 0.0, 0.03), |b| {
            b.rounded_box(Vec3::new(look.bar_width, inner.y, 0.05), 0.006, 1)
        });
    }
    for i in 1..rows {
        let y = (i as f32 / rows as f32 - 0.5) * inner.y;
        b.place(at(0.0, y, 0.028), |b| {
            b.rounded_box(Vec3::new(inner.x, look.bar_width, 0.044), 0.006, 1)
        });
    }
    // Sill.
    b.place(at(0.0, -size.y * 0.5 - 0.005, 0.07), |b| {
        b.rounded_box(Vec3::new(size.x + 0.14, 0.045, 0.14), 0.010, 2);
    });
    // The vertex tint scales the emission, so it is brightest where that is 1.
    let peak = 0.5;
    b.material(Material {
        tint: [0.03; 3],
        emissive: [peak; 3],
        roughness: 0.4,
        ..Material::default()
    });
    let mut rng = Rng::new((size.x * columns as f32 * 97.0) as u32 + rows as u32);
    let pane = inner / Vec2::new(columns as f32, rows as f32);
    for row in 0..rows {
        for column in 0..columns {
            // Old glass: every pane has its own tone.
            let tone = rng.range(0.80, 1.0);
            let corner = pane * Vec2::new(column as f32, row as f32) - inner * 0.5;
            b.grid(4, 4, |i, j| {
                let p = corner + pane * Vec2::new(j as f32, i as f32) / 3.0;
                (p.extend(0.012), Vec3::Z, p)
            });
            let mark = b.mark() - 16;
            b.repaint(mark, |p, _, paint| {
                let sky = look.sky[0].lerp(look.sky[1], p.y / inner.y + 0.5);
                let d = p.truncate() - look.spot.0;
                let spot = 1.0 + look.spot.1 * (-d.length_squared() * 3.0).exp();
                paint.tint = (sky * (tone * spot / peak)).min(Vec3::ONE);
            });
        }
    }
}
