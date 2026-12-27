//! Turns SDL events into what the interface and the workshop understand.

use crate::script::Action;
use glam::{Vec2, vec2};
use pf_ui::{Input, KeyEvent};
use sdl3::event::Event;
use sdl3::keyboard::{Keycode, Mod};
use sdl3::mouse::{MouseButton, MouseWheelDirection};

/// Keys that the game itself reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// Letter or digit, in lower case.
    Char(char),
    Space,
    Enter,
    Escape,
    Tab,
    Delete,
    Left,
    Right,
    Up,
    Down,
    /// The back button of Android.
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub shift: bool,
    pub ctrl: bool,
    pub repeat: bool,
}

/// Input of one frame. Positions are physical pixels.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// Pointer, wheel and text, for the interface and the workshop alike.
    pub ui: Input,
    pub keys: Vec<KeyPress>,
    /// Movement of the view by two fingers or the right or middle mouse button.
    pub pan: Vec2,
    /// Factor by which two fingers moved apart; 1 without a gesture.
    pub pinch: f32,
    /// Middle of the gesture.
    pub pinch_at: Vec2,
    /// The shift key is held.
    pub shift: bool,
}

impl Frame {
    /// The same moment without anything that the player does.
    pub fn quiet(&self) -> Self {
        Self {
            ui: Input {
                screen: self.ui.screen,
                scale: self.ui.scale,
                safe_area: self.ui.safe_area,
                dt: self.ui.dt,
                is_touch: self.ui.is_touch,
                ..Input::default()
            },
            pinch: 1.0,
            ..Self::default()
        }
    }

    pub fn pressed(&self, key: Key) -> bool {
        self.keys.iter().any(|k| k.key == key && !k.repeat)
    }

    /// Whether the player did anything, or still holds something down.
    pub fn is_used(&self) -> bool {
        let ui = &self.ui;
        ui.down
            || ui.pressed
            || ui.released
            || ui.cancelled
            || ui.wheel != Vec2::ZERO
            || !(ui.keys.is_empty() && ui.text.is_empty() && self.keys.is_empty())
            || self.pan != Vec2::ZERO
            || self.pinch != 1.0
    }
}

#[derive(Clone, Copy, Debug)]
struct Finger {
    id: u64,
    pos: Vec2,
}

/// Collects events between frames.
#[derive(Debug, Default)]
pub struct InputState {
    frame: Frame,
    /// Size of the picture in pixels.
    size: Vec2,
    /// Pixels per window unit; mouse positions come in window units.
    density: f32,
    fingers: Vec<Finger>,
    /// Two fingers move the view; what is left of the gesture must not click.
    gesture: bool,
    /// A mouse button other than the first moves the view.
    panning: bool,
    /// Where a script pointed last.
    scripted: Vec2,
}

impl InputState {
    pub fn new(size: (u32, u32), density: f32) -> Self {
        let mut state = Self::default();
        state.frame.pinch = 1.0;
        state.resize(size, density);
        state
    }

    pub fn resize(&mut self, size: (u32, u32), density: f32) {
        self.size = vec2(size.0 as f32, size.1 as f32);
        self.density = if density > 0.0 { density } else { 1.0 };
        self.frame.ui.screen = self.size;
    }

    /// The persistent part of the interface input: scale, insets, clipboard.
    pub fn ui(&mut self) -> &mut Input {
        &mut self.frame.ui
    }

    /// What happened since the last call.
    pub fn take(&mut self, dt: f32) -> Frame {
        self.frame.ui.dt = dt;
        let frame = self.frame.clone();
        self.frame.ui.end_frame();
        self.frame.keys.clear();
        self.frame.pan = Vec2::ZERO;
        self.frame.pinch = 1.0;
        frame
    }

    /// Forgets everything that is held, when the window loses the focus.
    pub fn release_all(&mut self) {
        if self.frame.ui.down {
            self.cancel();
        }
        self.fingers.clear();
        (self.gesture, self.panning) = (false, false);
        self.frame.shift = false;
    }

