//! Particles and light beams as camera-facing quads.

use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec3};
use pf_scene::{Beam, Particle, ParticleKind, Scene};

/// Per-instance vertex data, see `Input` in `sprite.vert.hlsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Sprite {
    pub centre_kind: [f32; 4],
    /// Half of the quad's width as a vector, and a random value.
    pub axis_u_seed: [f32; 4],
    /// Half of the quad's height as a vector, and a value specific to the kind.
    pub axis_v_extra: [f32; 4],
    pub color: [f32; 4],
}

const BEAM_KIND: f32 = 5.0;
/// Width of the quad relative to the cone of light, whose edge is soft. The
/// same as `BEAM_MARGIN` in `sprite.hlsli`.
const BEAM_MARGIN: f32 = 1.8;

/// Appends quads for all particles and beams of the scene.
pub fn collect(scene: &Scene, forward: Vec3, sprites: &mut Vec<Sprite>) {
    let right = forward.cross(scene.camera.up).normalize_or(Vec3::X);
    let up = right.cross(forward);
    let basis = Basis { right, up, forward };
    sprites.extend(scene.particles.iter().filter_map(|p| particle(p, &basis)));
    sprites.extend(scene.beams.iter().filter_map(|b| beam(b, scene.camera.eye)));
}

struct Basis {
    right: Vec3,
    up: Vec3,
    forward: Vec3,
}

fn particle(p: &Particle, basis: &Basis) -> Option<Sprite> {
    let half = p.size * 0.5;
    if !(half > 0.0
        && p.position.is_finite()
        && p.velocity.is_finite()
        && p.rotation.is_finite()
        && p.color.w > 0.0)
    {
        return None;
    }
    let (sin, cos) = p.rotation.sin_cos();
    let u = basis.right * cos + basis.up * sin;
    let v = basis.up * cos - basis.right * sin;
    // Fire that is thrown around rolls up into balls, it has no tongue.
    let thrown = p.kind == ParticleKind::Fire && p.velocity.length_squared() > 1e-4;
    let (kind, u, v) = match p.kind {
        // Smoke frays towards the edge of its quad and so looks smaller.
        ParticleKind::Smoke => (0.0, u * half * 1.3, v * half * 1.3),
        ParticleKind::Fire if thrown => (1.0, u * half * 1.3, v * half * 1.3),
        // Flames are taller than wide.
        ParticleKind::Fire => (1.0, u * half, v * half * 1.8),
        ParticleKind::Spark => {
            // Motion blur of a sixtieth of a second, seen from the camera.
            let flat = p.velocity - basis.forward * p.velocity.dot(basis.forward);
            let length = (flat.length() / 60.0).clamp(p.size, p.size * 12.0);
            let along = flat.normalize_or(u);
            let across = basis.forward.cross(along).normalize_or(v);
            (2.0, along * (half + length * 0.5), across * half * 0.6)
        }
        ParticleKind::Debris => {
            // Chips tumble around an axis that depends on the seed.
            let angle = p.seed * std::f32::consts::TAU;
            let axis = (basis.right * angle.cos() + basis.up * angle.sin() + basis.forward * 0.3)
                .normalize_or(Vec3::Z);
            let spin = Quat::from_axis_angle(axis, p.rotation * 1.7 + angle);
            let aspect = 0.45 + 0.55 * (p.seed * 7.3).fract();
            (3.0, spin * u * half, spin * v * half * aspect)
        }
        ParticleKind::Glow => (4.0, u * half, v * half),
    };
    Some(Sprite {
        centre_kind: p.position.extend(kind).into(),
        axis_u_seed: u.extend(p.seed).into(),
        axis_v_extra: v.extend(f32::from(thrown)).into(),
        color: p.color.into(),
    })
}

