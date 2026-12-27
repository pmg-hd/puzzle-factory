//! Frame state, hit testing and gesture recognition.

use crate::font::{Fonts, TextStyle};
use crate::geom::{Axis, Rect};
use crate::id::Id;
use crate::input::{Input, Key, KeyEvent};
use crate::paint::Painter;
use crate::theme::Theme;
use crate::widgets::scroll::ScrollState;
use crate::widgets::text_input::{FieldState, TextInputRequest};
use crate::widgets::toast::Toast;
use glam::Vec2;
use pf_scene::UiFrame;
use std::collections::HashMap;
use std::hash::Hash;

/// Interface sounds for the game to play. See [`Ui::drain_cues`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundCue {
    /// The mouse moved onto a control.
    Hover,
    Click,
    /// A tab or option was selected.
    Tab,
    ToggleOn,
    ToggleOff,
    /// A slider or stepper moved by one step.
    Tick,
    /// A part left the palette.
    PickUp,
    /// A dialog appeared.
    Open,
    /// A dialog was dismissed.
    Close,
    /// An action was refused.
    Error,
    /// A toast appeared.
    Notify,
    /// A character was typed or deleted.
    Type,
}

/// Clipboard access the game performs on behalf of the interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardRequest {
    Copy(String),
    /// Answer with [`Input::paste`] in the next frame.
    Paste,
}

/// Tooltips of the buttons that widgets bring along, in the language of the
/// user. Empty ones are not shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    /// Closes a dialog.
    pub close: String,
    /// Empties a text field.
    pub clear: String,
}

/// Which gestures a widget reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sense {
    /// Keeps the pointer from reaching what is behind.
    Block,
    /// Only reports hovering; used for disabled controls and tooltips.
    Hover,
    Click,
    /// Follows the pointer once touched, such as a slider moving along an axis.
    Slide(Axis),
    /// Can be clicked, or dragged out of the interface into the world. The
    /// value is passed on in [`DragOut::payload`].
    DragOut(u64),
    /// Text caret placement and selection.
    Text,
}

impl Sense {
    fn is_interactive(self) -> bool {
        !matches!(self, Sense::Block | Sense::Hover)
    }
}

/// What happened to a widget in this frame.
#[derive(Clone, Copy, Debug)]
pub struct Response {
    pub id: Id,
    pub rect: Rect,
    /// The mouse is over the widget. Never set for touch.
    pub hovered: bool,
    /// The widget is held down and the pointer is still on it.
    pub held: bool,
    /// Seconds since the press began, while `held`.
    pub held_for: f32,
    pub clicked: bool,
    pub double_clicked: bool,
    /// The user started dragging this widget out of the interface.
    pub drag_started: bool,
    /// Being dragged out, or moved by the pointer.
    pub dragging: bool,
    /// The value edited by the widget changed.
    pub changed: bool,
}

/// An object being dragged out of the interface. See [`Ui::drag_out`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DragOut {
    pub source: Id,
    /// Value given to the drag source.
    pub payload: u64,
    /// Where the press began, in logical pixels.
    pub start: Vec2,
    /// Current pointer position, in logical pixels.
    pub pos: Vec2,
    /// The drag began in this frame.
    pub started: bool,
    /// The object was dropped in this frame. Check
    /// [`Ui::pointer_over_ui`] to tell whether it was dropped back.
    pub released: bool,
    /// The gesture was interrupted in this frame; put the object back.
    pub cancelled: bool,
}

/// A widget area registered during the previous frame.
#[derive(Clone, Copy, Debug)]
struct Hit {
    id: Id,
    /// Visible part.
    rect: Rect,
    layer: u16,
    sense: Sense,
    /// Innermost scroll area around the widget, or the widget itself.
    scroll: Option<Id>,
}

/// What a press turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gesture {
    /// Not decided yet; a release now is a click.
    Pending,
    /// The widget follows the pointer.
    Captured,
    DragOut,
    Scroll(Id),
}

#[derive(Clone, Copy, Debug)]
struct Press {
    hit: Option<Hit>,
    start: Vec2,
    time: f64,
    gesture: Gesture,
    /// A tooltip was shown for this press or it went off by itself, so
    /// releasing must not click.
    explained: bool,
    /// How often it went off while it was held down.
    repeats: u32,
}

#[derive(Clone, Copy)]
struct Anim {
    value: f32,
    frame: u64,
}

/// Layers of the interface, drawn and hit-tested in this order.
pub(crate) mod layer {
    pub const BASE: u16 = 0;
    pub const POPUP: u16 = 10;
    pub const MODAL: u16 = 100;
    pub const TOAST: u16 = 1000;
    pub const TOOLTIP: u16 = 1100;
}

/// Pointer travel in logical pixels before a press stops being a click.
const MOUSE_SLOP: f32 = 5.0;
const TOUCH_SLOP: f32 = 9.0;
/// Smallest comfortable touch target.
pub const MIN_TOUCH: f32 = 44.0;
const LONG_PRESS: f64 = 0.38;
const DOUBLE_CLICK: f64 = 0.35;
/// Seconds between the repeats of a control that is held down.
const REPEAT: f64 = 0.3;

pub(crate) struct Tooltip {
    pub rect: Rect,
    pub text: String,
    pub alpha: f32,
}

/// The immediate-mode interface. Call [`Ui::begin`], then the widgets, then
/// [`Ui::end`], once per frame.
///
/// Input is matched against the widget areas of the *previous* frame, which is
/// what makes overlapping panels and dialogs work regardless of call order.
pub struct Ui {
    pub paint: Painter,
    pub theme: Theme,
    /// Names of the few buttons that widgets bring along.
    pub words: Words,

    pub(crate) input: Input,
    scale: f32,
    screen: Rect,
    safe: Rect,
    pub(crate) dt: f32,
    pub(crate) time: f64,
    frame: u64,

    /// Last known pointer position, in logical pixels.
    pub(crate) pointer: Vec2,
    pub(crate) pointer_delta: Vec2,
    pointer_present: bool,
    is_touch: bool,

    hits: Vec<Hit>,
    prev_hits: Vec<Hit>,
    pointer_over: bool,
    hovered: Option<Id>,
    hover_since: f64,
    press: Option<Press>,
    /// The press that ended in this frame.
    ended: Option<Press>,
    clicked: Option<Id>,
    double_clicked: bool,
    last_click: Option<(Id, f64)>,
    drag: Option<DragOut>,
    pub(crate) wheel_target: Option<Id>,

