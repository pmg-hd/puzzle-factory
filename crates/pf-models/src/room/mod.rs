//! Background: the back wall with a few props and the frame of floor, side
//! posts and ceiling beam around the play area.
//!
//! Everything is tiled, so rooms may have any size. Colours are kept darker
//! and less saturated than those of the parts, which must stand out.

mod props;
mod structure;

use crate::kit::{at, rot_z};
use crate::model::{Emit, Library, Mesh};
use glam::{Mat4, Vec2, Vec3};
use pf_core::level::{Room, Theme};
use pf_scene::{Environment, Scene, WALL_Z};
use std::f32::consts::{FRAC_PI_2, PI};

/// Side of the square wall tiles and length of the floor tiles, in metres. A
/// whole number of texture repeats fits into both.
pub(crate) const TILE: f32 = 4.0;
/// Length of the tiles that posts and the ceiling beam are made of.
pub(crate) const BEAM_TILE: f32 = 1.0;
/// Thickness of posts and ceiling beam.
pub(crate) const BEAM: f32 = 0.36;
/// How far the scenery continues beyond the play area, for wide screens.
const MARGIN: Vec2 = Vec2::new(8.0, 3.0);

/// Something hanging on the wall.
struct Prop {
    mesh: Mesh,
    size: Vec2,
}

struct ThemeModel {
    wall: Mesh,
    floor: Mesh,
    beam: Mesh,
    /// Pipe or trunking below the ceiling, one wall tile long.
    run: Mesh,
    props: Vec<Prop>,
    /// Glow of lit props, such as windows.
    glow: f32,
}

/// The meshes of all themes.
pub struct RoomModels {
    themes: [ThemeModel; 4],
}

impl RoomModels {
    pub fn build(library: &mut Library) -> Self {
        Self {
            themes: Theme::ALL.map(|theme| ThemeModel {
                wall: library.mesh(|b| structure::wall(b, theme)),
                floor: library.mesh(|b| structure::floor(b, theme)),
                beam: library.mesh(|b| structure::beam(b, theme)),
                run: library.mesh(|b| structure::run(b, theme)),
                props: props::build(library, theme),
                glow: if theme == Theme::Night { 1.0 } else { 0.0 },
            }),
        }
    }

    pub fn emit(&self, room: &Room, out: &mut Emit) {
        let size = Vec2::new(room.width, room.height);
        if !size.is_finite() || size.min_element() <= 0.0 {
            return;
        }
        // No valid room is that large; this only bounds the tile counts.
        let size = size.min(Vec2::splat(200.0));
        let model = &self.themes[room.theme as usize];

        // Wall tiles start in the lower left corner of the play area.
        let first = (-MARGIN / TILE).floor().as_ivec2();
        let last = ((size + MARGIN) / TILE).ceil().as_ivec2();
        for column in first.x..last.x {
            let x = column as f32 * TILE;
            for row in first.y..last.y {
                out.push(model.wall.id, at(x, row as f32 * TILE, WALL_Z));
            }
            out.push(model.floor.id, at(x, 0.0, 0.0));
            out.push(model.run.id, at(x, size.y - 0.42, WALL_Z));
        }

        // Beam tiles have their inner face on `y = 0`, the body below it.
        let beams = (MARGIN.x / BEAM_TILE).ceil() as i32;
        for i in -beams..(size.x / BEAM_TILE).ceil() as i32 + beams {
            let x = (i as f32 + 0.5) * BEAM_TILE;
            out.push(model.beam.id, at(x, size.y, 0.0) * rot_z(PI));
        }
        // Posts must end at the ceiling, so their tiles are stretched to fit.
        let count = (size.y / BEAM_TILE).round().max(1.0);
        let step = size.y / count;
        let stretch = Mat4::from_scale(Vec3::new(step / BEAM_TILE, 1.0, 1.0));
        for i in 0..count as usize {
            let y = (i as f32 + 0.5) * step;
            for (x, turn) in [(0.0, -FRAC_PI_2), (size.x, FRAC_PI_2)] {
                out.push(model.beam.id, at(x, y, 0.0) * rot_z(turn) * stretch);
            }
        }

        // One prop in the middle of every second bay, at varying heights.
        let bays = (size.x / TILE).floor() as usize;
        for bay in
            (0..bays).filter(|bay| bay % 2 == usize::from(bays.is_multiple_of(2) && bays > 2))
        {
            let prop = &model.props[(bay / 2) % model.props.len()];
            let level = if bay / 2 % 2 == 0 { 0.60 } else { 0.68 };
            let y = size.y * level;
            let top = size.y - 0.7 - prop.size.y * 0.5;
            if y - prop.size.y * 0.5 < 0.5 || y > top || prop.size.x > size.x - 0.4 {
                continue;
            }
            let x = (bay as f32 + 0.5) * TILE;
            out.push(prop.mesh.id, at(x, y, WALL_Z)).glow = model.glow;
        }
    }
}

