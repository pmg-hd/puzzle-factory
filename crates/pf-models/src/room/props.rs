//! Things that hang on the back wall. Their origin is in the middle of the
//! mounting face; colours are muted on purpose.

use super::Prop;
use crate::kit::{Curve, Extrude, MeshBuilder, Path, Shape, along_y, at, rot_x, rot_y, rot_z};
use crate::materials;
use crate::model::Library;
use glam::{Vec2, Vec3};
use pf_core::level::Theme;
use pf_scene::Material;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

type Build = fn(&mut MeshBuilder);

const TOOLS: (Build, [f32; 2]) = (tool_board, [1.9, 1.15]);
const SHELF: (Build, [f32; 2]) = (shelf, [1.9, 0.75]);
const CLOCK: (Build, [f32; 2]) = (clock, [0.8, 0.8]);
const FRAMES: (Build, [f32; 2]) = (blueprints, [1.6, 1.0]);
const CABINET: (Build, [f32; 2]) = (cabinet, [1.0, 1.3]);
const WINDOW: (Build, [f32; 2]) = (window, [1.5, 1.9]);

pub fn build(library: &mut Library, theme: Theme) -> Vec<Prop> {
    let list: &[(Build, [f32; 2])] = match theme {
        Theme::Workshop => &[TOOLS, SHELF, CLOCK],
        Theme::Loft => &[FRAMES, CLOCK, SHELF],
        Theme::Factory => &[CABINET, CLOCK, TOOLS],
        Theme::Night => &[WINDOW, SHELF, WINDOW, TOOLS],
    };
    list.iter()
        .map(|&(build, size)| Prop {
            mesh: library.mesh(build),
            size: Vec2::from(size),
        })
        .collect()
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

/// Board on iron brackets with tins, boxes and a jar.
fn shelf(b: &mut MeshBuilder) {
    let top = -0.25;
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
    let can = |b: &mut MeshBuilder, x: f32, radius: f32, height: f32, color: u32| {
        b.place(at(x, top + height * 0.5, 0.15) * along_y(), |b| {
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
    };
    can(b, -0.78, 0.085, 0.24, 0x5C2F24);
    can(b, -0.58, 0.085, 0.21, 0x2F4A50);
    can(b, 0.62, 0.065, 0.17, 0x6B5A2C);
    // Two crates of small parts and a pair of books.
    let cardboard = dull(materials::matte(0x8B6B45), 0.42);
    for (x, w, h, turn) in [
        (-0.24f32, 0.36f32, 0.22f32, 0.06f32),
        (0.16, 0.30, 0.30, -0.10),
    ] {
        b.place(at(x, top + h * 0.5, 0.145) * rot_y(turn), |b| {
            b.material(cardboard);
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
    for (i, color) in [0x3A4632, 0x4C2C2A, 0x2E3648].into_iter().enumerate() {
        let height = 0.25 + 0.02 * i as f32;
        b.material(dull(materials::matte(color), 0.6));
        b.place(at(0.40 + 0.055 * i as f32, top + height * 0.5, 0.14), |b| {
            b.rounded_box(Vec3::new(0.048, height, 0.19), 0.008, 2);
        });
    }
    // Coil of rope at the end.
    b.material(dull(materials::rope(0xA58D66), 0.45));
    for i in 0..3 {
        b.place(
            at(0.81, top + 0.022 + 0.036 * i as f32, 0.15) * rot_x(FRAC_PI_2),
            |b| {
                b.torus(0.078 - 0.006 * (i % 2) as f32, 0.02, 22, 8);
            },
        );
    }
}

/// Round station clock without numerals.
fn clock(b: &mut MeshBuilder) {
    b.material(dull(materials::cast_iron(), 0.7));
    let rim = Curve::open(&[
        (0.40, 0.0, 0.0),
        (0.40, 0.07, 0.02),
        (0.365, 0.095, 0.02),
        (0.345, 0.095, 0.006),
        (0.335, 0.05, 0.0),
    ]);
    b.lathe(&rim, 48);
    b.material(dull(materials::matte(0xE8E0CC), 0.42));
    b.place(at(0.0, 0.0, 0.051), |b| {
        b.plate(&Curve::circle(0.337, 48).into())
    });
    b.material(materials::matte(0x141312));
    b.around(12, |b, i| {
        let (long, wide) = if i % 3 == 0 {
            (0.075, 0.022)
        } else {
            (0.045, 0.012)
        };
        b.place(at(0.305 - long * 0.5, 0.0, 0.0525), |b| {
            b.plate(&Curve::rect(long, wide, 0.0).into());
        });
    });
    for (angle, long, wide, z) in [(2.42f32, 0.18, 0.024, 0.056), (1.05, 0.27, 0.016, 0.062)] {
        b.place(
            at(0.0, 0.0, z) * rot_z(angle) * at(long * 0.5 - 0.03, 0.0, 0.0),
            |b| {
                b.rounded_box(Vec3::new(long + 0.06, wide, 0.005), 0.002, 1);
            },
        );
    }
    b.place(at(0.0, 0.0, 0.055), |b| b.dome(0.022, 0.014, 3, 14));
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

/// Grey switch cabinet with vents, a lever and conduit.
fn cabinet(b: &mut MeshBuilder) {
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
    b.material(dull(materials::steel(), 0.4));
    for x in [-0.3f32, -0.22, 0.28] {
        b.place(at(x, 0.60, 0.10) * along_y(), |b| {
            b.cylinder(0.024, 0.10, 0.004, 14)
        });
    }
}

/// Window with moonlit panes; they shine when the instance glows.
fn window(b: &mut MeshBuilder) {
    let size = Vec2::new(1.5, 1.9);
    b.material(dull(materials::dark_wood(), 0.7));
    frame(b, size, 0.10, 0.09);
    let (columns, rows) = (3, 4);
    let inner = size - Vec2::splat(0.18);
    b.place(at(0.0, 0.0, 0.0), |b| {
        for i in 1..columns {
            let x = (i as f32 / columns as f32 - 0.5) * inner.x;
            b.place(at(x, 0.0, 0.03), |b| {
                b.rounded_box(Vec3::new(0.035, inner.y, 0.06), 0.008, 2)
            });
        }
        for i in 1..rows {
            let y = (i as f32 / rows as f32 - 0.5) * inner.y;
            b.place(at(0.0, y, 0.028), |b| {
                b.rounded_box(Vec3::new(inner.x, 0.035, 0.052), 0.008, 2)
            });
        }
    });
    // Sill.
    b.place(at(0.0, -size.y * 0.5 - 0.005, 0.07), |b| {
        b.rounded_box(Vec3::new(size.x + 0.14, 0.045, 0.14), 0.010, 2);
    });
    b.material(Material {
        tint: [0.02, 0.03, 0.05],
        emissive: [0.055, 0.085, 0.16],
        roughness: 0.35,
        ..Material::default()
    });
    let mark = b.mark();
    b.grid(9, 7, |row, column| {
        let p = Vec2::new(column as f32 / 6.0 - 0.5, row as f32 / 8.0 - 0.5) * inner;
        (p.extend(0.012), Vec3::Z, p)
    });
    // Brighter towards the moon in the upper right corner.
    b.repaint(mark, |p, _, paint| {
        let distance = Vec2::new(p.x - 0.45, p.y - 0.55).length();
        paint.tint = Vec3::splat((1.15 - 0.55 * distance).clamp(0.15, 1.0));
    });
}
