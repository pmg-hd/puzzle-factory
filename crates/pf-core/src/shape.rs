//! Physical shape of every part and the location of its working points.
//!
//! This is the single source of truth for collisions, placement rules and
//! hit testing. Visual models should follow it so that contacts look right.
//! Everything is in the part's local frame: centred on the bounding box,
//! facing `+x`, not flipped and not rotated.

use crate::math::{rotate, unit, unit_deg};
use crate::part::PartKind;
use glam::Vec2;

const fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// Pivot of the seesaw plank.
pub const SEESAW_PIVOT: Vec2 = v(0.0, 0.35);
/// Largest plank angle in radians, reached when an end is down.
pub const SEESAW_TILT: f32 = 0.314;
/// Half length and half thickness of the plank.
pub const SEESAW_PLANK: Vec2 = v(1.95, 0.06);
/// Height above the plank of the lips that keep balls from rolling off.
pub const SEESAW_LIP: f32 = 0.12;

/// Radius of the pulley wheel; ropes run along its rim.
pub const PULLEY_RADIUS: f32 = 0.35;
/// Radius of the pulleys that drive belts run on, the same for every shaft.
pub const BELT_RADIUS: f32 = 0.18;
/// Radius of the conveyor's end rollers.
pub const CONVEYOR_RADIUS: f32 = 0.3;

/// Pitch radii of the gears.
pub const SMALL_GEAR_RADIUS: f32 = 0.45;
pub const LARGE_GEAR_RADIUS: f32 = 0.9;

/// Centre and radius of the fan's blades.
pub const FAN_HUB: Vec2 = v(0.0, 0.25);
pub const FAN_RADIUS: f32 = 0.5;

/// Light bulb of the desk lamp.
pub const LAMP_BULB: Vec2 = v(0.25, 0.2);
/// Where the flashlight's beam starts.
pub const FLASHLIGHT_LENS: Vec2 = v(0.6, 0.0);
/// Centre and radius of the magnifier's lens, which is seen edge-on.
pub const MAGNIFIER_LENS: Vec2 = v(0.0, 0.35);
pub const MAGNIFIER_RADIUS: f32 = 0.35;

/// Direction in degrees along which the mirror's plate lies, its half length and
/// its half thickness. Both broad sides reflect.
pub const MIRROR_ANGLE: f32 = 45.0;
pub const MIRROR_PLATE: Vec2 = v(0.5, 0.05);

/// Centre of the electromagnet's pole face, which looks along `-y`, and half its
/// width.
pub const MAGNET_POLE: Vec2 = v(0.0, -0.375);
pub const MAGNET_HALF_WIDTH: f32 = 0.5;
/// How far the electromagnet reaches from the centre of its face, up to the
/// surface of a thing, and by how many degrees to each side of straight ahead.
pub const MAGNET_REACH: f32 = 2.0;
pub const MAGNET_SPREAD: f32 = 60.0;

/// Right side of the lift's mast, which is `x = -0.75` to this.
pub const LIFT_MAST: f32 = -0.35;
/// How much the tray and the top of the mast fall towards the left, per metre.
/// Whatever lies on the tray leans on the mast and rolls or slides over it at
/// the top.
pub const LIFT_SLOPE: f32 = 0.0875;
/// Thickness of the tray at the mast.
pub const LIFT_TRAY: f32 = 0.05;
/// Height of the right edge of the mast's top above the upper end of the part.
pub const LIFT_CROWN: f32 = 0.035;

/// Eyes of the robot cat.
pub const CAT_EYES: Vec2 = v(0.3, 0.25);

/// Where the candle flame starts and how far up it burns things.
pub const CANDLE_WICK: Vec2 = v(0.0, 0.2);
pub const FLAME_HEIGHT: f32 = 0.35;

