//! The rigid body world: building it from parts, contacts and ray casts.

use super::event::MaterialClass;
use crate::level::{Placed, Room};
use crate::math::{rotate, unit_deg};
use crate::part::PartKind;
use crate::shape::{self, Role, Shape};
use glam::Vec2;
use rapier2d::prelude::*;
use std::sync::Mutex;

/// Rapier steps per simulation step. Ropes are solved between them, so more
/// steps make loaded ropes stiffer.
pub(super) const SUBSTEPS: usize = 4;
pub(super) const SUB_DT: f32 = super::DT / SUBSTEPS as f32;

/// Collision group of cannons, which their balls start inside of.
const CANNONS: Group = Group::GROUP_2;

/// Mass of the lift's tray, and the force with which it moves: enough for a pile
/// of weights.
const TRAY_MASS: f32 = 3.0;
const TRAY_FORCE: f32 = 500.0;
/// Friction of tyres on whatever they stand on, and of what slides on purpose.
const TYRE_GRIP: f32 = 0.8;
const SMOOTH: f32 = 0.1;
/// Gap at which two things count as touching.
const TOUCHING: f32 = 0.004;

/// Index used for the room's walls in place of a part index.
pub(super) const ROOM: usize = u32::MAX as usize;

/// Physical properties of a part's surface.
#[derive(Clone, Copy)]
pub(super) struct Material {
    pub friction: f32,
    pub restitution: f32,
    pub class: MaterialClass,
}

pub(super) fn material(kind: PartKind) -> Material {
    use MaterialClass::*;
    use PartKind::*;
    let (friction, restitution, class) = match kind {
        BowlingBall => (0.4, 0.1, Stone),
        Basketball => (0.8, 0.8, Rubber),
        TennisBall => (0.8, 0.72, Soft),
        SteelBall => (0.35, 0.2, Metal),
        Balloon => (0.3, 0.3, Rubber),
        WoodPlank | Crate | Domino | Seesaw => (0.55, 0.05, Wood),
        BrickWall => (0.7, 0.0, Stone),
        SteelBeam => (0.05, 0.05, Metal),
        // So slippery that everything slides down the slope of the tray.
        Lift => (0.05, 0.0, Metal),
        Ramp => (0.5, 0.05, Wood),
        Pipe | PipeElbow => (0.2, 0.0, Glass),
        Trampoline => (0.6, 0.0, Metal),
        Conveyor => (0.9, 0.0, Rubber),
        SmallGear | LargeGear => (0.5, 0.05, Metal),
        Motor | Generator | Weight | Bucket | Cannon | Pulley | Hook | Scissors | Bell
        | Electromagnet => (0.45, 0.05, Metal),
        BoxingGlove => (0.5, 0.05, Wood),
        ToyMouse | RobotCat => (0.8, 0.05, Plastic),
        Basket => (0.6, 0.0, Wood),
        Dynamite | Rocket => (0.6, 0.05, Soft),
        Magnifier | Mirror => (0.4, 0.05, Glass),
        Candle => (0.5, 0.0, Soft),
        HamsterWheel | Windmill | Outlet | Switch | Button | SolarPanel | Fan | Lamp
        | Flashlight | Tacks | Timer => (0.45, 0.05, Plastic),
    };
    Material {
        friction,
        restitution,
        class,
    }
}

/// Mass in kg of parts that move.
pub(super) fn mass(kind: PartKind) -> f32 {
    use PartKind::*;
    match kind {
        BowlingBall => 7.0,
        Basketball => 0.6,
        TennisBall => 0.12,
        SteelBall => 4.0,
        // Including the air it has to push aside.
        Balloon => 0.2,
        Dynamite => 1.0,
        Rocket => 1.2,
        // Light enough for a balloon, even with a tennis ball in it.
        Bucket => 0.25,
        Weight => 10.0,
        Domino => 0.5,
        Crate => 3.0,
        ToyMouse => 0.5,
        // Pushes a crate, but not a weight.
        RobotCat => 5.0,
        Seesaw => 2.5,
        _ => 1.0,
    }
}

/// Which part and which of its pieces a collider belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tag {
    pub part: usize,
    pub role: Role,
}

