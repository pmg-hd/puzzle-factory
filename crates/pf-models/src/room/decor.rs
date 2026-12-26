//! The things in the room that come from model files, see [`crate::file`]. A
//! room without them only looks a little emptier.

use crate::file;
use crate::kit::smoothstep;
use crate::model::{Emit, Library, Mesh};
use glam::{Mat4, Vec3};
use pf_scene::{AssetSource, MeshData, PointLight};

/// Height of the worktop, which is lower than the vice.
pub const BENCH_TOP: f32 = 1.395;
/// Radiance of a burning lamp.
const FLAME: [f32; 3] = [2.6, 1.15, 0.34];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Lantern,
    Bench,
    Radio,
    Toolbox,
    Anvil,
    Clock,
    Drum,
    Extinguisher,
    Globe,
    Guitar,
    Handtruck,
    Phonograph,
    Plant,
    Telescope,
}

impl Item {
    const ALL: [Item; 14] = [
        Item::Lantern,
        Item::Bench,
        Item::Radio,
        Item::Toolbox,
        Item::Anvil,
        Item::Clock,
        Item::Drum,
        Item::Extinguisher,
        Item::Globe,
        Item::Guitar,
        Item::Handtruck,
        Item::Phonograph,
        Item::Plant,
        Item::Telescope,
    ];

    fn name(self) -> &'static str {
        match self {
            Item::Lantern => "lantern",
            Item::Bench => "bench",
            Item::Radio => "radio",
            Item::Toolbox => "toolbox",
            Item::Anvil => "anvil",
            Item::Clock => "clock",
            Item::Drum => "drum",
            Item::Extinguisher => "extinguisher",
            Item::Globe => "globe",
            Item::Guitar => "guitar",
            Item::Handtruck => "handtruck",
            Item::Phonograph => "phonograph",
            Item::Plant => "plant",
            Item::Telescope => "telescope",
        }
    }

    /// Width, height and depth in the room, in metres. Things that stand
    /// against the wall are flattened, as only their front shows.
    pub const fn size(self) -> Vec3 {
        match self {
            Item::Lantern => Vec3::new(0.36, 0.76, 0.28),
            Item::Bench => Vec3::new(2.45, 1.62, 0.52),
            Item::Radio => Vec3::new(0.60, 0.39, 0.25),
            Item::Toolbox => Vec3::new(0.70, 0.46, 0.27),
            Item::Anvil => Vec3::new(1.00, 1.00, 0.46),
            Item::Clock => Vec3::new(0.55, 0.70, 0.08),
            Item::Drum => Vec3::new(0.66, 1.00, 0.46),
            Item::Extinguisher => Vec3::new(0.32, 0.68, 0.17),
            Item::Globe => Vec3::new(0.34, 0.58, 0.28),
            Item::Guitar => Vec3::new(0.48, 1.20, 0.10),
            Item::Handtruck => Vec3::new(0.66, 1.31, 0.42),
            Item::Phonograph => Vec3::new(0.60, 0.76, 0.40),
            Item::Plant => Vec3::new(1.09, 1.42, 0.50),
            Item::Telescope => Vec3::new(1.30, 1.70, 0.42),
        }
    }

    /// Keeps it in the background, as everything on the wall is darker than
    /// the parts of a machine. Vivid colours need more of that.
    fn tone(self) -> f32 {
        match self {
            Item::Lantern | Item::Drum | Item::Handtruck | Item::Extinguisher => 0.42,
            Item::Bench | Item::Toolbox | Item::Guitar => 0.50,
            Item::Plant => 0.46,
            Item::Clock
            | Item::Globe
            | Item::Radio
            | Item::Anvil
            | Item::Phonograph
            | Item::Telescope => 0.60,
        }
    }

    /// Stands on the floor, where the wall and the machine take the light.
    fn on_the_floor(self) -> bool {
        matches!(
            self,
            Item::Anvil | Item::Drum | Item::Handtruck | Item::Plant | Item::Telescope
        )
    }
}

/// An item in its place.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub item: Item,
    /// Middle of its foot.
    pub at: Vec3,
    /// Turn around the vertical, in radians. A small one, because most models
    /// have no back.
    pub turn: f32,
    pub lit: bool,
}

pub struct Decor {
    meshes: [Option<Mesh>; Item::ALL.len()],
}

impl Decor {
    pub fn load(library: &mut Library, assets: Option<&dyn AssetSource>) -> Self {
        Self {
            meshes: Item::ALL.map(|item| {
                let levels = file::load(assets, item.name(), FLAME)?;
                let mut levels: Vec<_> =
                    levels.into_iter().map(|level| sized(level, item)).collect();
                levels
                    .iter_mut()
                    .skip(1)
                    .for_each(file::merge_small_sections);
                Some(library.levels(levels))
            }),
        }
    }

