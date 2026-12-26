//! Ropes, drive belts and electric cables, assembled every frame from short
//! prebuilt pieces, and the phases that make gear teeth interlock.

use crate::kit::{Curve, Path, SweepOptions, at, rot_y, rot_z};
use crate::materials;
use crate::model::{Emit, Library, Mesh};
use crate::parts::teeth;
use glam::{Mat4, Vec2, Vec3};
use pf_core::edit::{MESH_TOLERANCE, mesh_distance};
use pf_core::{LinkKind, LinkView, PartView, shape};
use pf_scene::Instance;
use std::f32::consts::{PI, TAU};

/// Depth of the middle of every drive belt.
pub const BELT_Z: f32 = 0.36;
/// Width of drive belts, along `z`.
pub const BELT_WIDTH: f32 = 0.08;
/// Depth of electric cables, in front of the machines.
pub const WIRE_Z: f32 = 0.47;

const ROPE_RADIUS: f32 = 0.03;
/// A third of the rope's lay: shifted by this length a rope looks the same,
/// so pieces of any multiple of it join up.
const ROPE_STEP: f32 = 0.055;
const WIRE_RADIUS: f32 = 0.0205;
const WIRE_STEP: f32 = 0.06;
/// Steps covered by a piece in the straight runs.
const LONG: usize = 4;

const BELT_THICKNESS: f32 = 0.028;
/// Angle covered by one belt piece on a pulley.
const BELT_ARC: f32 = PI / 12.0;
/// Desired distance between the ribs of a belt and the most it may have.
const RIB_PITCH: f32 = 0.1;
const MAX_RIBS: f32 = 160.0;
/// Every so many ribs one is painted, to make the motion readable.
const RIBS_PER_MARK: usize = 6;

/// Pieces of a flexible line that differ only in length.
struct Pieces {
    step: f32,
    short: Mesh,
    long: Mesh,
}

impl Pieces {
    fn build(
        library: &mut Library,
        step: f32,
        piece: impl Fn(&mut Library, usize) -> Mesh,
    ) -> Self {
        Self {
            step,
            short: piece(library, 1),
            long: piece(library, LONG),
        }
    }

    /// Covers a polyline with pieces laid end to end, starting at its first
    /// point. The last one overlaps its predecessor to end at the last point.
    /// `each` receives every instance and its distance from the start.
    fn lay(&self, line: &Line, z: f32, out: &mut Emit, mut each: impl FnMut(&mut Instance, f32)) {
        let total = line.length();
        let mut s = 0.0;
        while s < total - 1e-4 {
            let end = s + self.step * LONG as f32;
            let (steps, end) = if end <= total && line.is_straight(s, end, self.step * 0.03) {
                (LONG, end)
            } else {
                (1, s + self.step)
            };
            let end = end.min(total);
            let start = (end - self.step * steps as f32).max(0.0);
            let (a, b) = (line.at(start), line.at(end));
            let direction = (b - a).normalize_or(Vec2::X);
            let middle = b - direction * (self.step * steps as f32 * 0.5);
            let mesh = if steps == 1 { self.short } else { self.long };
            let place = Mat4::from_translation(middle.extend(z)) * heading(direction);
            each(out.push(mesh.id, place), (start + end) * 0.5);
            s = end;
        }
    }
}

/// Rotation about `z` that turns `+x` into `direction`.
fn heading(direction: Vec2) -> Mat4 {
    rot_z(direction.to_angle())
}

/// A polyline with arc length parametrisation.
struct Line<'a> {
    points: &'a [Vec2],
    along: Vec<f32>,
}

impl<'a> Line<'a> {
    /// `None` if there is nothing to draw.
    fn new(points: &'a [Vec2]) -> Option<Self> {
        if points.iter().any(|p| !p.is_finite()) {
            return None;
        }
        let mut along = Vec::with_capacity(points.len());
        let mut total = 0.0;
        for (i, p) in points.iter().enumerate() {
            total += if i == 0 {
                0.0
            } else {
                p.distance(points[i - 1])
            };
            along.push(total);
        }
        (total > 1e-3).then_some(Self { points, along })
    }

    fn length(&self) -> f32 {
        self.along[self.along.len() - 1]
    }

