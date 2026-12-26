//! Puzzle Factory: a physics contraption puzzle game with a level editor.
//!
//! * [`app`]: window, start-up and main loop
//! * [`game`]: the stack of [`screens`] and what they share
//! * [`board`]: building machines, independent of the rules of a level
//! * [`stage`]: a board that can be set in motion, with [`effects`]

pub mod app;
pub mod assets;
pub mod board;
pub mod campaign;
pub mod effects;
pub mod game;
pub mod graphics;
pub mod i18n;
pub mod input;
pub mod journal;
pub mod options;
pub mod pictures;
pub mod runner;
pub mod save;
pub mod screens;
pub mod script;
pub mod share;
pub mod sound;
pub mod stage;
pub mod trial;
pub mod window;
pub mod words;

/// Entry point called by SDL's activity on Android.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn SDL_main(
    _argc: std::ffi::c_int,
    _argv: *mut *mut std::ffi::c_char,
) -> std::ffi::c_int {
    // A panic must not cross into C: it would look like the game vanished
    // without a word.
    let run = std::panic::catch_unwind(|| app::run(options::Options::default()));
    let result = run.unwrap_or_else(|panic| {
        let text = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()));
        Err(text.unwrap_or_else(|| "panic".into()))
    });
    match result {
        Ok(()) => 0,
        Err(error) => {
            app::fatal(&error);
            1
        }
    }
}
