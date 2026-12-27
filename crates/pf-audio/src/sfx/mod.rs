//! The catalogue of sound effects and how collisions map onto it.

pub mod bank;
mod gadgets;
pub(crate) mod synth;

/// Surface families with their own impact recordings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Material {
    Wood,
    Metal,
    Stone,
    Glass,
    Rubber,
    Soft,
    Plastic,
}

impl Material {
    pub const ALL: [Self; 7] = [
        Self::Wood,
        Self::Metal,
        Self::Stone,
        Self::Glass,
        Self::Rubber,
        Self::Soft,
        Self::Plastic,
    ];

    fn name(self) -> &'static str {
        [
            "wood", "metal", "stone", "glass", "rubber", "soft", "plastic",
        ][self as usize]
    }

    /// How much of a collision this surface contributes to the sound.
    fn voice(self) -> f32 {
        [0.8, 1.0, 0.75, 1.0, 0.6, 0.45, 0.8][self as usize]
    }

    /// How freely the other body can ring when it hits this surface.
    fn lets_ring(self) -> f32 {
        [0.95, 1.0, 1.0, 1.0, 0.6, 0.4, 0.9][self as usize]
    }
}

/// Weight class of an impact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    Light,
    Medium,
    Heavy,
}

impl Size {
    pub const ALL: [Self; 3] = [Self::Light, Self::Medium, Self::Heavy];
    /// Masses in kg at which the next class begins.
    const LIMITS: [f32; 2] = [0.6, 4.0];

    fn name(self) -> &'static str {
        ["light", "medium", "heavy"][self as usize]
    }

    fn of(mass: f32) -> Self {
        match mass {
            m if m < Self::LIMITS[0] => Self::Light,
            m if m < Self::LIMITS[1] => Self::Medium,
            _ => Self::Heavy,
        }
    }
}

const IMPACTS: usize = Material::ALL.len() * Size::ALL.len();

/// How a sound comes into being.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    /// Recorded takes, `<name>_<n>.ogg`.
    Recorded(u8),
    /// A recorded loop, `loop_<name>.ogg`.
    Loop,
    /// Takes made with tono.
    Synth(u8),
    /// A loop made with tono.
    SynthLoop,
    /// The same, but made so that its end leads into its start.
    SynthCycle,
}

/// Static description of one sound effect.
#[derive(Clone, Copy, Debug)]
struct Entry {
    origin: Origin,
    /// Level in the mix. All sounds are stored equally loud.
    gain_db: f32,
    /// Random detune per play, as a fraction.
    detune: f32,
}

