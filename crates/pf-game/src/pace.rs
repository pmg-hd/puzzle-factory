//! How often the game draws: often enough to be smooth, no more than the
//! player wants, and hardly ever while nothing happens.
//!
//! A phone spends most of its energy on frames. Each one that shows the same
//! as the one before is wasted, and so is what a display with 120 Hz adds to
//! 60 frames a second in a game like this.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// What the player asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameRate {
    /// As fast as the monitor on a PC, 60 at most on a phone.
    #[default]
    #[serde(rename = "automatic")]
    Automatic,
    #[serde(rename = "30")]
    Thirty,
    #[serde(rename = "60")]
    Sixty,
    /// As fast as the display.
    #[serde(rename = "maximum")]
    Maximum,
}

/// How the player set up a phone for this game, in the numbers of Android.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameMode {
    #[default]
    Standard,
    Performance,
    Battery,
}

/// What a phone tells about itself while the game runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Phone {
    /// Of the display at this moment, or 0 if unknown.
    pub refresh: f32,
    pub mode: GameMode,
    /// Android's thermal status, from 0 to 6. From 3 on the system slows down
    /// everything.
    pub heat: u32,
}

/// Android's `THERMAL_STATUS_SEVERE`.
const HOT: u32 = 3;

/// Frames per second to reach, at most; infinite for the pace of the display.
pub fn goal(choice: FrameRate, android: bool, phone: Phone) -> f32 {
    match choice {
        FrameRate::Thirty => 30.0,
        FrameRate::Sixty => 60.0,
        FrameRate::Maximum => f32::INFINITY,
        FrameRate::Automatic if !android => f32::INFINITY,
        // Steady 30 are better than what is left when the system steps in.
        FrameRate::Automatic if phone.heat >= HOT => 30.0,
        FrameRate::Automatic => match phone.mode {
            GameMode::Battery => 30.0,
            GameMode::Standard => 60.0,
            GameMode::Performance => f32::INFINITY,
        },
    }
}

/// What goes on in the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Motion {
    /// It is the same as before.
    Still,
    /// Only small things move that nobody waits for, such as a flame.
    Flicker,
    /// A machine runs that nobody waits for, behind the menu.
    Ambient,
    /// The player watches a machine run, or one screen gives way to another.
    Lively,
}

/// Seconds after the last touch in which everything answers at full speed.
/// Lists that were flicked come to rest within that time.
const ATTENTION: f32 = 3.0;
/// Seconds until the picture counts as still, and as still for good.
const STILL: (f32, f32) = (0.3, 4.0);
/// Frames per second while things move that nobody waits for, on a phone.
const AMBIENT: f32 = 30.0;
/// The same for flames everywhere once nobody has touched anything for a while,
/// and after how many seconds. They look no worse for it; a machine would.
const DOZING: (f32, f32) = (15.0, 12.0);
/// Frames per second in which a still picture is looked after. A touch does not
/// wait for the next one.
const RESTING: (f32, f32) = (30.0, 15.0);

/// Decides from what happened how much haste there is.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    /// Seconds since the last touch or key.
    untouched: f32,
    /// Seconds since anything moved.
    still: f32,
    motion: Motion,
    is_phone: bool,
}

impl Rhythm {
    pub fn new(is_phone: bool) -> Self {
        Self {
            untouched: 0.0,
            still: 0.0,
            motion: Motion::Lively,
            is_phone,
        }
    }

    /// The player did something, or the window changed.
    pub fn touch(&mut self) {
        self.untouched = 0.0;
    }

    /// Notes what a frame that took `dt` seconds showed.
    pub fn frame(&mut self, dt: f32, motion: Motion) {
        self.untouched += dt;
        self.motion = motion;
        self.still = if motion == Motion::Still {
            self.still + dt
        } else {
            0.0
        };
    }

