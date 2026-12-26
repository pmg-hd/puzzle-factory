//! Settings, progress and machines of the player.
//!
//! Everything is a JSON file in the folder that SDL recommends. Writing goes
//! through a temporary file, because the process may end halfway, and reading
//! accepts whatever is still usable.

use crate::i18n::Lang;
use pf_core::{Level, Machine};
use pf_render::Quality;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// Where the window was, in the units of the desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    #[serde(default)]
    pub maximized: bool,
}

/// [`Quality`] for the settings file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Detail {
    Low,
    Medium,
    High,
}

impl From<Detail> for Quality {
    fn from(detail: Detail) -> Self {
        match detail {
            Detail::Low => Quality::Low,
            Detail::Medium => Quality::Medium,
            Detail::High => Quality::High,
        }
    }
}

impl From<Quality> for Detail {
    fn from(quality: Quality) -> Self {
        match quality {
            Quality::Low => Detail::Low,
            Quality::Medium => Detail::Medium,
            Quality::High => Detail::High,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// `None` follows the system.
    pub language: Option<Lang>,
    pub master: f32,
    pub music: f32,
    pub effects: f32,
    pub quality: Detail,
    pub vsync: bool,
    pub render_scale: f32,
    pub fullscreen: bool,
    pub ui_scale: f32,
    pub window: Option<Placement>,
    /// Name that new levels are signed with.
    pub author: String,
}

impl Default for Settings {
    fn default() -> Self {
        let render = pf_render::Settings::default();
        let volumes = pf_audio::Volumes::default();
        Self {
            language: None,
            master: volumes.master,
            music: volumes.music,
            effects: volumes.sfx,
            quality: render.quality.into(),
            vsync: render.vsync,
            render_scale: render.render_scale,
            fullscreen: false,
            ui_scale: 1.0,
            window: None,
            author: String::new(),
        }
    }
}

impl Settings {
    /// Replaces values that a damaged or edited file may contain.
    pub fn sanitised(mut self) -> Self {
        let fix = |value: &mut f32, lo: f32, hi: f32, default: f32| {
            *value = if value.is_finite() {
                value.clamp(lo, hi)
            } else {
                default
            };
        };
        fix(&mut self.master, 0.0, 1.0, 1.0);
        fix(&mut self.music, 0.0, 1.0, 1.0);
        fix(&mut self.effects, 0.0, 1.0, 1.0);
        fix(&mut self.render_scale, 0.5, 1.5, 1.0);
        fix(&mut self.ui_scale, 0.75, 1.5, 1.0);
        self
    }

    pub fn render(&self) -> pf_render::Settings {
        pf_render::Settings {
            quality: self.quality.into(),
            vsync: self.vsync,
            render_scale: self.render_scale,
        }
    }

    pub fn volumes(&self) -> pf_audio::Volumes {
        pf_audio::Volumes {
            master: self.master,
            music: self.music,
            sfx: self.effects,
        }
    }
}

/// What was achieved in a level, over all attempts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Achieved {
    pub solved: bool,
    /// With no more parts than the reference solution.
    #[serde(default)]
    pub frugal: bool,
    /// Without looking at the hint.
    #[serde(default)]
    pub unaided: bool,
}

impl Achieved {
    pub fn stars(self) -> u32 {
        u32::from(self.solved) + u32::from(self.frugal) + u32::from(self.unaided)
    }

