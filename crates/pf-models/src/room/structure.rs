//! Tiles of the wall, the floor, the frame and the pipes on the wall.

use super::{BEAM, BEAM_TILE, TILE};
use crate::kit::{
    Curve, MeshBuilder, Path, Rng, SweepOptions, at, noise, rot_x, rot_y, rot_z, smoothstep,
};
use crate::materials;
use glam::{Mat4, Vec2, Vec3};
use pf_core::level::Theme;
use pf_scene::{Material, TextureId, WALL_Z};
use std::f32::consts::FRAC_PI_2;

/// Front of floor and frame.
const FRONT: f32 = 0.55;

fn tinted(material: Material, tint: [f32; 3], uv_scale: f32) -> Material {
    Material {
        tint,
        uv_scale,
        clearcoat: 0.0,
        ..material
    }
}

/// Dull version of a surface for the background. Varnish would mirror the
/// light sources and draw attention.
fn backdrop(texture: TextureId, tint: [f32; 3], uv_scale: f32) -> Material {
    Material {
        texture,
        tint,
        uv_scale,
        ..Material::default()
    }
}

/// Bar along `x` from `0` to `length` without end caps, so that tiles join
/// invisibly. `y` and `z` give its cross-section.
fn bar(b: &mut MeshBuilder, length: f32, y: [f32; 2], z: [f32; 2], radius: f32) {
    let profile = Curve::rect(z[1] - z[0], y[1] - y[0], radius);
    let path = Path::open([Vec3::ZERO, Vec3::X * length]);
    b.place(at(0.0, (y[0] + y[1]) * 0.5, (z[0] + z[1]) * 0.5), |b| {
        b.sweep(&profile, &path, SweepOptions::default());
    });
}

/// Height of the panelling along the foot of the wall.
pub const DADO: f32 = 1.9;
/// Height of the band below the ceiling that carries lamps and decoration.
pub const CROWN: f32 = 3.2;
/// Part of a wall tile that the widest uprights take on either side, with a
/// little air.
pub const PIER: f32 = 0.36;
/// How far panelling and crown stand in front of the wall behind them.
pub const LINING: f32 = 0.014;
/// Share of the lamp light that reaches the wall between the pools.
const DIM: f32 = 0.72;

/// Edges of the boards in one repeat of the plank texture.
const BOARDS: [f32; 9] = [
    0.0, 0.1245, 0.2434, 0.3643, 0.5029, 0.6074, 0.7446, 0.8750, 1.0,
];

/// Wall surface of a theme, seen in full light.
fn wall_surface(theme: Theme) -> Material {
    match theme {
        Theme::Workshop => backdrop(TextureId::WoodPlanks, [0.62, 0.54, 0.47], 0.25),
        Theme::Loft => backdrop(TextureId::BrickPainted, [0.50, 0.455, 0.40], 0.25),
        Theme::Factory => Material {
            normal_strength: 0.45,
            ..backdrop(TextureId::Concrete, [1.0, 0.93, 0.81], 0.5)
        },
        Theme::Night => backdrop(TextureId::WoodPlanks, [0.52, 0.62, 0.92], 0.25),
    }
}

fn dimmed(material: Material, share: f32) -> Material {
    Material {
        tint: material.tint.map(|c| c * share),
        ..material
    }
}

/// Vertical stain that runs down from a point.
struct Streak {
    x: f32,
    top: f32,
    length: f32,
    width: f32,
    rust: f32,
}

