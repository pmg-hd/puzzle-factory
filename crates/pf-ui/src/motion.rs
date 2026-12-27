//! Movement: springs, easing and what widgets need to come, go and answer.
//!
//! Everything is kept by widget and slot in the [`Ui`], follows the clock
//! instead of the number of frames, and comes to rest for good: after that the
//! picture stays the same and nothing has to be drawn again. Glyphs are never
//! rasterised for a size in between, see [`Ui::moved`].

use crate::geom::Rect;
use crate::id::Id;
use crate::ui::Ui;
use glam::Vec2;
use std::f32::consts::TAU;

/// How much the interface moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Full,
    /// Things fade quickly instead of travelling, growing or bouncing.
    Reduced,
    /// Everything is where it ends up at once, for pictures made by a script.
    Off,
}

/// A damped spring that pulls a value to its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Seconds of one swing; the value arrives after about half of that.
    pub period: f32,
    /// Below 1 the value overshoots.
    pub damping: f32,
}

impl Spring {
    /// Answers at once and hardly overshoots, for what follows a finger.
    pub const SNAPPY: Self = Self::new(0.26, 0.82);
    /// Overshoots visibly, for what wants to be noticed.
    pub const BOUNCY: Self = Self::new(0.36, 0.52);
    /// Glides into place.
    pub const SMOOTH: Self = Self::new(0.34, 1.0);

    pub const fn new(period: f32, damping: f32) -> Self {
        Self { period, damping }
    }

    /// Value and velocity after `dt` seconds. This is the exact solution, so
    /// the way does not depend on the frame rate.
    pub fn step(self, value: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
        let pull = TAU / self.period.max(1e-3);
        let off = value - target;
        if self.damping >= 1.0 {
            let decay = (-pull * dt).exp();
            let push = velocity + pull * off;
            return (
                target + (off + push * dt) * decay,
                (velocity - push * pull * dt) * decay,
            );
        }
        let drag = self.damping.max(0.0) * pull;
        let swing = (pull * pull - drag * drag).sqrt();
        let decay = (-drag * dt).exp();
        let (sin, cos) = (swing * dt).sin_cos();
        (
            target + decay * (off * cos + (velocity + drag * off) / swing * sin),
            decay * (velocity * cos - (drag * velocity + pull * pull * off) / swing * sin),
        )
    }
}

/// Part of a longer movement: 0 until `start`, then up to 1 within `length`.
pub fn segment(time: f32, start: f32, length: f32) -> f32 {
    ((time - start) / length.max(1e-4)).clamp(0.0, 1.0)
}

/// Fast at first, for what appears.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Slow at both ends, for what travels.
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - 4.0 * (1.0 - t).powi(3)
    }
}

/// Goes a tenth too far before it settles, for what pops up.
pub fn ease_out_back(t: f32) -> f32 {
    const OVER: f32 = 1.7;
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + t * t * ((OVER + 1.0) * t + OVER)
}

/// State of one value of a widget.
#[derive(Clone, Copy, Default)]
pub(crate) struct Anim {
    pub value: f32,
    velocity: f32,
    /// What a change is noticed by.
    mark: u64,
    /// Frame in which it was used last.
    pub frame: u64,
}

/// Differences that nobody sees.
const REST: f32 = 1e-3;
/// Seconds that something takes to appear.
const APPEAR: f32 = 0.24;
/// The same with [`Motion::Reduced`], without any delay.
const FADE: f32 = 0.14;
const APPEAR_SLOT: u8 = 210;
const STAGGER_SLOT: u8 = 211;

impl Ui {
    /// Chooses how much moves, from the next frame on.
    pub fn set_motion(&mut self, motion: Motion) {
        self.motion = motion;
    }

    pub fn motion(&self) -> Motion {
        self.motion
    }

    /// Whether things travel, grow and bounce.
    pub fn is_motion_full(&self) -> bool {
        self.motion == Motion::Full
    }

    /// While the screen is still dark nothing appears unseen.
    pub fn hold_entrances(&mut self, hold: bool) {
        self.holding = hold;
    }

    pub fn is_holding(&self) -> bool {
        self.holding
    }

    /// Something of this frame is on its way: the next frames matter.
    pub fn keep_moving(&mut self) {
        self.moving = true;
    }

    /// Whether anything was on its way in the last frame.
    pub fn is_moving(&self) -> bool {
        self.moving
    }