    /// Draws `placed` relative to `origin`.
    pub fn emit(&self, placed: &Placed, origin: Vec3, out: &mut Emit) {
        let Some(mesh) = self.meshes[placed.item as usize] else {
            return;
        };
        let position = origin + placed.at;
        let turn = Mat4::from_rotation_y(placed.turn);
        // A flame is never quite still.
        let t = out.time + position.x;
        let flame = 1.0 + 0.035 * (t * 7.3).sin() + 0.025 * (t * 12.1).sin();
        let instance = out.push(mesh.id, Mat4::from_translation(position) * turn);
        instance.tint = Vec3::splat(placed.item.tone());
        if placed.lit {
            instance.glow = flame;
            out.lights.push(PointLight {
                position: position + Vec3::new(0.0, placed.item.size().y * 0.42, 0.30),
                color: Vec3::new(1.0, 0.52, 0.19) * (0.75 * flame),
                radius: 2.6,
            });
        }
    }
}

/// Brings a model to its size, with the middle of its foot at the origin.
fn sized(mut mesh: MeshData, item: Item) -> MeshData {
    let size = item.size();
    let half = Vec3::new(size.x, 0.0, size.z) * 0.5;
    file::fit(&mut mesh, -half, half + Vec3::Y * size.y);
    file::shine(&mut mesh);
    if item.on_the_floor() {
        for v in &mut mesh.vertices {
            let [_, y, z] = v.position;
            let light = 0.45 + 0.55 * smoothstep(0.0, 0.9, y);
            let light = light * (0.55 + 0.45 * smoothstep(-half.z, half.z, z));
            v.color = [255, 255, 255, (light * 255.0) as u8];
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::validate;
    use pf_scene::Scene;
    use pf_scene::assets::DirAssets;

    fn shipped() -> DirAssets {
        DirAssets::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))
    }

    #[test]
    fn shipped_models_are_valid_and_small() {
        for item in Item::ALL {
            let path = format!("models/{}.bin", item.name());
            let bytes = shipped().read(&path).unwrap();
            assert!(bytes.len() < 300_000, "{item:?}: {} bytes", bytes.len());
            let levels = file::load(Some(&shipped()), item.name(), FLAME).unwrap();
            assert_eq!(levels.len(), 2);
            for (level, most) in levels.into_iter().zip([8000, 1900]) {
                let glows = level
                    .sections
                    .iter()
                    .any(|s| s.material.emissive != [0.0; 3]);
                assert_eq!(glows, item == Item::Lantern);
                let report = validate(&sized(level, item)).unwrap();
                assert!((300..=most).contains(&report.triangles), "{item:?}");
                assert!((report.max - report.min).abs_diff_eq(item.size(), 1e-3));
                assert!(report.min.y.abs() < 1e-3);
            }
        }
    }

    #[test]
    fn things_stand_on_the_worktop() {
        let mut levels = file::load(Some(&shipped()), "bench", FLAME).unwrap();
        let bench = sized(levels.swap_remove(0), Item::Bench);
        let mut top = 0.0;
        for t in bench.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| Vec3::from(bench.vertices[i as usize].position));
            if ((a.y + b.y + c.y) / 3.0 - BENCH_TOP).abs() < 0.012 {
                top += (b - a).cross(c - a).y * 0.5;
            }
        }
        assert!(
            top > 0.6,
            "{top} square metres at the height of the worktop"
        );
    }

    #[test]
    fn missing_and_damaged_files_leave_a_gap() {
        struct Broken;
        impl AssetSource for Broken {
            fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
                anyhow::ensure!(path.contains("radio"), "not here");
                Ok(vec![7; 100])
            }
        }
        let placed = Placed {
            item: Item::Radio,
            at: Vec3::ZERO,
            turn: 0.0,
            lit: true,
        };
        let mut scene = Scene::new(pf_scene::Camera::facing(glam::Vec2::ZERO, 10.0, 0.5));
        for assets in [None, Some(&Broken as &dyn AssetSource)] {
            let mut library = Library::default();
            let decor = Decor::load(&mut library, assets);
            assert!(library.meshes().is_empty());
            decor.emit(&placed, Vec3::ZERO, &mut Emit::new(&mut scene, 0.0));
        }
        assert!(scene.instances.is_empty() && scene.lights.is_empty());
        let decor = Decor::load(&mut Library::default(), Some(&shipped()));
        decor.emit(&placed, Vec3::ZERO, &mut Emit::new(&mut scene, 0.0));
        assert_eq!((scene.instances.len(), scene.lights.len()), (1, 1));
    }
}