    /// Frames per second that make sense at the moment.
    pub fn most(&self) -> f32 {
        if self.untouched < ATTENTION {
            return f32::INFINITY;
        }
        match self.motion {
            Motion::Lively => f32::INFINITY,
            Motion::Still if self.still >= STILL.1 => RESTING.1,
            Motion::Still if self.still >= STILL.0 => RESTING.0,
            Motion::Flicker if self.untouched >= DOZING.1 => DOZING.0,
            _ if self.is_phone => AMBIENT,
            _ => f32::INFINITY,
        }
    }

    /// Seconds since the player did something.
    pub fn untouched(&self) -> f32 {
        self.untouched
    }

    /// Whether the picture has not changed for so long that nothing is gained
    /// by drawing it again.
    pub fn is_resting(&self) -> bool {
        self.still >= STILL.0
    }
}

/// The display that the frames go to.
#[derive(Clone, Copy, Debug)]
pub struct Display {
    /// Pictures per second, or 0 if that is not known.
    pub refresh: f32,
    pub vsync: bool,
}

/// How long frames should take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Seconds from one frame to the next, or 0 to leave it to the display.
    pub step: f64,
    /// `step` is a whole number of refreshes, so frames can keep their distance
    /// to them.
    pub in_step: bool,
}

/// Makes a plan for `wanted` frames per second.
pub fn plan(wanted: f32, display: Display) -> Plan {
    let Display { refresh, vsync } = display;
    let free = |fps: f32| Plan {
        step: if fps.is_finite() && fps > 0.0 {
            1.0 / f64::from(fps)
        } else {
            0.0
        },
        in_step: false,
    };
    if !vsync {
        // More frames than the monitor shows mean less delay, but not without
        // bounds.
        return free(wanted.min((refresh * 2.0).clamp(120.0, 300.0)));
    }
    if refresh <= 0.0 {
        return free(wanted);
    }
    // The display sets the pace. The limit is only a safeguard for drivers that
    // ignore vsync.
    if wanted > refresh * 0.93 {
        return free(refresh * 1.05);
    }
    let every = (refresh / wanted).round().max(1.0);
    let even = refresh / every;
    if (even - wanted).abs() < 0.1 * wanted {
        return Plan {
            step: 1.0 / f64::from(even),
            in_step: true,
        };
    }
    free(wanted)
}

/// Seconds that a frame may take when everything goes well.
pub fn expected(plan: Plan, refresh: f32) -> f32 {
    let refresh = if refresh > 0.0 { refresh } else { 60.0 };
    (plan.step as f32).max(1.0 / refresh)
}

/// A moment at which the display took over a picture, and the time between two.
#[derive(Clone, Copy, Debug)]
pub struct Beat {
    pub at: f64,
    pub period: f64,
}

/// Part of a refresh that a frame begins after it. Right at the refresh, a small
/// delay would decide which one shows the frame.
const AFTER_BEAT: f64 = 0.15;

/// When the frame after the one of `last` is due. All times are in seconds on
/// the same clock. With a `beat`, `step` has to be a multiple of its period.
pub fn due(now: f64, last: f64, step: f64, beat: Option<Beat>) -> f64 {
    let mut next = last + step;
    // A late frame may catch up, but after a long one the pace starts again.
    if next + step < now {
        next = now;
    }
    if let Some(beat) = beat.filter(|b| b.period > 0.0) {
        let first = beat.at + AFTER_BEAT * beat.period;
        next = first + ((next - first) / beat.period).round() * beat.period;
    }
    next
}

/// Keeps the pace without occupying a core.
pub struct Pace {
    origin: Instant,
    /// When the current frame was due.
    last: f64,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            origin: Instant::now(),
            last: 0.0,
        }
    }
}

impl Pace {
    fn now(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }

    /// Waits for the next frame. If `alert`, anything the player does ends the
    /// wait. Returns whether the wait was cut short.
    pub fn wait(&mut self, plan: Plan, alert: bool) -> bool {
        let cut_short = self.sleep(plan, alert);
        // The events until now are read next.
        *lock(&CALLED) = false;
        cut_short
    }

