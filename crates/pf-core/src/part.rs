//! The part catalogue.
//!
//! Every part lives in a local frame centred on its bounding box, facing `+x`.
//! `flip` mirrors it horizontally, then `angle` rotates it counter-clockwise.

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Identifies a part inside one machine.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct PartId(pub u32);

/// Palette tab a part belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Balls,
    Structure,
    Motion,
    Power,
    Fire,
    Ropes,
    Gadgets,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Balls,
        Category::Structure,
        Category::Motion,
        Category::Power,
        Category::Fire,
        Category::Ropes,
        Category::Gadgets,
    ];

    /// Stable identifier, for example to look up the translated name.
    pub fn id(self) -> &'static str {
        match self {
            Category::Balls => "balls",
            Category::Structure => "structure",
            Category::Motion => "motion",
            Category::Power => "power",
            Category::Fire => "fire",
            Category::Ropes => "ropes",
            Category::Gadgets => "gadgets",
        }
    }
}

/// What can be connected to a socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SocketKind {
    /// Rope end.
    Rope,
    /// A rope passes through (pulley wheel).
    RopeGuide,
    /// Drive belt around a shaft.
    Shaft,
    /// Electricity comes out of here.
    PowerOut,
    /// Electricity goes in here.
    PowerIn,
}

#[derive(Clone, Copy, Debug)]
pub struct Socket {
    pub kind: SocketKind,
    /// Position in the local frame. For resizable parts it is given for the
    /// default length: `x` scales with the length, and sockets of upright
    /// parts keep their height above the lower end.
    pub pos: Vec2,
}

/// Allowed length values for resizable parts.
#[derive(Clone, Copy, Debug)]
pub struct Resize {
    pub min: f32,
    pub max: f32,
    pub step: f32,
    /// The length is the height of the part: it runs along the local `y`
    /// instead of `x`.
    pub upright: bool,
}

impl Resize {
    /// Direction of the length in the local frame.
    pub fn along(&self) -> Vec2 {
        if self.upright { Vec2::Y } else { Vec2::X }
    }
}

/// Static description of a part kind.
#[derive(Clone, Copy, Debug)]
pub struct PartDef {
    pub kind: PartKind,
    /// Stable identifier used in level files.
    pub id: &'static str,
    pub category: Category,
    /// Bounding box at the default length, in metres.
    pub size: Vec2,
    /// Rotation increment in degrees; 0 when the part cannot be rotated.
    pub rotate_step: f32,
    pub can_flip: bool,
    pub resize: Option<Resize>,
    /// Moves freely once the machine runs.
    pub dynamic: bool,
    pub sockets: &'static [Socket],
}

macro_rules! sockets {
    ($($kind:ident $x:literal $y:literal),* $(,)?) => {
        &[$(Socket { kind: SocketKind::$kind, pos: Vec2::new($x, $y) }),*]
    };
}

macro_rules! resize {
    () => {
        None
    };
    ($min:literal $max:literal $step:literal) => {
        resize!(@ $min $max $step false)
    };
    ($min:literal $max:literal $step:literal upright) => {
        resize!(@ $min $max $step true)
    };
    (@ $min:literal $max:literal $step:literal $upright:literal) => {
        Some(Resize {
            min: $min,
            max: $max,
            step: $step,
            upright: $upright,
        })
    };
}

