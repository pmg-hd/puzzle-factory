//! Scrolling areas with kinetic dragging, wheel and scroll bar.

use crate::geom::{Axis, Rect};
use crate::id::Id;
use crate::ui::{Sense, Ui};
use pf_scene::Color;
use std::hash::Hash;

/// Persistent state of a scroll area.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ScrollState {
    pub axis: Axis,
    /// Scroll area around this one.
    pub parent: Option<Id>,
    /// Distance scrolled; briefly out of range while being pulled past an end.
    pub offset: f32,
    /// Logical pixels per second.
    velocity: f32,
    content: f32,
    view: f32,
    /// Where the wheel or `scroll_to` is heading.
    target: Option<f32>,
}

/// Decay rate of a flick, per second.
const FRICTION: f32 = 3.2;
/// How fast an overscrolled area returns, per second.
const SPRING: f32 = 14.0;
const WHEEL_STEP: f32 = 72.0;
const MAX_SPEED: f32 = 6000.0;

impl ScrollState {
    pub fn max_offset(&self) -> f32 {
        // Ignore overflow from rounding.
        let room = self.content - self.view;
        if room > 1.0 { room } else { 0.0 }
    }

    /// Finger moved by `delta` along the axis.
    fn drag(&mut self, delta: f32, dt: f32) {
        self.target = None;
        // Pulling past an end meets resistance, coming back does not.
        let next = self.offset - delta;
        let free = next.clamp(self.offset.min(0.0), self.offset.max(self.max_offset()));
        self.offset = free + (next - free) * 0.35;
        let limit = self.view * 0.3;
        self.offset = self.offset.clamp(-limit, self.max_offset() + limit);
        if dt > 0.0 {
            // Averaging over a few frames survives a jittery last sample.
            let blend = 1.0 - (-dt * 28.0).exp();
            let speed = (-delta / dt).clamp(-MAX_SPEED, MAX_SPEED);
            self.velocity += (speed - self.velocity) * blend;
        }
    }

    /// Advances free movement.
    fn coast(&mut self, dt: f32) {
        let max = self.max_offset();
        if let Some(target) = self.target {
            let target = target.clamp(0.0, max);
            self.velocity = 0.0;
            self.offset += (target - self.offset) * (1.0 - (-dt * 18.0).exp());
            if (target - self.offset).abs() < 0.5 {
                self.offset = target;
                self.target = None;
            }
            return;
        }
        let end = self.offset.clamp(0.0, max);
        if end != self.offset {
            self.velocity *= (-dt * 30.0).exp();
            self.offset += self.velocity * dt;
            self.offset += (end - self.offset) * (1.0 - (-dt * SPRING).exp());
            if (end - self.offset).abs() < 0.5 {
                self.offset = end;
                self.velocity = 0.0;
            }
            return;
        }
        // Exact integral of exponential decay, so that the distance travelled
        // does not depend on the frame rate.
        let decay = (-dt * FRICTION).exp();
        self.offset += self.velocity * (1.0 - decay) / FRICTION;
        self.velocity *= decay;
        if self.velocity.abs() < 8.0 {
            self.velocity = 0.0;
        }
    }

    fn wheel(&mut self, notches: f32) {
        let from = self.target.unwrap_or(self.offset);
        self.target = Some((from - notches * WHEEL_STEP).clamp(0.0, self.max_offset()));
        self.velocity = 0.0;
    }
}

/// Clipped view of content that may be longer than the space available.
#[must_use]
pub struct ScrollArea<K> {
    key: K,
    axis: Axis,
    content: f32,
    fade: Option<Color>,
    bar: bool,
}

impl<K: Hash> ScrollArea<K> {
    /// `content` is the full height of the content.
    pub fn vertical(key: K, content: f32) -> Self {
        Self {
            key,
            axis: Axis::Vertical,
            content,
            fade: None,
            bar: true,
        }
    }

    /// `content` is the full width of the content.
    pub fn horizontal(key: K, content: f32) -> Self {
        Self {
            key,
            axis: Axis::Horizontal,
            content,
            fade: None,
            bar: true,
        }
    }

