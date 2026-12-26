//! The window on a PC, its place on the monitors and the pace of the frames.

use crate::save::Placement;
use sdl3::VideoSubsystem;
use sdl3::keyboard::{Keycode, Mod};
use sdl3::rect::Rect as Area;
use sdl3::video::{FullscreenType, WindowPos};
use std::time::{Duration, Instant};

pub const ANDROID: bool = cfg!(target_os = "android");
/// Above the picture, for grabbing the window.
const TITLE_BAR: i32 = 32;
const SMALLEST: (u32, u32) = (640, 360);

/// Where a window can go: the saved place while its title bar can still be
/// reached on some monitor, or else the middle of the first one. `size` is
/// wanted instead of the saved one. `areas` are the parts of the monitors that
/// no task bar covers.
fn fit(saved: Option<Placement>, size: Option<(u32, u32)>, areas: &[Area]) -> Placement {
    let first = areas.first().copied().unwrap_or(Area::new(0, 0, 1280, 720));
    let reachable = |p: &Placement, a: &Area| {
        let left = p.x.max(a.left());
        let right = p.x.saturating_add(p.w as i32).min(a.right());
        right.saturating_sub(left) >= 160 && p.y >= a.top() && p.y < a.bottom() - TITLE_BAR
    };
    let mut p = saved.unwrap_or_default();
    let area = areas.iter().find(|a| saved.is_some() && reachable(&p, a));
    let room = area.unwrap_or(&first);
    let (most_w, most_h) = (room.width(), room.height().saturating_sub(TITLE_BAR as u32));
    let (w, h) = size.or(saved.map(|p| (p.w, p.h))).unwrap_or_else(|| {
        // 16:9, with enough of the desktop around it to tell that it is a window.
        let h = (most_h as f32 * 0.85).min(most_w as f32 * 0.85 * 9.0 / 16.0);
        ((h * 16.0 / 9.0) as u32, h as u32)
    });
    p.w = w.clamp(SMALLEST.0, most_w.max(SMALLEST.0));
    p.h = h.clamp(SMALLEST.1, most_h.max(SMALLEST.1));
    if size.is_some() {
        p.maximized = false;
    }
    if area.is_none() {
        let center = room.center();
        p.x = center.x - p.w as i32 / 2;
        p.y = (center.y + (TITLE_BAR - p.h as i32) / 2).max(room.top() + TITLE_BAR);
    }
    p
}

/// The window on a PC; a phone only has its screen.
pub struct Window {
    pub sdl: sdl3::video::Window,
    video: VideoSubsystem,
    /// What the player wants; the system may need a moment for it.
    fullscreen: bool,
    place: Placement,
    /// Place at the last `track`, and when that was.
    seen: (Option<Placement>, Instant),
    /// The monitors at that time.
    areas: Vec<Area>,
    /// When to look at the monitors again.
    check: Option<Instant>,
}

impl Window {
    pub fn open(
        video: &VideoSubsystem,
        title: &str,
        fullscreen: bool,
        saved: Option<Placement>,
        size: Option<(u32, u32)>,
    ) -> Result<Self, String> {
        let areas = usable_areas(video);
        let place = fit(saved, size, &areas);
        let mut builder = video.window(title, place.w, place.h);
        // Full screen opens on the monitor of that place and goes back to it later.
        builder
            .position(place.x, place.y)
            .resizable()
            .high_pixel_density();
        if fullscreen {
            builder.fullscreen();
        } else if place.maximized {
            builder.maximized();
        }
        let mut sdl = builder.build().map_err(|e| e.to_string())?;
        if !ANDROID {
            let _ = sdl.set_minimum_size(SMALLEST.0, SMALLEST.1);
        }
        Ok(Self {
            sdl,
            video: video.clone(),
            fullscreen,
            place,
            seen: (None, Instant::now()),
            areas,
            check: None,
        })
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        if self.fullscreen == on || ANDROID {
            return;
        }
        let place = self.placement();
        (self.fullscreen, self.place) = (on, place);
        if let Err(error) = self.sdl.set_fullscreen(on) {
            log::warn!("full screen {on}: {error}");
        }
        self.sdl.sync();
        self.check_soon();
        if on {
            return;
        }
        if place.maximized {
            self.sdl.maximize();
        } else {
            self.put(place);
        }
    }

