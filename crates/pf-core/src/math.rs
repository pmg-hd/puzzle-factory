//! Elementary functions that give the same bits on every platform.
//!
//! The standard library forwards trigonometry to the operating system, whose
//! results differ in the last digits. Those differences would grow into
//! different machine runs, so everything that feeds the simulation uses these.

use glam::Vec2;

/// Unit vector at `radians` from the `x` axis.
pub(crate) fn unit(radians: f32) -> Vec2 {
    Vec2::new(libm::cosf(radians), libm::sinf(radians))
}

/// Unit vector at `degrees`, exact for multiples of 90 degrees.
pub(crate) fn unit_deg(degrees: f32) -> Vec2 {
    let turn = degrees.rem_euclid(360.0);
    if turn == 0.0 {
        Vec2::X
    } else if turn == 90.0 {
        Vec2::Y
    } else if turn == 180.0 {
        Vec2::NEG_X
    } else if turn == 270.0 {
        Vec2::NEG_Y
    } else {
        unit(turn.to_radians())
    }
}

/// Rotates `v` by the angle of the unit vector `rot`.
pub(crate) fn rotate(rot: Vec2, v: Vec2) -> Vec2 {
    Vec2::new(rot.x * v.x - rot.y * v.y, rot.x * v.y + rot.y * v.x)
}

/// Rotates `v` by the opposite angle of the unit vector `rot`.
pub(crate) fn unrotate(rot: Vec2, v: Vec2) -> Vec2 {
    rotate(Vec2::new(rot.x, -rot.y), v)
}

/// `v` turned left by 90 degrees.
pub(crate) fn left(v: Vec2) -> Vec2 {
    Vec2::new(-v.y, v.x)
}

pub(crate) fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

/// Velocity of a point at `arm` from the centre of rotation.
pub(crate) fn spin_velocity(angular: f32, arm: Vec2) -> Vec2 {
    left(arm) * angular
}

/// Signed angle from `a` to `b` in `-pi..=pi`.
pub(crate) fn angle_between(a: Vec2, b: Vec2) -> f32 {
    libm::atan2f(cross(a, b), a.dot(b))
}

/// Moves `value` towards `target` by at most `step`.
pub(crate) fn approach(value: f32, target: f32, step: f32) -> f32 {
    value + (target - value).clamp(-step, step)
}

/// Distance between two segments; zero when they cross.
pub(crate) fn segment_distance(a: [Vec2; 2], b: [Vec2; 2]) -> f32 {
    if segment_crossing(a, b).is_some() {
        return 0.0;
    }
    point_segment_distance(a[0], b)
        .min(point_segment_distance(a[1], b))
        .min(point_segment_distance(b[0], a))
        .min(point_segment_distance(b[1], a))
}

pub(crate) fn point_segment_distance(p: Vec2, s: [Vec2; 2]) -> f32 {
    let d = s[1] - s[0];
    let len2 = d.length_squared();
    let t = if len2 > 0.0 {
        ((p - s[0]).dot(d) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(s[0] + d * t)
}

/// Point where two segments cross, if they do.
pub(crate) fn segment_crossing(a: [Vec2; 2], b: [Vec2; 2]) -> Option<Vec2> {
    let (da, db) = (a[1] - a[0], b[1] - b[0]);
    let det = cross(da, db);
    if det.abs() < 1e-9 {
        return None;
    }
    let offset = b[0] - a[0];
    let (t, u) = (cross(offset, db) / det, cross(offset, da) / det);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a[0] + da * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments() {
        let x = [Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0)];
        let y = [Vec2::new(0.0, -1.0), Vec2::new(0.0, 1.0)];
        assert_eq!(segment_crossing(x, y), Some(Vec2::ZERO));
        assert_eq!(segment_distance(x, y), 0.0);
        let far = [Vec2::new(2.0, 1.0), Vec2::new(2.0, 2.0)];
        assert!((segment_distance(x, far) - 2f32.sqrt()).abs() < 1e-6);
        let point = [Vec2::new(0.5, 0.5); 2];
        assert!((segment_distance(x, point) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn right_angles_are_exact() {
        assert_eq!(unit_deg(-90.0), Vec2::NEG_Y);
        assert_eq!(unit_deg(450.0), Vec2::Y);
        assert_eq!(rotate(Vec2::Y, Vec2::X), Vec2::Y);
        assert_eq!(unrotate(Vec2::Y, Vec2::Y), Vec2::X);
    }
}