    /// State of a value for this frame, and whether the widget was not shown in
    /// the frame before.
    fn anim(&mut self, id: Id, slot: u8) -> (Anim, bool) {
        let frame = self.frame;
        match self.anims.get(&(id, slot)) {
            Some(anim) if anim.frame + 1 >= frame => (*anim, false),
            _ => (Anim::default(), true),
        }
    }

    fn keep(&mut self, id: Id, slot: u8, anim: Anim) {
        let frame = self.frame;
        self.anims.insert((id, slot), Anim { frame, ..anim });
    }

    /// Value that eases towards `target`, starting there on first use.
    /// `rate` is roughly the number of settling times per second; `slot` tells
    /// several animations of one widget apart.
    pub fn animate(&mut self, id: Id, slot: u8, target: f32, rate: f32) -> f32 {
        self.animate_from(id, slot, target, target, rate)
    }

    /// Like [`Ui::animate`], but starts at `initial` whenever the widget was
    /// not shown in the previous frame.
    pub fn animate_from(&mut self, id: Id, slot: u8, initial: f32, target: f32, rate: f32) -> f32 {
        let step = 1.0 - (-rate * self.dt).exp();
        let (mut anim, new) = self.anim(id, slot);
        if new {
            anim.value = initial;
        }
        if new || anim.frame != self.frame {
            anim.value += (target - anim.value) * step;
        }
        if (target - anim.value).abs() < REST || self.motion == Motion::Off {
            anim.value = target;
        } else {
            self.moving = true;
        }
        self.keep(id, slot, anim);
        anim.value
    }

    /// Value on a spring, starting at its target on first use.
    pub fn spring(&mut self, id: Id, slot: u8, target: f32, spring: Spring) -> f32 {
        self.spring_from(id, slot, target, target, spring)
    }

    /// Like [`Ui::spring`], but starts at `initial` whenever the widget was not
    /// shown in the previous frame.
    pub fn spring_from(
        &mut self,
        id: Id,
        slot: u8,
        initial: f32,
        target: f32,
        spring: Spring,
    ) -> f32 {
        let (mut anim, new) = self.anim(id, slot);
        if new {
            (anim.value, anim.velocity) = (initial, 0.0);
        }
        if new || anim.frame != self.frame {
            self.swing(&mut anim, target, spring);
        }
        self.keep(id, slot, anim);
        anim.value
    }

    fn swing(&mut self, anim: &mut Anim, target: f32, mut spring: Spring) {
        if self.motion == Motion::Reduced {
            spring.damping = 1.0;
        }
        (anim.value, anim.velocity) = spring.step(anim.value, anim.velocity, target, self.dt);
        let rests = (anim.value - target).abs() < REST && anim.velocity.abs() < 0.05;
        if rests || self.motion == Motion::Off {
            (anim.value, anim.velocity) = (target, 0.0);
        } else {
            self.moving = true;
        }
    }

    /// Jumps up and swings back to 0 whenever `value` is another one than in
    /// the frame before. Add it to a scale of 1.
    pub fn bump(&mut self, id: Id, slot: u8, value: u64) -> f32 {
        let (mut anim, new) = self.anim(id, slot);
        if new {
            anim.mark = value;
        }
        if anim.mark != value {
            anim.mark = value;
            if self.motion == Motion::Full {
                anim.velocity += 7.0;
            }
        }
        if anim.frame != self.frame {
            self.swing(&mut anim, 0.0, Spring::BOUNCY);
        }
        self.keep(id, slot, anim);
        anim.value
    }

    /// Seconds since the widget appeared, up to `settled`.
    pub fn age(&mut self, id: Id, slot: u8, settled: f32) -> f32 {
        let (mut anim, _) = self.anim(id, slot);
        self.grow(&mut anim, settled);
        self.keep(id, slot, anim);
        anim.value
    }

    /// Seconds since `value` changed while the widget was visible, up to
    /// `settled`, which is also the answer when it never did.
    pub fn since(&mut self, id: Id, slot: u8, value: u64, settled: f32) -> f32 {
        let (mut anim, new) = self.anim(id, slot);
        if new {
            (anim.mark, anim.value) = (value, settled);
        } else if anim.mark != value {
            (anim.mark, anim.value) = (value, 0.0);
        }
        self.grow(&mut anim, settled);
        self.keep(id, slot, anim);
        anim.value
    }

    /// A glow that is 1 when `value` gets bigger while the widget is visible,
    /// and gone `length` seconds later.
    pub fn rise(&mut self, id: Id, slot: u8, value: u64, length: f32) -> f32 {
        let (mut anim, new) = self.anim(id, slot);
        if new || anim.mark != value {
            let more = !new && value > anim.mark;
            (anim.mark, anim.value) = (value, if more { 0.0 } else { length });
        }
        self.grow(&mut anim, length);
        self.keep(id, slot, anim);
        1.0 - anim.value / length
    }

