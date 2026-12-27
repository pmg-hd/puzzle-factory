//! How much detail the graphics have.
//!
//! The player chooses, or leaves it to the game. The game then starts with what
//! suits the platform. When the device cannot keep up, it first lowers the
//! resolution of the 3D view a little at a time, and raises it again when there
//! is room. Only if that is not enough the quality goes down. The quality never
//! goes up again, so that it cannot waver, and the game remembers where it ended.

use crate::save::{Detail, Settings};
use pf_render::{Gpu, Quality};
use serde::{Deserialize, Serialize};

/// What the game may choose, from the best to the fastest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    High,
    Medium,
    Low,
    /// Low quality in half the resolution.
    Least,
}

impl Level {
    /// Where to begin on a device that nothing is known of.
    pub fn usual() -> Self {
        match pf_render::Settings::default().quality {
            Quality::High => Self::High,
            Quality::Medium => Self::Medium,
            Quality::Low => Self::Low,
        }
    }

    fn below(self) -> Option<Self> {
        match self {
            Self::High => Some(Self::Medium),
            Self::Medium => Some(Self::Low),
            Self::Low => Some(Self::Least),
            Self::Least => None,
        }
    }

    pub fn quality(self) -> Quality {
        match self {
            Self::High => Quality::High,
            Self::Medium => Quality::Medium,
            Self::Low | Self::Least => Quality::Low,
        }
    }

    /// Share of the resolution that the player asks for.
    fn resolution(self) -> f32 {
        if self == Self::Least { 0.5 } else { 1.0 }
    }

    /// Smallest share of that which still looks good enough to be kept for the
    /// sake of smooth movement.
    fn lowest(self, is_phone: bool) -> f32 {
        match self {
            Self::Least => 0.8,
            // A monitor is larger, and closer to the eyes for its pixels.
            _ if !is_phone => 0.75,
            _ => 0.6,
        }
    }
}

/// What a device turned out to manage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    /// Another one has to be measured again.
    pub device: String,
    pub level: Level,
}

/// Frames that take longer than this, in seconds, are too slow for any quality.
const SLOW: f32 = 0.040;
/// The same on a phone for more than low quality, which can do without.
const SLUGGISH: f32 = 1.0 / 45.0;
/// What a PC should manage: below that a sharp picture is no longer worth it.
const PC: f32 = 1.0 / 35.0;
/// Seconds of slow frames after which something has to change.
const PATIENCE: f32 = 4.0;
/// A single hitch counts no more than this.
const LONGEST: f32 = 0.25;
/// Seconds after a change before frames are judged again.
const PAUSE: f32 = 2.0;

/// The choice of the game while the player leaves it to it.
#[derive(Clone, Debug)]
pub struct Automatic {
    level: Level,
    /// Seconds of slow frames, less those of fast ones.
    slow: f32,
    /// Seconds in which frames do not count.
    pause: f32,
    resolution: Resolution,
    is_phone: bool,
}

/// How long a frame took, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct FrameTime {
    /// From one frame to the next.
    pub whole: f32,
    /// The part in which the game was busy with other things than the picture.
    pub other: f32,
    /// What it takes at best at the pace that the game asked for.
    pub expected: f32,
    /// The pace was reduced because little happens. That tells when a device is
    /// too slow, but not whether it could do more.
    pub is_easy: bool,
}

impl Default for Automatic {
    fn default() -> Self {
        Self {
            level: Level::usual(),
            slow: 0.0,
            pause: PAUSE,
            resolution: Resolution::default(),
            is_phone: crate::window::ANDROID,
        }
    }
}

impl Automatic {
    /// Begins on a device, with what is known of it from an earlier time.
    pub fn on(gpu: &Gpu, measured: Option<&Measured>) -> Self {
        let known = measured.filter(|m| m.device == gpu.name).map(|m| m.level);
        let level = if gpu.is_software {
            Level::Least
        } else {
            known.unwrap_or_else(Level::usual).max(Level::usual())
        };
        Self {
            level,
            ..Self::default()
        }
    }