    pub fn event(&mut self, event: &Event) {
        match event {
            Event::MouseMotion { x, y, .. } => self.mouse_moved(vec2(*x, *y) * self.density),
            Event::MouseButtonDown {
                mouse_btn, x, y, ..
            } => {
                self.mouse_moved(vec2(*x, *y) * self.density);
                match mouse_btn {
                    MouseButton::Left => self.press(),
                    MouseButton::Right | MouseButton::Middle => self.panning = true,
                    _ => {}
                }
            }
            Event::MouseButtonUp {
                mouse_btn, x, y, ..
            } => {
                self.mouse_moved(vec2(*x, *y) * self.density);
                match mouse_btn {
                    MouseButton::Left => self.release(),
                    MouseButton::Right | MouseButton::Middle => self.panning = false,
                    _ => {}
                }
            }
            Event::MouseWheel {
                x, y, direction, ..
            } => {
                let sign = match direction {
                    MouseWheelDirection::Flipped => -1.0,
                    _ => 1.0,
                };
                self.frame.ui.wheel += vec2(*x, *y) * sign;
            }
            Event::FingerDown {
                finger_id, x, y, ..
            } => self.finger_down(*finger_id, vec2(*x, *y) * self.size),
            Event::FingerMotion {
                finger_id, x, y, ..
            } => self.finger_moved(*finger_id, vec2(*x, *y) * self.size),
            Event::FingerUp { finger_id, .. } => self.finger_up(*finger_id, false),
            Event::FingerCanceled { finger_id, .. } => self.finger_up(*finger_id, true),
            Event::TextInput { text, .. } => self.frame.ui.text.push_str(text),
            Event::KeyDown {
                keycode: Some(Keycode::LShift | Keycode::RShift),
                ..
            } => self.frame.shift = true,
            Event::KeyUp {
                keycode: Some(Keycode::LShift | Keycode::RShift),
                ..
            } => self.frame.shift = false,
            Event::KeyDown {
                keycode: Some(code),
                keymod,
                repeat,
                ..
            } => self.key_down(*code, *keymod, *repeat),
            _ => {}
        }
    }

    fn mouse_moved(&mut self, pos: Vec2) {
        let ui = &mut self.frame.ui;
        if self.panning
            && let Some(last) = ui.pointer
        {
            self.frame.pan += pos - last;
        }
        ui.pointer = Some(pos);
        ui.is_touch = false;
    }

    fn press(&mut self) {
        self.frame.ui.pressed = true;
        self.frame.ui.down = true;
    }

    fn release(&mut self) {
        if self.frame.ui.down {
            self.frame.ui.released = true;
            self.frame.ui.down = false;
        }
    }

    /// The press was none, even if it began in the same frame.
    fn cancel(&mut self) {
        self.frame.ui.cancelled = true;
        self.frame.ui.pressed = false;
        self.frame.ui.down = false;
    }

    /// Middle and spread of the first two fingers.
    fn spread(&self) -> Option<(Vec2, f32)> {
        let [a, b, ..] = self.fingers[..] else {
            return None;
        };
        // Fingers that touch each other would give wild factors.
        Some(((a.pos + b.pos) * 0.5, a.pos.distance(b.pos).max(20.0)))
    }

    fn finger_down(&mut self, id: u64, pos: Vec2) {
        self.fingers.push(Finger { id, pos });
        self.frame.ui.is_touch = true;
        if self.fingers.len() == 1 && !self.gesture {
            self.frame.ui.pointer = Some(pos);
            self.press();
        } else if !self.gesture {
            self.gesture = true;
            self.cancel();
        }
    }

    fn finger_moved(&mut self, id: u64, pos: Vec2) {
        let before = self.spread();
        let Some(index) = self.fingers.iter().position(|f| f.id == id) else {
            return;
        };
        self.fingers[index].pos = pos;
        if !self.gesture {
            if index == 0 {
                self.frame.ui.pointer = Some(pos);
            }
        } else if let (Some((from, near)), Some((to, far))) = (before, self.spread()) {
            self.frame.pan += to - from;
            self.frame.pinch *= far / near;
            self.frame.pinch_at = to;
        }
    }

