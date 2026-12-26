//! What the game feeds into the interface every frame.

use crate::geom::Insets;
use glam::Vec2;

/// Editing and navigation keys the interface reacts to. Printable characters
/// arrive through [`Input::text`] instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    A,
    C,
    V,
    X,
}

/// A key press or an auto-repeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub shift: bool,
    /// Ctrl, or Cmd on Apple keyboards.
    pub ctrl: bool,
}

impl KeyEvent {
    pub const fn new(key: Key) -> Self {
        Self {
            key,
            shift: false,
            ctrl: false,
        }
    }

    pub const fn shift(key: Key) -> Self {
        Self {
            key,
            shift: true,
            ctrl: false,
        }
    }

    pub const fn ctrl(key: Key) -> Self {
        Self {
            key,
            shift: false,
            ctrl: true,
        }
    }
}

/// Everything the interface needs to know about one frame. All positions and
/// sizes are physical pixels.
#[derive(Clone, Debug)]
pub struct Input {
    /// Render target size.
    pub screen: Vec2,
    /// Physical pixels per logical pixel; see [`crate::ui_scale`].
    pub scale: f32,
    /// Screen edges covered by cut-outs, system bars or the on-screen keyboard.
    pub safe_area: Insets,
    /// Seconds since the previous frame.
    pub dt: f32,

    /// Mouse position or primary finger. `None` when the mouse left the window
    /// or no finger is down (report the position on the release frame).
    pub pointer: Option<Vec2>,
    pub is_touch: bool,
    /// Primary button or finger is down.
    pub down: bool,
    /// Went down since the last frame. May be set together with `released`.
    pub pressed: bool,
    /// Went up since the last frame.
    pub released: bool,
    /// The gesture was taken over, for example by a second finger: forget it
    /// without clicking anything.
    pub cancelled: bool,
    /// Wheel movement in notches: `y` is positive away from the user, `x`
    /// positive to the right.
    pub wheel: Vec2,

    /// Text typed since the last frame.
    pub text: String,
    pub keys: Vec<KeyEvent>,
    /// Clipboard contents, in answer to [`crate::ClipboardRequest::Paste`].
    pub paste: Option<String>,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            screen: Vec2::new(1280.0, 720.0),
            scale: 1.0,
            safe_area: Insets::default(),
            dt: 1.0 / 60.0,
            pointer: None,
            is_touch: false,
            down: false,
            pressed: false,
            released: false,
            cancelled: false,
            wheel: Vec2::ZERO,
            text: String::new(),
            keys: Vec::new(),
            paste: None,
        }
    }
}

impl Input {
    /// Clears the per-frame events, keeping the persistent state, so one
    /// `Input` can be reused by an event loop.
    pub fn end_frame(&mut self) {
        self.pressed = false;
        self.released = false;
        self.cancelled = false;
        self.wheel = Vec2::ZERO;
        self.text.clear();
        self.keys.clear();
        self.paste = None;
        if self.is_touch && !self.down {
            self.pointer = None;
        }
    }
}

/// Recommended [`Input::scale`] for a screen: the system display density,
/// adjusted so that the interface always has between 400 and 1080 logical
/// pixels of height. That keeps controls reachable on small phones and
/// readable on a 4K television that reports a density of 1.
pub fn ui_scale(screen: Vec2, density: f32) -> f32 {
    let density = if density.is_finite() && density > 0.0 {
        density
    } else {
        1.0
    };
    let height = screen.y.max(1.0);
    density
        .clamp(height / 1080.0, (height / 400.0).max(height / 1080.0))
        .max(0.25)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;

    #[test]
    fn scale_covers_target_devices() {
        assert_eq!(ui_scale(vec2(1280.0, 720.0), 1.0), 1.0);
        assert_eq!(ui_scale(vec2(3840.0, 2160.0), 1.0), 2.0);
        assert_eq!(ui_scale(vec2(3840.0, 2160.0), 2.0), 2.0);
        assert_eq!(ui_scale(vec2(2400.0, 1080.0), 2.5), 2.5);
        assert_eq!(ui_scale(vec2(1280.0, 720.0), 3.0), 1.8);
        assert_eq!(ui_scale(vec2(1280.0, 720.0), f32::NAN), 1.0);
    }
}
