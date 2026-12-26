//! Materials without a suitable free scan, synthesised from tileable noise.
//!
//! Heights are in texels of the authoring size. All of them assume the tile's
//! physical size listed in docs/ASSETS.md.

use super::color::{mix, mix3, smoothstep};
use super::maps::{Field, Maps, WORK_SIZE};
use super::noise::{Rng, Stroke, cellular, draw_stroke, fbm, gradient, random, streaks};
use std::f32::consts::{PI, TAU};

const N: usize = WORK_SIZE;

fn tile(x: usize, y: usize) -> (f32, f32) {
    ((x as f32 + 0.5) / N as f32, (y as f32 + 0.5) / N as f32)
}

fn grey(value: f32) -> [f32; 3] {
    [value; 3]
}

/// Randomly scattered long, thin scratches. 1 at the centre of the deepest.
fn scratches(count: usize, length: [f32; 2], radius: [f32; 2], seed: u32) -> Field {
    let mut rng = Rng::new(seed);
    let mut field = Field::constant(N, 0.0);
    for _ in 0..count {
        let stroke = Stroke {
            start: [rng.range(0.0, N as f32), rng.range(0.0, N as f32)],
            angle: rng.range(0.0, TAU),
            bend: rng.range(-0.5, 0.5),
            length: rng.range(length[0], length[1]),
            radius: rng.range(radius[0], radius[1]),
            value: rng.range(0.15, 1.0),
        };
        draw_stroke(&mut field, &stroke);
    }
    field
}

/// Moulded plastic: practically flat, with handling marks in the gloss.
pub fn smooth() -> Maps {
    let marks = scratches(420, [60.0, 520.0], [1.0, 2.2], 11);
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        1.6 * fbm(u, v, [6, 6], 3, 0.5, 12) - 0.10 * marks.data[y * N + x]
    });
    Maps::from_height(&height, 1.0, 0.0, |x, y| {
        let (u, v) = tile(x, y);
        let cloud = fbm(u, v, [5, 5], 5, 0.55, 13);
        let mark = marks.data[y * N + x];
        (
            grey(0.86 + 0.012 * cloud - 0.012 * mark),
            (0.86 + 0.05 * cloud + 0.10 * mark).min(1.0),
        )
    })
}

/// Steel brushed along u.
pub fn metal_brushed() -> Maps {
    let long = streaks(N, 1500, 4, 21);
    let medium = streaks(N, 420, 2, 22);
    let short = streaks(N, 90, 1, 23);
    let brushing = Field::from_fn(N, |x, y| {
        let i = y * N + x;
        0.45 * long.data[i] + 0.40 * medium.data[i] + 0.30 * short.data[i]
    });
    Maps::from_height(&brushing, 0.075, 0.0, |x, y| {
        let (u, v) = tile(x, y);
        let line = brushing.data[y * N + x];
        let cloud = fbm(u, v, [3, 8], 4, 0.5, 24);
        let value = 0.80 + 0.022 * line + 0.02 * cloud;
        (
            [value, value * 0.995, value * 0.985],
            (0.36 + 0.035 * line + 0.05 * cloud).clamp(0.2, 0.6),
        )
    })
}

/// Steel plate with raised lozenges in alternating directions.
pub fn metal_plate() -> Maps {
    const CELLS: u32 = 12;
    // 0 on the plate and 1 on top of a lozenge.
    let lozenge = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        let (cu, cv) = (u * CELLS as f32, v * CELLS as f32);
        let (iu, iv) = (cu.floor(), cv.floor());
        let (px, py) = (cu - iu - 0.5, cv - iv - 0.5);
        let sign = if (iu as i32 + iv as i32) % 2 == 0 {
            1.0
        } else {
            -1.0
        };
        let along = (px + sign * py) * std::f32::consts::FRAC_1_SQRT_2;
        let across = (px - sign * py) * std::f32::consts::FRAC_1_SQRT_2;
        // Two circular arcs that meet in a slightly blunt point.
        let half_length = 0.50;
        let half_width = 0.115;
        let t = (along / half_length).abs();
        let outline = half_width * (1.0 - t.powf(2.2)).max(0.0);
        smoothstep(-0.028, 0.040, outline - across.abs()) * smoothstep(1.02, 0.86, t)
    });
    let marks = scratches(620, [40.0, 420.0], [1.0, 2.6], 31);
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        let i = y * N + x;
        15.0 * lozenge.data[i] + 1.1 * fbm(u, v, [40, 40], 4, 0.6, 32)
            - (0.25 + 0.55 * lozenge.data[i]) * marks.data[i]
    });
    // Dirt gathers around the foot of the lozenges where boots do not reach.
    let around = lozenge.blurred(16, 16);
    Maps::from_height(&height, 1.0, 1.6, |x, y| {
        let (u, v) = tile(x, y);
        let i = y * N + x;
        let top = lozenge.data[i];
        let cloud = fbm(u, v, [4, 4], 6, 0.6, 33);
        let grain = fbm(u, v, [90, 90], 3, 0.6, 34);
        let dirt = ((around.data[i] - top).max(0.0) * 1.7 + 0.35 * cloud.max(0.0)).clamp(0.0, 0.8);
        let steel = 0.52 + 0.05 * cloud + 0.05 * grain + 0.10 * top + 0.06 * marks.data[i];
        (
            mix3(
                [steel, steel * 0.985, steel * 0.96],
                [0.16, 0.135, 0.11],
                dirt,
            ),
            (0.46 - 0.14 * top + 0.40 * dirt + 0.10 * grain + 0.06 * cloud).clamp(0.2, 0.95),
        )
    })
}