/// Elevation of the cannon barrel in degrees and the centre of its muzzle.
pub const CANNON_ELEVATION: f32 = 35.0;
pub const CANNON_PIVOT: Vec2 = v(-0.2, -0.1);
pub const CANNON_BARREL_FRONT: f32 = 0.92;
pub const CANNON_BARREL_BACK: f32 = 0.45;
pub const CANNON_BARREL_RADIUS: f32 = 0.2;

/// Bottom of the rocket's nozzle.
pub const ROCKET_NOZZLE: Vec2 = v(0.0, -0.65);

/// Centre and radius of the retracted boxing glove, and how far it extends.
pub const GLOVE_CENTER: Vec2 = v(0.42, -0.06);
pub const GLOVE_RADIUS: f32 = 0.28;
pub const GLOVE_REACH: f32 = 1.0;

/// Area between the scissors' blades: opposite corners.
pub const SCISSORS_CUT: [Vec2; 2] = [v(0.05, -0.28), v(0.6, 0.28)];

/// Space inside the goal basket and the bucket that counts as "inside":
/// opposite corners.
pub const BASKET_INSIDE: [Vec2; 2] = [v(-0.62, -0.47), v(0.62, 0.55)];
pub const BUCKET_INSIDE: [Vec2; 2] = [v(-0.42, -0.49), v(0.42, 0.2)];

/// Centre of the cannon's muzzle.
pub fn cannon_muzzle() -> Vec2 {
    CANNON_PIVOT + unit_deg(CANNON_ELEVATION) * CANNON_BARREL_FRONT
}

/// Where the tray of a lift of the given height is at the bottom: the edge of its
/// surface next to the mast.
pub fn lift_rest(height: f32) -> Vec2 {
    v(LIFT_MAST, -0.5 * height + LIFT_TRAY)
}

/// How far the tray of a lift of the given height rises: a little higher than
/// the mast.
pub fn lift_travel(height: f32) -> f32 {
    height - LIFT_TRAY + LIFT_CROWN + 0.01
}

/// The lift's tray relative to the point given by [`lift_rest`]. The low nose lets
/// things roll onto it from the floor.
pub fn lift_tray() -> Shape {
    Shape::Polygon(vec![
        v(0.01, -LIFT_TRAY),
        v(1.1, -LIFT_TRAY),
        v(1.1, -0.035),
        v(0.86, 0.86 * LIFT_SLOPE),
        v(0.01, 0.01 * LIFT_SLOPE),
    ])
}

/// Pitch radius of gears, `None` for anything else.
pub fn gear_radius(kind: PartKind) -> Option<f32> {
    match kind {
        PartKind::SmallGear => Some(SMALL_GEAR_RADIUS),
        PartKind::LargeGear => Some(LARGE_GEAR_RADIUS),
        _ => None,
    }
}

/// Tip of the fuse and how generously it catches fire around that point.
pub fn fuse(kind: PartKind) -> Option<(Vec2, f32)> {
    match kind {
        PartKind::Dynamite => Some((v(0.0, 0.4), 0.2)),
        PartKind::Rocket => Some((v(0.0, -0.65), 0.1)),
        PartKind::Cannon => Some((v(-0.85, 0.05), 0.05)),
        _ => None,
    }
}

/// A convex piece of a part.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Convex polygon, counter-clockwise.
    Polygon(Vec<Vec2>),
    Circle {
        center: Vec2,
        radius: f32,
    },
}

impl Shape {
    pub fn rect(min: Vec2, max: Vec2) -> Self {
        Shape::Polygon(vec![min, v(max.x, min.y), max, v(min.x, max.y)])
    }

    fn circle(x: f32, y: f32, radius: f32) -> Self {
        Shape::Circle {
            center: v(x, y),
            radius,
        }
    }

    /// Applies `f` to the points. `mirrored` tells that `f` reverses the
    /// winding order, which is then restored.
    pub fn map(&self, mirrored: bool, f: impl Fn(Vec2) -> Vec2) -> Self {
        match self {
            Shape::Polygon(points) => {
                let mut points: Vec<Vec2> = points.iter().map(|p| f(*p)).collect();
                if mirrored {
                    points.reverse();
                }
                Shape::Polygon(points)
            }
            Shape::Circle { center, radius } => Shape::Circle {
                center: f(*center),
                radius: *radius,
            },
        }
    }

