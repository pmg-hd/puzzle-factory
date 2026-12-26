//! How much detail the graphics have.
//!
//! The player chooses, or leaves it to the game. The game then starts with what
//! suits the platform and goes down when the device cannot keep up. It never
//! goes up again, so that it cannot waver, and remembers where it ended.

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
}

/// What a device turned out to manage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    /// Another one has to be measured again.
    pub device: String,
    pub level: Level,
}

/// Frames that take longer than this, in seconds, are too slow.
const SLOW: f32 = 0.040;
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
}

/// How long a frame took, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct FrameTime {
    /// From one frame to the next.
    pub whole: f32,
    /// The part in which the game was busy with other things than the picture.
    pub other: f32,
    /// Of the monitor, or 0 if that is not known.
    pub refresh: f32,
}

impl Default for Automatic {
    fn default() -> Self {
        Self {
            level: Level::usual(),
            slow: 0.0,
            pause: PAUSE,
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

    /// Does not judge the next frames: something else keeps the game busy.
    pub fn pause(&mut self) {
        (self.slow, self.pause) = (0.0, PAUSE);
    }

    /// Judges a frame. Returns the new level once the device proved too slow
    /// for the current one.
    pub fn judge(&mut self, frame: FrameTime) -> Option<Level> {
        if self.pause > 0.0 {
            self.pause -= frame.whole.min(LONGEST);
            return None;
        }
        // Some screens show no more than 24 pictures a second.
        let refresh = if frame.refresh > 0.0 {
            1.5 / frame.refresh
        } else {
            0.0
        };
        if frame.whole <= SLOW.max(refresh) {
            self.slow = (self.slow - 3.0 * frame.whole).max(0.0);
        } else if frame.other < 0.5 * frame.whole {
            self.slow += frame.whole.min(LONGEST);
        }
        if self.slow < PATIENCE {
            return None;
        }
        self.pause();
        self.level = self.level.below()?;
        Some(self.level)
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
        vsync: settings.vsync,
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
            refresh: 60.0,
        }
    }

    /// Plays for some seconds and returns the levels that were chosen.
    fn play(automatic: &mut Automatic, seconds: f32, frame: FrameTime) -> Vec<Level> {
        let frames = (seconds / frame.whole) as usize;
        (0..frames).filter_map(|_| automatic.judge(frame)).collect()
    }

    fn at(level: Level) -> Automatic {
        Automatic {
            level,
            ..Automatic::default()
        }
    }

    #[test]
    fn slow_devices_go_down_and_never_up() {
        let mut automatic = at(Level::High);
        assert_eq!(play(&mut automatic, 5.0, frame(0.060)), []);
        assert_eq!(play(&mut automatic, 3.0, frame(0.060)), [Level::Medium]);
        assert_eq!(play(&mut automatic, 600.0, frame(0.016)), []);
        assert_eq!(automatic.level(), Level::Medium);
        let rest = play(&mut automatic, 600.0, frame(0.2));
        assert_eq!(rest, [Level::Low, Level::Least]);
        assert_eq!(play(&mut automatic, 600.0, frame(1.0)), []);
    }

    #[test]
    fn hitches_and_other_reasons_do_not_count() {
        let mut automatic = at(Level::High);
        for _ in 0..200 {
            // Something loads for two seconds, again and again.
            assert_eq!(automatic.judge(frame(2.0)), None);
            assert_eq!(play(&mut automatic, 1.0, frame(0.016)), []);
        }
        // The machine is what takes so long: less detail would not help.
        let busy = FrameTime {
            other: 0.05,
            ..frame(0.06)
        };
        assert_eq!(play(&mut automatic, 60.0, busy), []);
        // As fast as the screen allows.
        let film = FrameTime {
            refresh: 24.0,
            ..frame(1.0 / 24.0)
        };
        assert_eq!(play(&mut automatic, 60.0, film), []);
        assert_eq!(play(&mut automatic, 60.0, frame(1.0 / 30.0)), []);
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