impl Tag {
    const ROLES: [Role; 12] = [
        Role::Solid,
        Role::Mat,
        Role::ButtonCap,
        Role::Paddle,
        Role::TriggerPlate,
        Role::Glove,
        Role::Handles,
        Role::Blades,
        Role::Lens,
        Role::Plank,
        Role::Tray,
        Role::Pole,
    ];

    fn pack(self) -> u128 {
        let role = Self::ROLES
            .iter()
            .position(|r| *r == self.role)
            .unwrap_or(0);
        ((self.part as u128) << 8) | role as u128
    }

    pub fn of(collider: &Collider) -> Self {
        let role = (collider.user_data & 0xff) as usize;
        Tag {
            part: (collider.user_data >> 8) as usize,
            role: Self::ROLES.get(role).copied().unwrap_or(Role::Solid),
        }
    }
}

/// Motion of a part's surface relative to its body.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Surface {
    #[default]
    Still,
    /// The outline moves clockwise at this speed: belts, gears and wheels.
    Clockwise(f32),
    /// Wheels under the body push it along `heading` at this speed.
    Wheels { heading: Vec2, up: Vec2, speed: f32 },
    /// The same with tyres that grip on everything, unless the body leans too much
    /// for it, and with a smooth front that lets balls roll along in front of it.
    Tyres {
        heading: Vec2,
        up: Vec2,
        speed: f32,
        grip: bool,
    },
    /// Swallows every bounce.
    Padded,
}

impl Surface {
    /// Surface velocity where the outward normal is `normal`.
    fn velocity(self, normal: Vec2) -> Vec2 {
        match self {
            Surface::Still | Surface::Padded => Vec2::ZERO,
            Surface::Clockwise(speed) => Vec2::new(normal.y, -normal.x) * speed,
            Surface::Wheels { heading, up, speed }
            | Surface::Tyres {
                heading, up, speed, ..
            } => {
                if normal.dot(up) < -0.5 {
                    -heading * speed
                } else {
                    Vec2::ZERO
                }
            }
        }
    }

    /// Friction where the outward normal is `normal`, given what the materials say.
    fn friction(self, normal: Vec2, usual: f32) -> f32 {
        match self {
            Surface::Tyres { up, grip, .. } => {
                let height = normal.dot(up);
                if height < -0.5 && grip {
                    usual.max(TYRE_GRIP)
                } else if height < 0.5 {
                    usual.min(SMOOTH)
                } else {
                    usual
                }
            }
            _ => usual,
        }
    }
}

struct SurfaceHooks<'a>(&'a [Surface]);

impl PhysicsHooks for SurfaceHooks<'_> {
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        let surface = |handle| {
            let collider = context.colliders.get(handle)?;
            self.0.get(Tag::of(collider).part).copied()
        };
        let first = surface(context.collider1).unwrap_or_default();
        let second = surface(context.collider2).unwrap_or_default();
        if let Some(rigid) = context.rigid_mut() {
            let normal = *rigid.normal;
            if first == Surface::Padded || second == Surface::Padded {
                // Slippery for tyres as well: a cat has to slide off a lift.
                *rigid.restitution = 0.0;
            } else {
                *rigid.friction = second.friction(-normal, first.friction(normal, *rigid.friction));
            }
            let relative = first.velocity(normal) - second.velocity(-normal);
            for contact in rigid.solver_contacts.iter_mut() {
                contact.tangent_velocity = relative;
            }
        }
    }
}

/// Two parts started touching.
#[derive(Clone, Copy, Debug)]
pub(super) struct Touch {
    pub a: Tag,
    pub b: Tag,
    pub pos: Vec2,
    /// From `a` to `b`.
    pub normal: Vec2,
    /// Approach speed along the normal just before contact; the relative
    /// speed for the paddle of switches.
    pub speed: f32,
}

/// Where a body leans on something fixed.
pub(super) struct Support {
    pub point: Vec2,
    /// Away from the fixed surface.
    pub normal: Vec2,
    pub gap: f32,
    /// How strongly it pushed in the last step.
    pub impulse: f32,
}

#[derive(Default)]
struct TouchCollector(Mutex<Vec<Touch>>);