    fn at(&self, s: f32) -> Vec2 {
        let next = self
            .along
            .partition_point(|&a| a < s)
            .clamp(1, self.points.len() - 1);
        let (from, to) = (self.along[next - 1], self.along[next]);
        let t = if to > from {
            ((s - from) / (to - from)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.points[next - 1].lerp(self.points[next], t)
    }

    /// Whether the line stays within `tolerance` of its chord from `s` to `e`.
    fn is_straight(&self, s: f32, e: f32, tolerance: f32) -> bool {
        let (a, b) = (self.at(s), self.at(e));
        let chord = b - a;
        let length = chord.length();
        if length < 1e-5 {
            return false;
        }
        let first = self.along.partition_point(|&x| x <= s);
        let last = self.along.partition_point(|&x| x < e);
        self.points[first..last.max(first)]
            .iter()
            .all(|&p| (chord.perp_dot(p - a) / length).abs() <= tolerance)
    }
}

/// An open belt around two pulleys: tangents and arcs, walked
/// counter-clockwise starting where it leaves the first pulley.
struct Loop {
    centers: [Vec2; 2],
    radii: [f32; 2],
    /// Heading of the first straight run.
    start: f32,
    /// Angle wrapped around each pulley.
    wrap: [f32; 2],
    straight: f32,
}

impl Loop {
    fn new(centers: [Vec2; 2], radii: [f32; 2]) -> Option<Self> {
        let axis = centers[1] - centers[0];
        let distance = axis.length();
        let slope = (radii[1] - radii[0]) / distance;
        if !distance.is_finite() || slope.is_nan() || slope.abs() >= 1.0 {
            return None;
        }
        let lean = slope.asin();
        // The first run is the lower one seen along the axis, so that the walk
        // turns left around both pulleys.
        Some(Self {
            centers,
            radii,
            start: axis.to_angle() - lean,
            wrap: [PI - 2.0 * lean, PI + 2.0 * lean],
            straight: distance * lean.cos(),
        })
    }

    /// Lengths of the first run, the second pulley's arc, the way back and the
    /// first pulley's arc.
    fn spans(&self) -> [f32; 4] {
        let arc = |i: usize| self.wrap[i] * self.radii[i];
        [self.straight, arc(1), self.straight, arc(0)]
    }

    fn length(&self) -> f32 {
        self.spans().iter().sum()
    }

    /// Point on a pulley's rim where the outward direction has angle `a`.
    fn rim(&self, pulley: usize, a: f32) -> Vec2 {
        self.centers[pulley] + Vec2::from_angle(a) * self.radii[pulley]
    }

    /// Position and heading after walking `s` along the inner side.
    fn at(&self, s: f32) -> (Vec2, f32) {
        let [run, far, _, _] = self.spans();
        let mut s = s.rem_euclid(self.length());
        let out = self.start - PI / 2.0;
        if s < run {
            return (
                self.rim(0, out) + Vec2::from_angle(self.start) * s,
                self.start,
            );
        }
        s -= run;
        if s < far {
            let turned = s / self.radii[1];
            return (self.rim(1, out + turned), self.start + turned);
        }
        s -= far;
        let back = self.start + self.wrap[1];
        let out = back - PI / 2.0;
        if s < run {
            return (self.rim(1, out) + Vec2::from_angle(back) * s, back);
        }
        let turned = (s - run) / self.radii[0];
        (self.rim(0, out + turned), back + turned)
    }
}

/// Prebuilt pieces of all links.
pub struct LinkModels {
    rope: Pieces,
    knot: Mesh,
    wire: Pieces,
    plug: Mesh,
    /// Straight belt of one metre, stretched to fit: its canvas is plain.
    belt: Mesh,
    /// Belt on a pulley of the standard radius.
    belt_arc: Mesh,
    rib: Mesh,
    mark: Mesh,
}

impl LinkModels {
    pub fn build(library: &mut Library) -> Self {
        let hemp = materials::rope(0xD9B98A);
        let rope = Pieces::build(library, ROPE_STEP, |library, steps| {
            library.mesh(|b| {
                b.material(hemp);
                // A little longer than its share so that bends show no gaps.
                let stretch = 1.0 + 0.16 / steps as f32;
                let length = ROPE_STEP * steps as f32 * stretch;
                let turns = steps as f32 / 3.0 * stretch;
                b.rope(ROPE_RADIUS, length, turns, 5 * steps + 1, 8);
            })
        });
        let knot = library.mesh(|b| {
            b.material(hemp);
            // An eye around the socket, closed by three tight turns.
            let eye = Path::closed((0..20).map(|i| {
                let (s, c) = (TAU * i as f32 / 20.0).sin_cos();
                Vec3::new(0.012 + 0.052 * c, 0.043 * s, 0.0)
            }));
            b.tube(&eye, ROPE_RADIUS * 0.72, 8);
            b.place(at(0.105, 0.0, 0.0) * rot_y(PI / 2.0), |b| {
                let mark = b.mark();
                b.spring(0.053, 0.0165, 0.108, 3.0, 8);
                b.repaint(mark, |p, _, paint| {
                    paint.light = if p.y.hypot(p.z) < 0.035 { 0.35 } else { 1.0 };
                });
            });
            // The loose end.
            let tail = Path::bent(
                &[
                    (Vec3::new(0.055, -0.03, 0.02), 0.0),
                    (Vec3::new(0.10, -0.075, 0.03), 0.03),
                    (Vec3::new(0.155, -0.09, 0.02), 0.0),
                ],
                false,
                4,
            );
            b.tube(&tail, 0.015, 7);
        });
        let cable = materials::cable(0xE0561C);
        let wire = Pieces::build(library, WIRE_STEP, |library, steps| {
            library.mesh(|b| {
                b.material(cable);
                b.place(rot_y(PI / 2.0), |b| {
                    b.capsule(
                        WIRE_RADIUS,
                        WIRE_STEP * steps as f32 + 1.6 * WIRE_RADIUS,
                        2,
                        10,
                    );
                });
            })
        });
        let plug = library.mesh(plug);
        let canvas = materials::matte(0xCDBE9E);
        let belt = library.mesh(|b| {
            b.material(canvas);
            let section = Curve::rect(BELT_WIDTH, BELT_THICKNESS, 0.004);
            b.place(at(0.0, -BELT_THICKNESS * 0.5, 0.0), |b| {
                b.sweep(
                    &section,
                    &Path::open([Vec3::ZERO, Vec3::X]),
                    SweepOptions::default(),
                );
            });
        });
        let belt_arc = library.mesh(|b| {
            b.material(canvas);
            // Slightly longer than its share, starting at the lowest point.
            let r = shape::BELT_RADIUS;
            let profile = Curve::polygon(&[
                (r, -BELT_WIDTH * 0.5, 0.004),
                (r + BELT_THICKNESS, -BELT_WIDTH * 0.5, 0.004),
                (r + BELT_THICKNESS, BELT_WIDTH * 0.5, 0.004),
                (r, BELT_WIDTH * 0.5, 0.004),
            ]);
            b.lathe_arc(&profile, 3, -PI / 2.0 - 0.01, -PI / 2.0 + BELT_ARC + 0.01);
        });
        let mut rib = |hex: u32| {
            library.mesh(|b| {
                b.material(materials::matte(hex));
                b.place(at(0.0, -BELT_THICKNESS * 1.2, 0.0), |b| {
                    let size = Vec3::new(0.034, BELT_THICKNESS * 1.1, BELT_WIDTH * 0.96);
                    b.rounded_box(size, 0.007, 2);
                });
            })
        };
        let (rib, mark) = (rib(0x3A322B), rib(0xE2561E));
        Self {
            rope,
            knot,
            wire,
            plug,
            belt,
            belt_arc,
            rib,
            mark,
        }
    }

    pub fn emit(&self, view: &LinkView, out: &mut Emit) {
        match view.kind {
            LinkKind::Rope => self.emit_rope(view, out),
            LinkKind::Wire => self.emit_wire(view, out),
            LinkKind::Belt => self.emit_belt(view, out),
        }
    }

    fn emit_rope(&self, view: &LinkView, out: &mut Emit) {
        let Some(line) = Line::new(&view.points) else {
            return;
        };
        self.rope.lay(&line, 0.0, out, |_, _| ());
        let total = line.length();
        // Both knots point along the rope as it leaves the socket.
        let near = 0.16f32.min(total * 0.5);
        for (end, towards) in [(0.0, near), (total, total - near)] {
            let p = line.at(end);
            let direction = (line.at(towards) - p).normalize_or(Vec2::NEG_Y);
            out.push(
                self.knot.id,
                Mat4::from_translation(p.extend(0.0)) * heading(direction),
            );
        }
    }

    fn emit_wire(&self, view: &LinkView, out: &mut Emit) {
        let Some(line) = Line::new(&view.points) else {
            return;
        };
        let live = view.state.clamp(0.0, 1.0);
        let time = out.time;
        self.wire.lay(&line, WIRE_Z, out, |instance, s| {
            // Pulses of light run along a live cable.
            let wave = 0.5 + 0.5 * (s * 5.0 - time * 7.0).sin();
            instance.glow = live * (0.25 + 0.75 * wave.powi(3));
        });
        let total = line.length();
        let near = 0.12f32.min(total * 0.5);
        for (end, towards) in [(0.0, near), (total, total - near)] {
            let p = line.at(end);
            let direction = (line.at(towards) - p).normalize_or(Vec2::NEG_Y);
            let place = Mat4::from_translation(p.extend(WIRE_Z)) * heading(direction);
            out.push(self.plug.id, place).glow = live;
        }
    }

    fn emit_belt(&self, view: &LinkView, out: &mut Emit) {
        let &[a, b] = view.points.as_slice() else {
            return;
        };
        let radii = view.radii.map(|r| r.max(0.02));
        let Some(path) = Loop::new([a, b], radii) else {
            return;
        };
        let place = |p: Vec2| Mat4::from_translation(p.extend(BELT_Z));
        let [run, far, ..] = path.spans();
        for s in [0.0, run + far] {
            // The end points belong to the arcs, so ask just inside the run.
            let (_, angle) = path.at(s + run * 0.5);
            let (middle, _) = path.at(s + run * 0.5);
            let start = middle - Vec2::from_angle(angle) * (run * 0.5);
            let stretch = Mat4::from_scale(Vec3::new(run, 1.0, 1.0));
            out.push(self.belt.id, place(start) * rot_z(angle) * stretch);
        }
        for (pulley, first) in [(1, path.start), (0, path.start + path.wrap[1])] {
            let count = (path.wrap[pulley] / BELT_ARC - 0.02).ceil().max(1.0);
            // Pieces overlap a little when the wrap is not a multiple of them.
            let step = (path.wrap[pulley] - BELT_ARC) / (count - 1.0).max(1.0);
            let scale = path.radii[pulley] / shape::BELT_RADIUS;
            for i in 0..count as usize {
                let turn = rot_z(first + step * i as f32);
                let size = Mat4::from_scale(Vec3::new(scale, scale, 1.0));
                out.push(self.belt_arc.id, place(path.centers[pulley]) * turn * size);
            }
        }
        let length = path.length();
        // Whole groups of ribs, so that the marks are evenly spaced.
        let groups = (length / (RIB_PITCH * RIBS_PER_MARK as f32)).round();
        let ribs =
            groups.clamp(1.0, (MAX_RIBS / RIBS_PER_MARK as f32).floor()) as usize * RIBS_PER_MARK;
        for i in 0..ribs {
            let (p, angle) = path.at(view.state + length * i as f32 / ribs as f32);
            let mesh = if i % RIBS_PER_MARK == 0 {
                self.mark
            } else {
                self.rib
            };
            out.push(mesh.id, place(p) * rot_z(angle));
        }
    }
}

/// Round plug on a socket facing the viewer; the cable leaves along `+x`
/// through a ribbed sleeve. The origin is on the cable, in front of the
/// socket.
fn plug(b: &mut crate::kit::MeshBuilder) {
    b.material(materials::plastic(0x26272B));
    let body = Curve::open(&[
        (0.066, -0.225, 0.0),
        (0.066, -0.015, 0.012),
        (0.058, -0.015, 0.004),
        (0.050, 0.030, 0.014),
        (0.0, 0.030, 0.0),
    ]);
    b.lathe(&body, 28);
    b.place(rot_y(PI / 2.0), |b| {
        let mut sleeve = vec![(0.0, 0.03, 0.0), (0.034, 0.03, 0.0)];
        for i in 0..5 {
            let (z, r) = (0.062 + 0.017 * i as f32, 0.033 - 0.0022 * i as f32);
            sleeve.extend([
                (r, z, 0.003),
                (r - 0.007, z + 0.002, 0.0),
                (r - 0.007, z + 0.007, 0.0),
            ]);
            sleeve.push((r - 0.002, z + 0.009, 0.003));
        }
        sleeve.extend([(0.022, 0.15, 0.003), (0.0, 0.15, 0.0)]);
        b.lathe(&Curve::open(&sleeve), 16);
    });
    // Neon window that shows whether there is power.
    b.material(materials::lamp(0xFF7A1A, 5.0));
    b.place(at(0.0, 0.0, 0.028), |b| b.dome(0.017, 0.009, 3, 14));
}

/// Extra rotation of every part, in the order of `views`, that makes the
/// teeth of meshed gears interlock. It depends only on where the gears are,
/// so it stays the same while they turn.
pub fn gear_phases(views: &[PartView]) -> Vec<f32> {
    let mut phases = vec![0.0; views.len()];
    let gears: Vec<(usize, u32)> = views
        .iter()
        .enumerate()
        .map(|(i, v)| (i, teeth(v.kind)))
        .filter(|&(_, teeth)| teeth > 0)
        .collect();
    let mut done = vec![false; gears.len()];
    for start in 0..gears.len() {
        if done[start] {
            continue;
        }
        done[start] = true;
        let mut open = vec![start];
        while let Some(a) = open.pop() {
            let (i, teeth_a) = gears[a];
            for b in 0..gears.len() {
                let (j, teeth_b) = gears[b];
                let gap = views[j].pos - views[i].pos;
                let meshed = mesh_distance(views[i].kind, views[j].kind)
                    .is_some_and(|d| (gap.length() - d).abs() <= MESH_TOLERANCE);
                if done[b] || !meshed {
                    continue;
                }
                done[b] = true;
                open.push(b);
                // Seen from its own gear, the line between the centres lies a
                // certain fraction of a tooth after a tooth. A tooth of one
                // gear faces a gap of the other when both add up to a half.
                let line = gap.to_angle();
                let share = (line - phases[i]) * teeth_a as f32 / TAU;
                let pitch = TAU / teeth_b as f32;
                let phase = line + PI - (0.5 - share) * pitch;
                phases[j] = phase - (phase / pitch).round() * pitch;
            }
        }
    }
    phases
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{PartId, PartKind};
    use pf_scene::{Camera, Scene};

    fn emit(view: &LinkView) -> (Vec<Instance>, LinkModels) {
        let models = LinkModels::build(&mut Library::default());
        let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 10.0, 0.5));
        models.emit(view, &mut Emit::new(&mut scene, 0.0));
        (scene.instances, models)
    }

