//! Shows where light, magnets and cats reach while a machine is being built.

use super::{Board, Drag};
use glam::Vec2;
use pf_core::level::Room;
use pf_core::sim::{self, Aim};
use pf_core::{Machine, PartId, PartKind, Placed};
use pf_scene::Color;
use pf_ui::{Rect, Ui};

const LIGHT: Color = Color::hex(0xffe08a);
const HEAT: Color = Color::hex(0xff9340);
const MAGNETISM: Color = Color::hex(0x74c6ff);
const SIGHT: Color = Color::hex(0x9be87a);

/// The last answer, because the same machine is shown for many frames.
#[derive(Default)]
pub(super) struct Sights {
    known: Option<(Room, Machine, Aim)>,
}

impl Sights {
    fn of(&mut self, room: &Room, machine: &Machine) -> &Aim {
        let is_new = |(r, m, _): &(Room, Machine, Aim)| r != room || m != machine;
        if self.known.as_ref().is_none_or(is_new) {
            self.known = None;
        }
        let (.., aim) = self.known.get_or_insert_with(|| {
            let aim = sim::aim(room, machine);
            (room.clone(), machine.clone(), aim)
        });
        aim
    }
}

fn is_optic(kind: PartKind) -> bool {
    use PartKind::*;
    matches!(kind, Mirror | Flashlight | Magnifier | SolarPanel)
}

/// Whether the field of a magnet or the sight of a cat matters to the part in focus.
/// One that is being aimed is shown alone, and a thing with all that may do
/// something with it.
fn shows_field(focus: &Placed, part: &Placed) -> bool {
    let matters = match part.kind {
        PartKind::Electromagnet => focus.kind.is_magnetic(),
        PartKind::RobotCat => focus.kind == PartKind::ToyMouse,
        _ => return false,
    };
    matters || part.id == focus.id
}

impl Board {
    /// The part that the player is about to place or has chosen.
    fn focus(&self) -> Option<Placed> {
        match &self.drag {
            Some(Drag::Part(drag)) => (!drag.away).then_some(drag.part),
            Some(Drag::Handle(drag)) => Some(drag.part),
            Some(Drag::Group | Drag::Marquee) => None,
            Some(Drag::View) | None => self.selected_part().copied(),
        }
    }

    /// Draws what helps to aim the part in focus: the way of the light if there
    /// are mirrors, the field of magnets and what a sleeping cat sees.
    pub(super) fn draw_aim(&mut self, ui: &mut Ui) {
        let Some(focus) = self.focus() else { return };
        let machine = self.shown();
        let has = |kind| machine.parts.iter().any(|p| p.kind == kind);
        let light = is_optic(focus.kind) && has(PartKind::Mirror);
        let magnets = focus.kind == PartKind::Electromagnet
            || focus.kind.is_magnetic() && has(PartKind::Electromagnet);
        for part in machine.parts.iter().filter(|p| shows_field(&focus, p)) {
            self.draw_field(ui, part);
        }
        if !light && !magnets {
            return;
        }
        let mut sights = std::mem::take(&mut self.sights);
        let aim = sights.of(&self.room, &machine);
        if light {
            self.draw_light(ui, &machine, aim);
        }
        if magnets {
            let is_near =
                |(magnet, thing): &&(PartId, PartId)| focus.id == *magnet || focus.id == *thing;
            for (magnet, thing) in aim.pulled.iter().filter(is_near) {
                self.draw_pull(ui, &machine, *magnet, *thing);
            }
        }
        self.sights = sights;
    }

    /// What [`Board::draw_aim`] shows for the selected part, in pixels. Nothing else
    /// should be put on it.
    pub(super) fn aimed_areas(&self) -> Vec<Rect> {
        // Pieces of a slanting beam, so that they cover little more than the line.
        const PIECES: usize = 8;
        let Some(focus) = self.selected_part() else {
            return Vec::new();
        };
        let mut areas = Vec::new();
        for part in self.machine.parts.iter().filter(|p| shows_field(focus, p)) {
            let outline = sim::field(part.kind, 1.0).unwrap_or_default();
            areas.extend(self.around(outline.iter().map(|p| part.to_world(*p))));
        }
        if is_optic(focus.kind)
            && let Some((.., aim)) = &self.sights.known
            && self
                .machine
                .parts
                .iter()
                .any(|p| p.kind == PartKind::Mirror)
        {
            for beam in &aim.beams {
                let at = |i: usize| beam.from.lerp(beam.to, i as f32 / PIECES as f32);
                areas.extend((0..PIECES).filter_map(|i| self.around([at(i), at(i + 1)])));
            }
        }
        areas
    }