    /// Fades the content into this colour where there is more to see.
    pub fn fade(mut self, color: Color) -> Self {
        self.fade = Some(color);
        self
    }

    pub fn hide_bar(mut self) -> Self {
        self.bar = false;
        self
    }

    /// Calls `f` with the rectangle of the whole content, moved by the scroll
    /// position. Use [`crate::Painter::clip`] to skip what is out of sight.
    pub fn show<R>(self, ui: &mut Ui, rect: Rect, f: impl FnOnce(&mut Ui, Rect) -> R) -> R {
        let id = ui.claim(self.key);
        let axis = self.axis;
        let view = match axis {
            Axis::Horizontal => rect.w,
            Axis::Vertical => rect.h,
        };
        let parent = ui.current_scroll;
        let mut state = ui.scrolls.get(&id).copied().unwrap_or_default();
        state.axis = axis;
        state.parent = parent;
        state.content = if self.content.is_finite() {
            self.content.max(0.0)
        } else {
            0.0
        };
        state.view = view;

        ui.interact_in(id, rect, Sense::Block, Some(id));
        let scrolling = ui.is_scrolling(id);
        if scrolling {
            state.drag(axis.of(ui.pointer_delta), ui.dt);
        } else if ui.is_scroll_pressed(id) {
            // Touching a moving list stops it.
            state.velocity = 0.0;
            state.coast(ui.dt);
        } else {
            state.coast(ui.dt);
        }
        if ui.wheel_target == Some(id) {
            let wheel = ui.input.wheel;
            let notches = match axis {
                Axis::Vertical => wheel.y,
                Axis::Horizontal if wheel.x.abs() > wheel.y.abs() => -wheel.x,
                Axis::Horizontal => wheel.y,
            };
            state.wheel(notches);
        }
        ui.scrolls.insert(id, state);

        // Whole physical pixels keep text sharp while scrolling.
        let offset = (state.offset * ui.scale()).round() / ui.scale();
        let content = match axis {
            Axis::Horizontal => Rect {
                x: rect.x - offset,
                w: state.content.max(view),
                ..rect
            },
            Axis::Vertical => Rect {
                y: rect.y - offset,
                h: state.content.max(view),
                ..rect
            },
        };
        ui.current_scroll = Some(id);
        let result = ui.clipped(rect, |ui| ui.scope_id(id, |ui| f(ui, content)));
        ui.current_scroll = parent;

        // `f` may have asked for another position.
        let state = ui.scrolls.get(&id).copied().unwrap_or(state);
        if state.max_offset() > 0.0 {
            if let Some(color) = self.fade {
                fade_edges(ui, rect, &state, color);
            }
            if self.bar {
                scroll_bar(ui, id, rect, state);
            }
        }
        result
    }
}

fn fade_edges(ui: &mut Ui, rect: Rect, state: &ScrollState, color: Color) {
    const DEPTH: f32 = 26.0;
    let before = (state.offset / DEPTH).clamp(0.0, 1.0);
    let after = ((state.max_offset() - state.offset) / DEPTH).clamp(0.0, 1.0);
    let (mut start, mut end) = (rect, rect);
    let (start, end) = match state.axis {
        Axis::Horizontal => (start.cut_left(DEPTH), end.cut_right(DEPTH)),
        Axis::Vertical => (start.cut_top(DEPTH), end.cut_bottom(DEPTH)),
    };
    ui.paint
        .edge_fade(start, state.axis, false, color.alpha(color.a * before));
    ui.paint
        .edge_fade(end, state.axis, true, color.alpha(color.a * after));
}