    /// Smallest axis-aligned box around the shape.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        match self {
            Shape::Polygon(points) => points
                .iter()
                .fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(*p), hi.max(*p))
                }),
            Shape::Circle { center, radius } => (
                *center - Vec2::splat(*radius),
                *center + Vec2::splat(*radius),
            ),
        }
    }

    /// Distance from the surface, negative inside.
    pub fn signed_distance(&self, point: Vec2) -> f32 {
        match self {
            Shape::Circle { center, radius } => point.distance(*center) - radius,
            Shape::Polygon(points) => {
                let mut inside = f32::NEG_INFINITY;
                let mut outside = f32::INFINITY;
                for (a, b) in edges(points) {
                    let edge = b - a;
                    let normal = v(edge.y, -edge.x).normalize_or_zero();
                    inside = inside.max((point - a).dot(normal));
                    let t =
                        ((point - a).dot(edge) / edge.length_squared().max(1e-12)).clamp(0.0, 1.0);
                    outside = outside.min(point.distance(a + edge * t));
                }
                if inside > 0.0 { outside } else { inside }
            }
        }
    }

    /// How deep two shapes overlap; zero or negative when they do not.
    pub fn penetration(&self, other: &Shape) -> f32 {
        match (self, other) {
            (Shape::Circle { center, radius }, _) => radius - other.signed_distance(*center),
            (_, Shape::Circle { center, radius }) => radius - self.signed_distance(*center),
            (Shape::Polygon(a), Shape::Polygon(b)) => face_overlap(a, b).min(face_overlap(b, a)),
        }
    }

    pub fn area(&self) -> f32 {
        match self {
            Shape::Circle { radius, .. } => std::f32::consts::PI * radius * radius,
            Shape::Polygon(points) => {
                edges(points)
                    .map(|(a, b)| a.x * b.y - a.y * b.x)
                    .sum::<f32>()
                    * 0.5
            }
        }
    }
}

fn edges(points: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| (*a, *b))
}

/// Smallest overlap along the outward face normals of `a`.
fn face_overlap(a: &[Vec2], b: &[Vec2]) -> f32 {
    edges(a)
        .map(|(p, q)| {
            let normal = v(q.y - p.y, p.x - q.x).normalize_or_zero();
            let support = b
                .iter()
                .map(|c| (*c - p).dot(normal))
                .fold(f32::INFINITY, f32::min);
            -support
        })
        .fold(f32::INFINITY, f32::min)
}

/// What a piece of a part is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Plain solid body.
    Solid,
    /// Bouncy mat of the trampoline.
    Mat,
    /// Moving cap of the button.
    ButtonCap,
    /// Paddle of the switch: things pass through and flip it.
    Paddle,
    /// Trigger plate of the boxing glove.
    TriggerPlate,
    /// The boxing glove itself while retracted.
    Glove,
    /// Trigger handles of the scissors.
    Handles,
    /// Open blades of the scissors.
    Blades,
    /// Lens of the magnifier.
    Lens,
    /// Plank of the seesaw in its rest position.
    Plank,
    /// Tray of the lift at the bottom.
    Tray,
    /// Face of the electromagnet.
    Pole,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub shape: Shape,
    pub role: Role,
}

/// Pieces of the seesaw's plank relative to its pivot, when level.
pub fn seesaw_plank() -> Vec<Shape> {
    let Vec2 { x: hx, y: hy } = SEESAW_PLANK;
    vec![
        Shape::rect(v(-hx, -hy), v(hx, hy)),
        Shape::rect(v(-hx, hy), v(-hx + 0.08, hy + SEESAW_LIP)),
        Shape::rect(v(hx - 0.08, hy), v(hx, hy + SEESAW_LIP)),
    ]
}