    fn put(&mut self, p: Placement) {
        if self.sdl.size() != (p.w, p.h) {
            let _ = self.sdl.set_size(p.w, p.h);
        }
        if self.sdl.position() != (p.x, p.y) {
            self.sdl
                .set_position(WindowPos::Positioned(p.x), WindowPos::Positioned(p.y));
        }
    }

    /// Notices new monitors and where the player puts the window. A maximized
    /// one may show its size before it says so: only what stays counts.
    pub fn track(&mut self) {
        if self.seen.1.elapsed() < Duration::from_millis(200) {
            return;
        }
        // SDL has no event for a monitor that is only switched off.
        let areas = usable_areas(&self.video);
        if areas != self.areas {
            self.areas = areas;
            self.check_soon();
        }
        let now = self.normal();
        if let Some(place) = now.filter(|_| now == self.seen.0) {
            self.place = place;
        } else if !self.fullscreen && !self.sdl.is_minimized() {
            self.place.maximized = self.sdl.is_maximized();
        }
        self.seen = (now, Instant::now());
    }

    /// Where the window is, unless it is full screen, maximized or minimized.
    fn normal(&self) -> Option<Placement> {
        let ((x, y), (w, h)) = (self.sdl.position(), self.sdl.size());
        let normal = !self.fullscreen && !self.sdl.is_maximized() && !self.sdl.is_minimized();
        normal.then_some(Placement {
            x,
            y,
            w,
            h,
            maximized: false,
        })
    }

    /// The place as a window, on the monitor where the game is now.
    pub fn placement(&self) -> Placement {
        let p = self.normal().unwrap_or(self.place);
        let middle = (p.x + p.w as i32 / 2, p.y + p.h as i32 / 2);
        let here = self
            .sdl
            .get_display()
            .and_then(|d| Ok((d.get_bounds()?, d.get_usable_bounds()?)));
        match here {
            Ok((all, usable)) if self.fullscreen && !all.contains_point(middle) => {
                fit(Some(p), None, &[usable])
            }
            _ => p,
        }
    }

    /// The system needs a moment for its own answer to a change, and a slow
    /// one must not look like a refusal.
    pub fn check_soon(&mut self) {
        self.check = Some(Instant::now() + Duration::from_secs(1));
    }

    pub fn check_due(&mut self) -> bool {
        self.check.take_if(|at| Instant::now() >= *at).is_some()
    }

    /// After a change of the monitors or by the window manager. Returns whether
    /// the window is full screen if nobody here asked for it.
    pub fn settle(&mut self) -> Option<bool> {
        if self.sdl.is_minimized() {
            return None;
        }
        let on = self.sdl.fullscreen_state() != FullscreenType::Off;
        if on != self.fullscreen {
            self.fullscreen = on;
            return Some(on);
        }
        if on {
            let screen = self
                .sdl
                .get_display()
                .or_else(|_| self.video.get_primary_display())
                .and_then(|d| d.get_bounds());
            if let Ok(s) = screen
                && (self.sdl.position(), self.sdl.size())
                    != ((s.x(), s.y()), (s.width(), s.height()))
            {
                let _ = self.sdl.set_fullscreen(false);
                self.sdl
                    .set_position(WindowPos::Positioned(s.x()), WindowPos::Positioned(s.y()));
                let _ = self.sdl.set_fullscreen(true);
            }
        } else if let Some(place) = self.normal() {
            self.put(fit(Some(place), None, &usable_areas(&self.video)));
        }
        None
    }

