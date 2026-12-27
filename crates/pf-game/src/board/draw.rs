//! What the board looks like: parts and links in 3D, helpers on top in 2D.

use super::links::{self, Reached, socket_kind};
use super::{Board, BoardEvent, Drag, Rules, Selection};
use crate::i18n::t;
use glam::{Vec2, vec2};
use pf_core::edit;
use pf_core::{Machine, SocketRef, StockKind};
use pf_models::{Emit, Models, gear_phases};
use pf_scene::{Color, Overlay};
use pf_ui::{ButtonKind, Icon, IconButton, Rect, Ui};

/// Size of the buttons next to a selected part.
const BUTTON: f32 = 44.0;
const BUTTON_TOUCH: f32 = 50.0;
/// Seconds that the buttons stay where they are after one was used: the part
/// may have grown under them, and the next tap must not miss.
const BAR_STAYS: f32 = 1.2;

/// The buttons next to the selection while they are in use.
#[derive(Clone, Copy, Debug)]
pub(super) struct HeldBar {
    selection: u64,
    bar: Rect,
    /// Where the selection was on the screen.
    at: Vec2,
    until: f32,
}

impl Board {
    /// The machine with whatever is being dragged at its new place.
    pub(super) fn shown(&self) -> Machine {
        if let Some(moved) = self.with_group_moved() {
            return moved;
        }
        let mut machine = self.machine.clone();
        match &self.drag {
            Some(Drag::Part(drag)) => {
                if drag.away {
                    machine.remove_part(drag.part.id);
                } else if let Some(part) = machine.part_mut(drag.part.id) {
                    *part = drag.part;
                } else {
                    machine.parts.push(drag.part);
                }
            }
            Some(Drag::Handle(drag)) => {
                if let Some(part) = machine.part_mut(drag.part.id) {
                    *part = drag.part;
                }
            }
            _ => {}
        }
        machine
    }

    /// Adds the machine as it is being built to the scene.
    pub fn emit(&self, models: &Models, out: &mut Emit) {
        let machine = self.shown();
        let (views, link_views) = pf_core::sim::rest_views(&machine);
        let carried = match &self.drag {
            Some(Drag::Part(drag)) => Some((drag.part.id, drag.fits.is_ok())),
            Some(Drag::Handle(drag)) => Some((drag.part.id, drag.fits.is_ok())),
            _ => None,
        };
        let phases = gear_phases(&views);
        for (view, phase) in views.iter().zip(phases) {
            let selected = Some(Selection::Part(view.id));
            out.overlay = match carried {
                Some((id, true)) if id == view.id => Overlay::GhostValid,
                Some((id, false)) if id == view.id => Overlay::GhostInvalid,
                _ if self.is_in_group(view.id) => match &self.moving {
                    Some(moving) if moving.fits.is_ok() => Overlay::GhostValid,
                    Some(_) => Overlay::GhostInvalid,
                    None => Overlay::Selected,
                },
                _ if self.selection == selected || self.lit.contains(&Selection::Part(view.id)) => {
                    Overlay::Selected
                }
                _ if self.hover == selected => Overlay::Hover,
                _ => Overlay::None,
            };
            let mut view = *view;
            view.spin += phase;
            models.emit_part(&view, out);
        }
        for (index, view) in &link_views {
            let this = Some(Selection::Link(*index));
            let lit = self.lit.contains(&Selection::Link(*index));
            out.overlay = if self.selection == this || lit {
                Overlay::Selected
            } else if self.hover == this {
                Overlay::Hover
            } else {
                Overlay::None
            };
            models.emit_link(view, out);
        }
        if let Some((_, Ok(Reached::End(link)))) = &self.aimed
            && let Some(view) = pf_core::sim::rest_link(&machine, link)
        {
            out.overlay = Overlay::GhostValid;
            models.emit_link(&view, out);
        }
        out.overlay = Overlay::None;
    }

    /// Draws helpers and the buttons next to the selected part. Panels drawn
    /// later lie on top of them.
    pub fn overlay(&mut self, ui: &mut Ui, rules: &dyn Rules) -> Vec<BoardEvent> {
        self.buttons.clear();
        let mut events = Vec::new();
        let view = self.camera.view();
        ui.clipped(view, |ui| {
            self.draw_grid(ui);
            self.draw_aim(ui);
            self.draw_sockets(ui);
            self.draw_handles(ui, rules);
            self.draw_lock(ui);
            self.draw_marquee(ui);
        });
        if self.drag.is_none() && self.tool.is_none() && self.armed.is_none() {
            self.draw_buttons(ui, rules, &mut events);
        }
        events
    }

