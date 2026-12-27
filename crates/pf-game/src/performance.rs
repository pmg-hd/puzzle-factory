//! Measures how well the game runs: for a small display that the player can turn
//! on, and for the log.

use crate::i18n::{number, t, tf};
use glam::vec2;
use pf_ui::{Anchor, Rect, TextStyle, Ui};
use std::fmt;

/// Seconds between two updates of the display.
const REFRESH: f32 = 0.5;
/// Seconds between two lines in the log.
const REPORT: f32 = 60.0;
/// A report about less says nothing.
const TOO_SHORT: f32 = 5.0;
/// Frames above this length, in milliseconds, are counted together.
const BUCKETS: usize = 250;

/// How one frame went, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// From one frame to the next.
    pub whole: f32,
    /// The processor time of the main thread in it.
    pub busy: f32,
    /// The pace was reduced because little happened.
    pub is_easy: bool,
}

/// What the picture is drawn with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graphics {
    pub device: String,
    pub driver: String,
    /// Key of the name of the quality.
    pub quality: &'static str,
    /// Size of the 3D view.
    pub size: (u32, u32),
    /// Share of the wanted resolution that is drawn at the moment.
    pub scale: f32,
    pub refresh: f32,
    /// Android's thermal status, from 0 to 6.
    pub heat: u32,
}

/// Where a machine is built or runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Of the campaign, counted from 1.
    Level(usize),
    /// A level made with the editor.
    OwnLevel,
    Editor,
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Level(number) => write!(f, "level {number}"),
            Self::OwnLevel => f.write_str("a level of the player"),
            Self::Editor => f.write_str("the editor"),
        }
    }
}

/// Sums up frames without keeping them.
#[derive(Clone, Debug)]
struct Tally {
    /// Seconds at full pace, and frames in them.
    time: f32,
    frames: u32,
    busy: f32,
    longest: f32,
    /// Frames by their length in milliseconds.
    lengths: [u32; BUCKETS],
    /// Seconds at a reduced pace.
    easy: f32,
}

impl Default for Tally {
    fn default() -> Self {
        Self {
            time: 0.0,
            frames: 0,
            busy: 0.0,
            longest: 0.0,
            lengths: [0; BUCKETS],
            easy: 0.0,
        }
    }
}

impl Tally {
    fn add(&mut self, sample: Sample) {
        if sample.is_easy {
            self.easy += sample.whole;
            return;
        }
        self.time += sample.whole;
        self.frames += 1;
        self.busy += sample.busy;
        self.longest = self.longest.max(sample.whole);
        self.lengths[((sample.whole * 1000.0).round() as usize).min(BUCKETS - 1)] += 1;
    }

    fn fps(&self) -> f32 {
        self.frames as f32 / self.time.max(1e-3)
    }

    /// Mean processor time of a frame in milliseconds.
    fn busy(&self) -> f32 {
        1000.0 * self.busy / self.frames.max(1) as f32
    }

    /// Milliseconds that `part` of the frames stay below.
    fn quantile(&self, part: f32) -> usize {
        let mut left = (self.frames as f32 * part).ceil() as u32;
        let within = |count: &u32| {
            left = left.saturating_sub(*count);
            left == 0
        };
        self.lengths.iter().position(within).unwrap_or(BUCKETS - 1)
    }
}

/// What the log says about a while of play.
#[derive(Debug)]
pub struct Report {
    place: Place,
    tally: Tally,
    graphics: Graphics,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (tally, graphics) = (&self.tally, &self.graphics);
        write!(f, "performance in {}: ", self.place)?;
        if tally.frames > 0 {
            write!(
                f,
                "{:.1} fps in {:.0} s, 1 % of the frames above {} ms, longest {:.0} ms, CPU {:.1} ms; ",
                tally.fps(),
                tally.time,
                tally.quantile(0.99),
                1000.0 * tally.longest,
                tally.busy()
            )?;
        }
        let (width, height) = graphics.size;
        let quality = graphics.quality.rsplit('_').next().unwrap_or_default();
        write!(
            f,
            "{:.0} s at rest; {} on {}, {quality} quality, 3D {width} x {height} at {:.0} %, {:.0} Hz, heat {}",
            tally.easy,
            graphics.driver,
            graphics.device,
            100.0 * graphics.scale,
            graphics.refresh,
            graphics.heat
        )
    }
}

/// Collects the frames.
#[derive(Default)]
pub struct Meter {
    recent: Tally,
    lines: Vec<String>,
    /// Frames since the last report, and where they were.
    since: Tally,
    place: Option<Place>,
}

impl Meter {
    /// Adds a frame. `place` is the name of the level or editor that is open,
    /// if there is one. Returns what should be logged.
    pub fn frame(
        &mut self,
        sample: Sample,
        place: Option<Place>,
        is_shown: bool,
        graphics: impl FnOnce() -> Graphics,
    ) -> Option<Report> {
        let left = place != self.place;
        let time = self.since.time + self.since.easy;
        let report = if self.place.is_some() && (left && time > TOO_SHORT || time > REPORT) {
            self.place
        } else {
            None
        };
        self.recent.add(sample);
        // While the pace is reduced the display would only show that, and would
        // be the only thing that moves.
        let is_due = is_shown && !sample.is_easy && self.recent.time >= REFRESH;
        let graphics = (is_due || report.is_some()).then(graphics);
        if is_due && let Some(graphics) = &graphics {
            self.lines = lines(&std::mem::take(&mut self.recent), graphics);
        } else if self.recent.time >= REFRESH {
            self.recent = Tally::default();
        }
        if !is_shown {
            self.lines.clear();
        }
        let report = report.zip(graphics).map(|(place, graphics)| Report {
            place,
            tally: std::mem::take(&mut self.since),
            graphics,
        });
        if left {
            self.since = Tally::default();
            self.place = place;
        }
        self.since.add(sample);
        report
    }

