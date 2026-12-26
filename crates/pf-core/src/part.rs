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

    pub fn name(self) -> &'static str {
        match self {
            Category::Balls => "Balls",
            Category::Structure => "Structure",
            Category::Motion => "Motion",
            Category::Power => "Power",
            Category::Fire => "Fire",
            Category::Ropes => "Ropes",
            Category::Gadgets => "Gadgets",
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
    /// Position in the local frame. For resizable parts the `x` coordinate
    /// scales with the length: it is given for the default length.
    pub pos: Vec2,
}

/// Allowed length values for resizable parts.
#[derive(Clone, Copy, Debug)]
pub struct Resize {
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

/// Static description of a part kind.
#[derive(Clone, Copy, Debug)]
pub struct PartDef {
    pub kind: PartKind,
    /// Stable identifier used in level files.
    pub id: &'static str,
    pub name: &'static str,
    /// One-sentence help text.
    pub blurb: &'static str,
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
        Some(Resize {
            min: $min,
            max: $max,
            step: $step,
        })
    };
}

macro_rules! catalog {
    ($(
        $kind:ident $id:literal $name:literal $category:ident
        size($w:literal, $h:literal) rotate($rot:literal) flip($flip:literal)
        resize($($resize:literal)*) dynamic($dynamic:literal)
        sockets($($socket:tt)*)
        $blurb:literal;
    )*) => {
        /// Every kind of machine part.
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[repr(u8)]
        pub enum PartKind {
            $(#[serde(rename = $id)] $kind,)*
        }

        /// Part definitions in palette order, indexed by `PartKind as usize`.
        pub static CATALOG: &[PartDef] = &[$(PartDef {
            kind: PartKind::$kind,
            id: $id,
            name: $name,
            blurb: $blurb,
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
    BowlingBall "bowling_ball" "Bowling Ball" Balls
        size(0.84, 0.84) rotate(0.0) flip(false) resize() dynamic(true) sockets()
        "Heavy and hard to stop. Barely bounces.";
    Basketball "basketball" "Basketball" Balls
        size(0.8, 0.8) rotate(0.0) flip(false) resize() dynamic(true) sockets()
        "Light and very bouncy.";
    TennisBall "tennis_ball" "Tennis Ball" Balls
        size(0.4, 0.4) rotate(0.0) flip(false) resize() dynamic(true) sockets()
        "Small and bouncy. Fits almost anywhere and is easily blown around.";
    SteelBall "steel_ball" "Steel Ball" Balls
        size(0.5, 0.5) rotate(0.0) flip(false) resize() dynamic(true) sockets()
        "Small but heavy.";
    Balloon "balloon" "Balloon" Balls
        size(0.84, 1.1) rotate(0.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 -0.55)
        "Floats upwards and can lift light things tied to it. Pops on sharp or hot objects.";

    // --- Structure -------------------------------------------------------
    WoodPlank "wood_plank" "Wooden Plank" Structure
        size(3.0, 0.25) rotate(15.0) flip(false) resize(1.0 6.0 0.5) dynamic(false) sockets()
        "A fixed plank. Explosions destroy it.";
    BrickWall "brick_wall" "Brick Wall" Structure
        size(2.0, 0.5) rotate(90.0) flip(false) resize(0.5 6.0 0.5) dynamic(false) sockets()
        "Solid bricks. Explosions destroy them.";
    SteelBeam "steel_beam" "Steel Beam" Structure
        size(3.0, 0.3) rotate(15.0) flip(false) resize(1.0 8.0 0.5) dynamic(false) sockets()
        "Slippery and indestructible.";
    Ramp "ramp" "Ramp" Structure
        size(2.0, 1.0) rotate(90.0) flip(true) resize() dynamic(false) sockets()
        "A solid wedge, low on the left and high on the right.";
    Pipe "pipe" "Glass Pipe" Structure
        size(2.0, 1.2) rotate(15.0) flip(false) resize(1.0 5.0 0.5) dynamic(false) sockets()
        "Guides anything small enough to roll through it.";
    PipeElbow "pipe_elbow" "Pipe Elbow" Structure
        size(1.6, 1.6) rotate(90.0) flip(false) resize() dynamic(false) sockets()
        "A 90 degree turn joining its left and bottom openings.";
    Trampoline "trampoline" "Trampoline" Structure
        size(1.6, 0.5) rotate(15.0) flip(false) resize() dynamic(false) sockets()
        "Sends anything that lands on it back up.";

    // --- Motion ----------------------------------------------------------
    Seesaw "seesaw" "Seesaw" Motion
        size(4.0, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Rope -1.85 0.35, Rope 1.85 0.35)
        "Drop something on one end to launch or pull the other. Starts tilted down to the left.";
    Conveyor "conveyor" "Conveyor Belt" Motion
        size(3.0, 0.6) rotate(0.0) flip(false) resize(2.0 6.0 1.0) dynamic(false)
        sockets(Shaft 0.0 0.0)
        "Carries objects when its shaft turns: clockwise moves them to the right.";
    SmallGear "small_gear" "Small Gear" Motion
        size(1.0, 1.0) rotate(0.0) flip(false) resize() dynamic(false)
        sockets(Shaft 0.0 0.0)
        "Meshes with adjacent gears, turning them the opposite way.";
    LargeGear "large_gear" "Large Gear" Motion
        size(2.0, 2.0) rotate(0.0) flip(false) resize() dynamic(false)
        sockets(Shaft 0.0 0.0)
        "Turns a meshed small gear twice as fast.";
    Motor "motor" "Electric Motor" Motion
        size(1.2, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.35 0.0, PowerIn -0.5 -0.3)
        "Turns its shaft clockwise while powered. Flip it to reverse.";
    HamsterWheel "hamster_wheel" "Robo-Hamster Wheel" Motion
        size(1.6, 1.8) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.0 0.1)
        "Bump it and the robot hamster runs for a while, turning the shaft clockwise.";
    Windmill "windmill" "Windmill" Motion
        size(1.8, 1.8) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.0 0.0)
        "Turns clockwise when wind blows on it.";
    Generator "generator" "Generator" Motion
        size(1.2, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(Shaft 0.35 0.0, PowerOut -0.5 -0.3)
        "Produces electricity while its shaft turns.";

    // --- Power -----------------------------------------------------------
    Outlet "outlet" "Wall Outlet" Power
        size(0.6, 0.8) rotate(0.0) flip(false) resize() dynamic(false)
        sockets(PowerOut 0.0 0.0)
        "Always has power.";
    Switch "switch" "Paddle Switch" Power
        size(0.8, 1.0) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerIn 0.0 -0.35, PowerOut 0.2 -0.35)
        "Toggles when something hits the paddle on top. Starts switched off.";
    Button "button" "Big Red Button" Power
        size(0.9, 0.4) rotate(90.0) flip(false) resize() dynamic(false)
        sockets(PowerIn -0.35 -0.12, PowerOut 0.35 -0.12)
        "Passes power only while something presses it.";
    SolarPanel "solar_panel" "Solar Panel" Power
        size(1.4, 0.8) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerOut 0.0 -0.35)
        "Produces electricity when a lamp or flashlight shines on it.";
    Fan "fan" "Electric Fan" Power
        size(1.0, 1.5) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerIn -0.35 -0.65)
        "Blows light objects away while powered.";
    Lamp "lamp" "Desk Lamp" Power
        size(0.9, 1.2) rotate(0.0) flip(true) resize() dynamic(false)
        sockets(PowerIn -0.35 -0.5)
        "Lights up while powered.";
    Flashlight "flashlight" "Flashlight" Power
        size(1.2, 0.5) rotate(15.0) flip(true) resize() dynamic(false) sockets()
        "Bump it to switch on its beam.";
    Magnifier "magnifier" "Magnifying Glass" Power
        size(0.7, 1.4) rotate(0.0) flip(true) resize() dynamic(false) sockets()
        "Focuses light passing through it into a beam that lights fuses.";

    // --- Fire ------------------------------------------------------------
    Candle "candle" "Candle" Fire
        size(0.4, 0.9) rotate(0.0) flip(false) resize() dynamic(false) sockets()
        "Its flame lights fuses, burns ropes and pops balloons.";
    Dynamite "dynamite" "Dynamite" Fire
        size(0.6, 0.9) rotate(0.0) flip(false) resize() dynamic(true) sockets()
        "Light the fuse and stand back.";
    Rocket "rocket" "Rocket" Fire
        size(0.5, 1.4) rotate(15.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 -0.65)
        "Flies where it points once its fuse is lit, and bursts on impact.";
    Cannon "cannon" "Cannon" Fire
        size(1.8, 1.2) rotate(0.0) flip(true) resize() dynamic(false) sockets()
        "Fires a steel ball up and forward when its fuse is lit.";

    // --- Ropes -----------------------------------------------------------
    Hook "hook" "Eye Bolt" Ropes
        size(0.3, 0.4) rotate(90.0) flip(false) resize() dynamic(false)
        sockets(Rope 0.0 -0.1)
        "A fixed point to tie a rope to.";
    Pulley "pulley" "Pulley" Ropes
        size(0.7, 0.9) rotate(90.0) flip(false) resize() dynamic(false)
        sockets(RopeGuide 0.0 -0.1)
        "Changes the direction of a rope.";
    Bucket "bucket" "Bucket" Ropes
        size(1.0, 1.1) rotate(0.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 0.5)
        "Catches things. Hang it from a rope.";
    Weight "weight" "Counterweight" Ropes
        size(0.7, 0.8) rotate(0.0) flip(false) resize() dynamic(true)
        sockets(Rope 0.0 0.35)
        "Very heavy. Great at pulling ropes.";
    Scissors "scissors" "Scissors" Ropes
        size(1.2, 0.8) rotate(90.0) flip(true) resize() dynamic(false) sockets()
        "Snap shut when their handles are hit, cutting any rope between the blades.";

    // --- Gadgets ---------------------------------------------------------
    BoxingGlove "boxing_glove" "Boxing Glove" Gadgets
        size(1.4, 0.8) rotate(90.0) flip(true) resize() dynamic(false) sockets()
        "Touch the trigger plate on top and it punches forward, once.";
    Tacks "tacks" "Thumbtacks" Gadgets
        size(0.8, 0.3) rotate(90.0) flip(false) resize() dynamic(false) sockets()
        "Sharp. Balloons beware.";
    Domino "domino" "Domino" Gadgets
        size(0.2, 1.0) rotate(0.0) flip(false) resize() dynamic(true) sockets()
        "Topples easily.";
    Crate "crate" "Wooden Crate" Gadgets
        size(0.8, 0.8) rotate(0.0) flip(false) resize() dynamic(true) sockets()
        "A sturdy box to push, drop or stack.";
    ToyMouse "toy_mouse" "Clockwork Mouse" Gadgets
        size(0.8, 0.45) rotate(0.0) flip(true) resize() dynamic(true) sockets()
        "Bump it and it scurries forward, turning around at walls.";
    Bell "bell" "Bell" Gadgets
        size(0.8, 1.0) rotate(0.0) flip(false) resize() dynamic(false) sockets()
        "Rings when hit.";
    Basket "basket" "Goal Basket" Gadgets
        size(1.4, 1.1) rotate(0.0) flip(false) resize() dynamic(false) sockets()
        "Things usually have to end up in here.";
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
        if def.resize.is_some() && length > 0.0 {
            Vec2::new(length, def.size.y)
        } else {
            def.size
        }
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
                assert!((r.min..=r.max).contains(&def.size.x));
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