    /// Picture of the carried part at the pointer while it is over a panel.
    /// `icon` is the index in the icon atlas.
    pub fn draw_carried(&self, ui: &mut Ui, icon: impl Fn(StockKind) -> u32) {
        let (Some(Drag::Part(drag)), Some(at)) = (&self.drag, self.pointer) else {
            return;
        };
        if !drag.away {
            return;
        }
        let lift = if self.touch { 46.0 } else { 0.0 };
        let index = icon(StockKind::Part(drag.part.kind));
        let returning = drag.origin.is_some();
        ui.popup(|ui| {
            let rect = Rect::from_center(at - vec2(0.0, lift), Vec2::splat(84.0));
            ui.paint.thumbnail(
                rect,
                index,
                Color::WHITE.alpha(if returning { 0.6 } else { 0.95 }),
            );
            if returning {
                let badge = Rect::from_center(rect.max() - 16.0, Vec2::splat(30.0));
                let color = ui.theme.danger;
                ui.paint.circle(badge.center(), 15.0, color);
                ui.paint.icon(Icon::Trash, badge, 18.0, Color::WHITE);
            }
        });
    }

    fn draw_marquee(&self, ui: &mut Ui) {
        let Some(marquee) = &self.marquee else { return };
        let (a, b) = (marquee.from, marquee.to);
        let rect = self.camera.rect(a.min(b), a.max(b));
        let color = ui.theme.accent;
        ui.paint.rect(rect, 3.0, color.alpha(0.12));
        ui.paint.border(rect, 3.0, 1.5, color.alpha(0.9));
    }

    fn draw_grid(&self, ui: &mut Ui) {
        let id = ui.id("grid");
        let strength = ui.animate(id, 0, if self.is_dragging() { 1.0 } else { 0.0 }, 9.0);
        if strength < 0.02 {
            return;
        }
        let area = self
            .camera
            .rect(Vec2::ZERO, vec2(self.room.width, self.room.height));
        let line = |ui: &mut Ui, rect: Rect, strong: bool| {
            let alpha = if strong { 0.14 } else { 0.07 } * strength;
            ui.paint.rect(rect, 0.0, Color::WHITE.alpha(alpha));
        };
        for x in 1..self.room.width.ceil() as i32 {
            let at = self.camera.to_screen(vec2(x as f32, 0.0)).x;
            line(ui, Rect::new(at - 0.5, area.y, 1.0, area.h), x % 5 == 0);
        }
        for y in 1..self.room.height.ceil() as i32 {
            let at = self.camera.to_screen(vec2(0.0, y as f32)).y;
            line(ui, Rect::new(area.x, at - 0.5, area.w, 1.0), y % 5 == 0);
        }
    }

    /// Marks where the chosen kind of link can be attached.
    fn draw_sockets(&self, ui: &mut Ui) {
        let Some(kind) = self.tool else { return };
        let pulse = 0.5 + 0.5 * (self.clock * 5.0).sin();
        let (accent, good, bad) = (ui.theme.accent, ui.theme.success, ui.theme.danger);
        let started = self.draft.as_ref();
        if let (Some(draft), Some(pointer)) = (started, self.pointer) {
            let mut points: Vec<Vec2> = std::iter::once(&draft.from)
                .chain(&draft.via)
                .filter_map(|s| edit::rest_socket(&self.machine, *s))
                .map(|p| self.camera.to_screen(p))
                .collect();
            let complete = matches!(self.aimed, Some((_, Ok(Reached::End(_)))));
            if !complete {
                points.push(pointer);
            }
            let color = match self.aimed {
                Some((_, Err(_))) => bad,
                _ => accent,
            };
            let ink = Color::BLACK.alpha(0.45);
            ui.paint.polyline(&points, false, 7.0, ink);
            ui.paint.polyline(&points, false, 3.5, color);
        }
        for part in &self.machine.parts {
            for index in 0..part.kind.def().sockets.len() {
                let socket = SocketRef {
                    part: part.id,
                    socket: index as u8,
                };
                if !socket_kind(&self.machine, socket).is_some_and(|k| links::fits(kind, k)) {
                    continue;
                }
                let Some(world) = edit::rest_socket(&self.machine, socket) else {
                    continue;
                };
                let at = self.camera.to_screen(world);
                let used = started.is_some_and(|d| d.from == socket || d.via.contains(&socket));
                let usable = used
                    || match started {
                        Some(draft) => draft.reach(&self.machine, socket).is_ok(),
                        None => super::Draft::start(&self.machine, kind, socket).is_ok(),
                    };
                let aimed = self.aimed.as_ref().filter(|(s, _)| *s == socket);
                let color = match aimed {
                    Some((_, Err(_))) => bad,
                    _ if used || aimed.is_some() => good,
                    _ if usable => accent,
                    _ => Color::hex(0x9a9a9a).alpha(0.55),
                };
                let grow = if aimed.is_some() {
                    5.0
                } else if usable && !used {
                    2.5 * pulse
                } else {
                    0.0
                };
                let radius = if usable { 11.0 + grow } else { 8.0 };
                ui.paint.circle(at, radius + 2.0, Color::BLACK.alpha(0.4));
                ui.paint.ring(at, radius, 3.0, color);
                ui.paint.circle(at, 4.0, color);
            }
        }
    }