macro_rules! catalogue {
    ($($(#[$doc:meta])* $variant:ident = $name:literal $origin:expr, $gain:literal dB, $detune:literal;)*) => {
        /// Every sound effect of the game.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Sfx {
            /// A single collision sound; [`Sfx::impact`] picks and mixes them.
            Impact(Material, Size),
            $($(#[$doc])* $variant,)*
        }

        #[derive(Clone, Copy)]
        enum Row { $($variant,)* Count }

        impl Sfx {
            /// Number of different sound effects.
            pub const COUNT: usize = IMPACTS + Row::Count as usize;

            /// Position in tables indexed by effect.
            pub fn index(self) -> usize {
                match self {
                    Self::Impact(material, size) => material as usize * Size::ALL.len() + size as usize,
                    $(Self::$variant => IMPACTS + Row::$variant as usize,)*
                }
            }

            /// Every sound effect in the order of [`Sfx::index`].
            pub fn all() -> impl Iterator<Item = Self> {
                Material::ALL
                    .into_iter()
                    .flat_map(|m| Size::ALL.into_iter().map(move |s| Self::Impact(m, s)))
                    .chain([$(Self::$variant,)*])
            }

            /// Base name of its files.
            pub fn name(self) -> String {
                match self {
                    Self::Impact(material, size) => format!("{}_{}", material.name(), size.name()),
                    $(Self::$variant => $name.to_owned(),)*
                }
            }

            fn entry(self) -> Entry {
                match self {
                    Self::Impact(material, _) => Entry {
                        origin: match material {
                            Material::Rubber => Origin::Synth(3),
                            Material::Plastic => Origin::Recorded(3),
                            _ => Origin::Recorded(5),
                        },
                        gain_db: -4.0,
                        detune: 0.05,
                    },
                    $(Self::$variant => Entry { origin: $origin, gain_db: $gain, detune: $detune },)*
                }
            }
        }
    };
}

use Origin::{Loop, Recorded, Synth, SynthCycle, SynthLoop};

catalogue! {
    Trampoline = "trampoline" Recorded(3), -7.0 dB, 0.04;
    BalloonPop = "balloon_pop" Synth(3), -2.0 dB, 0.05;
    RopeCut = "rope_cut" Recorded(2), -5.0 dB, 0.05;
    /// A slack rope pulled tight.
    RopeTaut = "rope_taut" Synth(3), -9.0 dB, 0.08;
    /// Loop: a burning fuse.
    Fuse = "fuse" SynthLoop, -5.0 dB, 0.0;
    Explosion = "explosion" Synth(2), 0.0 dB, 0.05;
    ShatterWood = "shatter_wood" Recorded(2), -3.0 dB, 0.06;
    ShatterBrick = "shatter_brick" Recorded(2), -2.0 dB, 0.06;
    ShatterGlass = "shatter_glass" Recorded(2), -4.0 dB, 0.04;
    Cannon = "cannon" Synth(2), -1.0 dB, 0.04;
    /// Loop: a burning rocket motor.
    Rocket = "rocket" SynthLoop, -3.0 dB, 0.0;
    SwitchOn = "switch_on" Recorded(2), -6.0 dB, 0.03;
    SwitchOff = "switch_off" Recorded(2), -6.0 dB, 0.03;
    ButtonDown = "button_down" Recorded(2), -6.0 dB, 0.02;
    ButtonUp = "button_up" Recorded(1), -9.0 dB, 0.03;
    /// A lamp or flashlight turning on or off.
    LampClick = "lamp_click" Recorded(2), -9.0 dB, 0.03;
    /// Loop: a running fan.
    Fan = "fan" Loop, -5.0 dB, 0.0;
    /// Loop: an electric motor.
    Motor = "motor" Loop, -7.0 dB, 0.0;
    /// Loop: a moving conveyor belt.
    Conveyor = "conveyor" Loop, -6.0 dB, 0.0;
    /// Loop: a hamster running in its wheel.
    HamsterWheel = "hamster_wheel" Loop, -5.0 dB, 0.0;
    /// Loop: turning gears.
    Gears = "gears" Loop, -8.0 dB, 0.0;
    /// Loop: the patter of a clockwork mouse.
    Mouse = "mouse" Loop, -6.0 dB, 0.0;
    Bell = "bell" Recorded(3), -5.0 dB, 0.01;
    GlovePunch = "glove_punch" Recorded(3), -3.0 dB, 0.04;
    /// Scissors snipping.
    Scissors = "scissors" Recorded(2), -6.0 dB, 0.03;
    GearJam = "gear_jam" Recorded(1), -4.0 dB, 0.04;
    MagnetOn = "magnet_on" Synth(2), -9.0 dB, 0.02;
    MagnetOff = "magnet_off" Synth(2), -11.0 dB, 0.02;
    /// Loop: an electromagnet with power.
    MagnetHum = "magnet_hum" SynthCycle, -15.0 dB, 0.0;
    /// Iron clacking onto an electromagnet.
    MagnetCatch = "magnet_catch" Synth(3), -6.0 dB, 0.05;
    /// Loop: the winch and the chain of a lift.
    Lift = "lift" SynthCycle, -9.0 dB, 0.0;
    /// The tray of a lift arriving at one of its ends.
    LiftStop = "lift_stop" Synth(2), -9.0 dB, 0.03;
    /// Winding up a kitchen timer.
    TimerStart = "timer_start" Synth(2), -12.0 dB, 0.02;
    /// Two takes, which alternate: tick, tock.
    TimerTick = "timer_tick" Synth(2), -18.5 dB, 0.01;
    TimerRing = "timer_ring" Synth(1), -14.0 dB, 0.01;
    /// Loop: the servos and tyres of a robot cat that runs.
    CatRun = "cat_run" SynthCycle, -11.0 dB, 0.0;
    /// Loop: a pleased robot cat.
    CatPurr = "cat_purr" SynthCycle, -10.0 dB, 0.0;
    /// A robot cat that wakes up or wonders.
    CatChirp = "cat_chirp" Synth(2), -11.0 dB, 0.04;
    CatMeow = "cat_meow" Synth(3), -10.0 dB, 0.03;
    CatHiss = "cat_hiss" Synth(2), -11.0 dB, 0.04;
    /// Light that meets a mirror.
    Glint = "glint" Synth(2), -20.0 dB, 0.02;
    UiClick = "ui_click" Recorded(1), -9.0 dB, 0.02;
    UiHover = "ui_hover" Recorded(1), -20.0 dB, 0.03;
    UiBack = "ui_back" Recorded(1), -9.0 dB, 0.02;
    UiPick = "ui_pick" Recorded(1), -10.0 dB, 0.04;
    UiPlace = "ui_place" Recorded(1), -6.0 dB, 0.04;
    UiRotate = "ui_rotate" Recorded(1), -11.0 dB, 0.04;
    UiInvalid = "ui_invalid" Recorded(1), -8.0 dB, 0.0;
    UiTab = "ui_tab" Recorded(1), -11.0 dB, 0.02;
    /// The lever that sets the machine in motion.
    MachineStart = "machine_start" Recorded(1), -4.0 dB, 0.0;
    MachineStop = "machine_stop" Recorded(1), -5.0 dB, 0.0;
    /// Stands in for the musical chime when no music is playing.
    GoalMet = "goal_met" Recorded(1), -7.0 dB, 0.0;
    /// Stands in for the fanfare when no music is playing.
    Solved = "solved" Recorded(1), -6.0 dB, 0.0;
}

/// Playback parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    /// Linear gain on top of the level the sound has in the mix.
    pub gain: f32,
    /// -1 (left) to 1 (right).
    pub pan: f32,
    /// Playback speed; 2 is an octave up.
    pub pitch: f32,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: 0.0,
            pitch: 1.0,
        }
    }
}