    fn view(kind: LinkKind, points: Vec<Vec2>, state: f32) -> LinkView {
        LinkView {
            kind,
            points,
            radii: [shape::BELT_RADIUS; 2],
            state,
        }
    }

    #[test]
    fn rope_pieces_cover_the_line() {
        // Up, over a wheel and down again.
        let mut points = vec![Vec2::new(-0.35, 0.0), Vec2::new(-0.35, 2.0)];
        points.extend(
            (0..=16)
                .map(|i| Vec2::new(0.0, 2.0) + Vec2::from_angle(PI - PI * i as f32 / 16.0) * 0.35),
        );
        points.push(Vec2::new(0.35, 0.71));
        let line_length = Line::new(&points).unwrap().length();
        let (instances, models) = emit(&view(LinkKind::Rope, points.clone(), 1.0));
        let length = |i: &Instance| match i.mesh {
            id if id == models.rope.short.id => ROPE_STEP,
            id if id == models.rope.long.id => ROPE_STEP * LONG as f32,
            _ => 0.0,
        };
        let covered: f32 = instances.iter().map(length).sum();
        assert!(
            (covered - line_length).abs() < ROPE_STEP,
            "{covered} of {line_length}"
        );
        assert!(instances.len() < 60, "{} instances", instances.len());
        // Neighbouring pieces touch.
        let ends: Vec<[Vec3; 2]> = instances
            .iter()
            .filter(|i| length(i) > 0.0)
            .map(|i| [-0.5, 0.5].map(|e| i.transform.transform_point3(Vec3::X * e * length(i))))
            .collect();
        for pair in ends.windows(2) {
            assert!(pair[0][1].distance(pair[1][0]) < ROPE_STEP + 1e-3);
        }
        let last = ends[ends.len() - 1][1].truncate();
        assert!(last.distance(points[points.len() - 1]) < 1e-3);
    }

