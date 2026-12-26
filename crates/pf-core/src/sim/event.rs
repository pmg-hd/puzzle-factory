//! Notifications for sound, music and visual effects.

use crate::level::LinkKind;
use crate::part::PartId;
use glam::Vec2;

/// Surface family used to choose impact sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MaterialClass {
    Wood,
    Metal,
    Stone,
    Glass,
    Rubber,
    Soft,
    Plastic,
}

/// Something noticeable that happened during a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimEvent {
    /// Two surfaces collided. `strength` is the approach speed in m/s and
    /// `mass` the lighter body's mass in kg. `a` sorts before `b`.
    Impact {
        pos: Vec2,
        a: MaterialClass,
        b: MaterialClass,
        strength: f32,
        mass: f32,
    },
    TrampolineBounce {
        part: PartId,
        pos: Vec2,
        strength: f32,
    },
    BalloonPopped {
        part: PartId,
        pos: Vec2,
    },
    RopeCut {
        link: usize,
        pos: Vec2,
    },
    /// A slack rope suddenly pulled tight.
    RopeTaut {
        link: usize,
        pos: Vec2,
        strength: f32,
    },
    FuseLit {
        part: PartId,
        pos: Vec2,
    },
    Explosion {
        part: PartId,
        pos: Vec2,
        radius: f32,
    },
    /// A static part was blown to pieces.
    PartShattered {
        part: PartId,
        pos: Vec2,
    },
    CannonFired {
        part: PartId,
        pos: Vec2,
        direction: Vec2,
    },
    RocketLaunched {
        part: PartId,
        pos: Vec2,
    },
    SwitchToggled {
        part: PartId,
        pos: Vec2,
        on: bool,
    },
    ButtonChanged {
        part: PartId,
        pos: Vec2,
        pressed: bool,
    },
    /// A lamp, fan, motor or flashlight started or stopped working.
    PowerChanged {
        part: PartId,
        pos: Vec2,
        on: bool,
    },
    HamsterStarted {
        part: PartId,
        pos: Vec2,
    },
    MouseStarted {
        part: PartId,
        pos: Vec2,
    },
    BellRung {
        part: PartId,
        pos: Vec2,
        strength: f32,
    },
    GlovePunched {
        part: PartId,
        pos: Vec2,
    },
    ScissorsSnapped {
        part: PartId,
        pos: Vec2,
    },
    /// Contradictory rotation: the gear train is stuck.
    GearsJammed {
        part: PartId,
        pos: Vec2,
    },
    LinkRemoved {
        link: usize,
        kind: LinkKind,
    },
    GoalMet {
        index: usize,
    },
    /// All goals are met. Emitted once.
    Solved,
}