    pub(super) fn handle_radius(&self) -> f32 {
        if self.touch { 15.0 } else { 12.0 }
    }

    fn draw_handles(&self, ui: &mut Ui, rules: &dyn Rules) {
        let Some(handles) = self.handles(rules) else {
            return;
        };
        let angle = self.selected_part().map_or(0.0, |part| {
            let along = part.kind.def().resize.map_or(Vec2::X, |r| r.along());
            -part.angle.to_radians() - along.to_angle()
        });
        let (light, dark, ink) = (
            ui.theme.accent_light,
            ui.theme.accent_dark,
            ui.theme.on_accent,
        );
        for (_, at) in handles {
            let radius = self.handle_radius();
            ui.paint
                .circle(at + vec2(0.0, 1.5), radius + 2.0, Color::BLACK.alpha(0.45));
            ui.paint.circle_gradient(at, radius, light, dark);
            let rect = Rect::from_center(at, Vec2::splat(radius * 2.0));
            ui.paint
                .icon_rotated(Icon::Resize, rect, radius * 1.3, angle, ink);
        }
    }

    /// A padlock that rises from a part that belongs to the level.
    fn draw_lock(&self, ui: &mut Ui) {
        let Some((id, left)) = self.lock_flash else {
            return;
        };
        let Some(part) = self.machine.part(id) else {
            return;
        };
        let rise = 1.0 - left;
        let shake = (rise * 40.0).sin() * 5.0 * (1.0 - rise * 3.0).max(0.0);
        let at = self.camera.to_screen(part.pos) + vec2(shake, -10.0 * rise);
        let alpha = (left * 3.0).min(1.0);
        ui.paint.circle(at, 19.0, Color::BLACK.alpha(0.62 * alpha));
        let rect = Rect::from_center(at, Vec2::splat(38.0));
        let color = ui.theme.accent.alpha(alpha);
        ui.paint.icon(Icon::Lock, rect, 21.0, color);
    }

    /// Screen area of the selection.
    fn selection_rect(&self) -> Option<Rect> {
        if !self.group.is_empty() {
            let parts = self.selected_machine().parts;
            let (lo, hi) = super::group::bounds(&parts)?;
            return Some(self.camera.rect(lo, hi));
        }
        match self.selection? {
            Selection::Part(id) => {
                let (lo, hi) = edit::bounds(self.machine.part(id)?);
                Some(self.camera.rect(lo, hi))
            }
            Selection::Link(index) => {
                let (_, middle) = self.link_middles().into_iter().find(|(i, _)| *i == index)?;
                Some(Rect::from_center(
                    self.camera.to_screen(middle),
                    Vec2::splat(12.0),
                ))
            }
        }
    }

    /// World positions halfway along the links, with their indices.
    pub fn link_middles(&self) -> Vec<(usize, Vec2)> {
        let (_, views) = pf_core::sim::rest_views(&self.machine);
        views
            .iter()
            .filter_map(|(index, view)| {
                let middle = match view.points[..] {
                    [a, b] => (a + b) * 0.5,
                    _ => *view.points.get(view.points.len() / 2)?,
                };
                Some((*index, middle))
            })
            .collect()
    }

