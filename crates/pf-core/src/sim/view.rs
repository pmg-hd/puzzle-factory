//! Read-only snapshots of the running machine for rendering.

use crate::level::LinkKind;
use crate::part::{PartId, PartKind};
use glam::Vec2;

/// Pose and animation state of a part. Also produced for parts that are only
/// being edited, with every animation value at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartView {
    pub id: PartId,
    pub kind: PartKind,
    pub pos: Vec2,
    /// Counter-clockwise rotation in radians.
    pub angle: f32,
    pub flip: bool,
    /// Actual length for resizable parts, which is the height of the lift, otherwise
    /// the catalogue width.
    pub length: f32,
    /// Accumulated rotation in radians (counter-clockwise positive) of the
    /// moving element: gear, wheel, shaft, fan blades, conveyor rollers, wheels of
    /// the mouse and the cat, and pulley.
    pub spin: f32,
    /// Smoothed activity from 0 (off) to 1 (fully on): lamp brightness, fan
    /// speed, generator output, solar charge, hamster running, mouse running, field
    /// of the electromagnet, light on the mirror, power from the timer, speed of the
    /// lift. Robot cat: how awake it is, 0 lying asleep, 0.5 sitting up, 1 running.
    pub power: f32,
    /// Kind-specific articulation:
    /// * seesaw: plank angle in radians relative to the base, counter-clockwise;
    /// * trampoline: mat deflection in metres, negative is down;
    /// * switch: 0 off, 1 on (animated); button: 0 released, 1 pressed;
    /// * boxing glove: extension from 0 to 1; scissors: 0 open, 1 closed;
    /// * bell: swing angle in radians; balloon: 0;
    /// * lift: height of the tray above its lowest place in metres;
    /// * timer: time left on the dial from 1 to 0, 0 at rest. It gives power below
    ///   [`TIMER_POWERS`](super::TIMER_POWERS);
    /// * robot cat: its mood, see [`PartView::mood`];
    /// * dynamite, rocket and cannon: burnt fraction of the fuse from 0 to 1,
    ///   negative while unlit.
    pub pose: f32,
    /// Dynamite, rocket and cannon: the fuse is burning. Rocket: also while
    /// the engine is firing (`pose == 1`).
    pub burning: bool,
}

impl PartView {
    /// The mood of a robot cat, `None` for other parts.
    pub fn mood(&self) -> Option<CatMood> {
        let mood = CatMood::ALL.get(self.pose.round().max(0.0) as usize);
        mood.copied().filter(|_| self.kind == PartKind::RobotCat)
    }
}

/// What a robot cat feels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CatMood {
    #[default]
    Asleep,
    /// Awake and looking around.
    Alert,
    /// Runs after a mouse.
    Chasing,
    /// Runs away from a noise.
    Scared,
    /// Has caught a mouse.
    Pleased,
}

impl CatMood {
    pub const ALL: [CatMood; 5] = [
        CatMood::Asleep,
        CatMood::Alert,
        CatMood::Chasing,
        CatMood::Scared,
        CatMood::Pleased,
    ];
}

/// Rope, belt or wire geometry in world space.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkView {
    pub kind: LinkKind,
    /// Rope and wire: a polyline from `a` to `b` dense enough to look smooth,
    /// including sag. Belt: the two shaft centres.
    pub points: Vec<Vec2>,
    /// Belt: pulley radius at each end. Unused otherwise.
    pub radii: [f32; 2],
    /// Belt: accumulated travel in metres, positive when the shafts turn
    /// counter-clockwise. Wire: 1 when live, 0 when not. Rope: tension from
    /// 0 (slack) to 1 (tight).
    pub state: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GoalProgress {
    pub met: bool,
    /// For `Collect` goals, how many parts are inside right now.
    pub count: u32,
}