    fn finger_up(&mut self, id: u64, cancelled: bool) {
        self.fingers.retain(|f| f.id != id);
        if !self.gesture {
            if cancelled {
                self.cancel();
            } else {
                self.release();
            }
        }
        if self.fingers.is_empty() {
            self.gesture = false;
        }
    }

    fn key_down(&mut self, code: Keycode, keymod: Mod, repeat: bool) {
        let shift = keymod.intersects(Mod::LSHIFTMOD | Mod::RSHIFTMOD);
        let ctrl = keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD | Mod::LGUIMOD | Mod::RGUIMOD);
        if let Some(key) = ui_key(code) {
            self.frame.ui.keys.push(KeyEvent { key, shift, ctrl });
        }
        if let Some(key) = game_key(code) {
            self.frame.keys.push(KeyPress {
                key,
                shift,
                ctrl,
                repeat,
            });
        }
    }

    /// Performs a scripted action. Pictures are up to the caller.
    pub fn act(&mut self, action: &Action, touch: bool) {
        match action {
            Action::Point(pos) => {
                self.frame.ui.is_touch = touch;
                self.scripted = *pos;
                self.frame.ui.pointer = Some(*pos);
            }
            Action::Down => {
                // A finger only has a position while it touches the screen.
                self.frame.ui.pointer = Some(self.scripted);
                self.press();
            }
            Action::Up => self.release(),
            Action::Wheel(notches) => self.frame.ui.wheel.y += notches,
            Action::Text(text) => self.frame.ui.text.push_str(text),
            Action::Key(name) => {
                let mut keymod = Mod::NOMOD;
                let mut rest = name.as_str();
                while let Some((modifier, key)) = rest.split_once('+') {
                    keymod |= match modifier {
                        "ctrl" => Mod::LCTRLMOD,
                        "shift" => Mod::LSHIFTMOD,
                        _ => Mod::NOMOD,
                    };
                    rest = key;
                }
                match key_named(rest) {
                    Some(code) => self.key_down(code, keymod, false),
                    None => log::warn!("script: there is no key {rest}"),
                }
            }
            Action::Shift(held) => self.frame.shift = *held,
            Action::Paste(text) => self.frame.ui.paste = Some(text.clone()),
            Action::Shot(_) => {}
        }
    }
}

fn ui_key(code: Keycode) -> Option<pf_ui::Key> {
    use pf_ui::Key::*;
    Some(match code {
        Keycode::Left => Left,
        Keycode::Right => Right,
        Keycode::Up => Up,
        Keycode::Down => Down,
        Keycode::Home => Home,
        Keycode::End => End,
        Keycode::Backspace => Backspace,
        Keycode::Delete => Delete,
        Keycode::Return | Keycode::KpEnter => Enter,
        Keycode::Escape | Keycode::AcBack => Escape,
        Keycode::Tab => Tab,
        Keycode::A => A,
        Keycode::C => C,
        Keycode::V => V,
        Keycode::X => X,
        _ => return None,
    })
}

fn game_key(code: Keycode) -> Option<Key> {
    Some(match code {
        Keycode::Space => Key::Space,
        Keycode::Return | Keycode::KpEnter => Key::Enter,
        Keycode::Escape => Key::Escape,
        Keycode::AcBack => Key::Back,
        Keycode::Tab => Key::Tab,
        Keycode::Delete | Keycode::Backspace => Key::Delete,
        Keycode::Left => Key::Left,
        Keycode::Right => Key::Right,
        Keycode::Up => Key::Up,
        Keycode::Down => Key::Down,
        other => {
            // Printable keys carry their character as the code.
            let c = char::from_u32(other as u32)?.to_ascii_lowercase();
            if !c.is_ascii_graphic() {
                return None;
            }
            Key::Char(c)
        }
    })
}