/// Densely pebbled ball leather or moulded rubber.
pub fn leather() -> Maps {
    let pebbles = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        // Warping the lattice hides its rows.
        let warp = 0.0065;
        let cell = cellular(
            u + warp * gradient(u, v, [9, 9], 41),
            v + warp * gradient(u, v, [9, 9], 42),
            44,
            0.5,
            43,
        );
        // 0 at the feature point and 1 on the crease around the pebble.
        let t = cell.nearest / (cell.nearest + cell.border).max(1e-6);
        let dome = (1.0 - (1.06 * t).min(1.0).powi(3)).powf(0.7);
        dome * (0.82 + 0.18 * cell.id)
    })
    .blurred(1, 1);
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        15.0 * pebbles.data[y * N + x] + 0.7 * fbm(u, v, [120, 120], 3, 0.6, 44)
    });
    Maps::from_height(&height, 1.0, 1.4, |x, y| {
        let (u, v) = tile(x, y);
        let pebble = pebbles.data[y * N + x];
        let cloud = fbm(u, v, [5, 5], 5, 0.55, 45);
        (
            grey((0.66 + 0.20 * pebble + 0.02 * cloud).min(0.9)),
            (0.80 - 0.22 * pebble + 0.05 * cloud).clamp(0.4, 0.95),
        )
    })
}

/// Pressed wool felt: a mat of tangled fibres.
pub fn felt() -> Maps {
    let mut rng = Rng::new(51);
    let mut fibres = Field::constant(N, 0.0);
    const COUNT: usize = 60_000;
    for i in 0..COUNT {
        // Later fibres lie higher, which makes them overlap the earlier ones.
        let layer = i as f32 / COUNT as f32;
        let stroke = Stroke {
            start: [rng.range(0.0, N as f32), rng.range(0.0, N as f32)],
            angle: rng.range(0.0, TAU),
            bend: rng.range(-2.6, 2.6),
            length: rng.range(50.0, 190.0),
            radius: rng.range(1.5, 2.9),
            value: mix(0.35, 1.0, layer) * rng.range(0.8, 1.0),
        };
        draw_stroke(&mut fibres, &stroke);
    }
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        4.5 * fibres.data[y * N + x] + 7.0 * fbm(u, v, [22, 22], 3, 0.5, 52)
    });
    Maps::from_height(&height, 0.8, 1.2, |x, y| {
        let (u, v) = tile(x, y);
        let fibre = fibres.data[y * N + x];
        let cloud = fbm(u, v, [7, 7], 4, 0.55, 53);
        (grey((0.60 + 0.26 * fibre + 0.03 * cloud).min(0.9)), 0.97)
    })
}

/// Matte rubber with ribs across u, the running direction of a belt.
pub fn rubber() -> Maps {
    const RIBS: f32 = 16.0;
    let ribs = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        let wobble = 0.012 * gradient(u, v, [4, 6], 61);
        let phase = (u * RIBS + wobble).rem_euclid(1.0);
        let from_center = (phase - 0.5).abs() * 2.0;
        1.0 - smoothstep(0.52, 0.80, from_center)
    });
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        17.0 * ribs.data[y * N + x]
            + 1.5 * fbm(u, v, [150, 150], 3, 0.65, 62)
            + 1.5 * fbm(u, v, [12, 12], 3, 0.5, 63)
    });
    let marks = scratches(500, [20.0, 160.0], [1.2, 2.6], 64);
    Maps::from_height(&height, 1.0, 1.2, |x, y| {
        let (u, v) = tile(x, y);
        let i = y * N + x;
        let cloud = fbm(u, v, [6, 6], 5, 0.6, 65);
        let speck = fbm(u, v, [150, 150], 3, 0.65, 62);
        let mark = marks.data[i] * ribs.data[i];
        (
            grey((0.72 + 0.10 * ribs.data[i] + 0.04 * cloud + 0.05 * speck + 0.04 * mark).min(0.9)),
            (0.88 - 0.10 * ribs.data[i] + 0.06 * cloud + 0.05 * speck).clamp(0.6, 1.0),
        )
    })
}

