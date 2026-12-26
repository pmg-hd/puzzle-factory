//! The primitives of the modelling kit and the mesh checks themselves.

use glam::{Vec2, Vec3};
use pf_models::kit::{
    Curve, Extrude, GearSpec, MeshBuilder, Path, Shape, SweepOptions, at, gear_outline, mirrored,
    rot_y, spoke_holes, validate,
};
use pf_scene::MeshData;

fn mesh(build: impl FnOnce(&mut MeshBuilder)) -> MeshData {
    let mut b = MeshBuilder::new();
    build(&mut b);
    b.finish()
}

/// Every edge of a closed surface is shared by two triangles that run along
/// it in opposite directions. Compares positions, as sharp edges have several
/// vertices in the same place.
fn assert_closed(name: &str, mesh: &MeshData) {
    let key = |i: u32| {
        mesh.vertices[i as usize]
            .position
            .map(|x| (x * 1e4).round() as i32)
    };
    let mut edges = std::collections::HashMap::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            if a != b {
                *edges
                    .entry(if a < b { (a, b) } else { (b, a) })
                    .or_insert(0) += if a < b { 1 } else { -1 };
            }
        }
    }
    let open = edges.values().filter(|&&sum| sum != 0).count();
    assert_eq!(open, 0, "{name} has {open} open edges");
}

#[test]
fn solids_are_valid_closed_and_have_the_requested_size() {
    let gear = GearSpec {
        teeth: 14,
        pitch_radius: 0.45,
        addendum: 0.05,
        dedendum: 0.06,
    };
    let holed = Shape::new(Curve::circle(0.5, 40)).holes(spoke_holes(0.12, 0.42, 5, 0.08, 0.03));
    let bent = Path::bent(
        &[
            (Vec3::ZERO, 0.0),
            (Vec3::X, 0.3),
            (Vec3::new(1.0, 1.0, 0.0), 0.0),
        ],
        false,
        6,
    );
    let cases = [
        (
            "box",
            mesh(|b| b.rounded_box(Vec3::new(1.0, 2.0, 0.5), 0.05, 2)),
            [1.0, 2.0, 0.5],
        ),
        (
            "cylinder",
            mesh(|b| b.cylinder(0.5, 2.0, 0.05, 32)),
            [1.0, 1.0, 2.0],
        ),
        (
            "cone",
            mesh(|b| b.cone(0.5, 0.2, 1.0, 0.02, 32)),
            [1.0, 1.0, 1.0],
        ),
        (
            "ring",
            mesh(|b| b.ring(0.5, 0.3, 0.2, 0.02, 32)),
            [1.0, 1.0, 0.2],
        ),
        ("sphere", mesh(|b| b.sphere(0.5, 8)), [1.0, 1.0, 1.0]),
        (
            "capsule",
            mesh(|b| b.capsule(0.2, 1.0, 4, 16)),
            [0.4, 0.4, 1.0],
        ),
        (
            "torus",
            mesh(|b| b.torus(0.4, 0.1, 32, 12)),
            [1.0, 1.0, 0.2],
        ),
        (
            "gear",
            mesh(|b| b.extrude(&gear_outline(&gear).into(), Extrude::new(0.2, 0.01))),
            [1.0, 1.0, 0.2],
        ),
        (
            "wheel",
            mesh(|b| b.extrude(&holed, Extrude::new(0.1, 0.01))),
            [1.0, 1.0, 0.1],
        ),
        ("tube", mesh(|b| b.tube(&bent, 0.1, 12)), [1.1, 1.1, 0.2]),
        (
            "spring",
            mesh(|b| b.spring(0.2, 0.02, 1.0, 6.0, 8)),
            [0.4, 0.4, 1.0],
        ),
    ];
    for (name, mesh, size) in cases {
        let report = validate(&mesh).unwrap_or_else(|e| panic!("{name}: {e}"));
        validate(&mirrored(&mesh)).unwrap_or_else(|e| panic!("mirrored {name}: {e}"));
        let actual = report.max - report.min;
        assert!(
            (actual - Vec3::from(size)).abs().max_element() < 0.03,
            "{name} measures {actual}"
        );
        // The profile of tubes and springs ends in fans of the same points.
        assert_closed(name, &mesh);
    }
}