    #[test]
    fn degenerate_links_draw_nothing() {
        let same = Vec2::splat(1.0);
        for kind in [LinkKind::Rope, LinkKind::Wire, LinkKind::Belt] {
            for points in [
                vec![],
                vec![same],
                vec![same, same],
                vec![same, Vec2::splat(f32::NAN)],
            ] {
                assert!(emit(&view(kind, points, 0.0)).0.is_empty());
            }
        }
    }

    #[test]
    fn belts_run_around_both_pulleys() {
        for radii in [[0.18, 0.18], [0.1, 0.4], [0.3, 0.2]] {
            let path = Loop::new([Vec2::new(1.0, 1.0), Vec2::new(3.0, 2.0)], radii).unwrap();
            let steps = 4000;
            let step = path.length() / steps as f32;
            for i in 0..steps {
                let (p, angle) = path.at(step * i as f32);
                let (q, _) = path.at(step * (i + 1) as f32);
                assert!(
                    (p.distance(q) - step).abs() < step * 0.02,
                    "jump at {i} with {radii:?}"
                );
                let ahead = (q - p).normalize().dot(Vec2::from_angle(angle));
                assert!(ahead > 0.999, "wrong heading at {i} with {radii:?}");
                for (c, r) in path.centers.iter().zip(radii) {
                    assert!(p.distance(*c) > r - 1e-3, "inside a pulley at {i}");
                }
            }
        }
    }