/// Makes every tile of a wall look different: broad tonal changes and a few
/// streaks. Both vanish at the upper and lower edge, where tiles meet.
fn weather(b: &mut MeshBuilder, mark: usize, seed: u32, height: f32, amount: f32, streaks: usize) {
    let mut rng = Rng::new(seed);
    let shift = Vec3::new(
        rng.range(0.0, 50.0),
        rng.range(0.0, 50.0),
        rng.range(0.0, 50.0),
    );
    let streaks: Vec<Streak> = (0..streaks)
        .map(|_| Streak {
            x: rng.range(0.3, TILE - 0.3),
            top: rng.range(0.55, 0.92) * height,
            length: rng.range(0.25, 0.5) * height,
            width: rng.range(0.07, 0.16),
            rust: rng.range(0.0, 1.0),
        })
        .collect();
    b.repaint(mark, |p, _, paint| {
        let inner = smoothstep(0.0, 0.7, p.y.min(height - p.y));
        let q = Vec3::new(p.x, p.y, 0.0) + shift;
        let broad = 0.65 * noise(q * 0.8) + 0.35 * noise(q * 2.3);
        paint.tint *= 1.0 + amount * inner * (broad - 0.35).clamp(-1.0, 0.0) * 1.2;
        for s in &streaks {
            let down = s.top - p.y;
            if down < 0.0 || down > s.length {
                continue;
            }
            let fade = (1.0 - down / s.length) * smoothstep(0.0, 0.12, down) * inner;
            let across = (p.x - s.x) / (s.width * (1.0 + 0.5 * down / s.length));
            let strength = fade * (-across * across).exp() * amount;
            let color = Vec3::new(0.62, 0.50, 0.42).lerp(Vec3::new(0.75, 0.42, 0.24), s.rust);
            paint.tint *= Vec3::ONE.lerp(color, (strength * 1.5).min(0.8));
        }
    });
}

/// Planks from `y = 0` up to `height`, taken from the texture in random order
/// and from random places. The boards of the texture differ in width, so each
/// strip keeps the edges that it has there. Vertical boards run along `y`.
fn boarding(b: &mut MeshBuilder, seed: u32, size: Vec2, scale: f32, z: f32, vertical: bool) {
    const COLUMNS: usize = 16;
    let mut rng = Rng::new(seed);
    // A shuffled full set fills one repeat exactly.
    let mut order: Vec<usize> = (0..BOARDS.len() - 1).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, (rng.unit() * (i + 1) as f32) as usize % (i + 1));
    }
    let (along, across) = if vertical {
        (size.y, size.x)
    } else {
        (size.x, size.y)
    };
    let mut start = 0.0;
    for &board in order.iter().cycle() {
        if start >= across - 1e-3 {
            break;
        }
        let (v0, v1) = (BOARDS[board] / scale, BOARDS[board + 1] / scale);
        let width = (v1 - v0).min(across - start);
        let shift = rng.range(0.0, 1.0 / scale);
        let tone = rng.range(0.80, 1.0);
        b.tint(Vec3::splat(tone));
        let columns = if vertical { 5 } else { COLUMNS };
        let from = start;
        b.grid(2, columns + 1, |row, column| {
            let x = along * column as f32 / columns as f32;
            let y = width * row as f32;
            let uv = Vec2::new(x + shift, v1 - y);
            let p = if vertical {
                Vec3::new(across - from - y, x, z)
            } else {
                Vec3::new(x, from + y, z)
            };
            (p, Vec3::Z, uv)
        });
        start += width;
    }
    b.clean();
}

/// Flat field of wall with enough vertices for stains.
fn field(b: &mut MeshBuilder, corner: Vec2, size: Vec2, z: f32, uv: impl Fn(Vec2) -> Vec2) {
    let cells = |length: f32, step: f32| (length / step).ceil() as usize;
    let (columns, rows) = (cells(size.x, 0.16), cells(size.y, 0.25));
    b.grid(rows + 1, columns + 1, |row, column| {
        let t = Vec2::new(column as f32 / columns as f32, row as f32 / rows as f32);
        let p = corner + size * t;
        (p.extend(z), Vec3::Z, uv(p))
    });
}

