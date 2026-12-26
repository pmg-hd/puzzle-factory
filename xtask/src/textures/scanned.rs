//! Recipes that turn ambientCG scans into the game's materials.

use super::color::{luminance, mix, mix3, smoothstep};
use super::maps::{Field, Maps, WORK_SIZE, normalize};
use super::noise::{Rng, fbm, gradient};
use super::scan::{Scans, Stacking};
use anyhow::Result;

const N: usize = WORK_SIZE;

fn tile(i: usize) -> (f32, f32) {
    (
        ((i % N) as f32 + 0.5) / N as f32,
        ((i / N) as f32 + 0.5) / N as f32,
    )
}

/// Clear varnished ash with the grain along u.
pub fn wood_light(scans: &Scans) -> Result<Maps> {
    let stacking = Stacking {
        shift: 0.37,
        cut: 0.06,
        fade: 90.0,
    };
    let mut maps = scans.load("Wood095", stacking)?;
    maps.grade([0.56, 0.36, 0.19], 1.25, 1.0);
    Ok(maps)
}

/// Curly maple stained to walnut, grain along u.
pub fn wood_dark(scans: &Scans) -> Result<Maps> {
    let mut maps = scans.load("Wood094", Stacking::default())?;
    maps.grade([0.092, 0.045, 0.023], 1.9, 0.5);
    Ok(maps)
}

