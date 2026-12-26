//! View of the machine: zoom, pan and the mapping between screen and world.

use glam::{Vec2, vec2};
use pf_core::level::Room;
use pf_scene::Camera;
use pf_ui::Rect;

pub const FOV_Y: f32 = 0.5;
/// Scenery shown around the room when it is completely visible, in metres.
const MARGIN: f32 = 0.45;
/// Width of the smallest area that can be zoomed to, in metres.
const CLOSEST: f32 = 4.5;
/// How quickly the view glides to its target, per second.
const GLIDE: f32 = 14.0;

/// Looks straight at the machine plane, so that screen and world only differ
/// in scale and position. Screen coordinates are logical pixels.
#[derive(Clone, Copy, Debug)]
pub struct BoardCamera {
    room: Vec2,
    screen: Rect,
    /// Part of the screen that no panel covers.
    view: Rect,
    /// World position in the middle of `view`, and metres per pixel.
    focus: Vec2,
    scale: f32,
    target_focus: Vec2,
    target_scale: f32,
    /// Shows the whole room whatever the size of the window.
    fitted: bool,
}

impl BoardCamera {
    pub fn new(room: &Room) -> Self {
        let room = vec2(room.width, room.height);
        let mut camera = Self {
            room,
            screen: Rect::new(0.0, 0.0, 1280.0, 720.0),
            view: Rect::new(0.0, 0.0, 1280.0, 720.0),
            focus: room * 0.5,
            scale: 0.02,
            target_focus: room * 0.5,
            target_scale: 0.02,
            fitted: true,
        };
        camera.fit();
        camera.jump();
        camera
    }

    /// Adapts to another room size, for the level editor.
    pub fn set_room(&mut self, room: &Room) {
        let size = vec2(room.width, room.height);
        if size != self.room {
            self.room = size;
            self.clamp();
        }
    }

    /// Tells the size of the screen and which part of it is free.
    pub fn layout(&mut self, screen: Rect, view: Rect) {
        if (self.screen, self.view) == (screen, view) || view.is_empty() || screen.is_empty() {
            return;
        }
        (self.screen, self.view) = (screen, view);
        self.clamp();
        // Only a change of the window leads here, which is no time to glide.
        self.jump();
    }

    pub fn view(&self) -> Rect {
        self.view
    }

    /// Metres per logical pixel.
    pub fn metres_per_pixel(&self) -> f32 {
        self.scale
    }

    fn fit_scale(&self) -> f32 {
        let size = self.room + 2.0 * MARGIN;
        (size.x / self.view.w).max(size.y / self.view.h)
    }

    /// Shows the whole room.
    pub fn fit(&mut self) {
        self.fitted = true;
        self.clamp();
    }

    pub fn is_fitted(&self) -> bool {
        self.fitted
    }

    fn jump(&mut self) {
        (self.focus, self.scale) = (self.target_focus, self.target_scale);
    }

    fn clamp(&mut self) {
        let widest = self.fit_scale();
        if self.fitted {
            self.target_scale = widest;
        }
        let closest = (CLOSEST / self.view.w).min(widest);
        self.target_scale = self.target_scale.clamp(closest, widest);
        let half = self.view.size() * self.target_scale * 0.5;
        let (lo, hi) = (Vec2::splat(-MARGIN) + half, self.room + MARGIN - half);
        let axis = |value: f32, lo: f32, hi: f32| {
            if lo >= hi {
                (lo + hi) * 0.5
            } else {
                value.clamp(lo, hi)
            }
        };
        self.target_focus = vec2(
            axis(self.target_focus.x, lo.x, hi.x),
            axis(self.target_focus.y, lo.y, hi.y),
        );
    }

    /// Moves the view with the pointer by `delta` pixels, without delay.
    pub fn pan(&mut self, delta: Vec2) {
        if delta == Vec2::ZERO {
            return;
        }
        self.target_focus += vec2(-delta.x, delta.y) * self.scale;
        self.clamp();
        self.focus = self.target_focus;
    }

    /// Glides by a distance in metres.
    pub fn drift(&mut self, delta: Vec2) {
        self.target_focus += delta;
        self.clamp();
    }

    /// Zooms by `factor` (above 1 is closer), keeping the world still at the
    /// screen position `at`.
    pub fn zoom(&mut self, factor: f32, at: Vec2) {
        if !(factor.is_finite() && factor > 0.0) || (factor - 1.0).abs() < 1e-4 {
            return;
        }
        let from_middle = (at - self.view.center()) * vec2(1.0, -1.0);
        let fixed = self.target_focus + from_middle * self.target_scale;
        self.fitted = false;
        self.target_scale /= factor;
        self.clamp();
        self.target_focus = fixed - from_middle * self.target_scale;
        self.clamp();
        if self.target_scale >= self.fit_scale() * 0.999 {
            self.fitted = true;
        }
    }

