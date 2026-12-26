//! Background: the back wall with a few props and the frame of floor, side
//! posts and ceiling beam around the play area.
//!
//! Everything is tiled, so rooms may have any size. Several variants of each
//! tile keep the walls from repeating visibly. Colours are kept darker and less
//! saturated than those of the parts, which must stand out. Decoration hangs
//! high, where hardly any machine is built, or stands in a corner, and it goes
//! where the parts of a level leave room for it.

mod decor;
mod layout;
mod props;
mod structure;

use crate::kit::{at, rot_z};
use crate::model::{Emit, Library, Mesh};
use decor::{Decor, Item, Placed};
use glam::{Mat4, Vec2, Vec3};
use layout::{Hung, Space};
use pf_core::level::{Room, Theme};
use pf_scene::{AssetSource, Environment, Scene, WALL_Z};
use std::array::from_fn;
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Mutex;

/// Side of the square wall tiles and length of the floor tiles, in metres. A
/// whole number of texture repeats fits into both.
pub(crate) const TILE: f32 = 4.0;
/// Length of the tiles that posts and the ceiling beam are made of.
pub(crate) const BEAM_TILE: f32 = 1.0;
/// Thickness of posts and ceiling beam.
pub(crate) const BEAM: f32 = 0.36;
/// How far the scenery continues beyond the play area, for wide screens.
const MARGIN: Vec2 = Vec2::new(8.0, 3.0);
/// Height that the pipes below the ceiling take.
const PIPES: f32 = 0.78;

/// Something hanging on the wall.
struct Prop {
    mesh: Mesh,
    size: Vec2,
    /// Keeps it in the background: objects are toned down, windows are not.
    tone: f32,
    /// What stands on it or hangs beside it.
    items: &'static [Placed],
}

/// Different looking versions of each wall tile.
const WALLS: usize = 4;
const DADOS: usize = 2;
const CROWNS: usize = 2;
/// Rooms lower than this have no crown with lamps and decoration.
const CROWN_ROOM: f32 = structure::DADO + structure::CROWN + 0.6;

/// What stands behind the posts at the left or right end of the room, with
/// `x` counted from there outwards and turned towards the middle. `inside`
/// stand within the play area.
fn beyond(theme: Theme, right: bool, inside: &[Placed]) -> Vec<Placed> {
    let on_floor = |item: Item, x: f32, turn: f32| Placed {
        item,
        at: Vec3::new(x, 0.0, 0.05 + item.size().z * 0.5),
        turn,
        lit: false,
    };
    let bench = |x: f32, things: &[(Item, f32, bool)]| {
        let mut placed = vec![on_floor(Item::Bench, x, 0.0)];
        placed.extend(things.iter().map(|&(item, dx, lit)| Placed {
            item,
            at: Vec3::new(x + dx, decor::BENCH_TOP, 0.26),
            turn: 0.12,
            lit,
        }));
        placed
    };
    // One of a kind is enough.
    let free = |item: Item| !inside.iter().any(|p| p.item == item);
    let mut placed = Vec::new();
    match (theme, right) {
        (Theme::Workshop, false) => placed = bench(1.85, &[(Item::Radio, -0.3, false)]),
        (Theme::Workshop, true) if free(Item::Anvil) => {
            placed.push(on_floor(Item::Anvil, 1.05, 0.2));
            placed.extend(bench(3.1, &[(Item::Toolbox, 0.2, false)]));
        }
        (Theme::Workshop, true) => placed = bench(1.85, &[(Item::Toolbox, -0.2, false)]),
        (Theme::Loft, false) if free(Item::Plant) => {
            placed.push(on_floor(Item::Plant, 1.05, 0.0));
            placed.extend(bench(3.1, &[(Item::Globe, 0.3, false)]));
        }
        (Theme::Loft, false) => placed = bench(1.85, &[(Item::Globe, -0.1, false)]),
        (Theme::Loft, true) => placed = bench(1.85, &[(Item::Lantern, -0.4, false)]),
        (Theme::Factory, false) => {
            if free(Item::Handtruck) {
                placed.push(on_floor(Item::Handtruck, 0.85, 0.3));
            }
            placed.push(on_floor(Item::Drum, 1.75, 0.0));
            placed.push(on_floor(Item::Drum, 2.50, 0.3));
        }
        (Theme::Factory, true) => {
            placed = bench(1.85, &[(Item::Radio, 0.1, false)]);
        }
        (Theme::Night, false) => {
            placed = bench(
                1.85,
                &[(Item::Lantern, 0.35, true), (Item::Globe, -0.1, false)],
            );
        }
        (Theme::Night, true) if free(Item::Telescope) => {
            placed.push(on_floor(Item::Telescope, 1.25, 0.2));
            placed.extend(bench(3.3, &[(Item::Radio, -0.3, false)]));
        }
        (Theme::Night, true) => placed = bench(1.85, &[(Item::Radio, -0.3, false)]),
    }
    placed
}