    scope: Vec<Id>,
    seen: HashMap<Id, u32>,
    collisions: usize,
    prev_collisions: usize,
    pub(crate) current_layer: u16,
    pub(crate) current_scroll: Option<Id>,
    pub(crate) modals: Vec<Id>,
    pub(crate) prev_modals: Vec<Id>,
    escape: Option<Id>,

    anims: HashMap<(Id, u8), Anim>,
    pub(crate) scrolls: HashMap<Id, ScrollState>,
    pub(crate) fields: HashMap<Id, FieldState>,
    pub(crate) focus: Option<Id>,
    pub(crate) focus_seen: bool,
    pub(crate) field_order: Vec<Id>,
    pub(crate) text_input: Option<TextInputRequest>,
    prev_text_input: Option<TextInputRequest>,

    cues: Vec<SoundCue>,
    pub(crate) clipboard: Vec<ClipboardRequest>,
    pub(crate) toasts: Vec<Toast>,
    pub(crate) toast_top: f32,
    pub(crate) tooltip: Option<Tooltip>,
    output: UiFrame,
    /// The output of the frame before.
    previous: UiFrame,
    changed: bool,
}

impl Ui {
    pub fn new(fonts: Fonts) -> Self {
        Self::with_theme(fonts, Theme::default())
    }

    pub fn with_theme(fonts: Fonts, theme: Theme) -> Self {
        Self {
            paint: Painter::new(fonts),
            theme,
            words: Words::default(),
            input: Input::default(),
            scale: 1.0,
            screen: Rect::default(),
            safe: Rect::default(),
            dt: 0.0,
            time: 0.0,
            frame: 0,
            pointer: Vec2::ZERO,
            pointer_delta: Vec2::ZERO,
            pointer_present: false,
            is_touch: false,
            hits: Vec::new(),
            prev_hits: Vec::new(),
            pointer_over: false,
            hovered: None,
            hover_since: 0.0,
            press: None,
            ended: None,
            clicked: None,
            double_clicked: false,
            last_click: None,
            drag: None,
            wheel_target: None,
            scope: vec![Id::ROOT],
            seen: HashMap::new(),
            collisions: 0,
            prev_collisions: 0,
            current_layer: layer::BASE,
            current_scroll: None,
            modals: Vec::new(),
            prev_modals: Vec::new(),
            escape: None,
            anims: HashMap::new(),
            scrolls: HashMap::new(),
            fields: HashMap::new(),
            focus: None,
            focus_seen: false,
            field_order: Vec::new(),
            text_input: None,
            prev_text_input: None,
            cues: Vec::new(),
            clipboard: Vec::new(),
            toasts: Vec::new(),
            toast_top: 0.0,
            tooltip: None,
            output: UiFrame::default(),
            previous: UiFrame::default(),
            changed: true,
        }
    }

    // --- Frame ------------------------------------------------------------