/// Eight courses of pine boards, cut out of a scan of a single large panel.
pub fn wood_planks(scans: &Scans) -> Result<Maps> {
    struct Board {
        top: f32,
        bottom: f32,
        joint: f32,
        /// Start of the cut in the panel.
        source: [usize; 2],
        flip_x: bool,
        flip_y: bool,
        tone: f32,
        warmth: f32,
    }
    const BOARDS: usize = 8;
    /// Half of the visible gap and the width of the worn edge, in texels.
    const GAP: f32 = 3.5;
    const EDGE: f32 = 11.0;

    let mut panel = scans.load("Wood092", Stacking::default())?.rotated();
    panel.grade([0.30, 0.175, 0.090], 0.9, 0.75);

    let mut rng = Rng::new(17);
    let widths: Vec<f32> = (0..BOARDS).map(|_| rng.range(0.86, 1.14)).collect();
    let scale = N as f32 / widths.iter().sum::<f32>();
    let mut top = 0.0;
    let boards: Vec<Board> = widths
        .iter()
        .enumerate()
        .map(|(i, width)| {
            let bottom = top + width * scale;
            let board = Board {
                top,
                bottom,
                // Neighbouring joints stay well apart, like a carpenter would.
                joint: ((i * 3 % BOARDS) as f32 / BOARDS as f32 + rng.range(0.0, 0.08)) * N as f32,
                // Every board comes from another strip, so no knot appears twice.
                source: [
                    rng.range(0.0, N as f32) as usize,
                    (i * 5 + 2) % BOARDS * (N / BOARDS),
                ],
                flip_x: rng.range(0.0, 1.0) > 0.5,
                flip_y: rng.range(0.0, 1.0) > 0.5,
                tone: rng.range(0.84, 1.16),
                warmth: rng.range(-0.05, 0.05),
            };
            top = bottom;
            board
        })
        .collect();

    // Distance to the board's outline, and position along the board.
    let locate = |x: usize, y: usize| {
        let row = y as f32 + 0.5;
        let board = boards
            .iter()
            .find(|board| row < board.bottom)
            .unwrap_or(&boards[BOARDS - 1]);
        let along = (x as f32 + 0.5 - board.joint).rem_euclid(N as f32);
        let to_side = (row - board.top).min(board.bottom - row);
        let to_end = along.min(N as f32 - along);
        (board, to_side, to_end, along)
    };
    let nail = |x: usize, y: usize| {
        let (board, _, to_end, _) = locate(x, y);
        let width = board.bottom - board.top;
        let row = y as f32 + 0.5 - board.top;
        let dy = (row - 0.2 * width).abs().min((row - 0.8 * width).abs());
        let dx = to_end - 34.0;
        (dx * dx + dy * dy).sqrt()
    };
    const NAIL: f32 = 6.5;
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(y * N + x);
        let (_, to_side, to_end, _) = locate(x, y);
        // Hand-planed edges are not perfectly straight.
        let wear = 2.2 * fbm(u, v, [24, 24], 3, 0.5, 171);
        let edge = to_side.min(to_end) + wear * smoothstep(0.0, 6.0, to_side.min(to_end));
        let bevel = smoothstep(GAP - 2.0, GAP + EDGE, edge).sqrt();
        let hole = nail(x, y);
        let dent = 2.0 * smoothstep(NAIL + 6.0, NAIL, hole) - 1.2 * smoothstep(NAIL, 0.0, hole);
        16.0 * bevel - dent
    });
    let bevels = Maps::from_height(&height, 1.0, 1.3, |_, _| ([0.0; 3], 0.0));

    let mut maps = panel.clone();
    for i in 0..N * N {
        let (x, y) = (i % N, i / N);
        let (board, to_side, to_end, along) = locate(x, y);
        let (u, v) = tile(i);
        let along = along as usize % N;
        let across = y - (board.top as usize).min(y);
        let source_x = if board.flip_x { N - 1 - along } else { along };
        let source_y = if board.flip_y {
            N / BOARDS - 1 + N - across
        } else {
            across
        };
        let source = (source_y + board.source[1]) % N * N + (source_x + board.source[0]) % N;

        let grain = panel.normal[source];
        let grain_x = if board.flip_x { -grain[0] } else { grain[0] };
        let grain_y = if board.flip_y { -grain[1] } else { grain[1] };
        let bevel = bevels.normal[i];
        maps.normal[i] = normalize([
            grain_x / grain[2].max(0.2) + bevel[0] / bevel[2].max(0.1),
            grain_y / grain[2].max(0.2) + bevel[1] / bevel[2].max(0.1),
            1.0,
        ]);

        let gap = 1.0 - smoothstep(GAP - 1.5, GAP + 2.0, to_side.min(to_end));
        let dust = 0.5 + 0.5 * fbm(u, v, [3, 3], 5, 0.55, 172);
        let grime = 1.0 - 0.35 * smoothstep(30.0, 4.0, to_side.min(to_end)) * dust;
        let iron = smoothstep(NAIL + 0.8, NAIL - 0.8, nail(x, y));
        let stain = 1.0 - 0.45 * smoothstep(NAIL + 9.0, NAIL, nail(x, y));
        let tint = [1.0 + board.warmth, 1.0, 1.0 - board.warmth];
        let wood =
            std::array::from_fn(|c| panel.albedo[source][c] * tint[c] * board.tone * grime * stain);
        maps.albedo[i] = mix3(
            mix3(wood, [0.075, 0.066, 0.060], iron),
            [0.012, 0.008, 0.006],
            gap,
        );
        maps.roughness.data[i] = mix(
            (panel.roughness.data[source] + 0.10 * dust).clamp(0.45, 1.0),
            0.95,
            gap,
        );
        maps.roughness.data[i] = mix(maps.roughness.data[i], 0.55, iron);
        maps.occlusion.data[i] = panel.occlusion.data[source] * bevels.occlusion.data[i];
    }
    Ok(maps)
}

const OLD_BRICKS: Stacking = Stacking {
    shift: 0.5,
    cut: 0.0,
    fade: 14.0,
};

/// Weathered clay bricks.
pub fn brick_red(scans: &Scans) -> Result<Maps> {
    let mut maps = scans.load("Bricks097", OLD_BRICKS)?;
    maps.grade([0.27, 0.150, 0.105], 0.95, 0.8);
    Ok(maps)
}