/// The convex pieces that make up a part of the given length (`0.0` selects
/// the default length).
pub fn pieces(kind: PartKind, length: f32) -> Vec<Piece> {
    use PartKind::*;
    let half = kind.size_for(length) * 0.5;
    let whole = || Shape::rect(-half, half);
    let rect = |x0, y0, x1, y1| Shape::rect(v(x0, y0), v(x1, y1));
    let solid = |shapes: Vec<Shape>| -> Vec<Piece> {
        shapes
            .into_iter()
            .map(|shape| Piece {
                shape,
                role: Role::Solid,
            })
            .collect()
    };
    let with = |mut list: Vec<Piece>, role: Role, shapes: Vec<Shape>| -> Vec<Piece> {
        list.extend(shapes.into_iter().map(|shape| Piece { shape, role }));
        list
    };
    match kind {
        BowlingBall | Basketball | TennisBall | SteelBall => {
            solid(vec![Shape::circle(0.0, 0.0, half.x)])
        }
        // The knot and the string below the balloon are not solid.
        Balloon => solid(vec![Shape::circle(0.0, half.y - half.x, half.x)]),
        WoodPlank | BrickWall | SteelBeam | Motor | Generator | Outlet | Domino | Crate => {
            solid(vec![whole()])
        }
        Ramp => solid(vec![Shape::Polygon(vec![-half, v(half.x, -half.y), half])]),
        Pipe => solid(vec![
            rect(-half.x, half.y - 0.1, half.x, half.y),
            rect(-half.x, -half.y, half.x, -half.y + 0.1),
        ]),
        PipeElbow => {
            let mut shapes = arc_wall(-half, 1.5, 1.6);
            shapes.extend(arc_wall(-half, 0.4, 0.5));
            solid(shapes)
        }
        Trampoline => with(
            solid(vec![rect(-half.x, -half.y, half.x, 0.15)]),
            Role::Mat,
            vec![rect(-half.x + 0.05, 0.15, half.x - 0.05, half.y)],
        ),
        Seesaw => {
            let base = Shape::Polygon(vec![v(-0.45, -0.5), v(0.45, -0.5), v(0.0, 0.29)]);
            let tilt = unit(SEESAW_TILT);
            let plank = seesaw_plank()
                .iter()
                .map(|s| s.map(false, |p| SEESAW_PIVOT + rotate(tilt, p)))
                .collect();
            with(solid(vec![base]), Role::Plank, plank)
        }
        Conveyor => {
            // Belt around two rollers; the simulation uses an exact capsule.
            let r = CONVEYOR_RADIUS;
            let points = (0..=24)
                .map(|i| {
                    let side = if i <= 12 { 1.0 } else { -1.0 };
                    let angle = -90.0 + (i - i32::from(i > 12)) as f32 * 15.0;
                    v(side * (half.x - r), 0.0) + unit_deg(angle) * r
                })
                .collect();
            solid(vec![Shape::Polygon(points)])
        }
        Lift => {
            let mast = Shape::Polygon(vec![
                -half,
                v(LIFT_MAST, -half.y),
                v(LIFT_MAST, half.y + LIFT_CROWN),
                v(-half.x, half.y),
            ]);
            let rest = lift_rest(2.0 * half.y);
            let tray = lift_tray().map(false, |p| rest + p);
            with(solid(vec![mast]), Role::Tray, vec![tray])
        }
        SmallGear | LargeGear => solid(vec![Shape::circle(
            0.0,
            0.0,
            gear_radius(kind).unwrap_or(half.x),
        )]),
        HamsterWheel => solid(vec![
            Shape::circle(0.0, 0.1, 0.8),
            Shape::Polygon(vec![
                v(-0.55, -0.9),
                v(0.55, -0.9),
                v(0.3, -0.5),
                v(-0.3, -0.5),
            ]),
        ]),
        Windmill => solid(vec![Shape::circle(0.0, 0.0, 0.88)]),
        Switch => with(
            solid(vec![rect(-0.4, -0.5, 0.4, 0.12)]),
            Role::Paddle,
            vec![rect(-0.2, 0.12, 0.2, 0.5)],
        ),
        Button => with(
            solid(vec![rect(-0.45, -0.2, 0.45, 0.04)]),
            Role::ButtonCap,
            vec![Shape::Polygon(vec![
                v(-0.34, 0.04),
                v(0.34, 0.04),
                v(0.28, 0.2),
                v(-0.28, 0.2),
            ])],
        ),
        SolarPanel => solid(vec![Shape::Polygon(vec![
            v(-0.7, -0.4),
            v(0.7, -0.4),
            v(0.7, -0.25),
            v(-0.5, 0.4),
            v(-0.7, 0.4),
        ])]),
        Fan => solid(vec![
            Shape::circle(FAN_HUB.x, FAN_HUB.y, FAN_RADIUS),
            rect(-0.08, -0.65, 0.08, -0.2),
            rect(-0.4, -0.75, 0.4, -0.62),
        ]),
        Lamp => solid(vec![
            rect(-0.42, -0.6, 0.12, -0.5),
            Shape::Polygon(vec![
                v(-0.2, -0.5),
                v(-0.1, -0.5),
                v(0.05, 0.4),
                v(-0.05, 0.4),
            ]),
            Shape::Polygon(vec![
                v(-0.1, 0.35),
                v(0.05, 0.12),
                v(0.45, 0.12),
                v(0.25, 0.6),
                v(0.0, 0.6),
            ]),
        ]),
        Flashlight => solid(vec![
            rect(-0.6, -0.17, 0.3, 0.17),
            Shape::Polygon(vec![
                v(0.3, -0.17),
                v(0.42, -0.25),
                v(0.6, -0.25),
                v(0.6, 0.25),
                v(0.42, 0.25),
                v(0.3, 0.17),
            ]),
        ]),
        Magnifier => with(
            solid(vec![
                rect(-0.3, -0.7, 0.3, -0.6),
                rect(-0.05, -0.6, 0.05, 0.0),
            ]),
            Role::Lens,
            vec![rect(-0.06, 0.0, 0.06, 0.7)],
        ),
        Mirror => {
            let along = unit_deg(MIRROR_ANGLE);
            let plate = Shape::rect(-MIRROR_PLATE, MIRROR_PLATE);
            solid(vec![plate.map(false, |p| rotate(along, p))])
        }
        Electromagnet => with(
            solid(vec![
                rect(-0.2, 0.25, 0.2, 0.375),
                rect(-0.4, -0.2, 0.4, 0.25),
            ]),
            Role::Pole,
            vec![rect(-MAGNET_HALF_WIDTH, -0.375, MAGNET_HALF_WIDTH, -0.2)],
        ),
        Timer => solid(vec![
            Shape::circle(0.0, 0.05, 0.45),
            rect(-0.35, -0.5, 0.35, -0.2),
        ]),
        Candle => solid(vec![
            rect(-0.2, -0.45, 0.2, -0.35),
            rect(-0.12, -0.35, 0.12, 0.12),
        ]),
        Dynamite => solid(vec![rect(-0.3, -0.45, 0.3, 0.25)]),
        Rocket => solid(vec![Shape::Polygon(vec![
            v(-0.25, -0.7),
            v(0.25, -0.7),
            v(0.25, -0.45),
            v(0.16, 0.35),
            v(0.0, 0.7),
            v(-0.16, 0.35),
            v(-0.25, -0.45),
        ])]),
        Cannon => {
            let along = unit_deg(CANNON_ELEVATION);
            let (back, front, r) = (
                -CANNON_BARREL_BACK,
                CANNON_BARREL_FRONT,
                CANNON_BARREL_RADIUS,
            );
            let barrel = rect(back, -r, front, r).map(false, |p| CANNON_PIVOT + rotate(along, p));
            solid(vec![
                barrel,
                Shape::circle(-0.2, -0.3, 0.3),
                Shape::Polygon(vec![
                    v(-0.7, -0.6),
                    v(0.3, -0.6),
                    v(0.1, -0.25),
                    v(-0.5, -0.25),
                ]),
            ])
        }
        Hook => solid(vec![Shape::circle(0.0, 0.05, 0.14)]),
        Pulley => solid(vec![Shape::circle(0.0, -0.1, PULLEY_RADIUS)]),
        Bucket => solid(vec![
            rect(-0.46, -0.55, 0.46, -0.49),
            Shape::Polygon(vec![
                v(-0.46, -0.55),
                v(-0.4, -0.49),
                v(-0.44, 0.2),
                v(-0.5, 0.2),
            ]),
            Shape::Polygon(vec![
                v(0.46, -0.55),
                v(0.5, 0.2),
                v(0.44, 0.2),
                v(0.4, -0.49),
            ]),
        ]),
        Weight => solid(vec![Shape::Polygon(vec![
            v(-0.34, -0.4),
            v(0.34, -0.4),
            v(0.3, 0.2),
            v(0.1, 0.3),
            v(-0.1, 0.3),
            v(-0.3, 0.2),
        ])]),
        Scissors => {
            let list = with(
                Vec::new(),
                Role::Handles,
                vec![Shape::Polygon(vec![
                    v(-0.6, -0.32),
                    v(-0.3, -0.38),
                    v(0.0, -0.06),
                    v(0.0, 0.06),
                    v(-0.3, 0.38),
                    v(-0.6, 0.32),
                ])],
            );
            with(
                list,
                Role::Blades,
                vec![
                    Shape::Polygon(vec![
                        v(0.0, -0.06),
                        v(0.6, 0.27),
                        v(0.58, 0.35),
                        v(0.0, 0.06),
                    ]),
                    Shape::Polygon(vec![
                        v(0.0, -0.06),
                        v(0.58, -0.35),
                        v(0.6, -0.27),
                        v(0.0, 0.06),
                    ]),
                ],
            )
        }
        BoxingGlove => {
            let list = with(
                solid(vec![rect(-0.7, -0.4, 0.18, 0.28)]),
                Role::TriggerPlate,
                vec![rect(-0.58, 0.28, 0.08, 0.4)],
            );
            with(
                list,
                Role::Glove,
                vec![Shape::circle(GLOVE_CENTER.x, GLOVE_CENTER.y, GLOVE_RADIUS)],
            )
        }
        Tacks => solid(vec![whole()]),
        ToyMouse => solid(vec![Shape::Polygon(vec![
            v(-0.3, -0.225),
            v(0.3, -0.225),
            v(0.4, -0.1),
            v(0.22, 0.17),
            v(0.08, 0.225),
            v(-0.08, 0.225),
            v(-0.22, 0.17),
            v(-0.4, -0.1),
        ])]),
        // The same to both sides, as it turns around while it runs. Its wheels reach
        // around the lower corners and climb ramps and low steps, and its face is high
        // enough to topple dominoes.
        RobotCat => solid(vec![Shape::Polygon(vec![
            v(-0.36, -0.45),
            v(0.36, -0.45),
            v(0.5, -0.33),
            v(0.5, 0.22),
            v(0.4, 0.4),
            v(0.3, 0.45),
            v(-0.3, 0.45),
            v(-0.4, 0.4),
            v(-0.5, 0.22),
            v(-0.5, -0.33),
        ])]),
        Bell => solid(vec![
            Shape::Polygon(vec![
                v(-0.4, -0.4),
                v(0.4, -0.4),
                v(0.27, 0.05),
                v(0.12, 0.3),
                v(-0.12, 0.3),
                v(-0.27, 0.05),
            ]),
            rect(-0.06, 0.3, 0.06, 0.5),
        ]),
        Basket => solid(vec![
            rect(-0.6, -0.55, 0.6, -0.47),
            Shape::Polygon(vec![
                v(-0.6, -0.55),
                v(-0.52, -0.47),
                v(-0.62, 0.55),
                v(-0.7, 0.55),
            ]),
            Shape::Polygon(vec![
                v(0.6, -0.55),
                v(0.7, 0.55),
                v(0.62, 0.55),
                v(0.52, -0.47),
            ]),
        ]),
    }
}