    fn sleep(&mut self, plan: Plan, alert: bool) -> bool {
        let now = self.now();
        if plan.step <= 0.0 {
            self.last = now;
            return false;
        }
        let beat = plan.in_step.then(|| self.beat(plan.step)).flatten();
        self.last = due(now, self.last, plan.step, beat);
        let rest = Duration::from_secs_f64((self.last - now).clamp(0.0, 1.0));
        if rest.is_zero() {
            return false;
        }
        let nanos = rest.as_nanos() as u64;
        if alert && crate::window::ANDROID {
            // SDL must not look for events here: when the player leaves the
            // game, it would hold up this thread before anything is saved.
            if sleep_until_called(rest) {
                self.last = self.now();
                return true;
            }
            return false;
        }
        if alert {
            // SAFETY: without a place for the event it stays in the queue. The
            // caller is on the thread of the window.
            let event = unsafe {
                let millis = (nanos + 500_000) / 1_000_000;
                sdl3::sys::events::SDL_WaitEventTimeout(std::ptr::null_mut(), millis as i32)
            };
            if event {
                self.last = self.now();
            }
            return event;
        }
        // SAFETY: both only sleep.
        unsafe {
            if crate::window::ANDROID {
                // Precise enough there, and the other one stays awake for the
                // last part of the time.
                sdl3::sys::timer::SDL_DelayNS(nanos);
            } else {
                sdl3::sys::timer::SDL_DelayPrecise(nanos);
            }
        }
        false
    }

    /// The beat of the display in the time of this clock.
    fn beat(&self, step: f64) -> Option<Beat> {
        let (at, period) = (*lock_beat())?;
        // Clocks drift apart; asking again is up to the main loop.
        let age = at.elapsed();
        let every = (step / period).round();
        let fits = every >= 1.0 && (step / period - every).abs() < 0.02 * every;
        (fits && age < BEAT_LASTS).then(|| Beat {
            at: self.now() - age.as_secs_f64(),
            period,
        })
    }
}

/// How long a beat can be used before the clocks have drifted apart.
const BEAT_LASTS: Duration = Duration::from_secs(4);

static BEAT: Mutex<Option<(Instant, f64)>> = Mutex::new(None);
static REFRESH: AtomicU32 = AtomicU32::new(0);
static MODE: AtomicU32 = AtomicU32::new(0);
static HEAT: AtomicU32 = AtomicU32::new(0);

/// Whether something happened since the events were read, and who waits for it.
static CALLED: Mutex<bool> = Mutex::new(false);
static CALL: Condvar = Condvar::new();

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock_beat() -> MutexGuard<'static, Option<(Instant, f64)>> {
    lock(&BEAT)
}

/// The player does something: ends the wait of [`Pace::wait`]. Safe from any
/// thread. The event itself may take another moment to arrive.
pub fn call() {
    *lock(&CALLED) = true;
    CALL.notify_one();
}

/// Sleeps for `rest`, or less if there is a [`call`]. Returns whether there was.
fn sleep_until_called(rest: Duration) -> bool {
    let waiting = CALL.wait_timeout_while(lock(&CALLED), rest, |called| !*called);
    *waiting.unwrap_or_else(PoisonError::into_inner).0
}

/// Whether a new beat is needed soon to stay in step.
pub fn wants_beat() -> bool {
    lock_beat().is_none_or(|(at, _)| at.elapsed() > BEAT_LASTS / 2)
}

/// What Android told last. All unknown on other systems.
pub fn phone() -> Phone {
    Phone {
        refresh: f32::from_bits(REFRESH.load(Relaxed)),
        mode: match MODE.load(Relaxed) {
            2 => GameMode::Performance,
            3 => GameMode::Battery,
            _ => GameMode::Standard,
        },
        heat: HEAT.load(Relaxed),
    }
}

/// Takes over what Android says about the phone. Safe from any thread.
pub fn phone_changed(refresh: f32, mode: u32, heat: u32) {
    let refresh = if refresh.is_finite() { refresh } else { 0.0 };
    REFRESH.store(refresh.max(0.0).to_bits(), Relaxed);
    MODE.store(mode, Relaxed);
    HEAT.store(heat, Relaxed);
}