    /// Zooms around the middle, for buttons and keys.
    pub fn zoom_middle(&mut self, factor: f32) {
        self.zoom(factor, self.view.center());
    }

    pub fn update(&mut self, dt: f32) {
        let t = 1.0 - (-GLIDE * dt).exp();
        self.focus = self.focus.lerp(self.target_focus, t);
        self.scale += (self.target_scale - self.scale) * t;
    }

    /// World position in the middle of the whole screen.
    fn middle(&self) -> Vec2 {
        self.focus + (self.screen.center() - self.view.center()) * vec2(1.0, -1.0) * self.scale
    }

    pub fn to_world(&self, screen: Vec2) -> Vec2 {
        self.focus + (screen - self.view.center()) * vec2(1.0, -1.0) * self.scale
    }

    pub fn to_screen(&self, world: Vec2) -> Vec2 {
        self.view.center() + (world - self.focus) * vec2(1.0, -1.0) / self.scale
    }

    /// Screen rectangle around a world box given by opposite corners.
    pub fn rect(&self, lo: Vec2, hi: Vec2) -> Rect {
        let (a, b) = (self.to_screen(lo), self.to_screen(hi));
        Rect::from_min_max(a.min(b), a.max(b))
    }

    /// The camera for the renderer. `shake` moves it sideways, in metres.
    pub fn scene_camera(&self, shake: Vec2) -> Camera {
        Camera::facing(self.middle() + shake, self.screen.h * self.scale, FOV_Y)
    }

    /// Middle and size of the area that needs shadows.
    pub fn shadow_area(&self) -> (Vec2, Vec2) {
        let size = self.screen.size() * self.scale + 2.0;
        (self.middle(), size.min(self.room + 6.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> BoardCamera {
        let mut camera = BoardCamera::new(&Room::default());
        camera.layout(
            Rect::new(0.0, 0.0, 1280.0, 720.0),
            Rect::new(0.0, 60.0, 1040.0, 660.0),
        );
        camera
    }

    #[test]
    fn the_whole_room_is_visible_at_first() {
        let camera = camera();
        let area = camera.rect(Vec2::ZERO, vec2(20.0, 11.25));
        let view = camera.view();
        assert!(area.x >= view.x && area.right() <= view.right());
        assert!(area.y >= view.y && area.bottom() <= view.bottom());
        assert!(area.w > 0.9 * view.w || area.h > 0.9 * view.h);
    }

    #[test]
    fn screen_and_world_agree_with_the_scene_camera() {
        let mut camera = camera();
        camera.zoom(1.7, vec2(300.0, 200.0));
        camera.update(10.0);
        let world = vec2(7.0, 6.5);
        let screen = camera.to_screen(world);
        assert!(camera.to_world(screen).distance(world) < 1e-3);
        let ndc = camera
            .scene_camera(Vec2::ZERO)
            .project(world.extend(0.0), 1280.0 / 720.0);
        let drawn = vec2((ndc.x + 1.0) * 640.0, (1.0 - ndc.y) * 360.0);
        assert!(drawn.distance(screen) < 0.1, "{drawn} {screen}");
    }

    #[test]
    fn zooming_keeps_the_pointer_in_place() {
        let mut camera = camera();
        let at = vec2(600.0, 400.0);
        camera.zoom(1.5, at);
        camera.update(10.0);
        let before = camera.to_world(at);
        camera.zoom(1.5, at);
        camera.update(10.0);
        assert!(camera.to_world(at).distance(before) < 1e-3);
        assert!(!camera.is_fitted());
    }

    #[test]
    fn the_view_stays_in_the_room() {
        let mut camera = camera();
        for _ in 0..50 {
            camera.zoom(1.4, vec2(10.0, 100.0));
        }
        camera.update(10.0);
        assert!(camera.metres_per_pixel() * camera.view().w >= CLOSEST - 0.01);
        camera.pan(vec2(1e6, -1e6));
        let corner = camera.to_world(camera.view().min());
        assert!((corner.x + MARGIN).abs() < 1e-3);
        for _ in 0..50 {
            camera.zoom(0.5, vec2(500.0, 300.0));
        }
        assert!(camera.is_fitted());
        camera.zoom(f32::NAN, Vec2::ZERO);
        camera.update(10.0);
        assert!(camera.to_screen(Vec2::ZERO).is_finite());
    }
}