/// Brickwork with every variant showing another part of the texture. The
/// shift upwards is a multiple of two courses, so that tiles join.
fn brickwork(b: &mut MeshBuilder, variant: usize, size: Vec2, z: f32) {
    let (u, v) = [(0.0, 0.0), (1.37, 1.2), (2.61, 2.4), (0.72, 3.2)][variant % 4];
    let side = if variant % 2 == 1 { -1.0 } else { 1.0 };
    field(b, Vec2::ZERO, size, z, |p| {
        Vec2::new(side * p.x + u, v - p.y)
    });
}

/// Cast concrete: panels two metres wide, each with its own piece of texture
/// turned in its own way.
fn formwork(b: &mut MeshBuilder, seed: u32, height: f32, z: f32) {
    let mut rng = Rng::new(seed);
    let rows = (height / 2.0).ceil() as usize;
    for row in 0..rows {
        for column in 0..2 {
            let corner = Vec2::new(column as f32, row as f32) * 2.0;
            let size = Vec2::new(2.0, (height - corner.y).min(2.0));
            let turn = Vec2::from_angle((rng.unit() * 4.0).floor() * FRAC_PI_2);
            let side = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
            let shift = Vec2::new(rng.range(0.0, 2.0), rng.range(0.0, 2.0));
            let tone = rng.range(0.88, 1.0);
            b.tint(Vec3::new(tone, tone * rng.range(0.98, 1.0), tone));
            field(b, corner, size, z, |p| {
                turn.rotate(Vec2::new(side * p.x, -p.y)) + shift
            });
        }
    }
    b.clean();
}

/// Joints and tie holes of cast concrete.
fn joints(b: &mut MeshBuilder, height: f32, z: f32, tone: [f32; 3]) {
    b.material(backdrop(TextureId::Concrete, tone, 0.5));
    b.place(at(2.0, height * 0.5, z + 0.001), |b| {
        b.plate(&Curve::rect(0.016, height, 0.0).into())
    });
    let rows = (height / 2.0).ceil() as usize;
    for row in 0..rows {
        let y = row as f32 * 2.0;
        if row > 0 {
            b.place(at(TILE * 0.5, y, z + 0.001), |b| {
                b.plate(&Curve::rect(TILE, 0.016, 0.0).into())
            });
        }
        for (x, up) in [(0.55, 0.5), (1.55, 0.5), (2.45, 0.5), (3.45, 0.5)] {
            if y + up < height - 0.1 {
                b.place(at(x, y + up, z + 0.0015), |b| {
                    b.plate(&Curve::circle(0.026, 10).into())
                });
            }
        }
    }
}

/// Darkens the wall next to uprights of half width `w`.
fn shade_uprights(b: &mut MeshBuilder, mark: usize, w: f32) {
    b.repaint(mark, |p, _, paint| {
        let gap = p.x.min(TILE - p.x);
        paint.light *= 0.66 + 0.34 * smoothstep(w, w + 0.45, gap);
    });
}

/// One square of the back wall. The origin is its lower left corner.
pub fn wall(b: &mut MeshBuilder, theme: Theme, variant: usize) {
    let seed = 71 + 13 * variant as u32 + 101 * theme as u32;
    // Vertex paint cannot brighten, so the crown is drawn with the full tint
    // and dimmed between its lamps, and the wall below matches that.
    b.material(dimmed(wall_surface(theme), DIM));
    let mark = b.mark();
    match theme {
        Theme::Workshop | Theme::Night => {
            boarding(b, seed, Vec2::splat(TILE), 0.25, 0.0, false);
            weather(b, mark, seed, TILE, 0.30, 0);
        }
        Theme::Loft => {
            brickwork(b, variant, Vec2::splat(TILE), 0.0);
            weather(b, mark, seed, TILE, 0.22, 2);
        }
        Theme::Factory => {
            formwork(b, seed, TILE, 0.0);
            weather(b, mark, seed, TILE, 0.26, 3);
        }
    }
    shade_uprights(b, mark, half_upright(theme));
    if theme == Theme::Factory {
        joints(b, TILE, 0.0, [0.42, 0.38, 0.33]);
    }
    upright(b, theme);
}