macro_rules! catalog {
    ($(
        $(#[$doc:meta])*
        $kind:ident $id:literal $category:ident
        size($w:literal, $h:literal) rotate($rot:literal) flip($flip:literal)
        resize($($resize:tt)*) dynamic($dynamic:literal)
        sockets($($socket:tt)*);
    )*) => {
        /// Every kind of machine part.
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[repr(u8)]
        pub enum PartKind {
            $($(#[$doc])* #[serde(rename = $id)] $kind,)*
        }

        /// Part definitions in palette order, indexed by `PartKind as usize`.
        pub static CATALOG: &[PartDef] = &[$(PartDef {
            kind: PartKind::$kind,
            id: $id,
            category: Category::$category,
            size: Vec2::new($w, $h),
            rotate_step: $rot,
            can_flip: $flip,
            resize: resize!($($resize)*),
            dynamic: $dynamic,
            sockets: sockets![$($socket)*],
        },)*];
    };
}

catalog! {
    // --- Balls -----------------------------------------------------------
    /// Heavy and hard to stop. Barely bounces.
    BowlingBall "bowling_ball" Balls
        size(0.84, 0.84) rotate(0.0) flip(false) resize() dynamic(true) sockets();
    /// Light and very bouncy.
    Basketball "basketball" Balls
        size(0.8, 0.8) rotate(0.0) flip(false) resize() dynamic(true) sockets();
    /// Small and bouncy. Fits almost anywhere and is easily blown around.
    TennisBall "tennis_ball" Balls
        size(0.4, 0.4) rotate(0.0) flip(false) resize() dynamic(true) sockets();
    /// Small but heavy.
    SteelBall "steel_ball" Balls
        size(0.5, 0.5) rotate(0.0) flip(false) resize() dynamic(true) sockets();
    /// Floats upwards and can lift light things tied to it. Pops on sharp or hot objects.
    Balloon "balloon" Balls
        size(0.84, 1.1) rotate(0.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 -0.55);

    // --- Structure -------------------------------------------------------
    /// A fixed plank. Explosions destroy it.
    WoodPlank "wood_plank" Structure
        size(3.0, 0.25) rotate(15.0) flip(false) resize(1.0 6.0 0.5) dynamic(false) sockets();
    /// Solid bricks. Explosions destroy them.
    BrickWall "brick_wall" Structure
        size(2.0, 0.5) rotate(90.0) flip(false) resize(0.5 6.0 0.5) dynamic(false) sockets();
    /// Slippery and indestructible.
    SteelBeam "steel_beam" Structure
        size(3.0, 0.3) rotate(15.0) flip(false) resize(1.0 8.0 0.5) dynamic(false) sockets();
    /// A solid wedge, low on the left and high on the right.
    Ramp "ramp" Structure
        size(2.0, 1.0) rotate(90.0) flip(true) resize() dynamic(false) sockets();
    /// Guides anything small enough to roll through it.
    Pipe "pipe" Structure
        size(2.0, 1.2) rotate(15.0) flip(false) resize(1.0 5.0 0.5) dynamic(false) sockets();
    /// A 90 degree turn joining its left and bottom openings.
    PipeElbow "pipe_elbow" Structure
        size(1.6, 1.6) rotate(90.0) flip(false) resize() dynamic(false) sockets();
    /// Sends anything that lands on it back up.
    Trampoline "trampoline" Structure
        size(1.6, 0.5) rotate(15.0) flip(false) resize() dynamic(false) sockets();

    // --- Motion ----------------------------------------------------------
    /// Drop something on one end to launch or pull the other. Starts tilted down to the left.
    Seesaw "seesaw" Motion
        size(4.0, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Rope -1.85 0.35, Rope 1.85 0.35);
    /// Carries objects when its shaft turns: clockwise moves them to the right.
    Conveyor "conveyor" Motion
        size(3.0, 0.6) rotate(0.0) flip(false) resize(2.0 6.0 1.0) dynamic(false)
        sockets(Shaft 0.0 0.0);
    /// Its tray rises while the shaft turns clockwise and sinks slowly when nothing
    /// drives it. At the top the load rolls off over the mast, on the left side.
    Lift "lift" Motion
        size(1.5, 3.0) rotate(0.0) flip(true) resize(2.0 8.0 0.5 upright) dynamic(false)
        sockets(Shaft -0.55 -1.2);
    /// Meshes with adjacent gears, turning them the opposite way.
    SmallGear "small_gear" Motion
        size(1.0, 1.0) rotate(0.0) flip(false) resize() dynamic(false)
        sockets(Shaft 0.0 0.0);
    /// Turns a meshed small gear twice as fast.
    LargeGear "large_gear" Motion
        size(2.0, 2.0) rotate(0.0) flip(false) resize() dynamic(false)
        sockets(Shaft 0.0 0.0);
    /// Turns its shaft clockwise while powered. Flip it to reverse.
    Motor "motor" Motion
        size(1.2, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.35 0.0, PowerIn -0.5 -0.3);
    /// Bump it and the robot hamster runs for a while, turning the shaft clockwise.
    HamsterWheel "hamster_wheel" Motion
        size(1.6, 1.8) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.0 0.1);
    /// Turns clockwise when wind blows on it.
    Windmill "windmill" Motion
        size(1.8, 1.8) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.0 0.0);
    /// Produces electricity while its shaft turns.
    Generator "generator" Motion
        size(1.2, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.35 0.0, PowerOut -0.5 -0.3);

    // --- Power -----------------------------------------------------------
    /// Always has power.
    Outlet "outlet" Power
        size(0.6, 0.8) rotate(0.0) flip(false) resize() dynamic(false)
        sockets(PowerOut 0.0 0.0);
    /// Toggles when something hits the paddle on top. Starts switched off.
    Switch "switch" Power
        size(0.8, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerIn 0.0 -0.35, PowerOut 0.2 -0.35);
    /// Passes power only while something presses it.
    Button "button" Power
        size(0.9, 0.4) rotate(90.0) flip(false) resize() dynamic(false)
        sockets(PowerIn -0.35 -0.12, PowerOut 0.35 -0.12);
    /// Produces electricity when a lamp or flashlight shines on it.
    SolarPanel "solar_panel" Power
        size(1.4, 0.8) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerOut 0.0 -0.35);
    /// Blows light objects away while powered.
    Fan "fan" Power
        size(1.0, 1.5) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerIn -0.35 -0.65);
    /// Lights up while powered.
    Lamp "lamp" Power
        size(0.9, 1.2) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerIn -0.35 -0.5);
    /// Bump it to switch on its beam.
    Flashlight "flashlight" Power
        size(1.2, 0.5) rotate(15.0) flip(true) resize() dynamic(false) sockets();
    /// Focuses light passing through it into a beam that lights fuses.
    Magnifier "magnifier" Power
        size(0.7, 1.4) rotate(0.0) flip(true) resize() dynamic(false) sockets();

    /// Reflects beams of light on both sides. Its centre goes on the grid, so that
    /// it meets the beam of a flashlight.
    Mirror "mirror" Power
        size(0.78, 0.78) rotate(15.0) flip(false) resize() dynamic(false) sockets();
    /// Pulls iron things to its lower side while powered, and holds them.
    Electromagnet "electromagnet" Power
        size(1.0, 0.75) rotate(45.0) flip(false) resize() dynamic(false)
        sockets(PowerIn 0.0 0.05);
    /// Bump it and it ticks for 4 seconds, then gives power for 8 seconds.
    Timer "timer" Power
        size(1.0, 1.0) rotate(0.0) flip(false) resize() dynamic(false)
        sockets(PowerOut 0.3 -0.4);

    // --- Fire ------------------------------------------------------------
    /// Its flame lights fuses, burns ropes and pops balloons.
    Candle "candle" Fire
        size(0.4, 0.9) rotate(0.0) flip(false) resize() dynamic(false) sockets();
    /// Light the fuse and stand back.
    Dynamite "dynamite" Fire
        size(0.6, 0.9) rotate(0.0) flip(false) resize() dynamic(true) sockets();
    /// Flies where it points once its fuse is lit, and bursts on impact.
    Rocket "rocket" Fire
        size(0.5, 1.4) rotate(15.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 -0.65);
    /// Fires a steel ball up and forward when its fuse is lit.
    Cannon "cannon" Fire
        size(1.8, 1.2) rotate(0.0) flip(true) resize() dynamic(false) sockets();

    // --- Ropes -----------------------------------------------------------
    /// A fixed point to tie a rope to.
    Hook "hook" Ropes
        size(0.3, 0.4) rotate(90.0) flip(false) resize() dynamic(false)
        sockets(Rope 0.0 -0.1);
    /// Changes the direction of a rope.
    Pulley "pulley" Ropes
        size(0.7, 0.9) rotate(90.0) flip(false) resize() dynamic(false)
        sockets(RopeGuide 0.0 -0.1);
    /// Catches things. Hang it from a rope.
    Bucket "bucket" Ropes
        size(1.0, 1.1) rotate(0.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 0.5);
    /// Very heavy. Great at pulling ropes.
    Weight "weight" Ropes
        size(0.7, 0.8) rotate(0.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 0.35);
    /// Snap shut when their handles are hit, cutting any rope between the blades.
    Scissors "scissors" Ropes
        size(1.2, 0.8) rotate(90.0) flip(true) resize() dynamic(false) sockets();

    // --- Gadgets ---------------------------------------------------------
    /// Touch the trigger plate on top and it punches forward, once.
    BoxingGlove "boxing_glove" Gadgets
        size(1.4, 0.8) rotate(90.0) flip(true) resize() dynamic(false) sockets();
    /// Sharp. Balloons beware.
    Tacks "tacks" Gadgets
        size(0.8, 0.3) rotate(90.0) flip(false) resize() dynamic(false) sockets();
    /// Topples easily.
    Domino "domino" Gadgets
        size(0.2, 1.0) rotate(0.0) flip(false) resize() dynamic(true) sockets();
    /// A sturdy box to push, drop or stack.
    Crate "crate" Gadgets
        size(0.8, 0.8) rotate(0.0) flip(false) resize() dynamic(true) sockets();
    /// Bump it and it scurries forward, turning around at walls.
    ToyMouse "toy_mouse" Gadgets
        size(0.8, 0.45) rotate(0.0) flip(true) resize() dynamic(true) sockets();
    /// Sleeps until a mouse runs in front of it, chases it and pushes aside what is
    /// in the way. A bell or a bang scares it off.
    RobotCat "robot_cat" Gadgets
        size(1.0, 0.9) rotate(0.0) flip(true) resize() dynamic(true) sockets();
    /// Rings when hit.
    Bell "bell" Gadgets
        size(0.8, 1.0) rotate(0.0) flip(false) resize() dynamic(false) sockets();
    /// Things usually have to end up in here.
    Basket "basket" Gadgets
        size(1.4, 1.1) rotate(0.0) flip(false) resize() dynamic(false) sockets();
}