    pub fn level(&self) -> Level {
        self.level
    }

    /// Share of the resolution that is drawn at the moment.
    pub fn scale(&self) -> f32 {
        self.resolution.scale
    }

    /// Does not judge the next frames: something else keeps the game busy.
    pub fn pause(&mut self) {
        (self.slow, self.pause) = (0.0, PAUSE);
        self.resolution.start_over();
        // What comes next may take longer or shorter for other reasons.
        self.resolution.before = None;
    }

    /// Forgets about the resolution, when the player takes over.
    pub fn reset_scale(&mut self) {
        self.resolution = Resolution::default();
    }

    /// Judges a frame. Returns the new level once the device proved too slow
    /// for the current one.
    pub fn judge(&mut self, frame: FrameTime) -> Option<Level> {
        if self.pause > 0.0 {
            self.pause -= frame.whole.min(LONGEST);
            return None;
        }
        let lowest = self.level.lowest(self.is_phone);
        // A phone should be as fast as its display, a PC with a fast monitor
        // need not.
        let wanted = if self.is_phone {
            frame.expected
        } else {
            frame.expected.max(PC)
        };
        self.resolution.judge(frame, wanted, lowest);
        // Some screens show no more than 24 pictures a second.
        let limit = if self.is_phone && self.level < Level::Low && !frame.is_easy {
            SLUGGISH
        } else {
            SLOW
        };
        if frame.whole <= limit.max(1.5 * frame.expected) {
            self.slow = (self.slow - 3.0 * frame.whole).max(0.0);
        } else if frame.other < 0.5 * frame.whole && self.resolution.is_exhausted(lowest) {
            self.slow += frame.whole.min(LONGEST);
        }
        if self.slow < PATIENCE {
            return None;
        }
        self.pause();
        self.level = self.level.below()?;
        self.reset_scale();
        Some(self.level)
    }
}

/// Seconds of frames that are judged together. Single ones say little: with
/// vsync a frame that is late by a hair takes twice as long.
const SPAN: f32 = 1.0;
/// How much longer than expected frames take that are too slow, and that are
/// fast enough. What is in between changes nothing.
const TOO_SLOW: f32 = 1.06;
const FAST_ENOUGH: f32 = 1.03;
/// Spans in a row that have to be too slow.
const SPANS: u32 = 2;
/// Seconds without a slow span before more is tried, at first and at most. It
/// doubles whenever that was too much.
const TRY_AFTER: (f32, f32) = (4.0, 120.0);
/// Fewer pixels helped if frames became faster by this part of the share of
/// pixels saved.
const HELPS: f32 = 0.125;
/// Seconds until a lower resolution is tried again when it did not help.
const USELESS_FOR: f32 = 60.0;

/// Adapts the resolution of the 3D view to what the device manages.
#[derive(Clone, Debug)]
struct Resolution {
    scale: f32,
    /// Length and number of the frames in the current span, and the part in
    /// which the game was busy with other things.
    span: (f32, u32, f32),
    /// Slow spans in a row.
    slow: u32,
    /// Seconds since a span was slow or the resolution changed.
    good: f32,
    try_after: f32,
    /// Whether the last change was an increase.
    trying: bool,
    /// Mean length of a frame and resolution before it was lowered, until frames
    /// are fast enough or another scene begins.
    before: Option<(f32, f32)>,
    /// Seconds in which nothing is lowered, because it did not help.
    useless: f32,
}

impl Default for Resolution {
    fn default() -> Self {
        Self {
            scale: 1.0,
            span: (0.0, 0, 0.0),
            slow: 0,
            good: 0.0,
            try_after: TRY_AFTER.0,
            trying: false,
            before: None,
            useless: 0.0,
        }
    }
}