fn half_upright(theme: Theme) -> f32 {
    match theme {
        Theme::Workshop | Theme::Night => 0.11,
        Theme::Loft => 0.30,
        Theme::Factory => 0.17,
    }
}

/// The member that covers the joint between two columns of tiles.
fn upright(b: &mut MeshBuilder, theme: Theme) {
    let post = |b: &mut MeshBuilder, width: f32, depth: f32| {
        b.place(rot_z(FRAC_PI_2), |b| {
            bar(b, TILE, [-width * 0.5, width * 0.5], [-0.05, depth], 0.012);
        });
    };
    match theme {
        Theme::Workshop => {
            b.material(tinted(materials::dark_wood(), [0.66, 0.58, 0.52], 1.0));
            post(b, 0.22, 0.09);
        }
        Theme::Night => {
            b.material(tinted(materials::dark_wood(), [0.45, 0.50, 0.66], 1.0));
            post(b, 0.22, 0.09);
        }
        Theme::Loft => {
            // Brick pier.
            b.material(dimmed(wall_surface(theme), 0.80));
            let mark = b.mark();
            post(b, 0.60, 0.08);
            b.remap_uv(mark, |p, n| Vec2::new(p.x + p.z * n.x.signum() + 1.9, -p.y));
        }
        Theme::Factory => {
            // Wide-flange column with rows of rivets.
            b.material(tinted(
                materials::enamel(0xFFFFFF),
                [0.085, 0.135, 0.165],
                1.0,
            ));
            post(b, 0.34, 0.03);
            b.place(at(-0.10, 0.0, 0.0), |b| post(b, 0.03, 0.17));
            b.place(at(0.10, 0.0, 0.0), |b| post(b, 0.03, 0.17));
            for i in 0..8 {
                for x in [-0.142, 0.142] {
                    b.place(at(x, (i as f32 + 0.5) * TILE / 8.0, 0.029), |b| {
                        b.rivet(0.016)
                    });
                }
            }
        }
    }
}

/// Panelling or paint along the foot of the wall, one tile long. It hides
/// most of the wall behind it and gives the room a second colour.
pub fn dado(b: &mut MeshBuilder, theme: Theme, variant: usize) {
    let seed = 907 + 17 * variant as u32 + 101 * theme as u32;
    let size = Vec2::new(TILE, DADO);
    let mark = b.mark();
    match theme {
        Theme::Workshop | Theme::Night => {
            // Tongue-and-groove boards; the tint cancels the brown of the
            // texture, which leaves only the grain below the paint.
            let tint = if theme == Theme::Workshop {
                [0.28, 0.52, 0.66]
            } else {
                [0.20, 0.38, 0.90]
            };
            b.material(backdrop(TextureId::WoodPlanks, tint, 0.5));
            boarding(b, seed, size, 0.5, LINING, true);
        }
        Theme::Loft => {
            b.material(backdrop(
                TextureId::BrickPainted,
                [0.085, 0.125, 0.185],
                0.25,
            ));
            brickwork(b, variant + 1, size, LINING);
        }
        Theme::Factory => {
            b.material(Material {
                normal_strength: 0.35,
                roughness: 0.8,
                ..backdrop(TextureId::Concrete, [0.22, 0.60, 0.58], 0.5)
            });
            formwork(b, seed, DADO, LINING);
        }
    }
    weather(b, mark, seed, DADO, 0.25, 2);
    shade_uprights(b, mark, half_upright(theme));
    // Dust and boots darken the foot.
    b.repaint(mark, |p, _, paint| {
        paint.tint *= 0.62 + 0.38 * smoothstep(0.0, 0.55, p.y);
        paint.light *= 0.70 + 0.30 * smoothstep(0.0, 0.35, p.y);
    });
    let rail = |b: &mut MeshBuilder, tone: [f32; 3]| {
        b.material(tinted(materials::dark_wood(), tone, 1.0));
        bar(b, TILE, [DADO - 0.05, DADO + 0.05], [0.0, 0.055], 0.012);
        bar(b, TILE, [0.0, 0.17], [0.0, 0.045], 0.010);
    };
    match theme {
        Theme::Workshop => rail(b, [0.62, 0.54, 0.48]),
        Theme::Night => rail(b, [0.42, 0.46, 0.62]),
        Theme::Loft | Theme::Factory => {
            // A painted line finishes the colour.
            let tint = if theme == Theme::Loft {
                [0.36, 0.33, 0.28]
            } else {
                [0.52, 0.33, 0.07]
            };
            b.material(backdrop(TextureId::Plaster, tint, 1.0));
            for (y, height) in [(DADO, 0.09), (DADO + 0.11, 0.022)] {
                b.place(at(TILE * 0.5, y, LINING + 0.002), |b| {
                    b.plate(&Curve::rect(TILE, height, 0.0).into())
                });
            }
        }
    }
}

