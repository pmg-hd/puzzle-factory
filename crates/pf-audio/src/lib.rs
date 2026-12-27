//! Sound for Puzzle Factory: a sample mixer and a soundtrack that follows the
//! game, both independent of any audio device.
//!
//! [`AudioEngine`] belongs to the audio callback, which pulls interleaved
//! stereo with [`AudioEngine::fill`]. [`AudioHandle`] is the remote control for
//! the game: cheap to clone, usable from any thread and never blocking for
//! longer than it takes to copy a few values. Decoding and composing happen on
//! a loader thread; until a sound or theme is ready it is simply not heard.

mod density;
mod engine;
mod limiter;
mod loader;
mod mixer;
pub mod music;
pub mod sfx;

pub use engine::{AudioEngine, AudioHandle, Volumes};
pub use music::{MusicPhase, MusicState, MusicTheme, Stinger};
pub use sfx::{Impact, Material, Play, Sfx, Size};