struct ThemeModel {
    walls: [Mesh; WALLS],
    dados: [Mesh; DADOS],
    crowns: [Mesh; CROWNS],
    /// The night has a string of lights instead.
    sconce: Option<Mesh>,
    floor: Mesh,
    beam: Mesh,
    /// Pipe or trunking below the ceiling, one wall tile long.
    run: Mesh,
    /// Windows and other things.
    props: [Vec<Prop>; 2],
}

/// The meshes of all themes.
pub struct RoomModels {
    themes: [ThemeModel; 4],
    decor: Decor,
    /// The last arrangement: finding one takes too long for every frame.
    arranged: Mutex<Option<Arrangement>>,
}

#[derive(Clone)]
struct Arrangement {
    size: Vec2,
    theme: Theme,
    occupied: Vec<(Vec2, Vec2)>,
    hanging: Vec<Hung>,
    standing: Vec<Placed>,
}

/// First and one after the last column of wall tiles.
fn columns(size: Vec2) -> [i32; 2] {
    [
        (-MARGIN.x / TILE).floor() as i32,
        ((size.x + MARGIN.x) / TILE).ceil() as i32,
    ]
}

impl RoomModels {
    pub fn build(library: &mut Library, assets: Option<&dyn AssetSource>) -> Self {
        Self {
            decor: Decor::load(library, assets),
            arranged: Mutex::new(None),
            themes: Theme::ALL.map(|theme| ThemeModel {
                walls: from_fn(|i| library.mesh(|b| structure::wall(b, theme, i))),
                dados: from_fn(|i| library.mesh(|b| structure::dado(b, theme, i))),
                crowns: from_fn(|i| library.mesh(|b| structure::crown(b, theme, i))),
                sconce: (theme != Theme::Night)
                    .then(|| library.mesh(|b| structure::sconce(b, theme))),
                floor: library.mesh(|b| structure::floor(b, theme)),
                beam: library.mesh(|b| structure::beam(b, theme)),
                run: library.mesh(|b| structure::run(b, theme)),
                props: props::build(library, theme),
            }),
        }
    }

    fn arrange(&self, size: Vec2, theme: Theme, occupied: &[(Vec2, Vec2)]) -> Arrangement {
        let mut arranged = self.arranged.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = arranged.as_ref()
            && (last.size, last.theme) == (size, theme)
            && last.occupied == occupied
        {
            return last.clone();
        }
        let space = Space::new(size, occupied);
        let hanging = if size.y >= CROWN_ROOM {
            let band = [size.y - structure::CROWN + 0.14, size.y - PIPES];
            let [first, last] = columns(size);
            layout::hang(
                &space,
                &self.themes[theme as usize].props,
                first,
                last,
                band,
            )
        } else {
            Vec::new()
        };
        let new = Arrangement {
            size,
            theme,
            occupied: occupied.to_vec(),
            hanging,
            standing: layout::stand(&space, theme),
        };
        arranged.insert(new).clone()
    }