/// Area in which a click selects the part. Openings count as part of it.
pub(crate) fn touch_area(kind: PartKind, length: f32) -> Vec<Shape> {
    use PartKind::*;
    match kind {
        BowlingBall | Basketball | TennisBall | SteelBall | WoodPlank | BrickWall | SteelBeam
        | Ramp | Seesaw | Conveyor | SmallGear | LargeGear | Windmill | Domino | Crate => {
            pieces(kind, length).into_iter().map(|p| p.shape).collect()
        }
        PipeElbow => arc_wall(kind.size_for(length) * -0.5, 0.4, 1.6),
        // Not the shaft above the tray, where other things may be.
        Lift | Mirror => pieces(kind, length).into_iter().map(|p| p.shape).collect(),
        _ => {
            let half = kind.size_for(length) * 0.5;
            vec![Shape::rect(-half, half)]
        }
    }
}

/// Quarter ring from `+x` to `+y` around `center`, as convex blocks.
fn arc_wall(center: Vec2, inner: f32, outer: f32) -> Vec<Shape> {
    const STEPS: usize = 10;
    let at = |i: usize, r: f32| center + unit_deg(90.0 * i as f32 / STEPS as f32) * r;
    (0..STEPS)
        .map(|i| {
            Shape::Polygon(vec![
                at(i, inner),
                at(i, outer),
                at(i + 1, outer),
                at(i + 1, inner),
            ])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_are_convex_and_inside_the_bounding_box() {
        for kind in PartKind::all() {
            let half = kind.def().size * 0.5 + Vec2::splat(0.011);
            let pieces = pieces(kind, 0.0);
            assert!(!pieces.is_empty());
            for piece in pieces {
                assert!(
                    piece.shape.area() > 1e-4,
                    "{kind:?} has a flat or clockwise piece"
                );
                let (lo, hi) = piece.shape.bounds();
                // The seesaw's high end rises above its box, and the lift's mast
                // is not quite level.
                if piece.role != Role::Plank {
                    let crown = if kind == PartKind::Lift {
                        LIFT_CROWN
                    } else {
                        0.0
                    };
                    assert!(
                        lo.cmpge(-half).all() && hi.cmple(half + v(0.0, crown)).all(),
                        "{kind:?} {piece:?}"
                    );
                }
                if let Shape::Polygon(points) = &piece.shape {
                    let n = points.len();
                    for i in 0..n {
                        let (a, b, c) = (points[i], points[(i + 1) % n], points[(i + 2) % n]);
                        assert!(
                            (b - a).perp_dot(c - b) > -1e-5,
                            "{kind:?} is concave at {b}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn distances() {
        let unit = Shape::rect(-Vec2::ONE, Vec2::ONE);
        assert_eq!(unit.signed_distance(Vec2::ZERO), -1.0);
        assert_eq!(unit.signed_distance(v(3.0, 0.0)), 2.0);
        let ball = Shape::circle(1.5, 0.0, 1.0);
        assert!((ball.penetration(&unit) - 0.5).abs() < 1e-6);
        assert!((unit.penetration(&ball) - 0.5).abs() < 1e-6);
        let other = unit.map(false, |p| p + v(1.75, 0.0));
        assert!((unit.penetration(&other) - 0.25).abs() < 1e-6);
        assert!(unit.penetration(&unit.map(false, |p| p + v(2.5, 0.0))) < 0.0);
    }
}