    fn draw_buttons(&mut self, ui: &mut Ui, rules: &dyn Rules, events: &mut Vec<BoardEvent>) {
        let Some(area) = self.selection_rect() else {
            return;
        };
        #[derive(Clone, Copy)]
        enum Do {
            Left,
            Right,
            Flip,
            Copy,
            Toggle,
            Delete,
        }
        let mut actions = Vec::new();
        match self.selection {
            Some(Selection::Part(id)) => {
                let Some(part) = self.machine.part(id) else {
                    return;
                };
                if !rules.part_editable(id) {
                    return;
                }
                let def = part.kind.def();
                if def.rotate_step > 0.0 {
                    actions.push((Do::Left, Icon::RotateLeft, "board.rotate_left"));
                    actions.push((Do::Right, Icon::RotateRight, "board.rotate_right"));
                }
                if def.can_flip {
                    actions.push((Do::Flip, Icon::FlipHorizontal, "board.flip"));
                }
            }
            Some(Selection::Link(index)) if !rules.link_editable(index) => return,
            _ => {}
        }
        if rules.authoring() {
            if !matches!(self.selection, Some(Selection::Link(_))) {
                actions.push((Do::Copy, Icon::Duplicate, "board.copy"));
            }
            actions.push((Do::Toggle, Icon::Hand, "board.toggle"));
        }
        actions.push((Do::Delete, Icon::Trash, "board.delete"));

        let size = if self.touch { BUTTON_TOUCH } else { BUTTON };
        let gap = 8.0;
        let width = actions.len() as f32 * (size + gap) - gap;
        let clear = 26.0;
        let (mut above, mut below) = (area.y - clear, area.bottom() + clear);
        // The handles of a part that stands stick out towards the buttons.
        for (_, at) in self.handles(rules).into_iter().flatten() {
            let room = self.handle_radius() + 14.0;
            above = above.min(at.y - room);
            below = below.max(at.y + room);
        }
        let mut view = self.camera.view().inset(8.0);
        if rules.authoring() {
            // The editor has buttons of its own at the left edge.
            view.cut_left(58.0);
        }
        let mut bar = Rect::new(area.center().x - width * 0.5, above - size, width, size);
        if bar.y < view.y {
            bar.y = below;
        }
        let mut bar = bar.clamp_into(view);
        // Off the field of a magnet, if there is room on its other side or behind it.
        if let Some(field) = self.magnet_field()
            && bar.intersects(field)
        {
            let places = [
                above - size,
                below,
                field.bottom() + 8.0,
                field.y - 8.0 - size,
            ];
            let mut places = places.into_iter().map(|y| Rect { y, ..bar });
            let is_free =
                |place: &Rect| place.clamp_into(view) == *place && !place.intersects(field);
            bar = places.find(is_free).unwrap_or(bar);
        }
        let selection = self.selection_key();
        let at = match self.selected_part() {
            Some(part) => self.camera.to_screen(part.pos),
            None => area.center(),
        };
        if let Some(held) = self.held_bar.filter(|held| held.selection == selection) {
            if held.until > self.clock && held.at.distance(at) < 40.0 {
                bar = held.bar;
            } else {
                self.held_bar = None;
                // Appears anew where it belongs instead of jumping there.
                self.bar_moves += u32::from(held.bar.min().distance(bar.min()) > 4.0);
            }
        }
        let id = ui.id(("part buttons", selection, self.bar_moves));
        let appear = ui.animate_from(id, 0, 0.0, 1.0, 14.0);
        let place = bar;
        let bar = bar.translate(vec2(0.0, 8.0 * (1.0 - appear)));
        let mut chosen = None;
        let mut again = None;
        let mut in_use = false;
        ui.faded(appear, |ui| {
            ui.panel_radius(bar.expand(6.0), 14.0);
            let mut row = bar.row(gap);
            for (action, icon, key) in actions {
                let kind = match action {
                    Do::Delete => ButtonKind::Danger,
                    _ => ButtonKind::Secondary,
                };
                let button = IconButton::new(icon, t(key)).kind(kind);
                let rect = row.next(size);
                self.buttons.push((key, rect));
                let response = button.show(ui, rect);
                in_use |= response.held || response.clicked;
                if response.clicked {
                    chosen = Some(action);
                }
                if matches!(action, Do::Left | Do::Right)
                    && let Some(time) = ui.repeat(&response)
                {
                    again = Some((action, time));
                }
            }
        });
        if in_use {
            let until = self.clock + BAR_STAYS;
            self.held_bar = Some(HeldBar {
                selection,
                bar: place,
                at,
                until,
            });
        }
        if let Some((action, time)) = again {
            let direction = if matches!(action, Do::Left) {
                1.0
            } else {
                -1.0
            };
            let event = self.turn_far(direction, rules);
            // Once is enough to hear that there is no room.
            events.extend(event.filter(|e| time == 1 || *e == BoardEvent::Adjusted));
        }
        events.extend(match chosen {
            Some(Do::Left) => self.turn(1.0, rules),
            Some(Do::Right) => self.turn(-1.0, rules),
            Some(Do::Flip) => self.flip(rules),
            Some(Do::Copy) => Some(BoardEvent::WantsCopy),
            Some(Do::Toggle) => Some(BoardEvent::WantsToggle),
            Some(Do::Delete) => self.delete(rules),
            None => None,
        });
    }

    fn selection_key(&self) -> u64 {
        match self.selection {
            Some(Selection::Part(id)) => id.0.into(),
            Some(Selection::Link(index)) => (1 << 40) + index as u64,
            None => self.group.iter().map(|id| u64::from(id.0)).sum::<u64>() | 1 << 41,
        }
    }
}