    /// `occupied` are opposite corners of what decoration should not hide
    /// behind.
    pub fn emit(&self, room: &Room, occupied: &[(Vec2, Vec2)], out: &mut Emit) {
        let size = Vec2::new(room.width, room.height);
        if !size.is_finite() || size.min_element() <= 0.0 {
            return;
        }
        // No valid room is that large; this only bounds the tile counts.
        let size = size.min(Vec2::splat(200.0));
        let model = &self.themes[room.theme as usize];

        // Wall tiles start in the lower left corner of the play area. The
        // front of the floor hides what is below it.
        let [first, last] = columns(size);
        let rows = ((size.y + MARGIN.y) / TILE).ceil() as i32;
        let crowned = size.y >= CROWN_ROOM;
        for column in first..last {
            let x = column as f32 * TILE;
            let pick = |salt: i32, count: usize| {
                (column * 5 + salt * 7 + column * salt).rem_euclid(count as i32) as usize
            };
            for row in 0..rows {
                let wall = &model.walls[pick(row, WALLS)];
                out.push(wall.id, at(x, row as f32 * TILE, WALL_Z));
            }
            out.push(model.dados[pick(0, DADOS)].id, at(x, 0.0, WALL_Z));
            out.push(model.floor.id, at(x, 0.0, 0.0));
            out.push(model.run.id, at(x, size.y - 0.42, WALL_Z)).glow = 1.0;
            if crowned {
                out.push(model.crowns[pick(1, CROWNS)].id, at(x, size.y, WALL_Z));
                if let Some(sconce) = &model.sconce {
                    out.push(sconce.id, at(x + TILE * 0.5, size.y, WALL_Z)).glow = 1.0;
                }
            }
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

        let arrangement = self.arrange(size, room.theme, occupied);
        for hung in &arrangement.hanging {
            let prop = &model.props[usize::from(!hung.window)][hung.index];
            let origin = hung.at.extend(WALL_Z + structure::LINING);
            let instance = out.push(prop.mesh.id, Mat4::from_translation(origin));
            instance.glow = 1.0;
            instance.tint = Vec3::splat(prop.tone);
            for item in prop.items {
                self.decor.emit(item, origin, out);
            }
        }
        for placed in &arrangement.standing {
            self.decor.emit(placed, Vec3::ZERO, out);
        }
        // Nobody can build beyond the posts. Only wide screens show it.
        for right in [false, true] {
            for mut placed in beyond(room.theme, right, &arrangement.standing) {
                if right {
                    placed.turn = -placed.turn;
                } else {
                    placed.at.x = -placed.at.x;
                }
                let end = if right { size.x } else { 0.0 };
                self.decor.emit(&placed, Vec3::new(end, 0.0, WALL_Z), out);
            }
        }
    }
}

/// Sets sun, ambient light and grading to suit a theme.
pub fn apply_theme_lighting(theme: Theme, scene: &mut Scene) {
    let sun = |x: f32, y: f32, z: f32| Vec3::new(x, y, z).normalize();
    let base = Environment::default();
    let (direction, color, environment) = match theme {
        Theme::Workshop => (
            sun(0.40, -0.66, -0.86),
            Vec3::new(3.2, 2.75, 2.2),
            Environment {
                ambient: 0.9,
                background: Vec3::new(0.020, 0.014, 0.010),
                ..base
            },
        ),
        Theme::Loft => (
            sun(0.45, -0.62, -0.88),
            Vec3::new(3.2, 2.95, 2.6),
            Environment {
                ambient: 0.95,
                background: Vec3::new(0.03, 0.03, 0.032),
                ..base
            },
        ),
        Theme::Factory => (
            sun(0.32, -0.70, -0.86),
            Vec3::new(3.5, 3.35, 3.1),
            Environment {
                ambient: 0.95,
                background: Vec3::new(0.014, 0.016, 0.018),
                ..base
            },
        ),
        Theme::Night => (
            sun(-0.38, -0.62, -0.86),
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
    use pf_scene::assets::DirAssets;

    fn shipped() -> DirAssets {
        DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))
    }

    #[test]
    fn frame_surrounds_the_play_area() {
        let mut library = Library::default();
        let models = RoomModels::build(&mut library, Some(&shipped()));
        for theme in Theme::ALL {
            for (width, height) in [(20.0, 11.25), (6.3, 4.4), (30.0, 9.0)] {
                let room = Room {
                    width,
                    height,
                    theme,
                    ..Room::default()
                };
                let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 10.0, 0.5));
                models.emit(&room, &[], &mut Emit::new(&mut scene, 0.0));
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
        let models = RoomModels::build(&mut Library::default(), None);
        for size in [f32::NAN, f32::INFINITY, -3.0, 0.0] {
            let room = Room {
                width: size,
                ..Room::default()
            };
            let mut scene = Scene::new(Camera::facing(Vec2::ZERO, 10.0, 0.5));
            models.emit(&room, &[], &mut Emit::new(&mut scene, 0.0));
            assert!(scene.instances.is_empty());
        }
    }
}
