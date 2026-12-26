//! Procedural modelling toolkit.
//!
//! Everything axial (lathes, cylinders, gears, extrusions) is built along the
//! `z` axis, which is the axis shafts and wheels turn around in the game. Use
//! [`along_x`] and [`along_y`] to lay such a shape along another axis.

mod curve;
mod gear;
mod mesh;
mod parts;
mod shell;
mod solids;
mod sweep;
mod validate;

pub use curve::{Curve, CurvePoint, Shape};
pub use gear::{GearSpec, gear_outline, spoke_holes};
pub use mesh::{MeshBuilder, Paint, mirrored};
pub use parts::Drive;
pub use shell::Shell;
pub use solids::Extrude;
pub use sweep::{Path, SweepOptions};
pub use validate::{MeshReport, validate};

use glam::{Mat4, Quat, Vec3};
use std::cell::Cell;
use std::f32::consts::FRAC_PI_2;

/// Translation, the transform needed most often.
pub fn at(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// Lays a shape built along `+z` along `+x`.
pub fn along_x() -> Mat4 {
    Mat4::from_rotation_y(FRAC_PI_2)
}

/// Lays a shape built along `+z` along `+y`; its former `+y` faces the wall.
pub fn along_y() -> Mat4 {
    Mat4::from_rotation_x(-FRAC_PI_2)
}

pub fn rot_x(angle: f32) -> Mat4 {
    Mat4::from_rotation_x(angle)
}

pub fn rot_y(angle: f32) -> Mat4 {
    Mat4::from_rotation_y(angle)
}

pub fn rot_z(angle: f32) -> Mat4 {
    Mat4::from_rotation_z(angle)
}

/// Puts the origin at `from` and points `+z` at `to`.
pub fn aim(from: Vec3, to: Vec3) -> Mat4 {
    let turn = Quat::from_rotation_arc(Vec3::Z, (to - from).normalize_or(Vec3::Z));
    Mat4::from_rotation_translation(turn, from)
}

thread_local! {
    static COARSE: Cell<bool> = const { Cell::new(false) };
}

/// Runs `build` while all round shapes get about half as many segments. Every
/// model is described once and built twice this way, the second time for
/// views in which it is small, and for phones.
pub fn coarsely<T>(build: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            COARSE.set(self.0);
        }
    }
    let _restore = Restore(COARSE.replace(true));
    build()
}

/// A rounding of an edge, or none where it would be thinner than a pixel.
pub(crate) fn rounding(radius: f32) -> f32 {
    if COARSE.get() && radius < 0.009 {
        0.0
    } else {
        radius
    }
}

/// The number of segments to use where `fine` look perfectly smooth. Never
/// goes below `least` for the sake of saving.
pub(crate) fn segments(fine: usize, least: usize) -> usize {
    if COARSE.get() {
        fine.div_ceil(2).max(least).min(fine)
    } else {
        fine
    }
}

/// Cheap deterministic random numbers for wear, jitter and colour variation.
#[derive(Clone, Debug)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995)
    }

    /// Uniform in `0..1`.
    pub fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9);
        let mut z = self.0;
        z = (z ^ (z >> 16)).wrapping_mul(0x21f0_aaad);
        z = (z ^ (z >> 15)).wrapping_mul(0x735a_2d97);
        z ^= z >> 15;
        (z >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    /// Uniform in `-amount..amount`.
    pub fn jitter(&mut self, amount: f32) -> f32 {
        self.range(-amount, amount)
    }
}

/// Smooth value noise in roughly `-1..1`, for marbling and grime.
pub fn noise(p: Vec3) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let w = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let hash = |x: f32, y: f32, z: f32| {
        let q = cell + Vec3::new(x, y, z);
        let n = (q.x as i32).wrapping_mul(374_761_393)
            ^ (q.y as i32).wrapping_mul(668_265_263)
            ^ (q.z as i32).wrapping_mul(1_274_126_177);
        Rng::new(n as u32).unit() * 2.0 - 1.0
    };
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let plane = |z: f32| {
        mix(
            mix(hash(0.0, 0.0, z), hash(1.0, 0.0, z), w.x),
            mix(hash(0.0, 1.0, z), hash(1.0, 1.0, z), w.x),
            w.y,
        )
    };
    mix(plane(0.0), plane(1.0), w.z)
}

/// Hermite interpolation from 0 at `low` to 1 at `high`.
pub fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