/// The band below the ceiling, one tile long. Its upper edge is at `y = 0`.
/// The light of a lamp in the middle is part of the surface.
pub fn crown(b: &mut MeshBuilder, theme: Theme, variant: usize) {
    let seed = 1709 + 19 * variant as u32 + 101 * theme as u32;
    let size = Vec2::new(TILE, CROWN);
    b.place(at(0.0, -CROWN, 0.0), |b| {
        b.material(wall_surface(theme));
        let mark = b.mark();
        match theme {
            Theme::Workshop | Theme::Night => boarding(b, seed, size, 0.25, LINING, false),
            Theme::Loft => brickwork(b, variant + 2, size, LINING),
            Theme::Factory => formwork(b, seed, CROWN, LINING),
        }
        let glow = match theme {
            Theme::Night => Vec3::new(1.0, 0.78, 0.50),
            _ => Vec3::new(1.0, 0.94, 0.84),
        };
        shade_uprights(b, mark, half_upright(theme));
        b.repaint(mark, |p, _, paint| {
            let d = Vec2::new((p.x - TILE * 0.5) / 1.35, (p.y + 0.75) / 1.55);
            let pool = (-d.length_squared()).exp() * smoothstep(-CROWN, -CROWN + 1.1, p.y);
            paint.tint *= Vec3::splat(DIM).lerp(glow, pool);
        });
        if theme == Theme::Factory {
            joints(b, CROWN, LINING, [0.46, 0.41, 0.35]);
        }
        // The member that carries the crown hides where it ends.
        match theme {
            Theme::Workshop => {
                b.material(tinted(materials::dark_wood(), [0.66, 0.58, 0.52], 1.0));
                bar(b, TILE, [-0.10, 0.10], [0.0, 0.075], 0.012);
            }
            Theme::Night => {
                b.material(tinted(materials::dark_wood(), [0.45, 0.50, 0.66], 1.0));
                bar(b, TILE, [-0.10, 0.10], [0.0, 0.075], 0.012);
            }
            Theme::Loft => {
                // Corbelled course of brick.
                b.material(dimmed(wall_surface(theme), 0.85));
                b.uv_offset(0.7, 0.0);
                bar(b, TILE, [-0.10, 0.02], [0.0, 0.05], 0.010);
                bar(b, TILE, [0.02, 0.10], [0.0, 0.085], 0.010);
                b.uv_offset(0.0, 0.0);
            }
            Theme::Factory => {
                b.material(tinted(
                    materials::enamel(0xFFFFFF),
                    [0.085, 0.135, 0.165],
                    1.0,
                ));
                bar(b, TILE, [0.10, 0.14], [0.0, 0.13], 0.006);
                bar(b, TILE, [-0.14, -0.10], [0.0, 0.13], 0.006);
                b.light(0.7);
                bar(b, TILE, [-0.11, 0.11], [0.0, 0.05], 0.0);
                b.light(1.0);
            }
        }
    });
}

