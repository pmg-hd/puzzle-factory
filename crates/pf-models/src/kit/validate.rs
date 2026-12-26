//! Mesh sanity checks used by the tests of every model.

use glam::{Vec3, Vec4Swizzles};
use pf_scene::MeshData;

/// Facts about a valid mesh.
#[derive(Clone, Copy, Debug)]
pub struct MeshReport {
    pub triangles: usize,
    pub min: Vec3,
    pub max: Vec3,
}

/// Checks that a mesh is safe to draw: finite values, unit normals, tangents
/// perpendicular to them, no degenerate triangles, sections covering every
/// index once and front faces agreeing with the normals.
pub fn validate(mesh: &MeshData) -> Result<MeshReport, String> {
    if mesh.indices.is_empty() || !mesh.indices.len().is_multiple_of(3) {
        return Err(format!("{} indices", mesh.indices.len()));
    }
    let mut next = 0;
    for section in &mesh.sections {
        if section.first_index != next || section.index_count == 0 {
            return Err(format!(
                "section starts at {} instead of {next}",
                section.first_index
            ));
        }
        next += section.index_count;
        let m = &section.material;
        let factors = [m.metallic, m.roughness, m.alpha, m.clearcoat];
        if m.tint
            .iter()
            .chain(&factors)
            .any(|x| !(0.0..=1.0).contains(x))
            || m.uv_scale <= 0.0
        {
            return Err(format!("material out of range: {m:?}"));
        }
    }
    if next as usize != mesh.indices.len() {
        return Err("sections do not cover all indices".into());
    }
    let (mut min, mut max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for (i, v) in mesh.vertices.iter().enumerate() {
        let p = Vec3::from(v.position);
        let n = Vec3::from(v.normal);
        let t = glam::Vec4::from(v.tangent);
        if !p.is_finite() || !v.uv.iter().all(|x| x.is_finite()) {
            return Err(format!("vertex {i} is not finite"));
        }
        if (n.length() - 1.0).abs() > 1e-3 {
            return Err(format!("normal {i} has length {}", n.length()));
        }
        let straight = (t.xyz().length() - 1.0).abs() < 1e-3 && t.xyz().dot(n).abs() < 1e-2;
        if !straight || t.w.abs() != 1.0 {
            return Err(format!("bad tangent {t} at vertex {i} with normal {n}"));
        }
        (min, max) = (min.min(p), max.max(p));
    }
    for (i, t) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        if t.iter().any(|&k| k as usize >= mesh.vertices.len()) {
            return Err(format!("triangle {i} is out of range"));
        }
        let v = [0, 1, 2].map(|k| &mesh.vertices[t[k] as usize]);
        let p = v.map(|v| Vec3::from(v.position));
        let cross = (p[1] - p[0]).cross(p[2] - p[0]);
        if cross.length() < 1e-9 {
            return Err(format!("triangle {i} is degenerate: {p:?}"));
        }
        let sum: Vec3 = v.iter().map(|v| Vec3::from(v.normal)).sum();
        if cross.dot(sum) < 0.0 {
            return Err(format!("triangle {i} faces away from its normals"));
        }
    }
    Ok(MeshReport {
        triangles: mesh.indices.len() / 3,
        min,
        max,
    })
}