    fn grow(&mut self, anim: &mut Anim, settled: f32) {
        if anim.frame != self.frame && !self.holding {
            anim.value += self.dt;
        }
        if anim.value >= settled || self.motion == Motion::Off {
            anim.value = settled;
        } else {
            self.moving = true;
        }
    }

    /// From 0 to 1 after the widget appeared, `delay` seconds later.
    pub fn appear(&mut self, id: Id, delay: f32) -> f32 {
        match self.motion {
            Motion::Full => {
                let age = self.age(id, APPEAR_SLOT, delay + APPEAR);
                ease_out(segment(age, delay, APPEAR))
            }
            Motion::Reduced => ease_out(self.age(id, APPEAR_SLOT, FADE) / FADE),
            Motion::Off => 1.0,
        }
    }

    /// Lets what `f` draws fade in and glide from `offset` to its place when it
    /// appears. The pointer finds the widgets where they end up.
    pub fn entrance<R>(
        &mut self,
        id: Id,
        delay: f32,
        offset: Vec2,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        let shown = self.appear(id, delay);
        if shown >= 1.0 {
            return f(self);
        }
        self.faded(shown, |ui| ui.moved(offset * (1.0 - shown), f))
    }

    /// Like [`Ui::entrance`] for the items of a list that came on the screen
    /// together: each follows a little after the one before. Items that are
    /// scrolled into view later are simply there.
    pub fn stagger<R>(
        &mut self,
        list: Id,
        index: usize,
        offset: Vec2,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        const STEP: f32 = 0.028;
        const LAST: usize = 14;
        let shown = match self.motion {
            Motion::Full => {
                let age = self.age(list, STAGGER_SLOT, STEP * LAST as f32 + APPEAR);
                ease_out(segment(age, STEP * index.min(LAST) as f32, APPEAR))
            }
            _ => self.appear(list, 0.0),
        };
        if shown >= 1.0 {
            return f(self);
        }
        self.faded(shown, |ui| ui.moved(offset * (1.0 - shown), f))
    }

    /// Draws the widgets inside at another place, unless motion is reduced.
    pub fn moved<R>(&mut self, offset: Vec2, f: impl FnOnce(&mut Ui) -> R) -> R {
        if !self.is_motion_full() {
            return f(self);
        }
        self.placed(offset, Vec2::ZERO, 1.0, f)
    }

    /// Draws the widgets inside bigger or smaller around `pivot`, unless motion
    /// is reduced.
    pub fn zoomed<R>(&mut self, pivot: Vec2, scale: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        if !self.is_motion_full() {
            return f(self);
        }
        self.placed(Vec2::ZERO, pivot, scale, f)
    }

    /// Draws the widgets inside `scale` times as big around `pivot`, and then
    /// moved by `offset`. Text keeps the glyphs of its real size, which the
    /// graphics card scales: that costs nothing and no place in the atlas.
    pub fn placed<R>(
        &mut self,
        offset: Vec2,
        pivot: Vec2,
        scale: f32,
        f: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        if offset == Vec2::ZERO && (scale - 1.0).abs() < 1e-4 {
            return f(self);
        }
        let saved = self.paint.transform(offset, pivot, scale);
        let result = f(self);
        self.paint.set_transform(saved);
        result
    }

    /// Draws the widgets inside turned clockwise around `pivot` by an angle in
    /// radians, such as a stamp. The pointer finds them where they would be
    /// without it.
    pub fn turned<R>(&mut self, pivot: Vec2, angle: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        let saved = self.paint.turn(pivot, angle);
        let result = f(self);
        self.paint.set_transform(saved);
        result
    }

    /// How far a screen is there, for all layers of the interface except
    /// messages: its opacity, and where it comes from. Counts from the next
    /// [`Ui::begin`] on.
    pub fn set_presence(&mut self, alpha: f32, offset: Vec2) {
        self.presence = (alpha, offset);
    }

    /// Covers everything except messages with black.
    pub fn curtain(&mut self, strength: f32) {
        let screen = self.screen();
        let paint = self.paint.enter_layer(crate::ui::layer::CURTAIN);
        let black = pf_scene::Color::BLACK.alpha(strength);
        self.paint.rect(screen, 0.0, black);
        self.paint.restore(paint);
    }