impl Play {
    pub fn gain(gain: f32) -> Self {
        Self {
            gain,
            ..Self::default()
        }
    }

    pub fn panned(self, pan: f32) -> Self {
        Self { pan, ..self }
    }

    pub fn pitched(self, pitch: f32) -> Self {
        Self { pitch, ..self }
    }

    /// Replaces values no sound can be played with.
    pub(crate) fn sanitised(self) -> Self {
        let or = |x: f32, default: f32| if x.is_finite() { x } else { default };
        Self {
            gain: or(self.gain, 0.0).clamp(0.0, 4.0),
            pan: or(self.pan, 0.0).clamp(-1.0, 1.0),
            pitch: or(self.pitch, 1.0).clamp(0.125, 8.0),
        }
    }
}

/// The sounds of one collision: the body that rings most, and the other one
/// underneath it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Impact {
    pub layers: [Option<(Sfx, Play)>; 2],
}

impl Impact {
    pub fn is_silent(&self) -> bool {
        self.layers[0].is_none()
    }
}

impl Sfx {
    /// Linear level in the mix.
    pub(crate) fn gain(self) -> f32 {
        10f32.powf(self.entry().gain_db / 20.0)
    }

    pub(crate) fn detune(self) -> f32 {
        self.entry().detune
    }

    /// Whether the sound repeats until it is stopped.
    pub fn is_loop(self) -> bool {
        matches!(self.entry().origin, Loop | SynthLoop | SynthCycle)
    }