/// Small lamp on a bracket, which seems to light the middle of a crown. Its
/// origin is on the wall below the ceiling.
pub fn sconce(b: &mut MeshBuilder, theme: Theme) {
    let shade = match theme {
        Theme::Loft => [0.035, 0.036, 0.04],
        Theme::Factory => [0.04, 0.09, 0.09],
        _ => [0.05, 0.075, 0.055],
    };
    b.material(materials::dark_steel());
    let arm = Path::bent(
        &[
            (Vec3::new(0.0, -0.30, 0.0), 0.0),
            (Vec3::new(0.0, -0.18, 0.30), 0.10),
            (Vec3::new(0.0, -0.38, 0.32), 0.0),
        ],
        false,
        5,
    );
    b.tube(&arm, 0.014, 8);
    b.place(at(0.0, -0.47, 0.32) * rot_x(FRAC_PI_2), |b| {
        // `z` points down here.
        b.material(tinted(materials::enamel(0xFFFFFF), shade, 1.0));
        let profile = Curve::open(&[
            (0.0, -0.10, 0.0),
            (0.045, -0.10, 0.01),
            (0.055, -0.04, 0.02),
            (0.15, 0.05, 0.01),
            (0.155, 0.065, 0.0),
        ]);
        b.lathe(&profile, 22);
        b.material(Material {
            emissive: [5.0, 3.6, 2.0],
            ..materials::matte(0xFFF2DC)
        });
        b.place(at(0.0, 0.0, 0.045), |b| {
            b.plate(&Curve::circle(0.13, 18).into())
        });
    });
}

/// One tile of the floor: its top is at `y = 0`, its left end at `x = 0`.
pub fn floor(b: &mut MeshBuilder, theme: Theme) {
    let shadow = |b: &mut MeshBuilder| {
        // Dark front of whatever the floor rests on.
        b.material(backdrop(TextureId::WoodDark, [0.10, 0.09, 0.085], 1.0));
        bar(b, TILE, [-4.0, -0.20], [WALL_Z - 0.1, FRONT - 0.22], 0.01);
    };
    if theme == Theme::Factory {
        // Concrete slab with a bolted steel edge.
        b.material(backdrop(TextureId::Concrete, [0.60, 0.60, 0.60], 0.5));
        bar(b, TILE, [-0.4, 0.0], [WALL_Z - 0.05, FRONT - 0.16], 0.004);
        b.material(Material {
            texture: TextureId::MetalPlate,
            tint: [0.30, 0.31, 0.32],
            metallic: 0.9,
            uv_scale: 2.0,
            ..Material::default()
        });
        bar(b, TILE, [-0.03, 0.0], [FRONT - 0.155, FRONT], 0.006);
        b.material(tinted(materials::enamel(0xFFFFFF), [0.42, 0.25, 0.03], 1.0));
        bar(
            b,
            TILE,
            [-0.30, -0.034],
            [FRONT - 0.05, FRONT - 0.012],
            0.006,
        );
        b.material(materials::dark_steel());
        for i in 0..4 {
            b.place(at(i as f32 + 0.5, -0.17, FRONT - 0.013), |b| {
                b.hex_bolt(0.034)
            });
        }
        shadow(b);
        return;
    }
    // Workbench of thick boards with an edge board in front.
    let (wood, tone) = match theme {
        Theme::Loft => (materials::wood(), [0.42, 0.38, 0.34]),
        Theme::Night => (materials::dark_wood(), [0.75, 0.75, 0.85]),
        _ => (materials::wood(), [0.40, 0.31, 0.25]),
    };
    let wood = tinted(wood, tone, 0.5);
    let edge = FRONT - 0.09;
    let boards = 5;
    let width = (edge - WALL_Z) / boards as f32;
    b.material(wood);
    for i in 0..boards {
        let z = WALL_Z + width * i as f32;
        b.tint(Vec3::splat([0.94, 0.86, 1.0, 0.90, 0.97][i]));
        b.uv_offset(0.0, 0.37 * i as f32);
        bar(b, TILE, [-0.12, 0.0], [z + 0.002, z + width - 0.002], 0.008);
    }
    b.tint(Vec3::splat(0.82)).uv_offset(0.0, 2.1);
    bar(b, TILE, [-0.30, 0.0], [edge + 0.002, FRONT], 0.018);
    b.clean().uv_offset(0.0, 0.0);
    b.material(materials::dark_steel());
    for i in 0..4 {
        b.place(
            at(i as f32 + 0.5, -0.15, FRONT - 0.001) * rot_z(0.4 + i as f32),
            |b| {
                b.hex_bolt(0.028);
            },
        );
    }
    shadow(b);
}