    /// A ring that runs outwards from `rect` and fades, unless motion is reduced.
    /// `t` runs from 0 to 1.
    pub fn ripple(&mut self, rect: Rect, radius: f32, t: f32, color: pf_scene::Color) {
        if t <= 0.0 || t >= 1.0 || !self.is_motion_full() {
            return;
        }
        let far = ease_out(t);
        let grown = rect.expand(22.0 * far);
        let fade = (1.0 - t) * (1.0 - t);
        let width = 1.0 + 3.0 * (1.0 - far);
        let color = color.alpha(color.a * fade);
        self.paint.border(grown, radius + 22.0 * far, width, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::Driver;
    use crate::*;
    use glam::vec2;

    #[test]
    fn springs_do_not_depend_on_the_frame_rate() {
        for spring in [Spring::SNAPPY, Spring::BOUNCY, Spring::SMOOTH] {
            let run = |steps: u32| {
                let dt = 0.2 / steps as f32;
                (0..steps).fold((0.0, 3.0), |(x, v), _| spring.step(x, v, 1.0, dt))
            };
            let (once, often) = (run(1), run(40));
            assert!((once.0 - often.0).abs() < 1e-3, "{once:?} {often:?}");
            assert!((once.1 - often.1).abs() < 2e-2, "{once:?} {often:?}");
            // And they always come to rest at the target.
            let (x, v) = spring.step(0.0, 0.0, 1.0, 5.0);
            assert!((x - 1.0).abs() < 1e-3 && v.abs() < 1e-2);
        }
    }

    #[test]
    fn only_springs_that_bounce_overshoot() {
        let highest = |spring: Spring| {
            let mut state = (0.0, 0.0);
            let steps = (0..120).map(|_| {
                state = spring.step(state.0, state.1, 1.0, 0.01);
                state.0
            });
            steps.fold(0.0, f32::max)
        };
        assert!(highest(Spring::SMOOTH) <= 1.0001);
        assert!((1.05..1.3).contains(&highest(Spring::BOUNCY)));
    }

    #[test]
    fn what_is_turned_goes_around_the_pivot() {
        let mut d = Driver::new(false);
        let quarter = std::f32::consts::FRAC_PI_2;
        d.frame(|ui| {
            ui.turned(vec2(100.0, 100.0), quarter, |ui| {
                let r = Rect::new(120.0, 90.0, 40.0, 20.0);
                ui.paint.rect(r, 0.0, pf_scene::Color::WHITE);
            });
            let r = Rect::new(120.0, 90.0, 40.0, 20.0);
            ui.paint.rect(r, 0.0, pf_scene::Color::WHITE);
        });
        let quads = &d.ui.output().quads;
        let middle = |q: &pf_scene::UiQuad| {
            let [x, y, w, h] = q.rect;
            vec2(x + 0.5 * w, y + 0.5 * h)
        };
        // To the right becomes below.
        assert!(middle(&quads[0]).distance(vec2(100.0, 140.0)) < 0.01);
        assert!((quads[0].rotation - quarter).abs() < 1e-6);
        assert!(middle(&quads[1]).distance(vec2(140.0, 100.0)) < 0.01);
        assert_eq!(quads[1].rotation, 0.0);
    }

    #[test]
    fn easing_begins_and_ends_where_it_should() {
        for ease in [ease_out, ease_in_out, ease_out_back] {
            assert!(ease(0.0).abs() < 1e-5 && (ease(1.0) - 1.0).abs() < 1e-5);
            assert!((ease(7.0) - 1.0).abs() < 1e-5 && ease(-7.0).abs() < 1e-5);
        }
        assert_eq!(segment(0.25, 0.0, 0.5), 0.5);
    }

    /// Frames until nothing moves any more.
    fn frames_to_rest(d: &mut Driver, mut show: impl FnMut(&mut Ui)) -> u32 {
        (0..600)
            .find(|_| {
                d.frame(&mut show);
                !d.ui.is_moving()
            })
            .expect("it never rests")
    }

    #[test]
    fn everything_comes_to_rest() {
        let mut d = Driver::new(false);
        let id = Id::ROOT.with("x");
        let count = std::cell::Cell::new(3);
        let show = |ui: &mut Ui| {
            ui.spring_from(id, 0, 0.0, 1.0, Spring::BOUNCY);
            ui.animate_from(id, 1, 0.0, 1.0, 12.0);
            ui.bump(id, 2, count.get());
            ui.entrance(id, 0.1, vec2(20.0, 0.0), |_| ());
        };
        let first = frames_to_rest(&mut d, show);
        assert!((15..90).contains(&first), "{first}");
        count.set(2);
        let again = frames_to_rest(&mut d, show);
        assert!((10..90).contains(&again), "{again}");
        d.frame(show);
        assert!(!d.ui.is_moving() && !d.ui.has_changed());
        // It appears again after it was gone.
        d.frame(|_| ());
        d.frame(show);
        assert!(d.ui.is_moving());
    }

    #[test]
    fn a_change_is_noticed_once() {
        let mut d = Driver::new(false);
        let id = Id::ROOT.with("x");
        assert_eq!(d.frame(|ui| ui.since(id, 0, 1, 0.5)), 0.5);
        assert!(d.frame(|ui| ui.since(id, 0, 2, 0.5)) < 0.1);
        let bumps: Vec<f32> = (0..60)
            .map(|i| d.frame(|ui| ui.bump(id, 1, u64::from(i > 0))))
            .collect();
        assert_eq!((bumps[0], bumps[59]), (0.0, 0.0));
        let highest = bumps.iter().copied().fold(0.0, f32::max);
        assert!((0.1..0.4).contains(&highest), "{highest}");
    }

    #[test]
    fn reduced_motion_fades_and_no_motion_is_there_at_once() {
        let id = Id::ROOT.with("x");
        let place = rect(100.0, 100.0, 50.0, 50.0);
        let show = |ui: &mut Ui| {
            let shown = ui.appear(id, 0.5);
            ui.entrance(id, 0.5, vec2(200.0, 0.0), |ui| {
                ui.paint.rect(place, 0.0, pf_scene::Color::WHITE);
            });
            assert_eq!(ui.bump(id, 1, ui.time().to_bits()), 0.0);
            shown
        };
        for motion in [Motion::Reduced, Motion::Off] {
            let mut d = Driver::new(false);
            d.ui.set_motion(motion);
            let mut shown = d.frame(show);
            assert_eq!(d.ui.output().quads[0].rect[0], 100.0);
            assert_eq!(shown < 1.0, motion == Motion::Reduced);
            for _ in 0..12 {
                shown = d.frame(show);
            }
            assert_eq!(shown, 1.0, "there is no delay");
        }
    }

    #[test]
    fn scaled_text_uses_the_glyphs_that_are_there() {
        let mut d = Driver::new(false);
        let show = |scale: f32| {
            move |ui: &mut Ui| {
                ui.placed(Vec2::ZERO, vec2(200.0, 200.0), scale, |ui| {
                    let area = rect(100.0, 180.0, 200.0, 40.0);
                    ui.label(area, "Glyphs", TextStyle::new(30.0));
                });
            }
        };
        d.frame(show(1.0));
        let before = d.ui.output().quads.clone();
        assert!(!d.ui.output().atlas_updates.is_empty());
        for step in 1..20 {
            d.frame(show(1.0 + 0.031 * step as f32));
            assert!(d.ui.output().atlas_updates.is_empty());
        }
        d.frame(show(0.5));
        for (small, big) in d.ui.output().quads.iter().zip(&before) {
            assert_eq!(small.uv, big.uv);
            for axis in 0..2 {
                let expected = 200.0 + (big.rect[axis] - 200.0) * 0.5;
                assert!((small.rect[axis] - expected).abs() < 1e-3);
                assert!((small.rect[axis + 2] - big.rect[axis + 2] * 0.5).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn widgets_that_glide_in_can_be_used_at_once() {
        let mut d = Driver::new(false);
        let show = |ui: &mut Ui| {
            let id = ui.id("group");
            ui.entrance(id, 0.0, vec2(300.0, 0.0), |ui| {
                let place = rect(100.0, 100.0, 120.0, 48.0);
                Button::secondary("Go").show(ui, place).clicked
            })
        };
        d.frame(show);
        d.press(150.0, 120.0);
        d.release();
        assert!(d.frame(show));
    }

    #[test]
    fn a_screen_that_is_not_there_yet_fades_with_its_dialogs() {
        let mut d = Driver::new(false);
        let show = |ui: &mut Ui| {
            let place = rect(100.0, 100.0, 120.0, 48.0);
            ui.paint.rect(place, 0.0, pf_scene::Color::WHITE);
            ui.popup(|ui| ui.paint.rect(place, 0.0, pf_scene::Color::WHITE));
        };
        d.ui.set_presence(0.5, vec2(10.0, 0.0));
        d.frame(show);
        let quads = &d.ui.output().quads;
        assert_eq!(quads.len(), 2);
        assert!(
            quads
                .iter()
                .all(|q| q.color[3] == 0.5 && q.rect[0] == 110.0)
        );
    }
}