    pub fn refresh_rate(&self) -> f32 {
        self.sdl
            .get_display()
            .and_then(|d| d.get_mode())
            .map_or(0.0, |mode| mode.refresh_rate)
    }
}

/// The usable parts of the monitors, the main one first.
fn usable_areas(video: &VideoSubsystem) -> Vec<Area> {
    let mut all = video.displays().unwrap_or_default();
    let main = video.get_primary_display().ok();
    all.sort_by_key(|d| Some(*d) != main);
    all.iter()
        .filter_map(|d| d.get_usable_bounds().ok())
        .collect()
}

/// Keeps a frame limit without occupying a core.
pub struct Pace {
    next: Instant,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            next: Instant::now(),
        }
    }
}

impl Pace {
    pub fn wait(&mut self, fps: f32) {
        let now = Instant::now();
        if fps <= 0.0 {
            self.next = now;
            return;
        }
        let step = Duration::from_secs_f32(1.0 / fps);
        self.next += step;
        // A late frame may catch up, but after a long one the beat starts again.
        if self.next + step < now {
            self.next = now;
        }
        let rest = self.next.saturating_duration_since(now);
        // SAFETY: only sleeps.
        unsafe { sdl3::sys::timer::SDL_DelayPrecise(rest.as_nanos() as u64) };
    }
}

/// Frames per second to wait for; 0 leaves the pace to the monitor.
pub fn frame_limit(vsync: bool, refresh: f32, focused: bool) -> f32 {
    if !focused {
        // Behind another window nobody sees more.
        return 30.0;
    }
    if vsync {
        // Only a safeguard for drivers that ignore vsync.
        return if refresh > 0.0 { refresh * 1.05 } else { 0.0 };
    }
    // Without vsync more frames mean less delay, but not without bounds.
    (refresh * 2.0).clamp(120.0, 300.0)
}

/// Alt+Enter or F11.
pub fn wants_fullscreen(key: Option<Keycode>, keymod: Mod) -> bool {
    match key {
        Some(Keycode::Return | Keycode::KpEnter) => keymod.intersects(Mod::LALTMOD | Mod::RALTMOD),
        key => key == Some(Keycode::F11),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32, w: u32, h: u32) -> Placement {
        Placement {
            x,
            y,
            w,
            h,
            maximized: false,
        }
    }

    #[test]
    fn a_reachable_window_stays_where_it_was() {
        let areas = [Area::new(0, 0, 1920, 1040), Area::new(1920, 0, 1280, 1000)];
        let place = at(2000, 100, 1000, 600);
        assert_eq!(fit(Some(place), None, &areas), place);
        // Its monitor is gone.
        let moved = fit(Some(place), None, &areas[..1]);
        assert!(moved.x >= 0 && moved.x + moved.w as i32 <= 1920);
        // Placed by hand somewhere absurd.
        let absurd = at(i32::MAX - 5, i32::MIN, 5, 90_000);
        let p = fit(Some(absurd), None, &areas);
        assert!(p.w >= SMALLEST.0 && p.h <= 1040);
    }

    #[test]
    fn the_first_window_is_wide_and_centred() {
        let p = fit(None, None, &[Area::new(0, 0, 1920, 1040)]);
        assert!((p.w as f32 / p.h as f32 - 16.0 / 9.0).abs() < 0.01);
        assert!((p.x + p.w as i32 / 2 - 960).abs() <= 1);
        let p = fit(Some(at(0, 40, 700, 400)), Some((1280, 720)), &[]);
        assert_eq!((p.w, p.h), (1280, 688));
    }

    #[test]
    fn the_pace_follows_the_monitor() {
        assert_eq!(frame_limit(true, 60.0, false), 30.0);
        assert!(frame_limit(true, 60.0, true) > 60.0);
        assert_eq!(frame_limit(true, 0.0, true), 0.0);
        assert_eq!(frame_limit(false, 60.0, true), 120.0);
    }
}