impl EventHandler for TouchCollector {
    fn handle_collision_event(
        &self,
        bodies: &RigidBodySet,
        colliders: &ColliderSet,
        event: CollisionEvent,
        pair: Option<&ContactPair>,
    ) {
        let CollisionEvent::Started(h1, h2, _) = event else {
            return;
        };
        let (Some(c1), Some(c2)) = (colliders.get(h1), colliders.get(h2)) else {
            return;
        };
        let velocity = |c: &Collider, p: Vec2| {
            c.parent()
                .and_then(|h| bodies.get(h))
                .map_or(Vec2::ZERO, |b| b.velocity_at_point(p))
        };
        // Contacts are detected before they are solved, so the bodies still
        // have the speed with which they came.
        let contact = pair.and_then(|pair| pair.find_deepest_contact());
        let (pos, normal) = match contact {
            Some((manifold, point)) => (*c1.position() * point.local_p1, manifold.data.normal),
            None => (0.5 * (c1.translation() + c2.translation()), Vec2::ZERO),
        };
        let relative = velocity(c1, pos) - velocity(c2, pos);
        let speed = if contact.is_some() {
            relative.dot(normal)
        } else {
            relative.length()
        };
        if let Ok(mut list) = self.0.lock() {
            list.push(Touch {
                a: Tag::of(c1),
                b: Tag::of(c2),
                pos,
                normal,
                speed,
            });
        }
    }

    fn handle_contact_force_event(
        &self,
        _: Real,
        _: &RigidBodySet,
        _: &ColliderSet,
        _: &ContactPair,
        _: Real,
    ) {
    }

    fn handle_soft_body_tear_event(&self, _: &SoftBodySet, _: &SoftBodyTearEvent) {}
}

pub(super) struct Physics {
    pub world: PhysicsWorld,
    touches: TouchCollector,
}

/// Handles of the bodies that make up a part.
#[derive(Clone, Copy)]
pub(super) struct Bodies {
    pub main: RigidBodyHandle,
    /// The plank of a seesaw.
    pub plank: Option<RigidBodyHandle>,
    /// The tray of a lift and the joint that moves it.
    pub tray: Option<(RigidBodyHandle, ImpulseJointHandle)>,
}

impl Physics {
    pub fn new(room: &Room) -> Self {
        let mut world = PhysicsWorld::new();
        world.gravity = Vec2::new(0.0, -room.gravity);
        let params = &mut world.integration_parameters;
        params.dt = SUB_DT;
        params.num_solver_iterations = 1;
        params.min_ccd_dt = SUB_DT / 50.0;
        // Twice as springy as usual. Overlaps of stacked things go away before
        // they build up, which would make them tremble.
        params.contact_softness.damping_ratio = 5.0;
        let mut physics = Self {
            world,
            touches: TouchCollector::default(),
        };
        physics.add_walls(room);
        physics
    }

    fn add_walls(&mut self, room: &Room) {
        const T: f32 = 3.0;
        let half = Vec2::new(room.width, room.height) * 0.5;
        let walls = [
            (Vec2::new(half.x, -T), Vec2::new(half.x + 2.0 * T, T), 0.6),
            (
                Vec2::new(half.x, room.height + T),
                Vec2::new(half.x + 2.0 * T, T),
                0.4,
            ),
            (Vec2::new(-T, half.y), Vec2::new(T, half.y + 2.0 * T), 0.4),
            (
                Vec2::new(room.width + T, half.y),
                Vec2::new(T, half.y + 2.0 * T),
                0.4,
            ),
        ];
        let body = self.world.insert_body(RigidBodyBuilder::fixed());
        for (center, half, friction) in walls {
            let collider = ColliderBuilder::cuboid(half.x, half.y)
                .translation(center)
                .friction(friction)
                .friction_combine_rule(CoefficientCombineRule::Min)
                .restitution_combine_rule(CoefficientCombineRule::Max)
                .user_data(
                    Tag {
                        part: ROOM,
                        role: Role::Solid,
                    }
                    .pack(),
                );
            self.world.insert_collider(collider, Some(body));
        }
    }