/// Laid rope running along u. One repeat of v shows four strands, so mapping v
/// once around a cylinder gives a four-strand rope.
pub fn rope() -> Maps {
    const ACROSS: f32 = 4.0;
    const ALONG: f32 = 3.0;
    const YARNS: f32 = 7.0;
    // Position across the strands (integer part: strand, fraction: place in it)
    // and along them.
    let strand = |u: f32, v: f32| {
        let bend = 0.035 * gradient(u, v, [4, 4], 71);
        let across = u * ALONG + v * ACROSS + bend;
        let along = u * ACROSS - v * ALONG;
        (across, along)
    };
    let profile = |x: f32| {
        let centered = 2.0 * (x - x.floor()) - 1.0;
        (1.0 - centered * centered).max(0.0).sqrt()
    };
    let mut rng = Rng::new(72);
    let mut fibres = Field::constant(N, 0.0);
    let lay = -(ALONG / ACROSS).atan();
    for _ in 0..26_000 {
        let stroke = Stroke {
            start: [rng.range(0.0, N as f32), rng.range(0.0, N as f32)],
            angle: lay + 0.33 + rng.range(-0.16, 0.16),
            bend: rng.range(-0.25, 0.25),
            length: rng.range(80.0, 260.0),
            radius: rng.range(1.4, 2.8),
            value: rng.range(0.2, 1.0),
        };
        draw_stroke(&mut fibres, &stroke);
    }
    let yarn = |u: f32, v: f32| {
        let (across, along) = strand(u, v);
        // Yarns turn back against the lay of the strands. Seven of them per
        // strand and an integer pitch keep the pattern seamless.
        profile(across * YARNS + along * 2.0)
    };
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        let (across, _) = strand(u, v);
        let body = profile(across);
        120.0 * body + (17.0 * yarn(u, v) + 7.0 * fibres.data[y * N + x]) * body.sqrt()
    })
    // The crease between two strands has no hard edge.
    .blurred(2, 2);
    Maps::from_height(&height, 0.75, 0.9, |x, y| {
        let (u, v) = tile(x, y);
        let (across, _) = strand(u, v);
        let body = profile(across);
        let fibre = fibres.data[y * N + x];
        let cloud = fbm(u, v, [5, 5], 4, 0.55, 73);
        let value = (0.52 + 0.17 * body + 0.09 * yarn(u, v) + 0.12 * fibre + 0.03 * cloud)
            * mix(0.62, 1.0, smoothstep(0.0, 0.45, body));
        ([value, value * 0.985, value * 0.95], 0.93 - 0.05 * fibre)
    })
}

/// Sprayed enamel with orange peel, dust nibs and a few chipped spots.
pub fn enamel() -> Maps {
    let mut rng = Rng::new(81);
    let mut chips = Field::constant(N, 0.0);
    for _ in 0..9 {
        let center = [rng.range(0.0, N as f32), rng.range(0.0, N as f32)];
        let radius = rng.range(3.5, 10.0);
        let seed = rng.range(0.0, 1e6) as u32;
        let reach = (radius * 2.0) as isize;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (x, y) = (dx as f32, dy as f32);
                let angle = y.atan2(x) / TAU + 0.5;
                let edge = radius
                    * (1.0
                        + 0.55 * gradient(angle, 0.5, [5, 1], seed)
                        + 0.30 * gradient(angle, 0.5, [13, 1], seed + 1));
                let inside = smoothstep(1.2, -1.2, (x * x + y * y).sqrt() - edge);
                let tx = (center[0] as isize + dx).rem_euclid(N as isize) as usize;
                let ty = (center[1] as isize + dy).rem_euclid(N as isize) as usize;
                let texel = &mut chips.data[ty * N + tx];
                *texel = texel.max(inside);
            }
        }
    }
    let marks = scratches(160, [60.0, 380.0], [1.0, 1.8], 82);
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(x, y);
        let i = y * N + x;
        2.6 * fbm(u, v, [34, 34], 3, 0.42, 83) + 3.0 * fbm(u, v, [7, 7], 2, 0.5, 84)
            - 5.0 * chips.data[i]
            - 0.12 * marks.data[i]
    });
    Maps::from_height(&height, 1.0, 0.5, |x, y| {
        let (u, v) = tile(x, y);
        let i = y * N + x;
        let cloud = fbm(u, v, [4, 4], 5, 0.55, 85);
        let chip = chips.data[i];
        let grit = fbm(u, v, [160, 160], 2, 0.5, 86);
        let paint = 0.86 + 0.012 * cloud - 0.01 * marks.data[i];
        (
            mix3(grey(paint), grey(0.30 + 0.08 * grit), chip),
            mix(
                0.30 + 0.05 * cloud + 0.12 * marks.data[i],
                0.72 + 0.1 * grit,
                chip,
            )
            .clamp(0.15, 1.0),
        )
    })
}