impl Resolution {
    /// Forgets the frames so far, but not the resolution.
    fn start_over(&mut self) {
        (self.span, self.slow) = ((0.0, 0, 0.0), 0);
    }

    /// Whether nothing more can be done with the resolution.
    fn is_exhausted(&self, lowest: f32) -> bool {
        self.scale <= lowest + 1e-3 || self.useless > 0.0
    }

    fn judge(&mut self, frame: FrameTime, wanted: f32, lowest: f32) {
        // A hitch must not count like many slow frames.
        let whole = frame.whole.min(4.0 * wanted);
        self.span.0 += whole;
        self.span.1 += 1;
        self.span.2 += frame.other.min(whole);
        self.useless = (self.useless - whole).max(0.0);
        if self.span.0 < SPAN {
            return;
        }
        let (time, count, other) = std::mem::take(&mut self.span);
        let mean = time / count as f32;
        if mean > TOO_SLOW * wanted {
            self.good = 0.0;
            // Fewer pixels do not make the machine itself any faster.
            if other < 0.5 * time && self.useless <= 0.0 {
                self.slow += 1;
            }
            if self.slow >= SPANS {
                self.lower(mean, wanted, lowest);
            }
        } else {
            self.slow = 0;
            self.before = None;
            if mean <= FAST_ENOUGH * wanted && !frame.is_easy {
                self.good += time;
            }
            if self.good >= self.try_after && self.scale < 1.0 {
                self.set(self.scale + 0.05);
                self.trying = true;
            }
        }
    }

    fn lower(&mut self, mean: f32, wanted: f32, lowest: f32) {
        self.slow = 0;
        if std::mem::take(&mut self.trying) {
            self.try_after = (2.0 * self.try_after).min(TRY_AFTER.1);
        }
        let (before, scale) = *self.before.get_or_insert((mean, self.scale));
        if self.scale <= lowest + 1e-3 {
            let saved = 1.0 - (self.scale / scale).powi(2);
            if saved > 0.0 && mean > (1.0 - HELPS * saved) * before {
                // The picture got worse for nothing.
                self.set(1.0);
                self.useless = USELESS_FOR;
                self.before = None;
            }
            return;
        }
        // What would do if all of the time went into pixels. Less does, so this
        // never goes too far.
        let step = (1.0 - (wanted / mean).sqrt()).clamp(0.05, 0.2);
        self.set((self.scale - step).max(lowest));
    }

    fn set(&mut self, scale: f32) {
        // Even steps, so that the renderer sees few different sizes.
        self.scale = ((scale * 20.0).round() / 20.0).min(1.0);
        self.good = 0.0;
        self.trying = false;
        self.start_over();
    }
}

/// Key of the name of the quality that is drawn.
pub fn name(settings: &Settings, automatic: Level) -> &'static str {
    match (settings.quality, automatic) {
        (Detail::High, _) | (Detail::Automatic, Level::High) => "settings.quality_high",
        (Detail::Medium, _) | (Detail::Automatic, Level::Medium) => "settings.quality_medium",
        (Detail::Low, _) | (Detail::Automatic, Level::Low) => "settings.quality_low",
        (Detail::Automatic, Level::Least) => "settings.quality_least",
    }
}