    /// Chooses the sounds of a collision between surfaces `a` and `b`. `mass`
    /// is that of the lighter body in kg, `strength` the approach speed in m/s.
    /// Contacts too gentle to hear give a silent result.
    pub fn impact(a: Material, b: Material, mass: f32, strength: f32) -> Impact {
        const SILENT_BELOW: f32 = 0.25;
        const FULL_AT: f32 = 8.0;
        if strength.is_nan() || strength <= SILENT_BELOW || !mass.is_finite() {
            return Impact::default();
        }
        let size = Size::of(mass);
        let speed = ((strength - SILENT_BELOW) / (FULL_AT - SILENT_BELOW)).min(1.0);
        // Loudness grows quickly at first, as it does for the ear.
        let loudness = (0.06 + 0.94 * speed.powf(0.8)) * [0.65, 0.85, 1.0][size as usize];
        // Within a class, heavier bodies sound lower. Hard hits sound brighter.
        let centre = [0.2, 1.6, 8.0][size as usize];
        let pitch = (centre / mass.max(0.01)).powf(0.08).clamp(0.8, 1.25) * (0.96 + 0.08 * speed);

        let level = |own: Material, other: Material| own.voice() * other.lets_ring();
        let (first, second) = if level(a, b) >= level(b, a) {
            (a, b)
        } else {
            (b, a)
        };
        let play = |gain: f32| Play {
            gain: loudness * gain,
            pan: 0.0,
            pitch,
        };
        let mut layers = [
            Some((Self::Impact(first, size), play(level(first, second)))),
            None,
        ];
        if first != second {
            layers[1] = Some((Self::Impact(second, size), play(level(second, first) * 0.6)));
        }
        Impact { layers }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indices_follow_the_listing() {
        assert_eq!(Sfx::all().count(), Sfx::COUNT);
        for (position, sfx) in Sfx::all().enumerate() {
            assert_eq!(sfx.index(), position, "{sfx:?}");
        }
        let names: std::collections::HashSet<_> = Sfx::all().map(Sfx::name).collect();
        assert_eq!(names.len(), Sfx::COUNT);
    }

    #[test]
    fn impacts_do_not_depend_on_the_order_of_the_bodies() {
        for a in Material::ALL {
            for b in Material::ALL {
                let (ab, ba) = (Sfx::impact(a, b, 1.0, 3.0), Sfx::impact(b, a, 1.0, 3.0));
                let sounds = |i: Impact| {
                    let mut names: Vec<_> =
                        i.layers.iter().flatten().map(|(s, _)| s.name()).collect();
                    names.sort();
                    names
                };
                assert_eq!(sounds(ab), sounds(ba));
                assert!(!ab.is_silent());
            }
        }
    }

    #[test]
    fn impacts_scale_with_speed_and_mass() {
        let gain = |mass, strength| {
            Sfx::impact(Material::Wood, Material::Metal, mass, strength).layers[0]
                .map_or(0.0, |(_, p)| p.gain)
        };
        assert_eq!(gain(1.0, 0.1), 0.0);
        assert_eq!(gain(1.0, f32::NAN), 0.0);
        assert!(gain(1.0, 1.0) < gain(1.0, 4.0));
        assert!(gain(0.1, 4.0) < gain(10.0, 4.0));
        assert_eq!(gain(1.0, 100.0), gain(1.0, 50.0));
        let first = |mass| {
            Sfx::impact(Material::Wood, Material::Wood, mass, 4.0).layers[0]
                .unwrap()
                .0
        };
        assert_eq!(first(0.1), Sfx::Impact(Material::Wood, Size::Light));
        assert_eq!(first(20.0), Sfx::Impact(Material::Wood, Size::Heavy));
    }

    #[test]
    fn the_livelier_surface_leads() {
        let lead = |a, b| Sfx::impact(a, b, 1.0, 4.0).layers[0].unwrap().0;
        assert_eq!(
            lead(Material::Wood, Material::Metal),
            Sfx::Impact(Material::Metal, Size::Medium)
        );
        assert_eq!(
            lead(Material::Rubber, Material::Wood),
            Sfx::Impact(Material::Rubber, Size::Medium)
        );
    }

    #[test]
    fn odd_parameters_are_tamed() {
        let play = Play {
            gain: f32::NAN,
            pan: 7.0,
            pitch: 0.0,
        }
        .sanitised();
        assert_eq!(
            play,
            Play {
                gain: 0.0,
                pan: 1.0,
                pitch: 0.125
            }
        );
    }
}
