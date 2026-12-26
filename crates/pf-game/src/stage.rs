//! A machine in its room: being built, or running with all its effects.

use crate::board::Board;
use crate::effects::Effects;
use crate::runner::Runner;
use crate::sound::Sound;
use glam::Vec2;
use pf_core::level::Room;
use pf_core::{Goal, Machine, PartView, SimEvent};
use pf_models::{Emit, Models, apply_theme_lighting};
use pf_scene::{Beam, Camera, Scene};

pub struct Stage {
    pub board: Board,
    pub run: Option<Runner>,
    pub effects: Effects,
    /// Places of the parts when the machine was opened, which the decoration
    /// of the room leaves free. It would jump around if they were up to date.
    occupied: Vec<(Vec2, Vec2)>,
    /// What moved in the previous frame, to tell speeds.
    before: Vec<PartView>,
    clock: f32,
}

impl Stage {
    pub fn new(room: Room, machine: Machine) -> Self {
        Self {
            occupied: places(&machine),
            board: Board::new(room, machine),
            run: None,
            effects: Effects::default(),
            before: Vec::new(),
            clock: 0.0,
        }
    }

    /// Decorates the room for another machine than the one to begin with.
    pub fn decorate_for(&mut self, machine: &Machine) {
        self.occupied = places(machine);
    }

    pub fn start(&mut self, goals: &[Goal]) {
        self.board.stop();
        self.board.select(None);
        self.effects.clear();
        self.before.clear();
        self.run = Some(Runner::new(&self.board.room, &self.board.machine, goals));
    }

    /// Goes back to the machine as it was built.
    pub fn stop(&mut self) {
        self.run = None;
        self.effects.clear();
    }

    /// Lets time pass. Returns what happened in the machine.
    pub fn update(&mut self, dt: f32, sound: &mut Sound, volume: f32) -> Vec<SimEvent> {
        self.clock += dt;
        let Some(run) = &mut self.run else {
            self.effects.update(dt);
            return Vec::new();
        };
        let time = dt * run.speed;
        let events = run.update(dt);
        for event in &events {
            self.effects.event(event, &self.board.machine);
        }
        self.effects.update(time);
        let parts = run.parts();
        self.effects.follow(&parts, time);
        sound.hum(&parts, &self.before, time, volume);
        self.before = parts;
        events
    }

    /// Where on the stereo stage something at world position `x` is heard.
    pub fn pan(&self, x: f32) -> f32 {
        let camera = &self.board.camera;
        let half = camera.view().w * camera.metres_per_pixel() * 0.5;
        let middle = camera.to_world(camera.view().center()).x;
        ((x - middle) / half.max(1.0) * 0.6).clamp(-0.8, 0.8)
    }

    /// The scene as the board shows it.
    pub fn scene(&self, models: &Models) -> Scene {
        let camera = &self.board.camera;
        let shadows = camera.shadow_area();
        self.scene_from(
            models,
            camera.scene_camera(self.effects.shake_offset()),
            shadows,
        )
    }

    /// The scene from any other camera. `shadows` is the centre and size of
    /// the area that needs them.
    pub fn scene_from(&self, models: &Models, camera: Camera, shadows: (Vec2, Vec2)) -> Scene {
        let mut scene = Scene::new(camera);
        apply_theme_lighting(self.board.room.theme, &mut scene);
        (scene.shadow_center, scene.shadow_extent) = shadows;
        let mut out = Emit::new(&mut scene, self.clock);
        models.emit_room(&self.board.room, &self.occupied, &mut out);
        match &self.run {
            Some(run) => {
                models.emit_parts(&run.parts(), &mut out);
                for link in run.links() {
                    models.emit_link(&link, &mut out);
                }
                self.effects.emit(&mut out);
                scene.beams.extend(run.beams().iter().map(beam));
            }
            None => {
                self.board.emit(models, &mut out);
                self.effects.emit(&mut out);
            }
        }
        scene
    }
}

/// Boxes around the parts of a machine.
pub fn places(machine: &Machine) -> Vec<(Vec2, Vec2)> {
    machine.parts.iter().map(pf_core::edit::bounds).collect()
}

fn beam(light: &pf_core::LightBeam) -> Beam {
    const DEPTH: f32 = 0.1;
    let length = light.from.distance(light.to);
    let (from_radius, to_radius, color) = if light.focused {
        (0.16, 0.05, glam::vec3(1.0, 0.72, 0.34) * 2.2)
    } else {
        (
            0.13,
            0.13 + 0.07 * length,
            glam::vec3(1.0, 0.88, 0.62) * 0.55,
        )
    };
    Beam {
        from: light.from.extend(DEPTH),
        to: light.to.extend(DEPTH),
        from_radius,
        to_radius,
        color,
    }
}
