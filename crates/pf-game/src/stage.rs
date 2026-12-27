//! A machine in its room: being built, or running with all its effects.

use crate::board::Board;
use crate::effects::Effects;
use crate::runner::Runner;
use crate::sound::Sound;
use glam::Vec2;
use pf_core::level::Room;
use pf_core::{Goal, LinkKind, Machine, PartView, SimEvent};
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

    /// Whether the player watches something happen, rather than building.
    pub fn is_lively(&self) -> bool {
        self.run.is_some() || !self.effects.is_idle()
    }

    /// Writes the scene as the board shows it to `scene`.
    pub fn scene(&self, models: &Models, scene: &mut Scene) {
        let camera = &self.board.camera;
        let shadows = camera.shadow_area();
        let view = camera.scene_camera(self.effects.shake_offset());
        self.scene_from(models, view, shadows, scene);
    }

    /// The scene from any other camera. `shadows` is the centre and size of
    /// the area that needs them.
    pub fn scene_from(
        &self,
        models: &Models,
        camera: Camera,
        shadows: (Vec2, Vec2),
        scene: &mut Scene,
    ) {
        scene.clear();
        scene.camera = camera;
        apply_theme_lighting(self.board.room.theme, scene);
        (scene.shadow_center, scene.shadow_extent) = shadows;
        let mut out = Emit::new(scene, self.clock);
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
    }
}

/// Boxes around the parts of a machine and along its ropes and belts.
pub fn places(machine: &Machine) -> Vec<(Vec2, Vec2)> {
    const STEP: f32 = 0.5;
    let mut boxes: Vec<_> = machine.parts.iter().map(pf_core::edit::bounds).collect();
    // Wires are thin and hang lower than the line between their ends.
    for link in machine.links.iter().filter(|l| l.kind != LinkKind::Wire) {
        let ends = [link.a].into_iter().chain(link.via.iter().copied());
        let points: Vec<Vec2> = ends
            .chain([link.b])
            .filter_map(|end| machine.part(end.part)?.socket_pos(end.socket))
            .collect();
        for (a, b) in points.iter().zip(points.iter().skip(1)) {
            let count = (a.distance(*b) / STEP).ceil().clamp(1.0, 100.0);
            boxes.extend((0..count as u32).map(|i| {
                let [from, to] = [i, i + 1].map(|i| a.lerp(*b, i as f32 / count));
                (from.min(to), from.max(to))
            }));
        }
    }
    boxes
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

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec2;
    use pf_core::{Link, PartKind, Placed, SocketRef};

    #[test]
    fn places_follow_belts_but_not_wires() {
        let mut machine = Machine {
            parts: vec![
                Placed::new(1, PartKind::SmallGear, 2.0, 2.0),
                Placed::new(2, PartKind::SmallGear, 8.0, 6.0),
            ],
            links: vec![Link {
                kind: LinkKind::Belt,
                a: SocketRef::new(1, 0),
                b: SocketRef::new(2, 0),
                via: Vec::new(),
            }],
        };
        let boxes = places(&machine);
        assert!(boxes.len() > 10);
        assert!(boxes.iter().all(|(a, b)| a.cmple(*b).all()));
        let has = |p: Vec2| {
            boxes
                .iter()
                .any(|(a, b)| p.cmpge(*a - 0.05).all() && p.cmple(*b + 0.05).all())
        };
        assert!(has(vec2(5.0, 4.0)) && !has(vec2(3.0, 5.0)));
        machine.links[0].kind = LinkKind::Wire;
        assert_eq!(places(&machine).len(), 2);
    }
}