fn key_named(name: &str) -> Option<Keycode> {
    Some(match name {
        "space" => Keycode::Space,
        "enter" => Keycode::Return,
        "escape" => Keycode::Escape,
        "back" => Keycode::AcBack,
        "tab" => Keycode::Tab,
        "delete" => Keycode::Delete,
        "backspace" => Keycode::Backspace,
        "left" => Keycode::Left,
        "right" => Keycode::Right,
        "up" => Keycode::Up,
        "down" => Keycode::Down,
        _ => Keycode::from_name(name)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(state: &mut InputState, id: u64, x: f32, y: f32, how: &str) {
        let (timestamp, touch_id, pressure, window_id) = (0, 1, 1.0, 0);
        let (dx, dy, finger_id) = (0.0, 0.0, id);
        let event = match how {
            "down" => Event::FingerDown {
                timestamp,
                touch_id,
                finger_id,
                x,
                y,
                dx,
                dy,
                pressure,
                window_id,
            },
            "move" => Event::FingerMotion {
                timestamp,
                touch_id,
                finger_id,
                x,
                y,
                dx,
                dy,
                pressure,
                window_id,
            },
            _ => Event::FingerUp {
                timestamp,
                touch_id,
                finger_id,
                x,
                y,
                dx,
                dy,
                pressure,
                window_id,
            },
        };
        state.event(&event);
    }

    #[test]
    fn a_tap_presses_and_releases() {
        let mut state = InputState::new((1000, 500), 1.0);
        touch(&mut state, 7, 0.5, 0.5, "down");
        let frame = state.take(0.01);
        assert!(frame.ui.pressed && frame.ui.down && frame.ui.is_touch);
        assert_eq!(frame.ui.pointer, Some(vec2(500.0, 250.0)));
        touch(&mut state, 7, 0.5, 0.5, "up");
        let frame = state.take(0.01);
        assert!(frame.ui.released && frame.ui.pointer.is_some());
        assert!(state.take(0.01).ui.pointer.is_none());
    }

    #[test]
    fn two_fingers_move_the_view_without_clicking() {
        let mut state = InputState::new((1000, 1000), 1.0);
        touch(&mut state, 1, 0.4, 0.5, "down");
        touch(&mut state, 2, 0.6, 0.5, "down");
        let frame = state.take(0.01);
        assert!(frame.ui.cancelled && !frame.ui.down && !frame.ui.pressed);
        touch(&mut state, 1, 0.3, 0.6, "move");
        touch(&mut state, 2, 0.7, 0.6, "move");
        let frame = state.take(0.01);
        assert!((frame.pinch - 2.0).abs() < 1e-2 * 5.0, "{}", frame.pinch);
        assert!(frame.pan.distance(vec2(0.0, 100.0)) < 1.0);
        // The finger that is lifted last does not click either.
        touch(&mut state, 1, 0.3, 0.6, "up");
        touch(&mut state, 2, 0.8, 0.6, "move");
        touch(&mut state, 2, 0.8, 0.6, "up");
        let frame = state.take(0.01);
        assert!(!frame.ui.released && frame.pinch == 1.0);
        touch(&mut state, 3, 0.1, 0.1, "down");
        assert!(state.take(0.01).ui.pressed);
    }

    #[test]
    fn scripted_keys_carry_modifiers() {
        let mut state = InputState::new((100, 100), 1.0);
        for name in ["ctrl+z", "r", "space", "back"] {
            state.act(&Action::Key(name.into()), false);
        }
        let keys = state.take(0.01).keys;
        assert_eq!(keys.len(), 4);
        assert_eq!((keys[0].key, keys[0].ctrl), (Key::Char('z'), true));
        assert_eq!(keys[1].key, Key::Char('r'));
        assert_eq!((keys[2].key, keys[3].key), (Key::Space, Key::Back));
    }

    #[test]
    fn losing_the_focus_lets_go() {
        let mut state = InputState::new((100, 100), 1.0);
        state.act(&Action::Point(Vec2::ONE), false);
        state.act(&Action::Down, false);
        state.take(0.01);
        state.release_all();
        let frame = state.take(0.01);
        assert!(frame.ui.cancelled && !frame.ui.down && !frame.ui.released);
    }
}
