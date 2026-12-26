//! Tiles of the wall, the floor, the frame and the pipes on the wall.

use super::{BEAM, BEAM_TILE, TILE};
use crate::kit::{
    Curve, MeshBuilder, Path, SweepOptions, at, noise, rot_x, rot_y, rot_z, smoothstep,
};
use crate::materials;
use glam::{Vec2, Vec3};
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

/// Smooth random tint that repeats with the tile.
fn stains(b: &mut MeshBuilder, mark: usize, amount: f32) {
    b.repaint(mark, |p, _, paint| {
        let wave = |v: f32| Vec2::from_angle(v / TILE * std::f32::consts::TAU);
        let (a, c) = (wave(p.x), wave(p.y));
        let n = noise(Vec3::new(a.x + 3.0 * c.x, a.y + 3.0 * c.y, 1.7 * c.x - a.y) * 1.3);
        paint.tint *= 1.0 - amount * (0.5 + 0.5 * n);
    });
}

/// One square of the back wall. The origin is its lower left corner.
pub fn wall(b: &mut MeshBuilder, theme: Theme) {
    let surface = match theme {
        Theme::Workshop => backdrop(TextureId::WoodPlanks, [0.46, 0.41, 0.37], 0.25),
        Theme::Loft => backdrop(TextureId::BrickPainted, [0.42, 0.45, 0.49], 0.25),
        Theme::Factory => Material {
            normal_strength: 0.45,
            ..backdrop(TextureId::Concrete, [0.52, 0.55, 0.58], 0.5)
        },
        Theme::Night => backdrop(TextureId::WoodPlanks, [0.42, 0.42, 0.50], 0.25),
    };
    b.material(surface);
    const CELLS: usize = 16;
    let mark = b.mark();
    b.grid(CELLS + 1, CELLS + 1, |row, column| {
        let p = Vec2::new(column as f32, row as f32) * (TILE / CELLS as f32);
        (p.extend(0.0), Vec3::Z, Vec2::new(p.x, -p.y))
    });
    stains(b, mark, 0.35);
    // Upright members every tile hide the repetition of the texture.
    let upright = |b: &mut MeshBuilder, width: f32, depth: f32| {
        b.place(rot_z(FRAC_PI_2), |b| {
            bar(b, TILE, [-width * 0.5, width * 0.5], [-0.05, depth], 0.012);
        });
    };
    // Shade on the wall next to an upright of half width `w`.
    let shade = |b: &mut MeshBuilder, w: f32| {
        b.repaint(mark, |p, _, paint| {
            if p.z == 0.0 {
                let gap = p.x.min(TILE - p.x);
                paint.light = 0.7 + 0.3 * smoothstep(w, w + 0.4, gap);
            }
        });
    };
    match theme {
        Theme::Workshop => {
            b.material(tinted(materials::dark_wood(), [0.75, 0.70, 0.66], 1.0));
            upright(b, 0.22, 0.09);
            shade(b, 0.11);
        }
        Theme::Night => {
            b.material(tinted(materials::dark_wood(), [0.6, 0.6, 0.68], 1.0));
            upright(b, 0.22, 0.09);
            shade(b, 0.11);
        }
        // Painted brick needs no structure.
        Theme::Loft => {}
        Theme::Factory => {
            // Wide-flange column with rows of rivets.
            b.material(tinted(
                materials::enamel(0x5B6468),
                [0.13, 0.155, 0.17],
                1.0,
            ));
            upright(b, 0.34, 0.03);
            b.place(at(-0.10, 0.0, 0.0), |b| upright(b, 0.03, 0.17));
            b.place(at(0.10, 0.0, 0.0), |b| upright(b, 0.03, 0.17));
            for i in 0..8 {
                for x in [-0.142, 0.142] {
                    b.place(at(x, (i as f32 + 0.5) * TILE / 8.0, 0.029), |b| {
                        b.rivet(0.016)
                    });
                }
            }
            shade(b, 0.17);
            // Formwork marks of the concrete.
            b.material(backdrop(TextureId::Concrete, [0.12, 0.125, 0.13], 0.5));
            for (x, y) in [(0.9, 0.7), (3.1, 0.7), (0.9, 2.7), (3.1, 2.7)] {
                b.place(at(x, y, 0.002), |b| {
                    b.plate(&Curve::circle(0.03, 14).into())
                });
            }
        }
    }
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
            // Festoon cable on porcelain knobs.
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
                b.place(at(x, 0.0, 0.035) * rot_x(0.0), |b| {
                    b.cylinder(0.026, 0.07, 0.008, 14)
                });
            }
        }
    }
}