fn scroll_bar(ui: &mut Ui, id: Id, rect: Rect, mut state: ScrollState) {
    let max = state.max_offset();
    let vertical = state.axis == Axis::Vertical;
    let mut lane = rect;
    let lane = if vertical {
        lane.cut_right(12.0)
    } else {
        lane.cut_bottom(12.0)
    };
    let bar_id = id.with("bar");
    let length =
        (state.view * state.view / state.content).clamp(28.0_f32.min(state.view), state.view);
    let travel = state.view - length - 4.0;

    // With a finger the content itself is dragged; a grip that narrow would
    // only get in the way.
    let mut lit = f32::from(ui.is_scrolling(id));
    if !ui.is_touch() {
        let bar = ui.interact_in(bar_id, lane, Sense::Slide(state.axis), None);
        if bar.dragging && travel > 0.0 {
            state.offset =
                (state.offset + state.axis.of(ui.pointer_delta) * max / travel).clamp(0.0, max);
            state.velocity = 0.0;
            state.target = None;
            ui.scrolls.insert(id, state);
        }
        lit = lit.max(f32::from(bar.hovered || bar.dragging));
    }
    let lit = ui.animate(bar_id, 0, lit, 10.0);
    let start = 2.0 + travel * (state.offset / max).clamp(0.0, 1.0);
    let thick = 4.0 + 2.0 * lit;
    let thumb = if vertical {
        Rect::new(lane.right() - thick - 2.0, rect.y + start, thick, length)
    } else {
        Rect::new(rect.x + start, lane.bottom() - thick - 2.0, length, thick)
    };
    let color = Color::WHITE
        .alpha(0.20)
        .mix(ui.theme.accent.alpha(0.9), lit);
    ui.paint.rect(thumb, thick * 0.5, color);
}

impl Ui {
    /// Smoothly scrolls an area of the current scope so that `offset` is at its
    /// start. Out-of-range values stop at the ends.
    pub fn scroll_to(&mut self, key: impl Hash, offset: f32) {
        let id = self.id(key);
        self.scroll_id_to(id, offset);
    }

    /// Like [`Ui::scroll_to`], but the area is there at once.
    pub fn scroll_jump(&mut self, key: impl Hash, offset: f32) {
        let id = self.id(key);
        let state = self.scrolls.entry(id).or_default();
        (state.offset, state.velocity, state.target) = (offset, 0.0, None);
    }

    pub(crate) fn scroll_id_to(&mut self, id: Id, offset: f32) {
        let state = self.scrolls.entry(id).or_default();
        state.target = Some(offset);
    }

    /// Current position of a scroll area of the current scope.
    pub fn scroll_offset(&self, key: impl Hash) -> f32 {
        self.scrolls.get(&self.id(key)).map_or(0.0, |s| s.offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> ScrollState {
        ScrollState {
            content: 1000.0,
            view: 200.0,
            ..Default::default()
        }
    }

    #[test]
    fn flick_distance_is_independent_of_frame_rate() {
        let run = |fps: f32| {
            let mut s = ScrollState {
                velocity: 900.0,
                ..area()
            };
            for _ in 0..(3.0 * fps) as usize {
                s.coast(1.0 / fps);
            }
            assert_eq!(s.velocity, 0.0);
            s.offset
        };
        let (slow, fast) = (run(30.0), run(144.0));
        assert!((slow - fast).abs() < 3.0, "{slow} {fast}");
        assert!(slow > 250.0);
    }

    #[test]
    fn overscroll_resists_and_springs_back() {
        let mut s = area();
        s.drag(100.0, 0.016);
        s.drag(100.0, 0.016);
        assert!((-60.001..0.0).contains(&s.offset), "{}", s.offset);
        for _ in 0..120 {
            s.coast(0.016);
        }
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn wheel_accumulates_and_stops_at_the_end() {
        let mut s = area();
        s.wheel(-1.0);
        s.wheel(-1.0);
        assert_eq!(s.target, Some(2.0 * WHEEL_STEP));
        for _ in 0..50 {
            s.wheel(-1.0);
        }
        for _ in 0..200 {
            s.coast(0.016);
        }
        assert_eq!(s.offset, s.max_offset());
    }

    #[test]
    fn short_content_does_not_scroll() {
        let s = ScrollState {
            content: 200.4,
            view: 200.0,
            ..Default::default()
        };
        assert_eq!(s.max_offset(), 0.0);
    }
}
