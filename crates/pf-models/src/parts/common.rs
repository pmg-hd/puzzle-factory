//! Details shared by several machines, so that sockets, belts and wires line
//! up everywhere.

use crate::kit::{Curve, Drive, Extrude, MeshBuilder, Shape, at, rot_z};
use crate::links::{BELT_WIDTH, BELT_Z};
use crate::materials;
use crate::model::{Library, Mesh};
use pf_core::shape::BELT_RADIUS;

/// Radius of the bezel around a power socket; plugs are slightly smaller.
pub const JACK_RADIUS: f32 = 0.082;

/// The pulley that drive belts run on, centred on the shaft and ending at the
/// front of its axle. Every part with a `Shaft` socket carries one. `back` is
/// the depth at which the axle disappears into the machine.
pub fn belt_pulley(library: &mut Library, back: f32) -> Mesh {
    library.mesh(|b| {
        b.material(materials::steel());
        b.place(at(0.0, 0.0, BELT_Z), |b| {
            b.pulley(Drive {
                radius: BELT_RADIUS,
                width: BELT_WIDTH * 1.35,
                shaft: 0.034,
            });
        });
        let front = BELT_Z + 0.075;
        b.material(materials::dark_steel());
        // Axle with a flat for the key, which shows the rotation.
        let axle = Curve::polygon(&std::array::from_fn::<_, 20, _>(|i| {
            let (s, c) = (std::f32::consts::TAU * i as f32 / 20.0).sin_cos();
            (0.034 * c, (0.034 * s).min(0.024), 0.0)
        }));
        b.place(at(0.0, 0.0, (front + back) * 0.5), |b| {
            b.extrude(&axle.into(), Extrude::new(front - back, 0.006).front_only());
        });
        // Grub screw boss on the hub.
        b.place(at(0.0, 0.052, BELT_Z + BELT_WIDTH * 0.74), |b| {
            b.rivet(0.012)
        });
    })
}

/// Round power socket on a front face at `z = 0`. `live` ones (outputs) have
/// an amber ring, inputs a grey one.
pub fn jack(b: &mut MeshBuilder, live: bool) {
    b.material(if live {
        materials::plastic(0xE8A317)
    } else {
        materials::plastic(0xA9AEB4)
    });
    b.place(at(0.0, 0.0, 0.012), |b| {
        b.ring(JACK_RADIUS, 0.05, 0.028, 0.008, 24)
    });
    b.material(materials::plastic(0x17181A));
    let mark = b.mark();
    b.place(at(0.0, 0.0, 0.004), |b| {
        b.plate(&Curve::circle(0.056, 20).into())
    });
    b.repaint(mark, |_, _, paint| paint.light = 0.6);
    b.light(0.1);
    for x in [-0.021f32, 0.021] {
        b.place(at(x, 0.004, 0.006), |b| {
            b.plate(&Curve::rect(0.011, 0.034, 0.003).into())
        });
    }
    b.light(1.0);
}

/// Small indicator lamp in a chrome bezel on a front face at `z = 0`.
pub fn indicator(b: &mut MeshBuilder, color: u32, radius: f32) {
    b.material(materials::chrome());
    b.place(at(0.0, 0.0, radius * 0.25), |b| {
        b.ring(
            radius * 1.35,
            radius * 0.95,
            radius * 0.6,
            radius * 0.15,
            18,
        );
    });
    b.material(materials::lamp(color, 6.0));
    b.dome(radius, radius * 0.75, 4, 16);
}

/// Yellow warning triangle with a flash, on a front face at `z = 0`.
pub fn voltage_sign(b: &mut MeshBuilder, size: f32) {
    let corner = |a: f32| {
        let (s, c) = a.to_radians().sin_cos();
        (c * size, s * size, size * 0.16)
    };
    let triangle = |scale: f32| {
        Curve::polygon(&[90.0, 210.0, 330.0].map(|a| {
            let (x, y, r) = corner(a);
            (x * scale, y * scale, r * scale)
        }))
    };
    b.material(materials::enamel(0xF2B711));
    b.place(at(0.0, 0.0, 0.002), |b| {
        b.extrude(
            &Shape::new(triangle(1.0)),
            Extrude::new(0.008, 0.002).steps(1).front_only(),
        );
    });
    b.material(materials::matte(0x1B1B1D));
    b.place(at(0.0, 0.0, 0.007), |b| {
        b.plate(&Shape::new(triangle(0.86)).hole(triangle(0.72)));
        let k = size * 0.36;
        let flash = Curve::polygon(&[
            (0.25 * k, 1.05 * k, 0.0),
            (-0.5 * k, -0.15 * k, 0.0),
            (-0.05 * k, -0.15 * k, 0.0),
            (-0.3 * k, -1.1 * k, 0.0),
            (0.5 * k, 0.2 * k, 0.0),
            (0.05 * k, 0.2 * k, 0.0),
        ]);
        b.plate(&flash.into());
    });
}

/// Riveted maker's plate on a front face at `z = 0`, with embossed lines in
/// place of lettering.
pub fn name_plate(b: &mut MeshBuilder, width: f32, height: f32) {
    b.material(materials::brass());
    b.place(at(0.0, 0.0, 0.003), |b| {
        let plate = Curve::rect(width, height, height * 0.12);
        b.extrude(
            &plate.into(),
            Extrude::new(0.01, 0.003).steps(1).front_only(),
        );
    });
    b.material(materials::matte(0x3A2A18));
    for (i, share) in [0.62f32, 0.45, 0.55].into_iter().enumerate() {
        let y = height * (0.22 - 0.22 * i as f32);
        b.place(at(0.0, y, 0.0085), |b| {
            b.plate(&Curve::rect(width * share, height * 0.09, 0.0).into());
        });
    }
    b.material(materials::steel());
    for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let place = at(
            sx * (width * 0.5 - 0.013),
            sy * (height * 0.5 - 0.013),
            0.006,
        ) * rot_z(0.0);
        b.place(place, |b| b.dome(0.007, 0.004, 2, 8));
    }
}