    /// The display, or nothing if it is turned off.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}

fn lines(tally: &Tally, graphics: &Graphics) -> Vec<String> {
    let whole = |value: f32| number(value, 0);
    let (width, height) = graphics.size;
    vec![
        tf(
            "performance.speed",
            &[
                ("fps", &whole(tally.fps())),
                ("cpu", &number(tally.busy(), 1)),
                ("longest", &whole(1000.0 * tally.longest)),
            ],
        ),
        format!("{} · {}", graphics.device, graphics.driver),
        tf(
            "performance.picture",
            &[
                ("quality", t(graphics.quality)),
                ("size", &format!("{width} x {height}")),
                ("scale", &whole(100.0 * graphics.scale)),
            ],
        ),
    ]
}

/// Shows `lines` in the lower left corner. They are in nobody's way: taps go
/// through them.
pub fn show(ui: &mut Ui, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let style = TextStyle::new(11.5).tabular();
    let size = lines.iter().map(|line| ui.measure(line, &style, f32::MAX));
    let width = size.map(|s| s.x).fold(0.0, f32::max);
    let line = 15.0;
    let size = vec2(width + 16.0, line * lines.len() as f32 + 8.0);
    let area = ui.safe().inset(4.0).place(Anchor::BottomLeft, size);
    ui.popup(|ui| {
        let (ink, text) = (ui.theme.panel_bottom, ui.theme.text);
        ui.paint.rect(area, 5.0, ink.alpha(0.72));
        let mut rows = area.inset_xy(8.0, 4.0);
        for content in lines {
            let row: Rect = rows.cut_top(line);
            ui.label(row, content, style.color(text));
        }
    });
}

/// Processor time that this thread has used so far, in seconds. Waiting for
/// the display does not count, which no other clock can tell apart.
pub fn thread_time() -> Option<f64> {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        use std::ffi::{c_int, c_long};
        #[repr(C)]
        struct Time {
            seconds: c_long,
            nanos: c_long,
        }
        const THREAD: c_int = 3;
        unsafe extern "C" {
            fn clock_gettime(clock: c_int, time: *mut Time) -> c_int;
        }
        let mut time = Time {
            seconds: 0,
            nanos: 0,
        };
        // SAFETY: the C library of every Linux has this function, and `time` is
        // laid out like its `timespec`.
        if unsafe { clock_gettime(THREAD, &mut time) } == 0 {
            return Some(time.seconds as f64 + time.nanos as f64 * 1e-9);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(whole: f32) -> Sample {
        Sample {
            whole,
            busy: 0.002,
            is_easy: false,
        }
    }

    fn graphics() -> Graphics {
        Graphics {
            device: "Adreno".into(),
            driver: "vulkan".into(),
            quality: "settings.quality_medium",
            size: (1968, 886),
            scale: 0.9,
            refresh: 60.0,
            heat: 0,
        }
    }

    #[test]
    fn reports_come_every_minute_and_on_leaving() {
        let mut meter = Meter::default();
        let level = || Some(Place::Level(3));
        let mut play = |place: Option<Place>, frames: usize| {
            let frame = |_| meter.frame(sample(0.02), place, false, graphics);
            (0..frames).filter_map(frame).collect::<Vec<_>>()
        };
        // Menus are not interesting.
        assert!(play(None, 9000).is_empty());
        assert_eq!(play(level(), 6010).len(), 2);
        assert!(play(level(), 500).is_empty());
        let reports = play(None, 100);
        assert_eq!(reports.len(), 1);
        let text = reports[0].to_string();
        assert!(text.contains("level 3: 50.0 fps in 10 s"), "{text}");
        assert!(
            text.contains("medium quality, 3D 1968 x 886 at 90 %"),
            "{text}"
        );
        // Just looked in.
        assert!(play(level(), 100).is_empty() && play(None, 10).is_empty());
    }

    #[test]
    fn rare_long_frames_show() {
        let mut tally = Tally::default();
        for i in 0..1000 {
            tally.add(sample(if i % 50 == 0 { 0.08 } else { 0.016 }));
        }
        assert_eq!((tally.quantile(0.5), tally.quantile(0.99)), (16, 80));
        tally.add(Sample {
            is_easy: true,
            ..sample(5.0)
        });
        assert_eq!((tally.frames, tally.easy), (1000, 5.0));
        assert_eq!(Tally::default().quantile(0.99), 0);
    }

    #[test]
    fn the_display_only_changes_now_and_then() {
        let mut meter = Meter::default();
        let mut changes = 0;
        let mut last = Vec::new();
        for _ in 0..500 {
            meter.frame(sample(0.01), None, true, graphics);
            changes += usize::from(meter.lines() != last);
            last = meter.lines().to_vec();
        }
        assert_eq!((changes, last.len()), (1, 3));
        meter.frame(sample(0.01), None, false, graphics);
        assert!(meter.lines().is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn waiting_takes_no_processor_time() {
        let start = thread_time().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(thread_time().unwrap() - start < 0.05);
    }
}
