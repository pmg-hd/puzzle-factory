//! Pictures of parts and machines for the interface, rendered by the game.

use anyhow::Result;
use glam::{Mat4, Vec2, Vec3, vec2};
use pf_core::level::Room;
use pf_core::{LinkKind, LinkView, Machine, PartKind, Placed, StockKind};
use pf_models::{Emit, Models, apply_theme_lighting};
use pf_render::Renderer;
use pf_scene::ui::{PICTURE_COUNT, PICTURE_SIZE};
use pf_scene::{Camera, Scene};
use std::collections::VecDeque;

const LINKS: [LinkKind; 3] = [LinkKind::Rope, LinkKind::Belt, LinkKind::Wire];

/// Index of an item in the icon atlas.
pub fn icon(item: StockKind) -> u32 {
    match item {
        StockKind::Part(kind) => kind as u32,
        StockKind::Link(kind) => {
            let link = LINKS.iter().position(|k| *k == kind).unwrap_or_default();
            (PartKind::all().count() + link) as u32
        }
    }
}

/// Renders the pictures of all parts and links.
pub fn render_icons(renderer: &mut Renderer, models: &Models) -> Result<()> {
    let parts = PartKind::all().map(StockKind::Part);
    let scenes: Vec<Scene> = parts
        .chain(LINKS.map(StockKind::Link))
        .map(|item| portrait(models, item))
        .collect();
    renderer.render_icons(&scenes)
}

/// A single item against nothing, seen a little from above.
fn portrait(models: &Models, item: StockKind) -> Scene {
    let (extent, machine) = match item {
        StockKind::Part(kind) => {
            let mut part = Placed::new(1, kind, 0.0, 0.0);
            let size = part.size();
            // Long parts fill a square better along its diagonal.
            let slim = size.x > 2.6 * size.y;
            if slim {
                part.angle = 28.0;
            }
            let extent = if slim {
                size.x * 0.88 + size.y * 0.5
            } else {
                size.max_element() * 1.02 + 0.12
            };
            let machine = Machine {
                parts: vec![part],
                links: Vec::new(),
            };
            (extent, machine)
        }
        StockKind::Link(_) => (1.5, Machine::default()),
    };
    let mut camera = Camera::facing(Vec2::ZERO, extent, 0.32);
    let tilt = Mat4::from_rotation_y(0.38) * Mat4::from_rotation_x(-0.24);
    camera.eye = tilt.transform_point3(camera.eye);
    camera.up = Vec3::Y;
    let mut scene = Scene::new(camera);
    scene.shadow_extent = Vec2::splat(extent + 0.5);
    let mut out = Emit::new(&mut scene, 0.0);
    models.emit_parts(&pf_core::sim::rest_views(&machine).0, &mut out);
    if let StockKind::Link(kind) = item {
        models.emit_link(&sample(kind), &mut out);
    }
    scene
}

/// A short piece of a link to recognise it by.
fn sample(kind: LinkKind) -> LinkView {
    let points = match kind {
        LinkKind::Rope => (0..=70)
            .map(|i| {
                // A coil with a loose end.
                let t = i as f32 / 70.0;
                let turn = t * std::f32::consts::TAU * 2.6;
                Vec2::from_angle(turn) * (0.16 + 0.42 * t)
            })
            .collect(),
        LinkKind::Belt => vec![vec2(-0.36, -0.2), vec2(0.36, 0.2)],
        LinkKind::Wire => (0..=40)
            .map(|i| {
                let t = i as f32 / 40.0;
                let x = -0.62 + 1.24 * t;
                vec2(x, 0.34 * (t * std::f32::consts::TAU).sin())
            })
            .collect(),
    };
    LinkView {
        kind,
        points,
        radii: [0.24, 0.24],
        state: 0.0,
    }
}

struct Slot {
    key: String,
    last_use: u64,
    ready: bool,
}

/// Pictures of whole machines, made when they are first needed.
#[derive(Default)]
pub struct Pictures {
    slots: Vec<Slot>,
    queue: VecDeque<(usize, Room, Machine)>,
    clock: u64,
}