    /// Starts a frame. [`Ui::wants_pointer`] and [`Ui::drag_out`] are valid
    /// from here on, so the game can route the input before drawing widgets.
    pub fn begin(&mut self, input: &Input) {
        self.input.clone_from(input);
        self.frame += 1;
        let scale = if input.scale.is_finite() {
            input.scale.clamp(0.25, 16.0)
        } else {
            1.0
        };
        let rescaled = scale != self.scale;
        self.scale = scale;
        // A long hitch must not make animations and scrolling jump.
        self.dt = if input.dt.is_finite() {
            input.dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        self.time += f64::from(self.dt);
        let size = (input.screen / scale).max(Vec2::ONE);
        self.screen = Rect::new(0.0, 0.0, size.x, size.y);
        let s = input.safe_area;
        self.safe = self.screen.inset_ltrb(
            s.left.max(0.0) / scale,
            s.top.max(0.0) / scale,
            s.right.max(0.0) / scale,
            s.bottom.max(0.0) / scale,
        );

        self.paint.begin(scale, self.screen);
        self.current_layer = layer::BASE;
        self.current_scroll = None;
        self.scope.truncate(1);
        self.seen.clear();
        self.prev_collisions = std::mem::take(&mut self.collisions);
        std::mem::swap(&mut self.hits, &mut self.prev_hits);
        self.hits.clear();
        std::mem::swap(&mut self.modals, &mut self.prev_modals);
        self.modals.clear();
        self.tooltip = None;
        self.toast_top = 0.0;
        self.prev_text_input = self.text_input.take();

        let position = input.pointer.map(|p| p / scale);
        let moved = position.unwrap_or(self.pointer) - self.pointer;
        // Finger positions of separate touches, or positions measured at
        // different scales, are unrelated.
        self.pointer_delta = if (input.pressed && input.is_touch) || rescaled {
            Vec2::ZERO
        } else {
            moved
        };
        self.pointer = position.unwrap_or(self.pointer);
        self.pointer_present = position.is_some();
        self.is_touch = input.is_touch;

        self.update_gesture();
        self.update_hover();
        self.route_wheel();
        self.route_keys();

        if self.frame.is_multiple_of(128) {
            let oldest = self.frame.saturating_sub(240);
            self.anims.retain(|_, a| a.frame >= oldest);
        }
    }

    /// Finishes the frame and returns the draw data.
    pub fn end(&mut self) -> &UiFrame {
        self.draw_toasts();
        self.draw_tooltip();

        // A control that disappeared cannot stay pressed. An object dragged
        // out of the interface survives the control it came from.
        if let Some(press) = &mut self.press
            && let Some(hit) = press.hit
            && matches!(press.gesture, Gesture::Pending | Gesture::Captured)
            && !self.hits.iter().any(|h| h.id == hit.id)
        {
            press.hit = Some(Hit {
                sense: Sense::Block,
                scroll: None,
                ..hit
            });
            press.gesture = Gesture::Pending;
        }
        if !self.focus_seen {
            self.focus = None;
        }
        self.focus_seen = false;
        self.input.keys.clear();
        std::mem::swap(&mut self.output, &mut self.previous);
        self.paint.finish(&mut self.output);
        let (new, old) = (&self.output, &self.previous);
        self.changed =
            !new.atlas_updates.is_empty() || new.batches != old.batches || new.quads != old.quads;
        &self.output
    }

    /// Whether the last [`Ui::end`] returned something else than the one before.
    /// If not, there is no need to draw it again.
    pub fn has_changed(&self) -> bool {
        self.changed
    }

    /// What the last [`Ui::end`] returned.
    pub fn output(&self) -> &UiFrame {
        &self.output
    }

    fn update_gesture(&mut self) {
        self.ended = None;
        self.clicked = None;
        self.double_clicked = false;
        match &mut self.drag {
            Some(drag) if drag.released || drag.cancelled => self.drag = None,
            Some(drag) => {
                drag.started = false;
                drag.pos = self.pointer;
            }
            None => {}
        }

        if self.input.cancelled {
            self.press = None;
            if let Some(drag) = &mut self.drag {
                drag.cancelled = true;
            }
            return;
        }
        if self.input.pressed {
            // A second press while dragging can only mean that a release got lost.
            if let Some(drag) = &mut self.drag {
                drag.cancelled = true;
            }
            self.begin_press();
        }
        let Some(mut press) = self.press else { return };
        self.advance_press(&mut press);
        if self.input.released || !self.input.down {
            self.press = None;
            self.finish_press(press);
        } else {
            self.press = Some(press);
        }
    }

    fn begin_press(&mut self) {
        let hit = self.hit_test(self.pointer);
        let mut gesture = Gesture::Pending;
        if let Some(hit) = hit {
            let scrollable = self.scroll_chain(hit.scroll).next().is_some();
            // On a touch screen a press on a slider may be the start of
            // scrolling the page it is on.
            if matches!(hit.sense, Sense::Slide(_) | Sense::Text) && !(self.is_touch && scrollable)
            {
                gesture = Gesture::Captured;
            }
        }
        // Tapping elsewhere leaves a text field. With touch this waits for the
        // release, so that scrolling does not close the keyboard.
        if !self.is_touch && hit.map(|h| h.id) != self.focus {
            self.focus = None;
        }
        self.press = Some(Press {
            hit,
            start: self.pointer,
            time: self.time,
            gesture,
            explained: false,
            repeats: 0,
        });
    }

    fn advance_press(&mut self, press: &mut Press) {
        let Some(hit) = press.hit else { return };
        if press.gesture != Gesture::Pending {
            return;
        }
        let travel = self.pointer - press.start;
        let slop = if self.is_touch {
            TOUCH_SLOP
        } else {
            MOUSE_SLOP
        };
        if travel.length() <= slop {
            let held = self.time - press.time;
            if let Sense::DragOut(payload) = hit.sense
                && self.is_touch
                && held > LONG_PRESS
                && self.input.down
            {
                self.start_drag(press, hit.id, payload);
            }
            return;
        }
        let mostly = |axis: Axis| axis.of(travel).abs() >= axis.cross().of(travel).abs();
        let scroll = self
            .scroll_chain(hit.scroll)
            .find(|(_, axis)| mostly(*axis));
        let scroll = scroll.map(|(id, _)| Gesture::Scroll(id));
        match hit.sense {
            Sense::Slide(axis) if mostly(axis) => press.gesture = Gesture::Captured,
            Sense::Slide(_) | Sense::Text => press.gesture = scroll.unwrap_or(Gesture::Captured),
            Sense::DragOut(payload) => match scroll {
                Some(scroll) if self.is_touch => press.gesture = scroll,
                _ => self.start_drag(press, hit.id, payload),
            },
            Sense::Click | Sense::Block | Sense::Hover => {
                press.gesture = scroll.unwrap_or(Gesture::Pending);
            }
        }
    }

    fn start_drag(&mut self, press: &mut Press, source: Id, payload: u64) {
        press.gesture = Gesture::DragOut;
        self.drag = Some(DragOut {
            source,
            payload,
            start: press.start,
            pos: self.pointer,
            started: true,
            released: false,
            cancelled: false,
        });
        self.cue(SoundCue::PickUp);
    }

    fn finish_press(&mut self, press: Press) {
        self.ended = Some(press);
        if press.gesture == Gesture::DragOut {
            if let Some(drag) = &mut self.drag {
                drag.released = true;
            }
            return;
        }
        // Text follows the mouse from the start, yet a press without movement
        // still counts as a click, for selecting words.
        let tapped_text = press.gesture == Gesture::Captured
            && press.hit.is_some_and(|h| h.sense == Sense::Text)
            && (self.pointer - press.start).length() <= MOUSE_SLOP;
        if (press.gesture != Gesture::Pending && !tapped_text) || press.explained {
            return;
        }
        let target = press.hit.map(|h| h.id);
        if self.is_touch && target != self.focus {
            self.focus = None;
        }
        let Some(hit) = press.hit else { return };
        let still_on_it = match self.is_touch {
            true => hit.rect.at_least(MIN_TOUCH).contains(self.pointer),
            false => self.hit_test(self.pointer).is_some_and(|h| h.id == hit.id),
        };
        if still_on_it {
            self.clicked = Some(hit.id);
            self.double_clicked = self
                .last_click
                .is_some_and(|(id, time)| id == hit.id && self.time - time < DOUBLE_CLICK);
            // A third click starts over instead of counting as another double.
            self.last_click = (!self.double_clicked).then_some((hit.id, self.time));
        }
    }

    fn update_hover(&mut self) {
        let over = if self.pointer_present {
            self.hit_test(self.pointer)
        } else {
            None
        };
        self.pointer_over = over.is_some();
        let busy = self.press.is_some_and(|p| match p.hit {
            Some(hit) => Some(hit.id) != over.map(|o| o.id),
            None => true,
        });
        let hovered = over.filter(|_| !self.is_touch && !busy);
        let id = hovered.map(|h| h.id);
        if id != self.hovered {
            self.hovered = id;
            self.hover_since = self.time;
            if hovered.is_some_and(|h| h.sense.is_interactive()) && self.press.is_none() {
                self.cue(SoundCue::Hover);
            }
        }
    }

    fn route_wheel(&mut self) {
        self.wheel_target = None;
        if self.input.wheel != Vec2::ZERO
            && self.pointer_present
            && let Some(hit) = self.hit_test(self.pointer)
        {
            let target = self.scroll_chain(hit.scroll).next();
            self.wheel_target = target.map(|(id, _)| id);
        }
    }

    fn route_keys(&mut self) {
        let pressed = |key| self.input.keys.iter().any(|k: &KeyEvent| k.key == key);
        self.escape = if pressed(Key::Escape) {
            self.prev_modals.last().copied()
        } else {
            None
        };
        if pressed(Key::Tab)
            && let Some(focus) = self.focus
            && let Some(index) = self.field_order.iter().position(|&id| id == focus)
        {
            let back = self.input.keys.iter().any(|k| k.key == Key::Tab && k.shift);
            let count = self.field_order.len();
            let next = if back { index + count - 1 } else { index + 1 } % count;
            self.focus = Some(self.field_order[next]);
        }
        self.field_order.clear();
    }

    /// Scroll areas around a widget that have something to scroll, innermost
    /// first.
    fn scroll_chain(&self, first: Option<Id>) -> impl Iterator<Item = (Id, Axis)> + '_ {
        let mut next = first;
        std::iter::from_fn(move || {
            let id = next?;
            let state = self.scrolls.get(&id)?;
            next = state.parent;
            Some((id, state))
        })
        .take(16)
        .filter(|(_, state)| state.max_offset() > 0.0)
        .map(|(id, state)| (id, state.axis))
    }