/// One tile of posts and ceiling, centred on `x = 0`. The face towards the
/// play area is `y = 0`.
pub fn beam(b: &mut MeshBuilder, theme: Theme) {
    let back = WALL_Z - 0.05;
    b.place(at(-BEAM_TILE * 0.5, 0.0, 0.0), |b| {
        if theme == Theme::Factory {
            b.material(tinted(
                materials::enamel(0xFFFFFF),
                [0.12, 0.145, 0.16],
                1.0,
            ));
            let front = FRONT - 0.10;
            bar(b, BEAM_TILE, [-0.045, 0.0], [back, front], 0.010);
            bar(b, BEAM_TILE, [-BEAM, -BEAM + 0.045], [back, front], 0.010);
            b.light(0.75);
            bar(b, BEAM_TILE, [-BEAM + 0.04, -0.04], [0.05, 0.10], 0.0);
            b.light(1.0);
            for i in 0..4 {
                for y in [-0.022, -BEAM + 0.022] {
                    b.place(at((i as f32 + 0.5) * 0.25, y, front - 0.002), |b| {
                        b.rivet(0.013)
                    });
                }
            }
            // Stiffener plate.
            b.place(at(0.5, -BEAM * 0.5, 0.25), |b| {
                b.rounded_box(Vec3::new(0.03, BEAM - 0.07, front - 0.16), 0.006, 1);
            });
            return;
        }
        let tone = match theme {
            Theme::Workshop => [0.85, 0.74, 0.66],
            Theme::Loft => [0.55, 0.52, 0.50],
            _ => [0.62, 0.62, 0.70],
        };
        // Heavy timber in front, lining boards behind it.
        b.material(tinted(materials::dark_wood(), tone, 1.0));
        let front = FRONT - 0.10;
        bar(b, BEAM_TILE, [-BEAM, 0.0], [front - 0.34, front], 0.022);
        b.tint(Vec3::splat(0.82)).uv_offset(0.0, 0.45);
        let split = (front - 0.34 + back) * 0.5;
        bar(
            b,
            BEAM_TILE,
            [-0.10, 0.0],
            [split + 0.002, front - 0.343],
            0.006,
        );
        b.tint(Vec3::splat(0.74)).uv_offset(0.0, 0.8);
        bar(b, BEAM_TILE, [-0.10, 0.0], [back, split - 0.002], 0.006);
        b.clean().uv_offset(0.0, 0.0);
        b.material(materials::dark_steel());
        b.place(at(0.5, -BEAM * 0.5, front - 0.001), |b| b.hex_bolt(0.030));
    });
}