fn beam(b: &Beam, eye: Vec3) -> Option<Sprite> {
    let axis = b.to - b.from;
    let radius = b.from_radius.max(b.to_radius);
    if !(axis.is_finite() && axis.length_squared() > 1e-8 && radius > 0.0) {
        return None;
    }
    let centre = (b.from + b.to) * 0.5;
    let across = axis.cross(eye - centre).try_normalize()? * (radius * BEAM_MARGIN);
    // The sign tells the shader which end is the narrow one.
    let ratio = if b.from_radius <= b.to_radius {
        b.from_radius / radius
    } else {
        -(b.to_radius / radius).max(1e-3)
    };
    Some(Sprite {
        centre_kind: centre.extend(BEAM_KIND).into(),
        axis_u_seed: (axis * 0.5).extend(0.0).into(),
        axis_v_extra: across.extend(ratio).into(),
        color: b.color.extend(1.0).into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, Vec4, vec3};
    use pf_scene::Camera;

    fn scene_with(kind: ParticleKind, velocity: Vec3) -> Scene {
        let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 4.0, 0.6));
        scene.particles.push(Particle {
            kind,
            position: vec3(1.0, 2.0, 0.0),
            velocity,
            size: 0.1,
            rotation: 0.0,
            color: Vec4::ONE,
            seed: 0.3,
        });
        scene
    }

    #[test]
    fn only_burning_in_place_makes_a_tongue() {
        let height = |s: &Sprite| Vec4::from(s.axis_v_extra).truncate().length();
        let still = collected(&scene_with(ParticleKind::Fire, Vec3::ZERO))[0];
        let thrown = collected(&scene_with(ParticleKind::Fire, Vec3::X))[0];
        assert!(height(&still) > height(&thrown));
        assert_eq!((still.axis_v_extra[3], thrown.axis_v_extra[3]), (0.0, 1.0));
    }

    fn collected(scene: &Scene) -> Vec<Sprite> {
        let mut out = Vec::new();
        collect(scene, Vec3::NEG_Z, &mut out);
        out
    }

    #[test]
    fn upright_sprites_face_the_camera() {
        let s = collected(&scene_with(ParticleKind::Glow, Vec3::ZERO))[0];
        assert_eq!(s.axis_u_seed[..3], [0.05, 0.0, 0.0]);
        assert_eq!(s.axis_v_extra[..3], [0.0, 0.05, 0.0]);
    }

    #[test]
    fn sparks_stretch_along_their_velocity() {
        let s = collected(&scene_with(ParticleKind::Spark, vec3(0.0, -30.0, 0.0)))[0];
        assert!(s.axis_u_seed[1] < -0.2 && s.axis_u_seed[0].abs() < 1e-6);
    }

    #[test]
    fn unusable_sprites_are_dropped() {
        let mut scene = scene_with(ParticleKind::Smoke, vec3(f32::NAN, 0.0, 0.0));
        scene.particles.push(Particle {
            size: 0.0,
            velocity: Vec3::ZERO,
            ..scene.particles[0]
        });
        scene.beams.push(Beam {
            from: Vec3::ONE,
            to: Vec3::ONE,
            from_radius: 0.1,
            to_radius: 0.2,
            color: Vec3::ONE,
        });
        assert!(collected(&scene).is_empty());
    }

    #[test]
    fn beam_quad_spans_both_ends() {
        let mut scene = scene_with(ParticleKind::Glow, Vec3::ZERO);
        scene.particles.clear();
        scene.beams.push(Beam {
            from: Vec3::ZERO,
            to: vec3(2.0, 0.0, 0.0),
            from_radius: 0.1,
            to_radius: 0.4,
            color: Vec3::ONE,
        });
        let s = collected(&scene)[0];
        assert_eq!(s.centre_kind[..3], [1.0, 0.0, 0.0]);
        assert_eq!(s.axis_u_seed[0], 1.0);
        assert!((s.axis_v_extra[3] - 0.25).abs() < 1e-6);
        assert!((s.axis_v_extra[1].abs() - 0.4 * BEAM_MARGIN).abs() < 1e-6);
    }
}