impl PartKind {
    pub fn all() -> impl Iterator<Item = PartKind> {
        CATALOG.iter().map(|def| def.kind)
    }

    pub fn def(self) -> &'static PartDef {
        &CATALOG[self as usize]
    }

    /// Bounding box for a given length; `0.0` selects the default length.
    pub fn size_for(self, length: f32) -> Vec2 {
        let def = self.def();
        match def.resize {
            Some(resize) if length > 0.0 && resize.upright => Vec2::new(def.size.x, length),
            Some(_) if length > 0.0 => Vec2::new(length, def.size.y),
            _ => def.size,
        }
    }

    /// What [`PartView::length`](crate::PartView::length) is for a part of the
    /// given length: the height of upright kinds, the width of all others.
    pub fn extent_for(self, length: f32) -> f32 {
        let size = self.size_for(length);
        if self.is_upright() { size.y } else { size.x }
    }

    /// Whether the length of this kind is its height.
    pub fn is_upright(self) -> bool {
        self.def().resize.is_some_and(|resize| resize.upright)
    }

    /// Made of iron and able to move, so that an electromagnet attracts it.
    pub fn is_magnetic(self) -> bool {
        use PartKind::*;
        matches!(self, SteelBall | Weight | Bucket | ToyMouse)
    }

    pub fn from_id(id: &str) -> Option<PartKind> {
        CATALOG.iter().find(|def| def.id == id).map(|def| def.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent() {
        let mut ids = std::collections::HashSet::new();
        for (index, def) in CATALOG.iter().enumerate() {
            assert_eq!(def.kind as usize, index);
            assert!(ids.insert(def.id), "duplicate id {}", def.id);
            assert_eq!(PartKind::from_id(def.id), Some(def.kind));
            if let Some(r) = def.resize {
                let length = if r.upright { def.size.y } else { def.size.x };
                assert!((r.min..=r.max).contains(&length));
            }
        }
    }

    #[test]
    fn kinds_serialize_as_ids() {
        for def in CATALOG {
            let json = serde_json::to_string(&def.kind).unwrap();
            assert_eq!(json, format!("\"{}\"", def.id));
        }
    }
}