/// One tile of the pipes below the ceiling: along `x` from `0`, at `y = 0`,
/// standing off the wall at `z = 0`.
pub fn run(b: &mut MeshBuilder, theme: Theme) {
    let pipe = |b: &mut MeshBuilder, y: f32, z: f32, radius: f32| {
        b.place(at(0.0, y, z), |b| {
            let path = Path::open([Vec3::ZERO, Vec3::X * TILE]);
            b.sweep(&Curve::circle(radius, 16), &path, SweepOptions::default());
        });
    };
    let clamps = |b: &mut MeshBuilder, y: f32, z: f32, radius: f32| {
        for i in 0..2 {
            let x = (i as f32 + 0.5) * TILE * 0.5;
            b.place(at(x, y, z) * rot_y(FRAC_PI_2), |b| {
                b.ring(radius + 0.008, radius - 0.002, 0.035, 0.003, 18);
            });
            b.place(at(x, y, z * 0.5), |b| {
                b.rounded_box(Vec3::new(0.028, radius * 0.9, z), 0.005, 1);
            });
        }
    };
    match theme {
        Theme::Workshop | Theme::Loft => {
            // Two thin copper or iron pipes.
            let metal = if theme == Theme::Loft {
                Material {
                    tint: [0.16, 0.16, 0.17],
                    ..materials::cast_iron()
                }
            } else {
                Material {
                    tint: [0.34, 0.17, 0.10],
                    ..materials::copper()
                }
            };
            for (y, radius) in [(0.0, 0.032), (-0.11, 0.024)] {
                b.material(metal);
                pipe(b, y, 0.075, radius);
                b.material(materials::dark_steel());
                clamps(b, y, 0.075, radius);
            }
        }
        Theme::Factory => {
            // A lagged main with flanges, and conduit below it.
            b.material(tinted(materials::enamel(0xFFFFFF), [0.10, 0.19, 0.17], 1.0));
            pipe(b, -0.08, 0.17, 0.095);
            for x in [TILE * 0.5 - 0.022, TILE * 0.5 + 0.022] {
                b.place(at(x, -0.08, 0.17) * rot_y(FRAC_PI_2), |b| {
                    b.ring(0.15, 0.09, 0.034, 0.006, 28);
                });
            }
            b.material(materials::dark_steel());
            b.place(
                at(TILE * 0.5 + 0.039, -0.08, 0.17) * rot_y(FRAC_PI_2),
                |b| {
                    b.around(8, |b, _| {
                        b.place(at(0.122, 0.0, 0.0), |b| b.hex_bolt(0.012));
                    });
                },
            );
            pipe(b, -0.30, 0.05, 0.02);
            clamps(b, -0.30, 0.05, 0.02);
        }
        Theme::Night => {
            // Festoon cable with small bulbs, on porcelain knobs.
            b.material(materials::matte(0x17171A));
            let sag = |x: f32| {
                let t = (x / 2.0).fract();
                Vec3::new(x, -0.10 * 4.0 * t * (1.0 - t), 0.06)
            };
            b.tube(
                &Path::open((0..=32).map(|i| sag(i as f32 * TILE / 32.0))),
                0.011,
                6,
            );
            b.material(tinted(
                materials::lacquer(0xFFFFFF),
                [0.35, 0.34, 0.32],
                1.0,
            ));
            for x in [0.0, 2.0] {
                b.place(at(x, 0.0, 0.035), |b| b.cylinder(0.026, 0.07, 0.008, 14));
            }
            for i in 0..12 {
                let x = (i as f32 + 0.5) * TILE / 12.0;
                b.place(Mat4::from_translation(sag(x)) * rot_x(FRAC_PI_2), |b| {
                    b.material(materials::matte(0x17171A));
                    b.place(at(0.0, 0.0, 0.022), |b| b.cylinder(0.014, 0.03, 0.003, 8));
                    b.material(Material {
                        emissive: [9.0, 4.6, 1.5],
                        ..materials::matte(0xFFE0B0)
                    });
                    b.place(at(0.0, 0.0, 0.052), |b| b.sphere(0.021, 2));
                });
            }
        }
    }
}