/// Basket weave: canes along u passing in front of and behind upright stakes.
pub fn wicker() -> Maps {
    const STAKES: f32 = 8.0;
    const CANES: f32 = 24.0;
    struct Point {
        height: f32,
        id: u32,
        along: f32,
        across: f32,
        is_stake: bool,
    }
    let surface = |x: usize, y: usize| {
        let (u, v) = tile(x, y);
        let v = v + 0.0035 * gradient(u, v, [4, 6], 91);
        let row = (v * CANES).floor();
        let row_id = row.rem_euclid(CANES) as u32;
        let across = 2.0 * (v * CANES - row) - 1.0;
        let side = if row_id.is_multiple_of(2) { 1.0 } else { -1.0 };
        let wave = side * (u * STAKES * PI).sin();
        let round = (1.0 - across * across).max(0.0).sqrt();
        // A sharpened sine keeps the cane in front of the stakes for longer.
        let wave = wave.signum() * wave.abs().powf(0.75);
        let cane = 15.0 * wave + 34.0 * round - 10.0;

        let column = (u * STAKES).floor();
        let across_stake = (2.0 * (u * STAKES - column) - 1.0) / 0.42;
        let stake = if across_stake.abs() < 1.0 {
            30.0 * (1.0 - across_stake * across_stake).sqrt() - 14.0
        } else {
            f32::MIN
        };
        if cane >= stake {
            Point {
                height: cane,
                id: row_id,
                along: u,
                across: v * CANES,
                is_stake: false,
            }
        } else {
            Point {
                height: stake,
                id: 100 + column.rem_euclid(STAKES) as u32,
                along: v,
                across: u * STAKES * 3.0,
                is_stake: true,
            }
        }
    };
    // Fibres run along each cane; the noise axes are chosen to stay seamless.
    let fibre = |point: &Point| {
        let across = point.across / CANES;
        let long = gradient(point.along, across, [10, 24 * 9], 92 + point.id);
        let short = gradient(point.along, across, [40, 24 * 16], 93 + point.id);
        0.6 * long + 0.4 * short
    };
    let raw = Field::from_fn(N, |x, y| {
        let point = surface(x, y);
        point.height + 2.2 * fibre(&point)
    });
    // The hollows between canes are seen as shadow, not as endless pits.
    let height = raw.map(|h| h.max(-18.0)).blurred(1, 1);
    Maps::from_height(&height, 0.8, 1.5, |x, y| {
        let point = surface(x, y);
        let fibre = fibre(&point);
        let blotch = gradient(point.along, 0.37 + point.id as f32 * 0.013, [6, 3], 94);
        let tone = random(point.id, 5, 95);
        let color = mix3([0.52, 0.32, 0.14], [0.36, 0.195, 0.075], tone);
        let shade = (1.0 + 0.45 * fibre + 0.18 * blotch) * if point.is_stake { 0.72 } else { 1.0 };
        let depth = smoothstep(-20.0, 6.0, point.height);
        (
            color.map(|c| (c * shade * mix(0.22, 1.0, depth)).clamp(0.012, 0.8)),
            (0.56 - 0.10 * fibre + 0.25 * (1.0 - depth)).clamp(0.35, 0.95),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rope_strands_follow_u() {
        let maps = rope();
        // Strands cross any vertical line four times: the shading right of a
        // flank repeats a quarter of a tile further down.
        let column: Vec<f32> = (0..N).map(|y| maps.normal[y * N + 100][1]).collect();
        let correlation =
            |shift: usize| -> f32 { (0..N).map(|y| column[y] * column[(y + shift) % N]).sum() };
        assert!(correlation(N / 4) > 0.5 * correlation(0));
        assert!(correlation(N / 8) < 0.0);
    }

    #[test]
    fn neutral_materials_can_be_tinted() {
        for (name, maps) in [("smooth", smooth()), ("enamel", enamel())] {
            let mean = maps.mean_albedo();
            assert!(
                mean.iter().all(|&c| (0.78..0.92).contains(&c)),
                "{name}: {mean:?}"
            );
        }
    }
}