    pub fn merge(self, other: Achieved) -> Achieved {
        Achieved {
            solved: self.solved || other.solved,
            frugal: self.frugal || other.frugal,
            unaided: self.unaided || other.unaided,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub levels: BTreeMap<String, Achieved>,
}

impl Progress {
    pub fn of(&self, level: &str) -> Achieved {
        self.levels.get(level).copied().unwrap_or_default()
    }
}

/// Reads as much as possible: a field with an unusable value keeps its
/// default without spoiling the others.
fn read_tolerant<T: Serialize + DeserializeOwned + Default>(text: &str) -> T {
    let default = T::default();
    let (Ok(Value::Object(mut best)), Ok(Value::Object(saved))) =
        (serde_json::to_value(&default), serde_json::from_str(text))
    else {
        return default;
    };
    for (key, value) in saved {
        let before = best.insert(key.clone(), value);
        if T::deserialize(&Value::Object(best.clone())).is_err() {
            match before {
                Some(before) => best.insert(key, before),
                None => best.remove(&key),
            };
        }
    }
    serde_json::from_value(Value::Object(best)).unwrap_or(default)
}

pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut draft = path.as_os_str().to_owned();
    draft.push(".tmp");
    let draft = PathBuf::from(draft);
    std::fs::write(&draft, bytes)?;
    std::fs::rename(&draft, path)
}

/// A name that is safe as a file name on every system.
fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if safe.is_empty() { "_".into() } else { safe }
}

/// The save folder. Without one, as in screenshot mode, nothing is kept.
#[derive(Clone, Debug, Default)]
pub struct Store {
    folder: Option<PathBuf>,
}

impl Store {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self { folder }
    }

    fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.folder.as_ref()?.join(name)).ok()
    }

    fn write(&self, name: &str, value: &impl Serialize) {
        let Some(folder) = &self.folder else { return };
        let written = serde_json::to_vec_pretty(value)
            .map_err(io::Error::other)
            .and_then(|json| write_atomically(&folder.join(name), &json));
        if let Err(error) = written {
            log::warn!("{name} was not saved: {error}");
        }
    }

    pub fn settings(&self) -> Settings {
        let text = self.read("settings.json").unwrap_or_default();
        read_tolerant::<Settings>(&text).sanitised()
    }

    pub fn save_settings(&self, settings: &Settings) {
        self.write("settings.json", settings);
    }

    pub fn progress(&self) -> Progress {
        // One damaged entry must not cost the others.
        let text = self.read("progress.json").unwrap_or_default();
        let saved: Value = serde_json::from_str(&text).unwrap_or_default();
        let levels = saved.get("levels").and_then(Value::as_object);
        let levels = levels
            .into_iter()
            .flatten()
            .filter_map(|(id, value)| Some((id.clone(), Achieved::deserialize(value).ok()?)));
        Progress {
            levels: levels.collect(),
        }
    }

    pub fn save_progress(&self, progress: &Progress) {
        self.write("progress.json", progress);
    }

    fn build_name(level: &str) -> String {
        format!("machines/{}.json", file_name(level))
    }

    /// What the player had built in a level.
    pub fn build(&self, level: &str) -> Option<Machine> {
        serde_json::from_str(&self.read(&Self::build_name(level))?).ok()
    }

    pub fn save_build(&self, level: &str, build: &Machine) {
        self.write(&Self::build_name(level), build);
    }

    /// The levels made by the player as `(file name, level)`, sorted by name.
    pub fn own_levels(&self) -> Vec<(String, Level)> {
        let Some(folder) = self.folder.as_ref().map(|f| f.join("levels")) else {
            return Vec::new();
        };
        let mut levels: Vec<(String, Level)> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_stem()?.to_str()?.to_owned();
                if path.extension()? != "json" {
                    return None;
                }
                let text = std::fs::read_to_string(&path).ok()?;
                match Level::from_json(&text) {
                    Ok(level) => Some((name, level)),
                    Err(error) => {
                        log::warn!("{}: {error}", path.display());
                        None
                    }
                }
            })
            .collect();
        levels.sort_by(|a, b| a.0.cmp(&b.0));
        levels
    }

    /// An unused file name for a new level.
    pub fn new_level_name(&self, title: &str) -> String {
        let base = file_name(&title.trim().to_lowercase().replace(' ', "-"));
        let taken = |name: &str| {
            self.folder
                .as_ref()
                .is_some_and(|f| f.join("levels").join(format!("{name}.json")).exists())
        };
        if !taken(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base}-{n}"))
            .find(|name| !taken(name))
            .unwrap_or(base)
    }

    pub fn save_level(&self, name: &str, level: &Level) -> io::Result<()> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        let path = folder
            .join("levels")
            .join(format!("{}.json", file_name(name)));
        write_atomically(&path, level.to_json().as_bytes())
    }

    pub fn delete_level(&self, name: &str) {
        if let Some(folder) = &self.folder {
            let path = folder
                .join("levels")
                .join(format!("{}.json", file_name(name)));
            if let Err(error) = std::fs::remove_file(&path) {
                log::warn!("{}: {error}", path.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{PartKind, Placed};

    /// A store in a folder of its own that disappears with it.
    struct Temporary(Store);

    impl Temporary {
        fn new(name: &str) -> Self {
            let folder =
                std::env::temp_dir().join(format!("pf-save-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Self(Store::new(Some(folder)))
        }

        fn put(&self, name: &str, text: &str) {
            std::fs::write(self.0.folder.as_ref().unwrap().join(name), text).unwrap();
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.folder.as_ref().unwrap());
        }
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let store = Temporary::new("settings");
        assert_eq!(store.0.settings(), Settings::default());
        let changed = Settings {
            language: Some(Lang::Es),
            music: 0.25,
            quality: Detail::Low,
            window: Some(Placement {
                x: -5,
                w: 900,
                h: 500,
                ..Placement::default()
            }),
            ..Settings::default()
        };
        store.0.save_settings(&changed);
        assert_eq!(store.0.settings(), changed);
    }

    #[test]
    fn unusable_values_cost_only_themselves() {
        let store = Temporary::new("tolerant");
        store.put(
            "settings.json",
            r#"{"music":0.5,"effects":7,"quality":"ultra","vsync":"yes","future":1,"language":"es"}"#,
        );
        let read = store.0.settings();
        assert_eq!((read.music, read.effects), (0.5, 1.0));
        assert_eq!(read.quality, Settings::default().quality);
        assert_eq!(read.language, Some(Lang::Es));
        store.put("settings.json", "{ half a fi");
        assert_eq!(store.0.settings(), Settings::default());
        store.put(
            "progress.json",
            r#"{"levels":{"a":{"solved":true},"b":3,"c":{"solved":true,"unaided":true}}}"#,
        );
        let progress = store.0.progress();
        assert_eq!(progress.levels.len(), 2);
        assert_eq!(progress.of("c").stars(), 2);
        assert_eq!(progress.of("b").stars(), 0);
    }

    #[test]
    fn machines_and_levels_are_kept() {
        let store = Temporary::new("levels");
        let machine = Machine {
            parts: vec![Placed::new(4, PartKind::Crate, 1.0, 2.0)],
            links: Vec::new(),
        };
        assert_eq!(store.0.build("first"), None);
        store.0.save_build("first", &machine);
        assert_eq!(store.0.build("first"), Some(machine));

        let name = store.0.new_level_name("My ../ Level!");
        assert!(!name.contains(['/', '.', ' ']));
        let level = Level::empty("My Level", "Me");
        store.0.save_level(&name, &level).unwrap();
        assert_ne!(store.0.new_level_name("My ../ Level!"), name);
        std::fs::write(
            store.0.folder.as_ref().unwrap().join("levels/broken.json"),
            "nonsense",
        )
        .unwrap();
        assert_eq!(store.0.own_levels(), [(name.clone(), level)]);
        store.0.delete_level(&name);
        assert!(store.0.own_levels().is_empty());
    }

    #[test]
    fn stars_add_up_over_attempts() {
        let first = Achieved {
            solved: true,
            unaided: true,
            frugal: false,
        };
        let second = Achieved {
            solved: true,
            unaided: false,
            frugal: true,
        };
        assert_eq!(first.merge(second).stars(), 3);
    }
}