    /// Topmost widget at a point. Fingers also reach small controls close by.
    fn hit_test(&self, p: Vec2) -> Option<Hit> {
        let top = self
            .prev_hits
            .iter()
            .enumerate()
            .filter(|(_, h)| h.rect.contains(p))
            .max_by_key(|(i, h)| (h.layer, *i));
        if !self.is_touch || top.is_some_and(|(_, h)| h.sense.is_interactive()) {
            return top.map(|(_, h)| *h);
        }
        let above = |i: usize, h: &Hit| top.is_none_or(|(ti, th)| (h.layer, i) > (th.layer, ti));
        let near = self
            .prev_hits
            .iter()
            .enumerate()
            .filter(|(i, h)| {
                h.sense.is_interactive()
                    && above(*i, h)
                    && !h.rect.is_empty()
                    && h.rect.at_least(MIN_TOUCH).contains(p)
            })
            .min_by(|(_, a), (_, b)| a.rect.distance(p).total_cmp(&b.rect.distance(p)));
        near.or(top).map(|(_, h)| *h)
    }

    // --- Identity and interaction -----------------------------------------

    /// Identifier a widget with this key gets in the current scope.
    pub fn id(&self, key: impl Hash) -> Id {
        self.scope.last().copied().unwrap_or(Id::ROOT).with(key)
    }

    /// Derives the identifiers of the widgets inside from `key`. Use it around
    /// repeated groups of widgets, such as list rows.
    pub fn scope<R>(&mut self, key: impl Hash, f: impl FnOnce(&mut Ui) -> R) -> R {
        let id = self.id(key);
        self.scope_id(id, f)
    }

    pub(crate) fn scope_id<R>(&mut self, id: Id, f: impl FnOnce(&mut Ui) -> R) -> R {
        let depth = self.scope.len();
        self.scope.push(id);
        let result = f(self);
        self.scope.truncate(depth);
        result
    }

    /// Reserves an identifier for a widget. When the same key is used again in
    /// one frame the widgets are told apart by their order, so both keep
    /// working; see [`Ui::id_collisions`].
    pub fn claim(&mut self, key: impl Hash) -> Id {
        let id = self.id(key);
        let count = self.seen.entry(id).or_insert(0);
        *count += 1;
        if *count == 1 {
            return id;
        }
        self.collisions += 1;
        id.with(("duplicate", *count))
    }

    /// Number of widgets in the previous frame whose key was already taken.
    /// They work, but lose their state when an earlier one disappears.
    pub fn id_collisions(&self) -> usize {
        self.prev_collisions
    }

    /// Registers a widget area and reports what the user does with it. This is
    /// the building block for custom widgets; get `id` from [`Ui::claim`].
    pub fn interact(&mut self, id: Id, rect: Rect, sense: Sense) -> Response {
        self.interact_in(id, rect, sense, self.current_scroll)
    }

    pub(crate) fn interact_in(
        &mut self,
        id: Id,
        rect: Rect,
        sense: Sense,
        scroll: Option<Id>,
    ) -> Response {
        let visible = rect.intersect(self.paint.clip());
        self.hits.push(Hit {
            id,
            rect: visible,
            layer: self.current_layer,
            sense,
            scroll,
        });
        let usable = sense.is_interactive();
        let press = self
            .press
            .filter(|p| usable && p.hit.is_some_and(|h| h.id == id));
        let near = if self.is_touch {
            rect.at_least(MIN_TOUCH)
        } else {
            rect
        };
        let held = press.is_some_and(|p| match p.gesture {
            Gesture::Pending => near.contains(self.pointer),
            Gesture::Captured => true,
            _ => false,
        });
        let dragged_out = self.drag.filter(|d| d.source == id);
        let captured = press.is_some_and(|p| p.gesture == Gesture::Captured);
        Response {
            id,
            rect,
            hovered: self.hovered == Some(id),
            held,
            held_for: press
                .filter(|_| held)
                .map_or(0.0, |p| (self.time - p.time) as f32),
            clicked: usable && self.clicked == Some(id),
            double_clicked: usable && self.clicked == Some(id) && self.double_clicked,
            drag_started: dragged_out.is_some_and(|d| d.started),
            dragging: captured || dragged_out.is_some(),
            changed: false,
        }
    }

    /// Lets a control go off again and again while it is held down. Returns
    /// which time this is, counted from 1, in the frames where that happens.
    /// Releasing the control does not count as a click then.
    pub fn repeat(&mut self, response: &Response) -> Option<u32> {
        let time = self.time;
        let press = self
            .press
            .as_mut()
            .filter(|p| response.held && p.hit.is_some_and(|h| h.id == response.id))?;
        if time - press.time < LONG_PRESS + REPEAT * f64::from(press.repeats) {
            return None;
        }
        press.repeats += 1;
        press.explained = true;
        Some(press.repeats)
    }

    /// Whether the press that ended in this frame was following the widget.
    pub(crate) fn capture_ended(&self, id: Id) -> bool {
        self.ended
            .is_some_and(|p| p.gesture == Gesture::Captured && p.hit.is_some_and(|h| h.id == id))
    }