    /// What the selected electromagnet reaches, in pixels.
    pub(super) fn magnet_field(&self) -> Option<Rect> {
        let part = self.selected_part()?;
        let outline = sim::field(part.kind, 1.0).filter(|_| part.kind == PartKind::Electromagnet);
        self.around(outline?.iter().map(|p| part.to_world(*p)))
    }

    /// Pixels that some points of the room take.
    fn around(&self, points: impl IntoIterator<Item = Vec2>) -> Option<Rect> {
        let points = points.into_iter().map(|p| (p, p));
        let (lo, hi) = points.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        Some(self.camera.rect(lo, hi).expand(6.0))
    }

    fn draw_field(&self, ui: &mut Ui, part: &Placed) {
        let color = match part.kind {
            PartKind::Electromagnet => MAGNETISM,
            _ => SIGHT,
        };
        // Two lines within make clear that all of it counts.
        for (share, width, alpha) in [(0.4, 1.5, 0.22), (0.7, 1.5, 0.3), (1.0, 2.5, 0.8)] {
            let Some(outline) = sim::field(part.kind, share) else {
                return;
            };
            let place = |p: &Vec2| self.camera.to_screen(part.to_world(*p));
            let points: Vec<Vec2> = outline.iter().map(place).collect();
            if share == 1.0 {
                let ink = Color::BLACK.alpha(0.3);
                ui.paint.polyline(&points, true, width + 2.5, ink);
                ui.paint.polyline(&points, true, width, color.alpha(alpha));
            } else {
                let arc =
                    &points[1..points.len() - usize::from(part.kind == PartKind::Electromagnet)];
                ui.paint.polyline(arc, false, width, color.alpha(alpha));
            }
        }
    }

    fn draw_light(&self, ui: &mut Ui, machine: &Machine, aim: &Aim) {
        for beam in &aim.beams {
            let color = if beam.focused { HEAT } else { LIGHT };
            let [from, to] = [beam.from, beam.to].map(|p| self.camera.to_screen(p));
            ui.paint.line(from, to, 6.0, Color::BLACK.alpha(0.35));
            ui.paint.line(from, to, 3.0, color.alpha(0.9));
            let length = from.distance(to);
            if length > 40.0 {
                let along = (to - from) / length;
                let tip = (from + to) * 0.5 + along * 6.0;
                let back = tip - along * 12.0;
                let wing = along.perp() * 7.0;
                let arrow = [back + wing, tip, back - wing];
                ui.paint
                    .polyline(&arrow, false, 5.5, Color::BLACK.alpha(0.35));
                ui.paint.polyline(&arrow, false, 3.0, color);
            }
        }
        let success = ui.theme.success;
        for part in aim.sunlit.iter().filter_map(|id| machine.part(*id)) {
            self.draw_ring(ui, part, success);
        }
    }

    fn draw_pull(&self, ui: &mut Ui, machine: &Machine, magnet: PartId, thing: PartId) {
        let (Some(magnet), Some(thing)) = (machine.part(magnet), machine.part(thing)) else {
            return;
        };
        let pole = magnet.to_world(pf_core::shape::MAGNET_POLE);
        let [from, to] = [thing.pos, pole].map(|p| self.camera.to_screen(p));
        let along = (to - from).normalize_or_zero();
        let start = from + along * self.ring_radius(thing);
        let steps = (start.distance(to) / 12.0).ceil().clamp(1.0, 200.0) as usize;
        if (to - start).dot(along) > 0.0 {
            for step in 1..steps {
                let at = start.lerp(to, step as f32 / steps as f32);
                ui.paint.circle(at, 2.5, MAGNETISM);
            }
        }
        self.draw_ring(ui, thing, MAGNETISM);
    }

    fn ring_radius(&self, part: &Placed) -> f32 {
        0.5 * part.size().max_element() / self.camera.metres_per_pixel() + 5.0
    }

    /// Marks a part that something reaches.
    fn draw_ring(&self, ui: &mut Ui, part: &Placed, color: Color) {
        let (at, radius) = (self.camera.to_screen(part.pos), self.ring_radius(part));
        ui.paint.ring(at, radius, 5.5, Color::BLACK.alpha(0.3));
        ui.paint.ring(at, radius, 3.0, color.alpha(0.9));
    }
}