impl Pictures {
    /// The picture called `key`, or `None` while it is not ready. `subject`
    /// tells what is on it.
    pub fn get(&mut self, key: &str, subject: impl FnOnce() -> (Room, Machine)) -> Option<u32> {
        self.clock += 1;
        if let Some(index) = self.slots.iter().position(|s| s.key == key) {
            let slot = &mut self.slots[index];
            slot.last_use = self.clock;
            return slot.ready.then_some(index as u32);
        }
        let slot = Slot {
            key: key.to_owned(),
            last_use: self.clock,
            ready: false,
        };
        let index = if self.slots.len() < PICTURE_COUNT as usize {
            self.slots.push(slot);
            self.slots.len() - 1
        } else {
            let oldest = (0..self.slots.len()).min_by_key(|i| self.slots[*i].last_use)?;
            self.queue.retain(|(waiting, ..)| *waiting != oldest);
            self.slots[oldest] = slot;
            oldest
        };
        let (room, machine) = subject();
        self.queue.push_back((index, room, machine));
        None
    }

    /// Makes the picture anew the next time, after its subject changed.
    pub fn forget(&mut self, key: &str) {
        if let Some(index) = self.slots.iter().position(|s| s.key == key) {
            self.queue.retain(|(waiting, ..)| *waiting != index);
            self.slots[index].key.clear();
            self.slots[index].last_use = 0;
        }
    }

    pub fn is_waiting(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Renders one picture, so that the frame rate hardly suffers.
    pub fn render_next(&mut self, renderer: &mut Renderer, models: &Models) -> Result<()> {
        let Some((index, room, machine)) = self.queue.pop_front() else {
            return Ok(());
        };
        renderer.render_picture(index as u32, &overview(models, &room, &machine))?;
        self.slots[index].ready = true;
        Ok(())
    }
}

/// The part of the room where the machine is, as on a photograph.
fn overview(models: &Models, room: &Room, machine: &Machine) -> Scene {
    const PADDING: f32 = 1.0;
    let size = vec2(room.width, room.height);
    let aspect = PICTURE_SIZE.0 as f32 / PICTURE_SIZE.1 as f32;
    let (lo, hi) = machine
        .parts
        .iter()
        .map(pf_core::edit::bounds)
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        .unwrap_or((Vec2::ZERO, size));
    let (lo, hi) = (
        (lo - PADDING).max(Vec2::splat(-0.15)),
        (hi + PADDING).min(size + 0.15),
    );
    let height = (hi.y - lo.y).max((hi.x - lo.x) / aspect).max(6.0);
    let half = vec2(height * aspect, height) * 0.5;
    // Stays within the walls where the room is large enough.
    let (first, last) = (half - 0.15, size + 0.15 - half);
    let middle = ((lo + hi) * 0.5).max(first).min(last.max(first));
    let mut scene = Scene::new(Camera::facing(middle, height, 0.45));
    apply_theme_lighting(room.theme, &mut scene);
    // Small pictures need more light to be read.
    scene.environment.exposure *= 1.5;
    scene.shadow_center = size * 0.5;
    scene.shadow_extent = size + 3.0;
    let mut out = Emit::new(&mut scene, 0.0);
    models.emit_room(room, &crate::stage::places(machine), &mut out);
    let (parts, links) = pf_core::sim::rest_views(machine);
    models.emit_parts(&parts, &mut out);
    for (_, link) in &links {
        models.emit_link(link, &mut out);
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_has_its_own_icon() {
        let items = PartKind::all()
            .map(StockKind::Part)
            .chain(LINKS.map(StockKind::Link));
        for (index, item) in items.enumerate() {
            assert_eq!(icon(item), index as u32);
        }
    }

    #[test]
    fn the_least_used_picture_makes_room() {
        let mut pictures = Pictures::default();
        let subject = || (Room::default(), Machine::default());
        for n in 0..PICTURE_COUNT {
            assert_eq!(pictures.get(&n.to_string(), subject), None);
        }
        pictures.get("0", subject);
        assert_eq!(pictures.queue.len(), PICTURE_COUNT as usize);
        pictures.get("new", subject);
        assert_eq!(pictures.slots[1].key, "new");
        assert_eq!(pictures.queue.len(), PICTURE_COUNT as usize);
        pictures.forget("new");
        assert!(pictures.slots.iter().all(|s| s.key != "new"));
        assert!(pictures.queue.iter().all(|(slot, ..)| *slot != 1));
        assert!(pictures.is_waiting());
    }
}