    /// Whether a widget that only blocks the pointer was clicked.
    pub(crate) fn was_clicked(&self, id: Id) -> bool {
        self.clicked == Some(id)
    }

    /// How long the press that ended in this frame lasted, in seconds.
    pub(crate) fn press_duration(&self) -> f32 {
        self.ended.map_or(0.0, |p| (self.time - p.time) as f32)
    }

    /// Whether a drag is currently scrolling the given area.
    pub(crate) fn is_scrolling(&self, id: Id) -> bool {
        self.press.is_some_and(|p| p.gesture == Gesture::Scroll(id))
    }

    /// Whether anything inside or on the given scroll area is pressed.
    pub(crate) fn is_scroll_pressed(&self, id: Id) -> bool {
        self.press
            .and_then(|p| p.hit)
            .is_some_and(|h| h.scroll == Some(id))
    }

    /// Keeps presses in `rect` from reaching the world behind it. Panels do
    /// this on their own.
    pub fn block_pointer(&mut self, rect: Rect) {
        let id = self.id("block");
        self.interact(id, rect, Sense::Block);
    }

    // --- Queries ------------------------------------------------------------

    /// The pointer belongs to the interface: the game should ignore it.
    ///
    /// A press belongs to whatever it began on until it is released, so moving
    /// something in the world across a panel keeps working. While an object is
    /// being dragged out of the interface the pointer belongs to the world.
    pub fn wants_pointer(&self) -> bool {
        if self.drag.is_some() {
            return false;
        }
        match self.press.or(self.ended) {
            Some(press) => press.hit.is_some(),
            None => self.pointer_over,
        }
    }

    /// The pointer is geometrically over a panel or widget, whoever owns it.
    pub fn pointer_over_ui(&self) -> bool {
        self.pointer_over
    }

    /// The wheel was used over the interface. Zoom the world only otherwise.
    pub fn wants_wheel(&self) -> bool {
        self.pointer_over
    }

    /// A text field has the focus: do not treat keys as shortcuts.
    pub fn wants_keyboard(&self) -> bool {
        self.focus.is_some()
    }

    /// The focused text field, if any. Show the on-screen keyboard while this
    /// is `Some`.
    pub fn text_input(&self) -> Option<&TextInputRequest> {
        self.text_input
            .as_ref()
            .or(self.prev_text_input.as_ref())
            .filter(|_| self.focus.is_some())
    }

    /// Object being dragged out of the interface.
    pub fn drag_out(&self) -> Option<&DragOut> {
        self.drag.as_ref()
    }

    /// Ends a drag without dropping, for example when the back button is used.
    pub fn cancel_drag_out(&mut self) {
        self.drag = None;
        self.press = None;
    }

    pub fn is_modal_open(&self) -> bool {
        !self.modals.is_empty() || !self.prev_modals.is_empty()
    }

    /// Whole screen in logical pixels.
    pub fn screen(&self) -> Rect {
        self.screen
    }

    /// Screen without cut-outs and system bars.
    pub fn safe(&self) -> Rect {
        self.safe
    }

    /// Little vertical space, as on a phone in landscape: prefer compact layouts.
    pub fn is_compact(&self) -> bool {
        self.screen.h < 560.0
    }

    pub fn is_touch(&self) -> bool {
        self.is_touch
    }

    /// Physical pixels per logical pixel.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Pointer position in logical pixels.
    pub fn pointer(&self) -> Vec2 {
        self.pointer
    }

    /// Seconds since the first frame.
    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    // --- Output for the game ------------------------------------------------

    pub fn cue(&mut self, cue: SoundCue) {
        if !self.cues.contains(&cue) {
            self.cues.push(cue);
        }
    }