    /// Creates the bodies and colliders of the part with the given index.
    pub fn add_part(&mut self, index: usize, placed: &Placed) -> Bodies {
        let kind = placed.kind;
        let dynamic = kind.def().dynamic;
        let rot = unit_deg(placed.angle);
        let pose = Pose::from_parts(placed.pos, Rotation::from_cos_sin(rot));
        let mut builder = if dynamic {
            RigidBodyBuilder::dynamic()
        } else {
            RigidBodyBuilder::fixed()
        };
        builder = builder.pose(pose).user_data(index as u128);
        if dynamic {
            let (linear, angular, gravity) = match kind {
                // The simulation applies its own drag and lift.
                PartKind::Balloon => (0.0, 3.0, 0.0),
                PartKind::BowlingBall | PartKind::SteelBall => (0.0, 0.15, 1.0),
                PartKind::Basketball | PartKind::TennisBall => (0.03, 0.3, 1.0),
                PartKind::Bucket | PartKind::Weight => (0.05, 0.6, 1.0),
                _ => (0.0, 0.1, 1.0),
            };
            // Bodies never sleep: ropes, wind and pressure switches act on
            // resting ones, and waking them reliably is not worth the few
            // microseconds that sleeping would save.
            builder = builder
                .linear_damping(linear)
                .angular_damping(angular)
                .gravity_scale(gravity)
                .can_sleep(false)
                .ccd_enabled(matches!(
                    kind,
                    PartKind::BowlingBall
                        | PartKind::Basketball
                        | PartKind::TennisBall
                        | PartKind::SteelBall
                        | PartKind::Rocket
                ));
        }
        let main = self.world.insert_body(builder);

        let pieces = shape::pieces(kind, placed.length);
        let area: f32 = pieces.iter().map(|p| p.shape.area()).sum();
        let density = mass(kind) / area.max(1e-3);
        let moves = |role| matches!(role, Role::Plank | Role::Tray);
        for piece in pieces.iter().filter(|p| !moves(p.role)) {
            let tag = Tag {
                part: index,
                role: piece.role,
            };
            let collider = if kind == PartKind::Conveyor {
                let r = shape::CONVEYOR_RADIUS;
                Some(ColliderBuilder::capsule_x(placed.size().x * 0.5 - r, r))
            } else {
                collider(&piece.shape, placed.flip)
            };
            if let Some(collider) = collider {
                self.world
                    .insert_collider(self.finish(collider, kind, tag, density), Some(main));
            }
        }
        let plank = (kind == PartKind::Seesaw).then(|| self.add_plank(index, placed, main));
        let tray = (kind == PartKind::Lift).then(|| self.add_tray(index, placed, main));
        Bodies { main, plank, tray }
    }

    fn finish(
        &self,
        collider: ColliderBuilder,
        kind: PartKind,
        tag: Tag,
        density: f32,
    ) -> ColliderBuilder {
        let material = material(kind);
        let mut hooks = ActiveHooks::empty();
        if matches!(
            kind,
            PartKind::Conveyor
                | PartKind::SmallGear
                | PartKind::LargeGear
                | PartKind::HamsterWheel
                | PartKind::ToyMouse
                | PartKind::RobotCat
                | PartKind::Lift
                | PartKind::Electromagnet
        ) {
            hooks = ActiveHooks::MODIFY_SOLVER_CONTACTS;
        }
        let membership = if kind == PartKind::Cannon {
            CANNONS
        } else {
            Group::ALL
        };
        collider
            .collision_groups(InteractionGroups::new(
                membership,
                Group::ALL,
                InteractionTestMode::And,
            ))
            .density(density)
            .friction(material.friction)
            .restitution(material.restitution)
            // The slippery surface and the bouncy surface win.
            .friction_combine_rule(CoefficientCombineRule::Min)
            .restitution_combine_rule(CoefficientCombineRule::Max)
            .sensor(tag.role == Role::Paddle)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .active_hooks(hooks)
            .user_data(tag.pack())
    }