/// What the renderer has to do for these settings.
pub fn render(settings: &Settings, automatic: Level) -> pf_render::Settings {
    let (quality, share) = match settings.quality {
        Detail::Automatic => (automatic.quality(), automatic.resolution()),
        Detail::Low => (Quality::Low, 1.0),
        Detail::Medium => (Quality::Medium, 1.0),
        Detail::High => (Quality::High, 1.0),
    };
    pf_render::Settings {
        quality,
        // A phone shows no choice: without it, it would only get hot.
        vsync: settings.vsync || crate::window::ANDROID,
        render_scale: settings.render_scale * share,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(name: &str) -> Gpu {
        Gpu {
            name: name.into(),
            is_software: false,
        }
    }

    fn frame(whole: f32) -> FrameTime {
        FrameTime {
            whole,
            other: 0.002,
            expected: 1.0 / 60.0,
            is_easy: false,
        }
    }

    /// Plays for some seconds and returns the levels that were chosen.
    fn play(automatic: &mut Automatic, seconds: f32, frame: FrameTime) -> Vec<Level> {
        let frames = (seconds / frame.whole) as usize;
        (0..frames).filter_map(|_| automatic.judge(frame)).collect()
    }

    fn at(level: Level, is_phone: bool) -> Automatic {
        Automatic {
            level,
            is_phone,
            ..Automatic::default()
        }
    }

    /// A graphics card that needs a fixed time and some for the pixels, behind
    /// a display with vsync.
    fn draw(automatic: &Automatic, fixed: f32, pixels: f32, owed: &mut f32) -> FrameTime {
        const TICK: f32 = 1.0 / 60.0;
        let work = fixed + pixels * automatic.scale().powi(2);
        // Finished frames wait in a queue, so late ones show up as whole
        // refreshes now and then.
        *owed += work - TICK;
        let ticks = (*owed / TICK).ceil().max(0.0);
        *owed = (*owed - ticks * TICK).max(-TICK);
        frame(TICK * (1.0 + ticks))
    }

    /// Plays on such a card and returns all changes of the resolution.
    fn adapt(automatic: &mut Automatic, seconds: f32, fixed: f32, pixels: f32) -> Vec<f32> {
        let (mut time, mut owed) = (0.0, 0.0);
        let mut scales = Vec::new();
        while time < seconds {
            let frame = draw(automatic, fixed, pixels, &mut owed);
            time += frame.whole;
            automatic.judge(frame);
            if scales.last() != Some(&automatic.scale()) {
                scales.push(automatic.scale());
            }
        }
        scales
    }

    #[test]
    fn slow_devices_go_down_and_never_up() {
        let mut automatic = at(Level::High, false);
        assert_eq!(play(&mut automatic, 5.0, frame(0.060)), []);
        assert_eq!(play(&mut automatic, 6.0, frame(0.060)), [Level::Medium]);
        assert_eq!(play(&mut automatic, 600.0, frame(0.016)), []);
        assert_eq!(automatic.level(), Level::Medium);
        let rest = play(&mut automatic, 600.0, frame(0.2));
        assert_eq!(rest, [Level::Low, Level::Least]);
        assert_eq!(play(&mut automatic, 600.0, frame(1.0)), []);
    }

    #[test]
    fn hitches_and_other_reasons_do_not_count() {
        for is_phone in [false, true] {
            let mut automatic = at(Level::High, is_phone);
            for _ in 0..200 {
                // Something loads for two seconds, again and again.
                assert_eq!(automatic.judge(frame(2.0)), None);
                assert_eq!(play(&mut automatic, 1.0, frame(0.016)), []);
            }
            assert_eq!(automatic.scale(), 1.0);
            // The machine is what takes so long: less detail would not help.
            let busy = FrameTime {
                other: 0.05,
                ..frame(0.06)
            };
            assert_eq!(play(&mut automatic, 60.0, busy), []);
            // As fast as the screen allows.
            let film = FrameTime {
                expected: 1.0 / 24.0,
                ..frame(1.0 / 24.0)
            };
            assert_eq!(play(&mut automatic, 60.0, film), []);
            assert_eq!(automatic.scale(), 1.0);
        }
    }

    #[test]
    fn the_resolution_settles_where_the_device_keeps_up() {
        let mut automatic = at(Level::Medium, true);
        // 21 ms in full resolution, 16 ms at 0.85.
        let scales = adapt(&mut automatic, 30.0, 3.0e-3, 18.0e-3);
        assert!(automatic.scale() >= 0.8 && automatic.scale() <= 0.9);
        // Straight down, then hardly any attempts to go up.
        assert!(scales.len() < 9, "{scales:?}");
        let later = adapt(&mut automatic, 600.0, 3.0e-3, 18.0e-3);
        assert!(later.len() < 14, "{later:?}");
        assert!(later.iter().all(|s| (0.79..0.91).contains(s)), "{later:?}");
        assert_eq!(automatic.level(), Level::Medium);
        // An easy scene gets everything back.
        adapt(&mut automatic, 900.0, 3.0e-3, 9.0e-3);
        assert_eq!(automatic.scale(), 1.0);
    }

    #[test]
    fn the_resolution_stays_when_pixels_are_not_the_problem() {
        let mut automatic = at(Level::Low, true);
        adapt(&mut automatic, 12.0, 24.0e-3, 0.5e-3);
        assert_eq!(automatic.scale(), 1.0);
        let more = adapt(&mut automatic, 40.0, 24.0e-3, 0.5e-3);
        assert_eq!(more, [1.0]);
        assert_eq!(automatic.level(), Level::Low);
    }

    #[test]
    fn a_heavy_scene_is_not_compared_with_a_light_one() {
        for heavy in [(8.0e-3, 34.0e-3), (12.0e-3, 18.0e-3)] {
            for is_paused in [false, true] {
                let mut automatic = at(Level::Medium, true);
                adapt(&mut automatic, 30.0, 3.0e-3, 17.0e-3);
                assert!(automatic.scale() < 1.0);
                if is_paused {
                    automatic.pause();
                }
                adapt(&mut automatic, 60.0, heavy.0, heavy.1);
                assert_eq!(automatic.level(), Level::Medium);
                assert!(automatic.scale() < 0.7, "{}", automatic.scale());
            }
        }
    }

    #[test]
    fn phones_give_up_quality_for_smooth_movement() {
        let mut automatic = at(Level::Medium, true);
        // Still 34 ms at the lowest resolution.
        adapt(&mut automatic, 30.0, 15.0e-3, 53.0e-3);
        assert_eq!(automatic.level(), Level::Low);
        // A PC is content with that.
        let mut automatic = at(Level::Medium, false);
        adapt(&mut automatic, 60.0, 15.0e-3, 33.0e-3);
        assert_eq!(automatic.level(), Level::Medium);
        assert_eq!(automatic.scale(), 0.75);
    }

    #[test]
    fn a_reduced_pace_proves_nothing_good() {
        let mut automatic = at(Level::Medium, true);
        adapt(&mut automatic, 8.0, 3.0e-3, 18.0e-3);
        let scale = automatic.scale();
        assert!(scale < 1.0);
        let easy = FrameTime {
            expected: 1.0 / 30.0,
            is_easy: true,
            ..frame(1.0 / 30.0)
        };
        play(&mut automatic, 300.0, easy);
        assert_eq!(automatic.scale(), scale);
    }

    #[test]
    fn what_was_measured_counts_for_that_device_only() {
        let measured = Measured {
            device: "Old".into(),
            level: Level::Least,
        };
        let level = |name| Automatic::on(&gpu(name), Some(&measured)).level();
        assert_eq!(level("Old"), Level::Least);
        assert_eq!(level("New"), Level::usual());
        let software = Gpu {
            is_software: true,
            ..gpu("New")
        };
        assert_eq!(Automatic::on(&software, None).level(), Level::Least);
    }

    #[test]
    fn the_choice_of_the_player_counts() {
        let settings = |quality| Settings {
            quality,
            render_scale: 0.8,
            ..Settings::default()
        };
        let chosen = render(&settings(Detail::High), Level::Least);
        assert_eq!((chosen.quality, chosen.render_scale), (Quality::High, 0.8));
        let left = render(&settings(Detail::Automatic), Level::Least);
        assert_eq!((left.quality, left.render_scale), (Quality::Low, 0.4));
    }
}
