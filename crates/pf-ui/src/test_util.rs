//! Helpers shared by the unit tests.

use crate::{Fonts, Input, Ui};
use glam::Vec2;
use pf_scene::assets::DirAssets;

pub fn assets() -> DirAssets {
    DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))
}

pub fn fonts() -> Fonts {
    Fonts::load(&assets()).expect("packaged fonts")
}

/// Drives an interface with a scripted pointer.
pub struct Driver {
    pub ui: Ui,
    pub input: Input,
}

impl Driver {
    pub fn new(touch: bool) -> Self {
        Self {
            ui: Ui::new(fonts()),
            input: Input {
                is_touch: touch,
                ..Default::default()
            },
        }
    }

    /// Runs one frame with the current input, then clears its events.
    pub fn frame<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.ui.begin(&self.input);
        let result = f(&mut self.ui);
        self.ui.end();
        self.input.end_frame();
        result
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.input.pointer = Some(Vec2::new(x, y));
    }

    pub fn press(&mut self, x: f32, y: f32) {
        self.move_to(x, y);
        self.input.down = true;
        self.input.pressed = true;
    }

    pub fn release(&mut self) {
        self.input.down = false;
        self.input.released = true;
    }
}