/// Sets sun, ambient light and grading to suit a theme.
pub fn apply_theme_lighting(theme: Theme, scene: &mut Scene) {
    let sun = |x: f32, y: f32, z: f32| Vec3::new(x, y, z).normalize();
    let base = Environment::default();
    let (direction, color, environment) = match theme {
        Theme::Workshop => (
            sun(0.45, -0.75, -0.6),
            Vec3::new(3.2, 2.8, 2.3),
            Environment {
                ambient: 0.9,
                background: Vec3::new(0.020, 0.014, 0.010),
                ..base
            },
        ),
        Theme::Loft => (
            sun(0.5, -0.7, -0.65),
            Vec3::new(3.1, 3.0, 2.8),
            Environment {
                ambient: 0.95,
                background: Vec3::new(0.03, 0.03, 0.032),
                ..base
            },
        ),
        Theme::Factory => (
            sun(0.3, -0.85, -0.6),
            Vec3::new(2.7, 2.9, 3.1),
            Environment {
                ambient: 0.85,
                background: Vec3::new(0.014, 0.016, 0.018),
                ..base
            },
        ),
        Theme::Night => (
            sun(-0.4, -0.7, -0.7),
            Vec3::new(0.75, 0.98, 1.55),
            Environment {
                ambient: 0.42,
                background: Vec3::new(0.004, 0.005, 0.009),
                vignette: 0.45,
                exposure: 1.15,
                ..base
            },
        ),
    };
    scene.sun.direction = direction;
    scene.sun.color = color;
    scene.environment = environment;
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_scene::Camera;

    #[test]
    fn frame_surrounds_the_play_area() {
        let mut library = Library::default();
        let models = RoomModels::build(&mut library);
        for theme in Theme::ALL {
            for (width, height) in [(20.0, 11.25), (6.3, 4.4), (30.0, 9.0)] {
                let room = Room {
                    width,
                    height,
                    theme,
                    ..Room::default()
                };
                let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 10.0, 0.5));
                models.emit(&room, &mut Emit::new(&mut scene, 0.0));
                assert!(scene.instances.len() < 260, "{}", scene.instances.len());
                // Nothing in front of the wall's own decoration may reach into
                // the play area.
                for i in &scene.instances {
                    for v in &library.meshes()[i.mesh.0 as usize].vertices {
                        let p = i.transform.transform_point3(v.position.into());
                        let inside = p.x > 0.002
                            && p.x < width - 0.002
                            && p.y > 0.002
                            && p.y < height - 0.002;
                        assert!(!inside || p.z < -0.45, "{theme:?}: {p} is in the way");
                    }
                }
            }
        }
    }

    #[test]
    fn absurd_rooms_are_harmless() {
        let models = RoomModels::build(&mut Library::default());
        for size in [f32::NAN, f32::INFINITY, -3.0, 0.0] {
            let room = Room {
                width: size,
                ..Room::default()
            };
            let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 10.0, 0.5));
            models.emit(&room, &mut Emit::new(&mut scene, 0.0));
            assert!(scene.instances.is_empty());
        }
    }
}