    fn add_plank(
        &mut self,
        index: usize,
        placed: &Placed,
        base: RigidBodyHandle,
    ) -> RigidBodyHandle {
        let tilt = if placed.flip {
            -shape::SEESAW_TILT
        } else {
            shape::SEESAW_TILT
        };
        let angle = placed.angle.to_radians() + tilt;
        let pivot = placed.to_world(shape::SEESAW_PIVOT);
        let body = RigidBodyBuilder::dynamic()
            .pose(Pose::new(pivot, angle))
            .angular_damping(0.2)
            .can_sleep(false)
            // Heavy things slam the light plank against its stops. With
            // less effort they would bounce off as if it were a spring.
            .additional_solver_iterations(5)
            .user_data(index as u128);
        let plank = self.world.insert_body(body);
        let shapes = shape::seesaw_plank();
        let area: f32 = shapes.iter().map(Shape::area).sum();
        for shape in &shapes {
            if let Some(collider) = collider(shape, false) {
                let tag = Tag {
                    part: index,
                    role: Role::Plank,
                };
                let density = mass(PartKind::Seesaw) / area;
                self.world.insert_collider(
                    self.finish(collider, PartKind::Seesaw, tag, density),
                    Some(plank),
                );
            }
        }
        // A little dry friction keeps the unloaded plank where it is.
        let joint = RevoluteJointBuilder::new()
            .local_anchor1(shape::SEESAW_PIVOT)
            .local_anchor2(Vec2::ZERO)
            .contacts_enabled(false)
            .limits([-shape::SEESAW_TILT, shape::SEESAW_TILT])
            .motor_velocity(0.0, 1.0e3)
            .motor_max_force(0.6);
        self.world.insert_impulse_joint(base, plank, joint);
        plank
    }

    /// The tray only goes up and down, and its motor has a limited force, so that
    /// nothing is crushed between it and a ceiling.
    fn add_tray(
        &mut self,
        index: usize,
        placed: &Placed,
        base: RigidBodyHandle,
    ) -> (RigidBodyHandle, ImpulseJointHandle) {
        let height = placed.size().y;
        let mut rest = shape::lift_rest(height);
        if placed.flip {
            rest.x = -rest.x;
        }
        let body = RigidBodyBuilder::dynamic()
            .translation(placed.pos + rest)
            .enabled_translations(false, true)
            .lock_rotations()
            .gravity_scale(0.0)
            .can_sleep(false)
            .additional_solver_iterations(4)
            .user_data(index as u128);
        let tray = self.world.insert_body(body);
        let shape = shape::lift_tray();
        let density = TRAY_MASS / shape.area();
        let tag = Tag {
            part: index,
            role: Role::Tray,
        };
        if let Some(collider) = collider(&shape, placed.flip) {
            self.world.insert_collider(
                self.finish(collider, PartKind::Lift, tag, density),
                Some(tray),
            );
        }
        let joint = GenericJointBuilder::new(JointAxesMask::empty())
            .local_anchor1(rest)
            .local_anchor2(Vec2::ZERO)
            .contacts_enabled(false)
            .limits(JointAxis::LinY, [0.0, shape::lift_travel(height)])
            .motor_velocity(JointAxis::LinY, 0.0, 1.0e4)
            .motor_max_force(JointAxis::LinY, TRAY_FORCE);
        (tray, self.world.insert_impulse_joint(base, tray, joint))
    }

    /// Sets the speed at which the tray of a lift should move.
    pub fn drive_tray(&mut self, joint: ImpulseJointHandle, speed: f32) {
        if let Some(joint) = self.world.impulse_joints.get_mut(joint, false) {
            joint.data.set_motor_velocity(JointAxis::LinY, speed, 1.0e4);
        }
    }

