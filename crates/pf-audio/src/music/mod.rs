//! Dynamic soundtrack: original scores rendered and mixed with tono.

pub mod arrange;
pub mod director;
pub mod drummer;
pub mod drums;
mod glide;
mod layers;
pub mod loudness;
pub mod notation;
pub mod pack;
pub mod render;
pub mod resample;
mod room;
pub mod score;
pub mod themes;

/// Sample rate of all rendered music. The engine resamples to the device
/// rate; 32 kHz keeps everything audible in this material at two thirds of
/// the CPU time and memory of 48 kHz.
pub const MUSIC_RATE: u32 = 32_000;

/// The available compositions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MusicTheme {
    /// "Open Workshop", for menus and the editor.
    Menu,
    /// "Marimba Mischief", light swing.
    Marimba,
    /// "Blueprint Bossa", relaxed bossa nova.
    Bossa,
    /// "Escapement", quirky clockwork march.
    Clockwork,
}

impl MusicTheme {
    pub const ALL: [Self; 4] = [Self::Menu, Self::Marimba, Self::Bossa, Self::Clockwork];
    /// The themes meant for levels.
    pub const GAMEPLAY: [Self; 3] = [Self::Marimba, Self::Bossa, Self::Clockwork];
}

/// What the game is doing, which decides how the theme is arranged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MusicPhase {
    /// Menus: rhythm and melody at an easy level.
    #[default]
    Menu,
    /// The machine is being built: a sparse bed with room to think.
    Build,
    /// The machine runs: drums and melody, more layers with more action.
    Run,
    /// Entering this phase plays the fanfare, then the full arrangement.
    Solved,
}

/// Everything the soundtrack reacts to. Cheap to send every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicState {
    pub theme: MusicTheme,
    pub phase: MusicPhase,
    /// How much is happening in the machine, 0..1.
    pub intensity: f32,
    /// Fraction of the goals that are met, 0..1.
    pub progress: f32,
}

/// Musical one-shots, played on the beat in the key of the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stinger {
    /// A rising chime through the current chord.
    GoalMet,
    /// The fanfare. Entering [`MusicPhase::Solved`] plays it as well; asking
    /// for both plays it once.
    Solved,
    /// One soft note of the current chord.
    Placed,
}

/// Drive from which the layer reserved for a solved level is heard.
pub const SOLVED_ENTER: f32 = 0.95;