    /// Sounds to play for this frame.
    pub fn drain_cues(&mut self) -> std::vec::Drain<'_, SoundCue> {
        self.cues.drain(..)
    }

    /// Puts text into the clipboard.
    pub fn copy(&mut self, text: impl Into<String>) {
        self.clipboard.push(ClipboardRequest::Copy(text.into()));
    }

    /// Asks for the contents of the clipboard, which arrive as
    /// [`Input::paste`] of a later frame.
    pub fn request_paste(&mut self) {
        self.clipboard.push(ClipboardRequest::Paste);
    }

    pub fn drain_clipboard(&mut self) -> std::vec::Drain<'_, ClipboardRequest> {
        self.clipboard.drain(..)
    }

    // --- Animation ------------------------------------------------------------

    /// Value that eases towards `target`, starting there on first use.
    /// `rate` is roughly the number of settling times per second; `slot` tells
    /// several animations of one widget apart.
    pub fn animate(&mut self, id: Id, slot: u8, target: f32, rate: f32) -> f32 {
        self.animate_from(id, slot, target, target, rate)
    }

    /// Like [`Ui::animate`], but starts at `initial` whenever the widget was
    /// not shown in the previous frame.
    pub fn animate_from(&mut self, id: Id, slot: u8, initial: f32, target: f32, rate: f32) -> f32 {
        let frame = self.frame;
        let step = 1.0 - (-rate * self.dt).exp();
        let anim = self.anims.entry((id, slot)).or_insert(Anim {
            value: initial,
            frame,
        });
        if anim.frame + 1 < frame {
            anim.value = initial;
        }
        if anim.frame != frame {
            anim.frame = frame;
            anim.value += (target - anim.value) * step;
        }
        if (target - anim.value).abs() < 1e-3 {
            anim.value = target;
        }
        anim.value
    }

    // --- Containers -----------------------------------------------------------

    /// Draws and hit-tests the widgets inside above everything else on screen
    /// except dialogs. Inside a dialog it is above that dialog.
    pub fn popup<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        let layer = match self.current_layer {
            dialog if dialog >= layer::MODAL => dialog | 1,
            _ => layer::POPUP,
        };
        self.on_layer(layer, f)
    }

    pub(crate) fn on_layer<R>(&mut self, layer: u16, f: impl FnOnce(&mut Ui) -> R) -> R {
        let paint = self.paint.enter_layer(layer);
        let saved = (self.current_layer, self.current_scroll);
        self.current_layer = layer;
        self.current_scroll = None;
        let result = f(self);
        (self.current_layer, self.current_scroll) = saved;
        self.paint.restore(paint);
        result
    }

    /// Restricts drawing and interaction to `rect`.
    pub fn clipped<R>(&mut self, rect: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        let saved = self.paint.push_clip(rect);
        let result = f(self);
        self.paint.set_clip(saved);
        result
    }

    /// Draws the widgets inside with reduced opacity.
    pub fn faded<R>(&mut self, alpha: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        let saved = self.paint.fade(alpha);
        let result = f(self);
        self.paint.set_fade(saved);
        result
    }

    /// Whether Escape was pressed for this dialog.
    pub(crate) fn escape_pressed(&self, modal: Id) -> bool {
        self.escape == Some(modal)
    }

    // --- Text -------------------------------------------------------------------

    /// Draws text and returns the area it covers.
    pub fn label(&mut self, rect: Rect, text: &str, style: TextStyle) -> Rect {
        let color = style.color.unwrap_or(self.theme.text);
        self.paint.text(
            rect,
            text,
            &TextStyle {
                color: Some(color),
                ..style
            },
        )
    }

    /// Size of text on a single line, or wrapped to `max_width`.
    pub fn measure(&mut self, text: &str, style: &TextStyle, max_width: f32) -> Vec2 {
        self.paint.fonts.measure(text, style, max_width)
    }

    /// Explains a control: after a moment of hovering with the mouse, or while
    /// it is held down with a finger. Holding it for the explanation does not
    /// trigger the control.
    pub fn tooltip(&mut self, response: &Response, text: &str) {
        if text.is_empty() {
            return;
        }
        let id = response.id;
        let shown = if self.is_touch {
            let held = self.press.is_some_and(|p| {
                p.hit.is_some_and(|h| h.id == id)
                    && p.gesture == Gesture::Pending
                    && self.time - p.time > LONG_PRESS
            });
            if held && let Some(press) = &mut self.press {
                press.explained = true;
            }
            held
        } else {
            response.hovered && self.press.is_none() && self.time - self.hover_since > 0.45
        };
        let alpha = self.animate_from(id, 200, 0.0, if shown { 1.0 } else { 0.0 }, 18.0);
        if alpha > 0.01 && !text.is_empty() {
            self.tooltip = Some(Tooltip {
                rect: response.rect,
                text: text.to_owned(),
                alpha,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Driver;
    use crate::*;
    use glam::vec2;

    const BUTTON: Rect = rect(100.0, 100.0, 120.0, 48.0);

    fn button(d: &mut Driver) -> Response {
        d.frame(|ui| Button::secondary("Go").show(ui, BUTTON))
    }

    #[test]
    fn a_picture_that_stays_the_same_counts_as_unchanged() {
        let mut d = Driver::new(false);
        // Until the letters are uploaded and the button has faded in.
        for _ in 0..60 {
            button(&mut d);
        }
        button(&mut d);
        assert!(!d.ui.has_changed());
        d.frame(|ui| Button::secondary("No").show(ui, BUTTON));
        assert!(d.ui.has_changed());
        d.frame(|_| ());
        assert!(d.ui.has_changed());
    }

    #[test]
    fn a_held_control_repeats_instead_of_clicking() {
        for touch in [false, true] {
            let mut d = Driver::new(touch);
            d.input.dt = 0.05;
            button(&mut d);
            d.press(150.0, 120.0);
            let mut times = Vec::new();
            for _ in 0..21 {
                times.extend(d.frame(|ui| {
                    let response = Button::secondary("Go").show(ui, BUTTON);
                    ui.repeat(&response)
                }));
            }
            assert_eq!(times, [1, 2, 3], "touch: {touch}");
            d.release();
            assert!(!button(&mut d).clicked);
        }
    }

    #[test]
    fn click_needs_press_and_release_on_the_widget() {
        for touch in [false, true] {
            let mut d = Driver::new(touch);
            button(&mut d);
            d.press(150.0, 120.0);
            let r = button(&mut d);
            assert!(r.held && !r.clicked);
            assert!(d.ui.wants_pointer());
            d.release();
            assert!(button(&mut d).clicked);
            assert!(
                d.ui.wants_pointer(),
                "the release is not for the world either"
            );
            assert!(d.ui.drain_cues().any(|c| c == SoundCue::Click));

            d.press(150.0, 120.0);
            button(&mut d);
            d.move_to(500.0, 400.0);
            button(&mut d);
            assert!(d.ui.wants_pointer(), "the press began on the button");
            d.release();
            assert!(!button(&mut d).clicked);
            button(&mut d);
            assert!(!d.ui.wants_pointer());
        }
    }

    #[test]
    fn click_within_one_frame_and_double_click() {
        let mut d = Driver::new(false);
        button(&mut d);
        d.press(150.0, 120.0);
        d.release();
        assert!(button(&mut d).clicked);
        d.press(150.0, 120.0);
        d.release();
        assert!(button(&mut d).double_clicked);
        d.press(150.0, 120.0);
        d.release();
        assert!(!button(&mut d).double_clicked);
    }

    #[test]
    fn hovering_is_for_the_mouse_only() {
        for touch in [false, true] {
            let mut d = Driver::new(touch);
            button(&mut d);
            d.press(150.0, 120.0);
            d.release();
            button(&mut d);
            d.move_to(150.0, 120.0);
            assert_eq!(button(&mut d).hovered, !touch);
        }
    }

    #[test]
    fn a_cancelled_press_does_nothing() {
        let mut d = Driver::new(true);
        button(&mut d);
        d.press(150.0, 120.0);
        button(&mut d);
        d.input.cancelled = true;
        d.release();
        assert!(!button(&mut d).clicked);
    }

    #[test]
    fn fingers_reach_small_controls() {
        let small = rect(100.0, 100.0, 20.0, 20.0);
        for touch in [false, true] {
            let mut d = Driver::new(touch);
            let show = |ui: &mut Ui| {
                ui.panel(rect(50.0, 50.0, 300.0, 300.0));
                IconButton::new(Icon::Close, "Close")
                    .show(ui, small)
                    .clicked
            };
            d.frame(show);
            d.press(92.0, 110.0);
            d.release();
            assert_eq!(d.frame(show), touch);
        }
    }

    #[test]
    fn a_press_in_the_world_stays_there() {
        let mut d = Driver::new(false);
        button(&mut d);
        d.press(600.0, 400.0);
        button(&mut d);
        d.move_to(150.0, 120.0);
        let r = button(&mut d);
        assert!(!r.hovered && !d.ui.wants_pointer());
        d.release();
        assert!(!button(&mut d).clicked);
    }

    /// A vertical palette with more cards than fit.
    fn palette(ui: &mut Ui) -> Vec<Response> {
        let area = rect(1000.0, 100.0, 120.0, 300.0);
        ScrollArea::vertical("palette", 1000.0).show(ui, area, |ui, content| {
            let grid = content.grid(1, 90.0, 10.0);
            (0..10)
                .map(|i| PartCard::new("Gear", 0, i).show(ui, grid.cell(i as usize)))
                .collect()
        })
    }

    fn drag(d: &mut Driver, by: Vec2) {
        let from = vec2(1060.0, 150.0);
        d.frame(palette);
        d.press(from.x, from.y);
        d.frame(palette);
        for step in 1..=10 {
            let p = from + by * step as f32 / 10.0;
            d.move_to(p.x, p.y);
            d.frame(palette);
        }
    }

    #[test]
    fn a_finger_scrolls_along_the_list() {
        let mut d = Driver::new(true);
        drag(&mut d, vec2(6.0, -100.0));
        assert!(d.ui.drag_out().is_none());
        assert!(d.ui.scroll_offset("palette") > 60.0);
        d.release();
        assert!(d.frame(palette).iter().all(|r| !r.clicked));
        let before = d.ui.scroll_offset("palette");
        for _ in 0..10 {
            d.frame(palette);
        }
        assert!(d.ui.scroll_offset("palette") > before, "keeps rolling");
    }

    #[test]
    fn a_finger_drags_a_card_out_sideways() {
        let mut d = Driver::new(true);
        drag(&mut d, vec2(-200.0, 20.0));
        assert_eq!(d.ui.scroll_offset("palette"), 0.0);
        let out = *d.ui.drag_out().expect("dragging");
        assert_eq!((out.payload, out.pos), (0, vec2(860.0, 170.0)));
        assert!(!d.ui.wants_pointer() && !d.ui.pointer_over_ui());
        assert!(d.ui.drain_cues().any(|c| c == SoundCue::PickUp));
        d.release();
        assert!(d.frame(palette).iter().all(|r| !r.clicked));
        assert!(d.ui.drag_out().is_some_and(|o| o.released));
        d.frame(palette);
        assert!(d.ui.drag_out().is_none());
    }

    #[test]
    fn a_resting_finger_picks_a_card_up() {
        let mut d = Driver::new(true);
        d.frame(palette);
        d.press(1060.0, 150.0);
        for _ in 0..30 {
            d.frame(palette);
        }
        assert!(d.ui.drag_out().is_some());
        d.move_to(1060.0, 350.0);
        d.frame(palette);
        assert_eq!(d.ui.scroll_offset("palette"), 0.0);
        d.input.cancelled = true;
        d.frame(palette);
        assert!(d.ui.drag_out().is_some_and(|o| o.cancelled && !o.released));
    }

    #[test]
    fn the_mouse_drags_out_in_any_direction() {
        let mut d = Driver::new(false);
        drag(&mut d, vec2(0.0, 100.0));
        assert!(d.ui.drag_out().is_some());
        // The source may disappear, for example when the palette closes.
        d.frame(|_| ());
        assert!(d.ui.drag_out().is_some());
        d.release();
        d.frame(|_| ());
        assert!(d.ui.drag_out().is_some_and(|o| o.released));
    }

    #[test]
    fn a_tap_on_a_card_is_a_click() {
        for touch in [false, true] {
            let mut d = Driver::new(touch);
            d.frame(palette);
            d.press(1060.0, 250.0);
            d.frame(palette);
            d.move_to(1063.0, 252.0);
            d.release();
            let clicked: Vec<bool> = d.frame(palette).iter().map(|r| r.clicked).collect();
            assert_eq!(clicked.iter().position(|&c| c), Some(1));
        }
    }

    #[test]
    fn the_wheel_scrolls_what_is_under_the_pointer() {
        let mut d = Driver::new(false);
        d.move_to(1060.0, 150.0);
        d.frame(palette);
        d.input.wheel.y = -2.0;
        d.frame(palette);
        assert!(d.ui.wants_wheel());
        for _ in 0..60 {
            d.frame(palette);
        }
        assert_eq!(d.ui.scroll_offset("palette"), 144.0);
        d.move_to(300.0, 300.0);
        d.input.wheel.y = -2.0;
        d.frame(palette);
        assert!(!d.ui.wants_wheel());
    }

    #[test]
    fn a_slider_in_a_page_tells_sliding_from_scrolling() {
        let page = |ui: &mut Ui, value: &mut f32| {
            ScrollArea::vertical("page", 900.0).show(ui, rect(0.0, 0.0, 400.0, 300.0), |ui, r| {
                Slider::new("v", value, 0.0..=1.0).show(ui, Rect { h: 48.0, ..r });
            });
        };
        for (by, slides) in [(vec2(80.0, 4.0), true), (vec2(4.0, -80.0), false)] {
            let mut d = Driver::new(true);
            let mut value = 0.5;
            d.frame(|ui| page(ui, &mut value));
            d.press(200.0, 24.0);
            d.frame(|ui| page(ui, &mut value));
            assert_eq!(value, 0.5, "not decided yet");
            for step in 1..=8 {
                let p = vec2(200.0, 24.0) + by * step as f32 / 8.0;
                d.move_to(p.x, p.y);
                d.frame(|ui| page(ui, &mut value));
            }
            assert_eq!(value > 0.6, slides, "{value}");
            assert_eq!(d.ui.scroll_offset("page") > 30.0, !slides);
        }
    }

    #[test]
    fn equal_keys_stay_apart_and_are_reported() {
        let mut d = Driver::new(false);
        let show = |ui: &mut Ui| {
            [0.0, 200.0].map(|x| Button::secondary("Go").show(ui, BUTTON.translate(vec2(x, 0.0))))
        };
        let [a, b] = d.frame(show);
        assert_ne!(a.id, b.id);
        d.press(350.0, 120.0);
        d.release();
        let [a, b] = d.frame(show);
        assert!(!a.clicked && b.clicked);
        assert_eq!(d.ui.id_collisions(), 1);

        let scoped = |ui: &mut Ui| {
            [0, 1].map(|i| ui.scope(i, |ui| Button::secondary("Go").show(ui, BUTTON).id))
        };
        let [a, b] = d.frame(scoped);
        assert_ne!(a, b);
        assert_eq!(d.frame(scoped), [a, b], "stable between frames");
        assert_eq!(d.ui.id_collisions(), 0);
    }

    #[test]
    fn dialogs_shield_what_is_behind() {
        let mut d = Driver::new(false);
        let show = |ui: &mut Ui| {
            let behind = Button::secondary("Go").show(ui, BUTTON).clicked;
            let modal = Modal::new("m", vec2(400.0, 300.0))
                .title("Quit?")
                .show(ui, |ui, body| {
                    Button::primary("Yes")
                        .show(ui, Rect { h: 48.0, ..body })
                        .clicked
                });
            (behind, modal.inner, modal.dismissed)
        };
        for _ in 0..40 {
            assert_eq!(d.frame(show), (false, false, false));
        }
        assert!(d.ui.is_modal_open());
        d.press(150.0, 120.0);
        d.frame(show);
        d.release();
        assert_eq!(d.frame(show), (false, false, true));
        d.press(640.0, 320.0);
        d.frame(show);
        d.release();
        assert_eq!(d.frame(show), (false, true, false));
        d.input.keys.push(KeyEvent::new(Key::Escape));
        assert_eq!(d.frame(show), (false, false, true));
    }

    #[test]
    fn popups_in_a_dialog_are_above_it() {
        let mut d = Driver::new(false);
        let show = |ui: &mut Ui| {
            Modal::new("m", vec2(400.0, 300.0))
                .show(ui, |ui, body| {
                    let clicked = ui.popup(|ui| Button::primary("Top").show(ui, body).clicked);
                    clicked && !Button::primary("Below").show(ui, body).clicked
                })
                .inner
        };
        for _ in 0..40 {
            d.frame(show);
        }
        d.press(640.0, 360.0);
        d.frame(show);
        d.release();
        assert!(d.frame(show));
    }

    #[test]
    fn toasts_expire_and_can_be_dismissed() {
        let mut d = Driver::new(false);
        d.frame(|ui| ui.toast(ToastKind::Info, "Level saved"));
        d.frame(|ui| ui.toast(ToastKind::Info, "Level saved"));
        assert_eq!(d.ui.toasts.len(), 1);
        for _ in 0..60 {
            d.frame(|ui| ui.toasts_below(100.0));
        }
        d.press(640.0, 130.0);
        d.frame(|ui| ui.toasts_below(100.0));
        d.release();
        for _ in 0..60 {
            d.frame(|_| ());
        }
        assert!(d.ui.toasts.is_empty());
        for i in 0..20 {
            d.frame(|ui| ui.toast(ToastKind::Error, format!("Problem {i}")));
        }
        for _ in 0..600 {
            d.frame(|_| ());
        }
        assert!(d.ui.toasts.is_empty());
    }

    #[test]
    fn toasts_do_not_follow_to_the_next_screen() {
        let mut d = Driver::new(false);
        d.frame(|ui| ui.toast(ToastKind::Warning, "Something is in the way"));
        d.frame(|_| ());
        // The way out was chosen together with a message about it.
        d.frame(|ui| {
            ui.toast(ToastKind::Success, "Level saved");
            ui.retire_toasts();
        });
        for _ in 0..40 {
            d.frame(|_| ());
        }
        assert_eq!(d.ui.toasts.len(), 1);
    }

    #[test]
    fn holding_a_finger_explains_instead_of_clicking() {
        let mut d = Driver::new(true);
        let show = |ui: &mut Ui| {
            IconButton::new(Icon::Trash, "Delete part")
                .show(ui, BUTTON)
                .clicked
        };
        d.frame(show);
        d.press(150.0, 120.0);
        let explained = d.frame(|ui| {
            ui.time += 1.0;
            assert!(!show(ui));
            ui.tooltip.as_ref().map(|t| t.text.clone())
        });
        assert_eq!(explained.as_deref(), Some("Delete part"));
        d.release();
        assert!(!d.frame(show));
    }

    #[test]
    fn output_is_consistent_at_every_scale() {
        let mut d = Driver::new(false);
        for (size, scale) in [
            ((1280.0, 720.0), 1.0),
            ((2400.0, 1080.0), 2.5),
            ((3840.0, 2160.0), 3.0),
        ] {
            d.input.screen = size.into();
            d.input.scale = scale;
            d.input.safe_area.left = 40.0 * scale;
            for _ in 0..3 {
                d.frame(|ui| {
                    assert_eq!(ui.safe().x, 40.0);
                    ui.toast(ToastKind::Info, "Hi");
                    palette(ui);
                });
            }
            let frame = d.ui.end();
            let mut next = 0;
            for batch in &frame.batches {
                assert_eq!(batch.first_quad, next);
                next += batch.quad_count;
                if let Some(c) = batch.clip {
                    assert!(c.x >= 0 && c.y >= 0 && c.w >= 0 && c.h >= 0);
                    assert!((c.x + c.w) as f32 <= size.0 && (c.y + c.h) as f32 <= size.1);
                }
            }
            assert_eq!(next as usize, frame.quads.len());
            for q in &frame.quads {
                let numbers = q
                    .rect
                    .iter()
                    .chain(&q.uv)
                    .chain(&q.color)
                    .chain(&q.border_color);
                assert!(numbers.into_iter().all(|v| v.is_finite()));
            }
        }
    }

    #[test]
    fn degenerate_input_is_survived() {
        let mut d = Driver::new(false);
        d.input.screen = Vec2::ZERO;
        d.input.scale = f32::NAN;
        d.input.dt = f32::NAN;
        d.input.safe_area.top = 1e9;
        d.input.pointer = Some(Vec2::NAN);
        let mut value = f32::NAN;
        let mut text = String::new();
        d.frame(|ui| {
            palette(ui);
            Slider::new("v", &mut value, 0.0..=0.0).show(ui, ui.safe());
            Stepper::new("s", &mut value, 0.0..=1.0).show(ui, ui.safe());
            TextArea::new("t", &mut text).show(ui, ui.safe());
            Modal::new("m", vec2(400.0, 300.0)).show(ui, |_, _| ());
        });
    }
}