    #[test]
    fn belt_travel_moves_the_ribs_with_the_pulley() {
        let points = vec![Vec2::ZERO, Vec2::new(3.0, 0.0)];
        let turn = 0.1;
        let travel = turn * shape::BELT_RADIUS;
        let (before, models) = emit(&view(LinkKind::Belt, points.clone(), 0.0));
        let (after, _) = emit(&view(LinkKind::Belt, points, travel));
        let ribs = |list: &[Instance]| -> Vec<Vec2> {
            list.iter()
                .filter(|i| i.mesh == models.rib.id || i.mesh == models.mark.id)
                .map(|i| i.transform.w_axis.truncate().truncate())
                .collect()
        };
        let mut on_pulley = 0;
        for (a, b) in ribs(&before).into_iter().zip(ribs(&after)) {
            // Counter-clockwise on the first pulley's far side.
            if a.x < -0.02 && b.x < -0.02 {
                assert!(Vec2::from_angle(turn).rotate(a).distance(b) < 1e-3);
                on_pulley += 1;
            }
        }
        assert!(on_pulley > 2);
    }

    #[test]
    fn meshed_teeth_face_gaps() {
        let gear = |kind, x: f32, y: f32| PartView {
            id: PartId(0),
            kind,
            pos: Vec2::new(x, y),
            angle: 0.0,
            flip: false,
            length: 1.0,
            spin: 0.0,
            power: 0.0,
            pose: 0.0,
            burning: false,
        };
        let up = Vec2::from_angle(0.7) * 0.9;
        let views = [
            gear(PartKind::LargeGear, 0.0, 0.0),
            gear(PartKind::Crate, 0.2, 0.0),
            gear(PartKind::SmallGear, 1.35, 0.0),
            gear(PartKind::SmallGear, 1.35 + up.x, up.y),
        ];
        let phases = gear_phases(&views);
        assert_eq!(phases[1], 0.0);
        for (a, b) in [(0, 2), (2, 3)] {
            let line = (views[b].pos - views[a].pos).to_angle();
            let share =
                |i: usize, angle: f32| (angle - phases[i]) * teeth(views[i].kind) as f32 / TAU;
            let sum = share(a, line) + share(b, line + PI);
            assert!(
                ((sum - 0.5) - (sum - 0.5).round()).abs() < 1e-3,
                "gears {a} and {b}: {sum}"
            );
        }
    }
}