    /// Everything that touches the body on the side of `direction`.
    pub fn touching_at(
        &self,
        handle: RigidBodyHandle,
        direction: Vec2,
    ) -> impl Iterator<Item = Tag> + '_ {
        self.contacts(handle)
            .filter(move |(_, normal, gap)| *gap < TOUCHING && normal.dot(direction) > 0.5)
            .map(|(other, _, _)| other)
    }

    /// Everything that touches the body.
    pub fn touching(&self, handle: RigidBodyHandle) -> impl Iterator<Item = Tag> + '_ {
        self.contacts(handle)
            .filter(|(_, _, gap)| *gap < TOUCHING)
            .map(|(other, _, _)| other)
    }

    /// Other piece, direction to it and gap in between for everything close to a
    /// body.
    fn contacts(&self, handle: RigidBodyHandle) -> impl Iterator<Item = (Tag, Vec2, f32)> + '_ {
        let world = &self.world;
        let colliders = world.bodies.get(handle).map_or(&[][..], |b| b.colliders());
        colliders.iter().flat_map(move |&own| {
            world
                .narrow_phase
                .contact_pairs_with(own)
                .filter_map(move |pair| {
                    let (manifold, point) = pair.find_deepest_contact()?;
                    let first = pair.collider1 == own;
                    let (other, normal) = if first {
                        (pair.collider2, manifold.data.normal)
                    } else {
                        (pair.collider1, -manifold.data.normal)
                    };
                    let other = Tag::of(world.colliders.get(other)?);
                    Some((other, normal, point.dist))
                })
        })
    }

    /// Holds a body where it is, as if it were nailed to the wall, or lets it go.
    pub fn hold(&mut self, handle: RigidBodyHandle, held: bool) {
        if let Some(body) = self.world.bodies.get_mut(handle) {
            body.set_linvel(Vec2::ZERO, true);
            body.set_angvel(0.0, true);
            body.lock_translations(held, true);
            body.lock_rotations(held, true);
        }
    }

    /// Extends the flat top of a conveyor to its end on the given side.
    pub fn add_conveyor_plate(
        &mut self,
        body: RigidBodyHandle,
        index: usize,
        half_length: f32,
        side: f32,
    ) {
        const THICKNESS: f32 = 0.05;
        let r = shape::CONVEYOR_RADIUS;
        let plate = ColliderBuilder::cuboid(0.5 * r, 0.5 * THICKNESS).translation(Vec2::new(
            side * (half_length - 0.5 * r),
            r - 0.5 * THICKNESS,
        ));
        let tag = Tag {
            part: index,
            role: Role::Solid,
        };
        self.world
            .insert_collider(self.finish(plate, PartKind::Conveyor, tag, 1.0), Some(body));
    }

    /// Whether a body passes through cannons.
    pub fn set_ghost(&mut self, body: RigidBodyHandle, ghost: bool) {
        let groups = if ghost {
            InteractionGroups::new(Group::ALL, !CANNONS, InteractionTestMode::And)
        } else {
            InteractionGroups::all()
        };
        let colliders = self.world.bodies.get(body).map(|b| b.colliders().to_vec());
        for handle in colliders.unwrap_or_default() {
            if let Some(collider) = self.world.colliders.get_mut(handle) {
                collider.set_collision_groups(groups);
            }
        }
    }

    /// Replaces the open blades of scissors by closed ones.
    pub fn close_blades(&mut self, body: RigidBodyHandle, index: usize, flip: bool) {
        let blades: Vec<_> = self.world.bodies.get(body).map_or(Vec::new(), |b| {
            b.colliders()
                .iter()
                .copied()
                .filter(|h| {
                    self.world
                        .colliders
                        .get(*h)
                        .is_some_and(|c| Tag::of(c).role == Role::Blades)
                })
                .collect()
        });
        for handle in blades {
            self.world.remove_collider(handle);
        }
        // The blades are symmetric, so only the direction depends on `flip`.
        let x = if flip { -0.3 } else { 0.3 };
        let closed = ColliderBuilder::cuboid(0.3, 0.07).translation(Vec2::new(x, 0.0));
        let tag = Tag {
            part: index,
            role: Role::Blades,
        };
        self.world.insert_collider(
            self.finish(closed, PartKind::Scissors, tag, 1.0),
            Some(body),
        );
    }

    pub fn body(&self, handle: RigidBodyHandle) -> Option<&RigidBody> {
        self.world.bodies.get(handle)
    }

    pub fn body_mut(&mut self, handle: RigidBodyHandle) -> Option<&mut RigidBody> {
        self.world.bodies.get_mut(handle)
    }

    /// Advances the world by [`SUB_DT`] and returns the new contacts.
    pub fn step(&mut self, surfaces: &[Surface]) -> Vec<Touch> {
        self.world
            .step_with_events(&SurfaceHooks(surfaces), &self.touches);
        self.touches
            .0
            .get_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Impulse that pushed along `-normal` on the given piece in the last
    /// step.
    pub fn pressure(&self, body: RigidBodyHandle, role: Role, normal: Vec2) -> f32 {
        let Some(body) = self.world.bodies.get(body) else {
            return 0.0;
        };
        let mut total = 0.0;
        for &handle in body.colliders() {
            if self
                .world
                .colliders
                .get(handle)
                .is_none_or(|c| Tag::of(c).role != role)
            {
                continue;
            }
            for pair in self.world.narrow_phase.contact_pairs_with(handle) {
                for manifold in pair.manifolds() {
                    let along = manifold.data.normal.dot(normal).abs();
                    let impulse: f32 = manifold.points.iter().map(|p| p.data.impulse).sum();
                    total += impulse * along;
                }
            }
        }
        total
    }

    /// Contacts of a body with things that cannot move.
    pub fn supports(&self, handle: RigidBodyHandle) -> Vec<Support> {
        let mut supports = Vec::new();
        let world = &self.world;
        let Some(body) = world.bodies.get(handle) else {
            return supports;
        };
        for &collider in body.colliders() {
            for pair in world.narrow_phase.contact_pairs_with(collider) {
                let first = pair.collider1 == collider;
                let other = if first {
                    pair.collider2
                } else {
                    pair.collider1
                };
                let other = world.colliders.get(other).and_then(|c| c.parent());
                if other
                    .and_then(|h| world.bodies.get(h))
                    .is_none_or(|b| b.is_dynamic())
                {
                    continue;
                }
                for manifold in pair.manifolds() {
                    let data = &manifold.data;
                    let normal = if first { -data.normal } else { data.normal };
                    for contact in &data.solver_contacts {
                        let (p1, p2) = data.solver_contact_world_points(contact, &world.bodies);
                        let index = (contact.contact_id[0] & !NEW_CONTACT_BIT) as usize;
                        supports.push(Support {
                            point: p1.midpoint(p2),
                            normal,
                            gap: (p2 - p1).dot(data.normal),
                            impulse: manifold.points.get(index).map_or(0.0, |p| p.data.impulse),
                        });
                    }
                }
            }
        }
        supports
    }

    /// Lets [`Physics::cast`] find what was just added, without any movement. A
    /// step does the same.
    pub fn look_around(&mut self) {
        self.world.detect_collisions(&(), &());
    }

    /// First thing a ray hits within `reach`, ignoring the listed parts.
    /// Light passes through glass pipes, wind is only stopped by things that
    /// cannot move.
    pub fn cast(
        &self,
        origin: Vec2,
        dir: Vec2,
        reach: f32,
        ignore: &[usize],
        medium: Medium,
        is_glass: &dyn Fn(usize) -> bool,
    ) -> Option<(usize, f32)> {
        let accept = |_: ColliderHandle, collider: &Collider| {
            let part = Tag::of(collider).part;
            !ignore.contains(&part) && (medium == Medium::Wind || !is_glass(part))
        };
        let filter = match medium {
            Medium::Light => QueryFilter::default(),
            Medium::Wind => QueryFilter::only_fixed(),
        };
        let filter = filter.exclude_sensors().predicate(&accept);
        let (handle, distance) = self.world.query_pipeline_with_filter(filter).cast_ray(
            &Ray::new(origin, dir),
            reach,
            true,
        )?;
        Some((Tag::of(self.world.colliders.get(handle)?).part, distance))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Medium {
    Light,
    /// Wind and blast waves.
    Wind,
}

fn collider(shape: &Shape, flip: bool) -> Option<ColliderBuilder> {
    let mirror = |p: Vec2| if flip { Vec2::new(-p.x, p.y) } else { p };
    match shape.map(flip, mirror) {
        Shape::Circle { center, radius } => Some(ColliderBuilder::ball(radius).translation(center)),
        Shape::Polygon(points) => ColliderBuilder::convex_polyline(points),
    }
}

trait FromCosSin {
    fn from_cos_sin(unit: Vec2) -> Self;
}

impl FromCosSin for Rotation {
    fn from_cos_sin(unit: Vec2) -> Self {
        Rotation {
            re: unit.x,
            im: unit.y,
        }
    }
}

/// World position and rotation (as a unit vector) of a body.
pub(super) fn pose_of(body: &RigidBody) -> (Vec2, Vec2) {
    let rotation = body.rotation();
    (body.translation(), Vec2::new(rotation.re, rotation.im))
}

/// Maps a point of a body's frame to the world.
pub(super) fn to_world(pose: (Vec2, Vec2), local: Vec2) -> Vec2 {
    pose.0 + rotate(pose.1, local)
}