#[test]
fn normals_of_solids_point_outwards() {
    for mesh in [
        mesh(|b| b.rounded_box(Vec3::ONE, 0.1, 2)),
        mesh(|b| b.sphere(0.5, 6)),
        mesh(|b| b.cylinder(0.5, 1.0, 0.1, 24)),
        mesh(|b| b.extrude(&Curve::rect(1.0, 1.0, 0.1).into(), Extrude::new(1.0, 0.05))),
    ] {
        for v in &mesh.vertices {
            assert!(Vec3::from(v.position).dot(v.normal.into()) > 0.0);
        }
    }
}

#[test]
fn closed_sweeps_and_ropes_are_valid() {
    let ring = Path::bent(
        &[
            (Vec3::new(-1.0, 0.0, -0.5), 0.2),
            (Vec3::new(1.0, 0.0, -0.5), 0.2),
            (Vec3::new(1.0, 0.0, 0.5), 0.2),
            (Vec3::new(-1.0, 0.0, 0.5), 0.2),
        ],
        true,
        5,
    );
    let hoop = mesh(|b| b.sweep(&Curve::circle(0.05, 8), &ring, SweepOptions::default()));
    validate(&hoop).unwrap();
    assert_closed("hoop", &hoop);
    let rope = validate(&mesh(|b| b.rope(0.05, 0.6, 2.0, 24, 8))).unwrap();
    assert!((rope.max.y - 0.05).abs() < 0.002, "{:?}", rope.max);
}

#[test]
fn texture_coordinates_are_in_metres() {
    let plank = mesh(|b| b.rounded_box(Vec3::new(3.0, 0.2, 0.5), 0.01, 1));
    let front: Vec<_> = plank
        .vertices
        .iter()
        .filter(|v| v.normal[2] > 0.99)
        .collect();
    let span = |f: fn(&[f32; 2]) -> f32| {
        let values = front.iter().map(|v| f(&v.uv));
        values.clone().fold(f32::MIN, f32::max) - values.fold(f32::MAX, f32::min)
    };
    assert!((span(|uv| uv[0]) - 3.0).abs() < 0.05);
    assert!((span(|uv| uv[1]) - 0.2).abs() < 0.03);
}

#[test]
fn placing_transforms_positions_and_normals() {
    let moved = mesh(|b| {
        b.place(
            at(1.0, 0.0, 0.0) * rot_y(std::f32::consts::FRAC_PI_2),
            |b| {
                b.plate(&Curve::rect(1.0, 1.0, 0.0).into());
            },
        );
    });
    for v in &moved.vertices {
        assert!((v.position[0] - 1.0).abs() < 1e-6);
        assert!((v.normal[0] - 1.0).abs() < 1e-6);
    }
}

#[test]
fn broken_meshes_are_reported() {
    let good = mesh(|b| b.rounded_box(Vec3::ONE, 0.1, 1));
    assert!(validate(&good).is_ok());
    let broken = |edit: fn(&mut MeshData)| {
        let mut bad = good.clone();
        edit(&mut bad);
        validate(&bad).unwrap_err()
    };
    assert!(broken(|m| m.indices.swap(0, 1)).contains("faces away"));
    assert!(broken(|m| m.indices[1] = m.indices[0]).contains("degenerate"));
    assert!(broken(|m| m.indices[0] = 1_000_000).contains("out of range"));
    assert!(broken(|m| m.vertices[3].position[1] = f32::NAN).contains("not finite"));
    assert!(broken(|m| m.vertices[3].normal = [0.0; 3]).contains("normal"));
    assert!(broken(|m| m.vertices[3].tangent[3] = 0.5).contains("tangent"));
    assert!(broken(|m| m.sections[0].index_count -= 3).contains("cover"));
    assert!(validate(&MeshData::default()).is_err());
}

#[test]
fn curves_with_holes_keep_their_area() {
    let shape = Shape::new(Curve::rect(1.0, 1.0, 0.0)).hole(Curve::rect(0.5, 0.5, 0.0));
    let sheet = mesh(|b| b.plate(&shape));
    let area: f32 = sheet
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let [a, b, c] =
                [0, 1, 2].map(|k| Vec3::from(sheet.vertices[t[k] as usize].position).truncate());
            Vec2::perp_dot(b - a, c - a) * 0.5
        })
        .sum();
    assert!((area - 0.75).abs() < 1e-4, "{area}");
}