/// The display took over a picture `age` ago. Safe from any thread.
pub fn beat_heard(age: Duration, period: f64) {
    if !(0.001..0.2).contains(&period) {
        return;
    }
    if let Some(at) = Instant::now().checked_sub(age) {
        *lock_beat() = Some((at, period));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: Display = Display {
        refresh: 120.0,
        vsync: true,
    };

    #[test]
    fn phones_aim_for_sixty_unless_the_player_wants_otherwise() {
        let phone = Phone::default();
        assert_eq!(goal(FrameRate::Automatic, true, phone), 60.0);
        assert_eq!(goal(FrameRate::Automatic, false, phone), f32::INFINITY);
        assert_eq!(goal(FrameRate::Thirty, false, phone), 30.0);
        let hot = Phone { heat: 4, ..phone };
        assert_eq!(goal(FrameRate::Automatic, true, hot), 30.0);
        // The choice of the player counts even then.
        assert_eq!(goal(FrameRate::Maximum, true, hot), f32::INFINITY);
        let with = |mode| goal(FrameRate::Automatic, true, Phone { mode, ..phone });
        assert_eq!(with(GameMode::Battery), 30.0);
        assert_eq!(with(GameMode::Performance), f32::INFINITY);
    }

    #[test]
    fn the_rhythm_slows_down_step_by_step_and_wakes_at_once() {
        let mut rhythm = Rhythm::new(true);
        let mut seen = Vec::new();
        for _ in 0..600 {
            rhythm.frame(1.0 / 60.0, Motion::Still);
            if seen.last() != Some(&rhythm.most()) {
                seen.push(rhythm.most());
            }
        }
        assert_eq!(seen, [f32::INFINITY, 30.0, 15.0]);
        assert!(rhythm.is_resting());
        rhythm.touch();
        assert_eq!(rhythm.most(), f32::INFINITY);
        // The machine starts without a touch, by the space key of a script.
        rhythm.frame(10.0, Motion::Still);
        rhythm.frame(0.07, Motion::Lively);
        assert_eq!(rhythm.most(), f32::INFINITY);
        assert!(!rhythm.is_resting());
    }

    #[test]
    fn a_call_from_another_thread_ends_the_wait() {
        let long = Duration::from_secs(20);
        let started = Instant::now();
        let player = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(30));
            call();
        });
        assert!(sleep_until_called(long));
        // One that came before the wait counts as well.
        assert!(sleep_until_called(long));
        assert!(started.elapsed() < long);
        player.join().unwrap();
        // Until the events were read.
        let at_once = Plan {
            step: 0.0,
            in_step: false,
        };
        Pace::default().wait(at_once, true);
        assert!(!sleep_until_called(Duration::from_millis(1)));
    }

    #[test]
    fn only_phones_save_on_flames() {
        for (is_phone, most) in [(true, 30.0), (false, f32::INFINITY)] {
            let mut rhythm = Rhythm::new(is_phone);
            rhythm.frame(10.0, Motion::Flicker);
            assert_eq!(rhythm.most(), most);
            // Until nobody seems to be there.
            rhythm.frame(5.0, Motion::Flicker);
            assert_eq!(rhythm.most(), 15.0);
            // The machine behind the menu would stutter.
            rhythm.frame(60.0, Motion::Ambient);
            assert_eq!(rhythm.most(), most);
            rhythm.frame(0.07, Motion::Lively);
            assert_eq!(rhythm.most(), f32::INFINITY);
            rhythm.touch();
            rhythm.frame(4.0, Motion::Ambient);
            assert_eq!(rhythm.most(), most);
        }
    }

    #[test]
    fn the_display_sets_the_pace_where_it_can() {
        let fps = |wanted, refresh, vsync| {
            let plan = plan(wanted, Display { refresh, vsync });
            (plan.step.recip().round(), plan.in_step)
        };
        let all = f32::INFINITY;
        assert_eq!(fps(all, 60.0, true), (63.0, false));
        // Nearly the same is the same: 60 frames on a display with 59.94.
        assert_eq!(fps(60.0, 59.94, true), (63.0, false));
        assert_eq!(fps(60.0, 120.0, true), (60.0, true));
        assert_eq!(fps(30.0, 144.0, true), (29.0, true));
        assert_eq!(fps(30.0, 60.0, true), (30.0, true));
        // Nothing even is close to it.
        assert_eq!(fps(60.0, 90.0, true), (60.0, false));
        assert_eq!(fps(60.0, 0.0, true), (60.0, false));
        assert_eq!(
            plan(
                all,
                Display {
                    refresh: 0.0,
                    ..PHONE
                }
            )
            .step,
            0.0
        );
        assert_eq!(fps(all, 60.0, false), (120.0, false));
        assert_eq!(fps(all, 500.0, false), (300.0, false));
        assert_eq!(fps(30.0, 60.0, false), (30.0, false));
    }

    /// Runs frames on a simulated clock and returns the refresh in which each
    /// one was ready to be shown.
    fn shown(refresh: f64, noise: f64, beat: bool, frames: usize) -> Vec<i64> {
        let period = 1.0 / refresh;
        let plan = plan(60.0, PHONE);
        let (mut now, mut last) = (0.0f64, 0.0);
        (0..frames)
            .map(|i| {
                // The clock of the display runs a little differently and was
                // heard of within the last seconds.
                let heard = ((now - 2.0).max(0.0) / period).floor() * period;
                let beat = beat.then_some(Beat { at: heard, period });
                let step = if beat.is_some() {
                    2.0 * period
                } else {
                    plan.step
                };
                last = due(now, last, step, beat);
                now = now.max(last);
                // Frames are done after 3 ms, give or take.
                let jitter = noise * ((i * 7919 % 13) as f64 / 6.0 - 1.0);
                ((now + 0.003 + jitter) / period).ceil() as i64
            })
            .collect()
    }

    #[test]
    fn frames_keep_an_even_distance_on_fast_displays() {
        let uneven = |refreshes: Vec<i64>| {
            let pairs = refreshes.windows(2).skip(3);
            pairs.filter(|p| p[1] - p[0] != 2).count()
        };
        assert_eq!(uneven(shown(120.13, 0.0012, true, 6000)), 0);
        // What it is good for.
        assert!(uneven(shown(120.13, 0.0012, false, 6000)) > 50);
    }

    #[test]
    fn late_frames_catch_up_but_not_forever() {
        let step = 1.0 / 60.0;
        assert_eq!(due(1.0, 0.99, step, None), 0.99 + step);
        // Ten milliseconds late: the next one makes up for it.
        assert!(due(1.0 + step + 0.01, 1.0, step, None) < 1.0 + step + 0.01);
        assert_eq!(due(9.0, 1.0, step, None), 9.0);
    }

    #[test]
    fn beats_that_make_no_sense_are_ignored() {
        beat_heard(Duration::ZERO, f64::NAN);
        beat_heard(Duration::ZERO, 0.0);
        assert!(wants_beat());
    }

    #[test]
    fn a_slower_pace_that_fits_the_display_is_expected() {
        let time = |wanted, refresh| {
            let display = Display {
                refresh,
                vsync: true,
            };
            expected(plan(wanted, display), refresh)
        };
        // Else the game would take its own limit for a slow GPU.
        assert!((time(30.0, 165.0) - 6.0 / 165.0).abs() < 1e-5);
        assert!((time(60.0, 165.0) - 3.0 / 165.0).abs() < 1e-5);
        assert!((time(60.0, 60.0) - 1.0 / 60.0).abs() < 1e-5);
        assert!((time(f32::INFINITY, 144.0) - 1.0 / 144.0).abs() < 1e-5);
        assert!((time(f32::INFINITY, 0.0) - 1.0 / 60.0).abs() < 1e-5);
    }
}