/// The same kind of wall under a worn coat of whitewash.
pub fn brick_painted(scans: &Scans) -> Result<Maps> {
    let mut maps = scans.load(
        "Bricks104",
        Stacking {
            shift: 0.0,
            cut: 0.0,
            fade: 0.0,
        },
    )?;
    let coat = scans.load("Plaster002", Stacking::default())?;
    maps.grade([0.33, 0.145, 0.095], 0.9, 0.85);
    let mean_coat = luminance(coat.mean_albedo());
    for i in 0..N * N {
        let (u, v) = tile(i);
        // Paint wears first where the brick's own surface is rough, in patches.
        let patch = fbm(u, v, [11, 11], 5, 0.62, 181);
        let fine = gradient(u, v, [180, 260], 182);
        let brick = luminance(maps.albedo[i]);
        let wear = smoothstep(0.27, 0.38, patch + 0.05 * fine + 0.15 * (brick - 0.18));
        let thin = 0.10 + 0.10 * fbm(u, v, [9, 9], 4, 0.6, 183);
        let tone = luminance(coat.albedo[i]) / mean_coat;
        let tone = 1.0 + (tone - 1.0) * 1.2;
        let paint = [0.74 * tone, 0.715 * tone, 0.66 * tone];
        let bare = maps.albedo[i];
        maps.albedo[i] = mix3(mix3(paint, bare, thin.clamp(0.0, 0.3)), bare, 0.85 * wear);
        // The brush leaves its own relief on top of the bricks.
        let (base, brush) = (maps.normal[i], coat.normal[i]);
        maps.normal[i] = normalize([
            base[0] / base[2].max(0.2) + 0.6 * brush[0] * (1.0 - wear),
            base[1] / base[2].max(0.2) + 0.6 * brush[1] * (1.0 - wear),
            1.0,
        ]);
        maps.roughness.data[i] = mix(
            0.62 + 0.25 * (coat.roughness.data[i] - 0.5),
            maps.roughness.data[i].max(0.75),
            wear,
        );
    }
    Ok(maps)
}

pub fn concrete(scans: &Scans) -> Result<Maps> {
    let mut maps = scans.load("Concrete012", Stacking::default())?;
    maps.grade([0.34, 0.325, 0.30], 1.0, 0.6);
    Ok(maps)
}

pub fn plaster(scans: &Scans) -> Result<Maps> {
    let mut maps = scans.load("Plaster001", Stacking::default())?;
    maps.grade([0.80, 0.795, 0.785], 0.9, 0.3);
    Ok(maps)
}

/// Bare steel with rust creeping out of pits and scratches.
pub fn metal_worn(scans: &Scans) -> Result<Maps> {
    let mut maps = scans.load("Metal055A", Stacking::default())?;
    let pitted = scans.load("Metal063", Stacking::default())?;
    maps.grade([0.50, 0.485, 0.46], 1.1, 0.35);
    let crust = Field::from_fn(N, |x, y| {
        let (u, v) = tile(y * N + x);
        let broad = fbm(u, v, [3, 3], 7, 0.62, 191);
        let runs = fbm(u, v, [26, 4], 4, 0.55, 192);
        smoothstep(0.10, 0.30, broad + 0.35 * runs)
    });
    let height = Field::from_fn(N, |x, y| {
        let (u, v) = tile(y * N + x);
        crust.data[y * N + x] * (3.0 + 5.0 * fbm(u, v, [110, 110], 4, 0.65, 193))
    });
    let relief = Maps::from_height(&height, 1.0, 1.0, |_, _| ([0.0; 3], 0.0));
    for i in 0..N * N {
        let (u, v) = tile(i);
        let rust = crust.data[i];
        let tone = 0.5 + 0.9 * fbm(u, v, [14, 14], 6, 0.62, 194);
        let color = mix3(
            [0.105, 0.040, 0.018],
            [0.30, 0.135, 0.055],
            tone.clamp(0.0, 1.0),
        );
        // Rust thins out to a brown haze around the patches.
        let haze = mix3(
            maps.albedo[i],
            [0.30, 0.21, 0.14],
            0.5 * smoothstep(0.0, 0.5, rust),
        );
        maps.albedo[i] = mix3(haze, color, smoothstep(0.35, 0.9, rust));
        maps.roughness.data[i] = mix(
            (0.8 * maps.roughness.data[i] + 0.3 * pitted.roughness.data[i]).clamp(0.25, 0.8),
            0.90,
            rust,
        );
        let (a, b, c) = (maps.normal[i], pitted.normal[i], relief.normal[i]);
        maps.normal[i] = normalize([
            a[0] + b[0] + c[0] / c[2].max(0.2),
            a[1] + b[1] + c[1] / c[2].max(0.2),
            1.0,
        ]);
        maps.occlusion.data[i] *= relief.occlusion.data[i];
    }
    Ok(maps)
}
