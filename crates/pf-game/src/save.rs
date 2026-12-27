//! Settings, progress and machines of the player.
//!
//! Everything is a JSON file in the folder that SDL recommends. Writing goes
//! through a temporary file, because the process may end halfway, and reading
//! accepts whatever is still usable. What cannot be used at all is put aside
//! instead of being overwritten. Another game may run in the same folder, so
//! progress and settings are read again before they are written.

use crate::graphics::Measured;
use crate::i18n::Lang;
use crate::pace::FrameRate;
use pf_core::{Level, LevelProblem, Machine};
use pf_render::Quality;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, TryLockError};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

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

/// The quality of the graphics that the player asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Detail {
    /// What the device can keep up with, see [`crate::graphics`].
    Automatic,
    Low,
    Medium,
    High,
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
    /// What the automatic choice of the quality came to.
    pub measured: Option<Measured>,
    pub vsync: bool,
    pub frame_rate: FrameRate,
    pub render_scale: f32,
    /// Shows how fast the game runs, in a corner of the screen.
    pub show_performance: bool,
    pub fullscreen: bool,
    pub ui_scale: f32,
    /// Fades instead of big movements in the interface.
    pub reduce_motion: bool,
    pub window: Option<Placement>,
    /// Name that new levels are signed with.
    pub author: String,
    /// Tips that were read and do not come again.
    pub tips: BTreeSet<String>,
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
            quality: Detail::Automatic,
            measured: None,
            vsync: render.vsync,
            frame_rate: FrameRate::default(),
            show_performance: false,
            render_scale: render.render_scale,
            fullscreen: true,
            ui_scale: 1.0,
            reduce_motion: false,
            window: None,
            author: String::new(),
            tips: BTreeSet::new(),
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

/// Levels are known by the names of their files, whatever their place in the
/// campaign is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub levels: BTreeMap<String, Achieved>,
    /// Levels of the campaign that could be played once. They stay open when
    /// levels are added or moved.
    #[serde(default)]
    pub opened: BTreeSet<String>,
    /// Levels that the campaign had when its ending was shown. It comes again
    /// once there are others and they are solved as well.
    #[serde(default)]
    pub celebrated: BTreeSet<String>,
}

impl Progress {
    pub fn of(&self, level: &str) -> Achieved {
        self.levels.get(level).copied().unwrap_or_default()
    }

    fn add(&mut self, other: Progress) {
        for (level, achieved) in other.levels {
            let best = self.of(&level).merge(achieved);
            self.levels.insert(level, best);
        }
        self.opened.extend(other.opened);
        self.celebrated.extend(other.celebrated);
    }

    /// Takes over what was saved by this version or an older one.
    pub(crate) fn read(saved: &Object) -> io::Result<Self> {
        let levels = match saved.get("levels") {
            None => return Ok(Progress::default()),
            Some(Value::Object(levels)) => levels,
            Some(_) => return Err(io::ErrorKind::InvalidData.into()),
        };
        // One damaged entry must not cost the others.
        let levels = levels
            .iter()
            .filter_map(|(id, value)| Some((id.clone(), Achieved::deserialize(value).ok()?)));
        let names = |field: &str| match saved.get(field) {
            Some(Value::Array(ids)) => {
                let ids = ids.iter().filter_map(Value::as_str);
                Some(ids.map(str::to_owned).collect())
            }
            _ => None,
        };
        let mut progress = Progress {
            levels: levels.collect(),
            opened: BTreeSet::new(),
            celebrated: names("celebrated").unwrap_or_default(),
        };
        progress.opened = names("opened").unwrap_or_else(|| progress.opened_at_first());
        Ok(progress)
    }

    /// What could be played in the first published version, which only noted
    /// what was solved: everything up to the third level still to be solved.
    fn opened_at_first(&self) -> BTreeSet<String> {
        let mut unsolved = 0;
        let within = FIRST_ORDER.iter().take_while(|id| {
            unsolved += usize::from(!self.of(id).solved);
            unsolved <= 3
        });
        let solved = self.levels.iter().filter(|(_, a)| a.solved);
        let solved = solved.map(|(id, _)| id.as_str());
        let solved = solved.filter(|id| FIRST_ORDER.contains(id));
        within.copied().chain(solved).map(str::to_owned).collect()
    }
}

/// The campaign as it was when only solved levels were noted.
pub(crate) const FIRST_ORDER: [&str; 32] = [
    "mind_the_gap",
    "over_the_wall",
    "heave_ho",
    "belt_drive",
    "counterweight",
    "burning_rope",
    "fair_wind",
    "lights_on",
    "glass_plumbing",
    "snip",
    "one_two_punch",
    "domino_effect",
    "hamster_power",
    "wrong_way_round",
    "what_goes_down",
    "air_mail",
    "winds_of_change",
    "solar_shift",
    "blast_open",
    "direct_hit",
    "sorting_office",
    "assembly_line",
    "liftoff",
    "full_shift",
    "night_light",
    "light_touch",
    "slippery_slope",
    "see_through",
    "double_trouble",
    "lean_on_me",
    "fireworks",
    "grand_finale",
];

pub(crate) type Object = Map<String, Value>;

/// The fields of a value, with the numbers as they are written in a file.
fn fields_of(value: &impl Serialize) -> Object {
    let text = serde_json::to_string(value).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// Reads as much as possible: a field with an unusable value keeps its
/// default without spoiling the others.
fn read_tolerant<T: Serialize + DeserializeOwned + Default>(saved: Object) -> T {
    let mut best = fields_of(&T::default());
    for (key, value) in saved {
        let before = best.insert(key.clone(), value);
        if T::deserialize(&Value::Object(best.clone())).is_err() {
            match before {
                Some(before) => best.insert(key, before),
                None => best.remove(&key),
            };
        }
    }
    serde_json::from_value(Value::Object(best)).unwrap_or_default()
}

/// Virus scanners and backup tools on Windows keep files to themselves for a
/// moment.
fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut retries = if cfg!(windows) { 5 } else { 0 };
    loop {
        match action() {
            Err(error) if retries > 0 && error.kind() != io::ErrorKind::NotFound => {
                retries -= 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}

pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut draft = path.as_os_str().to_owned();
    // Two games may write at the same time.
    draft.push(format!(".{}.tmp", std::process::id()));
    let draft = PathBuf::from(draft);
    let written = File::create(&draft)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            // Otherwise a power cut may leave the new name without its content.
            file.sync_all()
        })
        .and_then(|()| patiently(|| std::fs::rename(&draft, path)));
    if written.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    written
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

/// Tells names apart that look the same as file names (FNV-1a).
fn checksum(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// Work in the editor that was not saved when the program ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unsaved {
    /// The file it belongs to, once there is one.
    #[serde(default)]
    pub file: Option<String>,
    pub level: Level,
}

/// The settings as this program knows them.
#[derive(Clone, Debug, Default)]
struct Known {
    /// Those of the player, as far as they were saved.
    saved: Object,
    /// Those in use at the last time of saving. They differ from the others
    /// by what the command line said.
    used: Object,
}

/// The file with unsaved work that belongs to this program alone.
#[derive(Debug)]
struct Slot {
    name: String,
    /// Locked until the program ends.
    _lock: File,
}

/// The save folder. Without one, as in screenshot mode, nothing is kept.
#[derive(Clone, Debug, Default)]
pub struct Store {
    folder: Option<PathBuf>,
    known: RefCell<Known>,
    slot: Option<Rc<Slot>>,
    /// Why something could not be written, until somebody asks.
    trouble: RefCell<Option<String>>,
}

impl Store {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            ..Self::default()
        }
    }

    /// Finds a file for unsaved work that no other running game uses, and
    /// takes over what one that is gone has left.
    pub fn claim(mut self) -> Self {
        let Some(folder) = self.folder.clone() else {
            return self;
        };
        let _ = std::fs::create_dir_all(&folder);
        for number in 1..=9 {
            let name = match number {
                1 => UNSAVED.to_owned(),
                n => format!("unsaved-{n}.json"),
            };
            let path = folder.join(&name);
            if self.slot.is_some() && !path.exists() {
                continue;
            }
            let Ok(lock) = File::create(path.with_extension("lock")) else {
                continue;
            };
            // Where files cannot be locked, as on some phones, there is only
            // one game anyway.
            if matches!(lock.try_lock(), Err(TryLockError::WouldBlock)) {
                continue;
            }
            match &self.slot {
                None => self.slot = Some(Rc::new(Slot { name, _lock: lock })),
                Some(own) => {
                    let own = folder.join(&own.name);
                    if !own.exists() {
                        let _ = std::fs::rename(path, own);
                    }
                }
            }
        }
        self
    }

    fn unsaved_name(&self) -> &str {
        self.slot.as_ref().map_or(UNSAVED, |slot| &slot.name)
    }

    /// The text of a file, or `None` if there is no such file.
    fn read(&self, name: &str) -> io::Result<Option<String>> {
        let Some(folder) = &self.folder else {
            return Ok(None);
        };
        match patiently(|| std::fs::read_to_string(folder.join(name))) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn read_object(&self, name: &str) -> io::Result<Option<Object>> {
        let Some(text) = self.read(name)? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_str(&text)?))
    }

    fn write(&self, name: &str, value: &impl Serialize) -> io::Result<()> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        let path = folder.join(name);
        let json = serde_json::to_vec_pretty(value)?;
        // Most of the time nothing has changed.
        if std::fs::read(&path).is_ok_and(|old| old == json) {
            return Ok(());
        }
        write_atomically(&path, &json)
    }

    /// Keeps a file that cannot be used, before a new one takes its place.
    fn put_aside(&self, name: &str, why: &io::Error) -> io::Result<()> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        let path = folder.join(name);
        let mut aside = path.with_extension("damaged");
        for number in 2..10 {
            if !aside.exists() {
                break;
            }
            aside = path.with_extension(format!("damaged-{number}"));
        }
        log::warn!(
            "{name} cannot be used and becomes {}: {why}",
            aside.display()
        );
        patiently(|| std::fs::rename(&path, &aside))
    }

    /// Notes when something was not written. Returns whether it was.
    fn check(&self, name: &str, written: io::Result<()>) -> bool {
        if let Err(error) = &written {
            log::warn!("{name} was not saved: {error}");
            *self.trouble.borrow_mut() = Some(error.to_string());
        }
        written.is_ok()
    }

    /// Why something could not be written since the last time.
    pub fn take_trouble(&self) -> Option<String> {
        self.trouble.take()
    }

    pub fn settings(&self) -> Settings {
        let saved = self.read_object(SETTINGS).unwrap_or_else(|error| {
            log::warn!("{SETTINGS}: {error}");
            None
        });
        let settings = read_tolerant::<Settings>(saved.unwrap_or_default()).sanitised();
        let fields = fields_of(&settings);
        *self.known.borrow_mut() = Known {
            saved: fields.clone(),
            used: fields,
        };
        settings
    }

    /// Tells what the command line made of the settings. That is not saved.
    pub fn use_settings(&self, settings: &Settings) {
        self.known.borrow_mut().used = fields_of(settings);
    }

    /// Saves what the player has changed.
    pub fn save_settings(&self, settings: &Settings) {
        let used = fields_of(settings);
        let mut known = self.known.borrow_mut();
        let (found, ready) = match self.read_object(SETTINGS) {
            Ok(found) => (found, Ok(())),
            Err(error) => (None, self.put_aside(SETTINGS, &error)),
        };
        let mut saved = known.saved.clone();
        saved.extend(found.unwrap_or_default());
        for (key, value) in &used {
            if known.used.get(key) != Some(value) {
                saved.insert(key.clone(), value.clone());
            }
        }
        let written = ready.and_then(|()| self.write(SETTINGS, &saved));
        if self.check(SETTINGS, written) {
            *known = Known { saved, used };
        }
    }

    fn saved_progress(&self) -> io::Result<Progress> {
        Progress::read(&self.read_object(PROGRESS)?.unwrap_or_default())
    }

    pub fn progress(&self) -> Progress {
        self.saved_progress().unwrap_or_else(|error| {
            log::warn!("{PROGRESS}: {error}");
            Progress::default()
        })
    }

    /// Changes the progress and saves it, together with what is only in the
    /// file: another game may have written there.
    pub fn update_progress(&self, progress: &mut Progress, change: impl FnOnce(&mut Progress)) {
        let ready = match self.saved_progress() {
            Ok(saved) => {
                progress.add(saved);
                Ok(())
            }
            Err(error) => self.put_aside(PROGRESS, &error),
        };
        change(progress);
        let written = ready.and_then(|()| self.write(PROGRESS, progress));
        self.check(PROGRESS, written);
    }

    fn build_name(level: &str) -> String {
        // Different levels must not end up with the same file.
        let mut name = file_name(level);
        if name != level {
            name = format!("{name}-{:08x}", checksum(level));
        }
        format!("machines/{name}.json")
    }

    /// What the player had built in a level.
    pub fn build(&self, level: &str) -> Option<Machine> {
        let text = self.read(&Self::build_name(level)).ok()??;
        serde_json::from_str(&text).ok()
    }

    pub fn save_build(&self, level: &str, build: &Machine) {
        let name = Self::build_name(level);
        self.check(&name, self.write(&name, build));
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
        // Leaves space for a number, and for the prefix of `own_id`.
        const LONGEST: usize = 60;
        let mut base = title_name(title);
        base.truncate(LONGEST);
        if base.is_empty() {
            base = "level".into();
        }
        let taken = |name: &str| self.level_path(name).is_some_and(|path| path.exists());
        if !taken(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base}-{n}"))
            .find(|name| !taken(name))
            .unwrap_or(base)
    }

    /// The names come from [`Store::own_levels`] or [`Store::new_level_name`].
    /// Files that the player put there may be called anything, and have to be
    /// found again under that very name.
    fn level_path(&self, name: &str) -> Option<PathBuf> {
        let file = if name.is_empty() || name.contains(['/', '\\', ':']) {
            file_name(name)
        } else {
            name.to_owned()
        };
        Some(self.levels_folder()?.join(format!("{file}.json")))
    }

    /// Where the levels of the player are.
    pub fn levels_folder(&self) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join("levels"))
    }

    pub fn save_level(&self, name: &str, level: &Level) -> io::Result<()> {
        match self.level_path(name) {
            Some(path) => write_atomically(&path, level.to_json().as_bytes()),
            None => Ok(()),
        }
    }

    pub fn delete_level(&self, name: &str) {
        let build = self
            .folder
            .as_ref()
            .map(|f| f.join(Self::build_name(&own_id(name))));
        if let Some(path) = self.level_path(name)
            && let Err(error) = std::fs::remove_file(&path)
        {
            log::warn!("{}: {error}", path.display());
        }
        // Most levels were never played.
        let _ = build.map(std::fs::remove_file);
    }

    /// Gives a level another title, and its file a name to match. Returns the
    /// new name of the file.
    pub fn rename_level(&self, name: &str, level: &Level) -> io::Result<String> {
        let wanted = title_name(&level.title);
        let base = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
        if name == wanted || base == wanted {
            self.save_level(name, level)?;
            return Ok(name.to_owned());
        }
        let new = self.new_level_name(&level.title);
        self.save_level(&new, level)?;
        if let Some(build) = self.build(&own_id(name)) {
            self.save_build(&own_id(&new), &build);
        }
        self.delete_level(name);
        Ok(new)
    }

    /// Keeps a copy of what the editor holds, in case the program ends before
    /// it is saved. Returns whether that worked.
    pub fn keep_unsaved(&self, unsaved: &Unsaved) -> bool {
        let name = self.unsaved_name();
        self.check(name, self.write(name, unsaved))
    }

    pub fn forget_unsaved(&self) {
        if let Some(folder) = &self.folder {
            let _ = std::fs::remove_file(folder.join(self.unsaved_name()));
        }
    }

    pub fn unsaved(&self) -> Option<Unsaved> {
        let text = self.read(self.unsaved_name()).ok()??;
        let unsaved: Unsaved = serde_json::from_str(&text).ok()?;
        let damaged = unsaved.level.validate().iter().any(LevelProblem::is_damage);
        (!damaged).then_some(unsaved)
    }

    /// Saves forgotten work as a level of its own. Returns its title.
    pub fn adopt_unsaved(&self) -> Option<String> {
        let unsaved = self.unsaved()?;
        let name = self.new_level_name(&unsaved.level.title);
        if let Err(error) = self.save_level(&name, &unsaved.level) {
            log::error!("unsaved work stays where it is: {error}");
            return None;
        }
        self.forget_unsaved();
        Some(unsaved.level.title)
    }
}

const SETTINGS: &str = "settings.json";
const PROGRESS: &str = "progress.json";
const UNSAVED: &str = "unsaved.json";

/// Name under which builds and progress of the player's own level are kept.
pub fn own_id(name: &str) -> String {
    format!("own-{name}")
}

/// File name that goes with a title.
fn title_name(title: &str) -> String {
    let plain: String = title
        .trim()
        .to_lowercase()
        .chars()
        .map(plain_letter)
        .collect();
    let name = file_name(&plain.replace(' ', "-"));
    let name = name.trim_matches('_');
    if is_device(name) {
        return format!("level-{name}");
    }
    name.to_owned()
}

/// Names that Windows does not allow for files.
fn is_device(name: &str) -> bool {
    let port = |kind| {
        name.strip_prefix(kind)
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
    };
    ["con", "prn", "aux", "nul"].contains(&name) || port("com") || port("lpt")
}

/// The letter without its accent.
pub fn plain_letter(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        _ => c,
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
            measured: Some(Measured {
                device: "Some GPU".into(),
                level: crate::graphics::Level::Least,
            }),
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

    /// The file as the first published version wrote it after so many levels.
    fn published(solved: usize) -> String {
        let entry = |id: &&str| {
            format!(
                "    \"{id}\": {{\n      \"solved\": true,\n      \"frugal\": true,\n      \"unaided\": false\n    }}"
            )
        };
        let entries: Vec<String> = FIRST_ORDER[..solved].iter().map(entry).collect();
        format!("{{\n  \"levels\": {{\n{}\n  }}\n}}", entries.join(",\n"))
    }

    #[test]
    fn progress_of_the_first_version_is_taken_over() {
        let store = Temporary::new("published");
        assert!(store.0.progress().opened.is_empty());
        store.put("progress.json", &published(13));
        let mut progress = store.0.progress();
        assert_eq!(progress.levels.len(), 13);
        assert!(progress.levels.values().all(|a| a.stars() == 2));
        // The 13 and the three after them.
        let open: BTreeSet<String> = FIRST_ORDER[..16].iter().map(|id| id.to_string()).collect();
        assert_eq!(progress.opened, open);
        // It is written down once, and not worked out anew from then on.
        solved(&store.0, &mut progress, "winds_of_change");
        assert_eq!(store.0.progress().opened, open);
        assert_eq!(store.0.progress().levels.len(), 14);
        // An unusable list is as good as none.
        store.put("progress.json", r#"{"levels":{},"opened":7}"#);
        assert_eq!(store.0.progress().opened.len(), 3);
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
    fn a_renamed_level_takes_its_build_along() {
        let store = Temporary::new("rename").0.clone();
        let mut level = Level::empty("Äpfel & Ñandúes", "Me");
        let name = store.new_level_name(&level.title);
        assert_eq!(name, "apfel-_-nandues");
        store.save_level(&name, &level).unwrap();
        let build = Machine {
            parts: vec![Placed::new(4, PartKind::Crate, 1.0, 2.0)],
            links: Vec::new(),
        };
        store.save_build(&own_id(&name), &build);
        level.title = "Pears".into();
        let new = store.rename_level(&name, &level).unwrap();
        assert_eq!(new, "pears");
        assert_eq!(store.build(&own_id("pears")), Some(build));
        assert_eq!(store.own_levels(), [("pears".to_owned(), level.clone())]);
        // The same name again is no reason for a number.
        assert_eq!(store.rename_level(&new, &level).unwrap(), "pears");
        assert_ne!(store.new_level_name("???"), "");
    }

    #[test]
    fn long_titles_do_not_run_out_of_names() {
        let store = Temporary::new("long");
        let level = Level::empty("x".repeat(80), "");
        let build = |id| Machine {
            parts: vec![Placed::new(id, PartKind::Crate, 1.0, 2.0)],
            links: Vec::new(),
        };
        let mut names = Vec::new();
        for n in 1..=12 {
            let name = store.0.new_level_name(&level.title);
            store.0.save_level(&name, &level).unwrap();
            store.0.save_build(&own_id(&name), &build(n));
            names.push(name);
        }
        assert_eq!(store.0.own_levels().len(), 12);
        for (name, n) in names.iter().zip(1..) {
            assert_eq!(store.0.build(&own_id(name)), Some(build(n)));
        }
        let level = Level::empty("x".repeat(80), "Me");
        store.0.keep_unsaved(&Unsaved { file: None, level });
        assert!(store.0.adopt_unsaved().is_some());
        assert_eq!(store.0.own_levels().len(), 13);
    }

    #[test]
    fn files_of_any_name_stay_themselves() {
        let store = Temporary::new("names");
        let titles = |store: &Temporary| -> Vec<(String, String)> {
            let levels = store.0.own_levels().into_iter();
            levels.map(|(name, level)| (name, level.title)).collect()
        };
        std::fs::create_dir_all(store.0.levels_folder().unwrap()).unwrap();
        let other = Level::empty("Precious", "");
        store.put("levels/my_level.json", &other.to_json());
        for name in ["my level", "Café (1)", "a.b"] {
            let file = format!("levels/{name}.json");
            store.put(&file, &Level::empty("Unwanted", "").to_json());
            let mut level = Level::empty("Changed", "");
            store.0.save_level(name, &level).unwrap();
            assert!(titles(&store).contains(&(name.into(), "Changed".into())));
            assert_eq!(titles(&store).len(), 2);
            store.0.save_build(&own_id(name), &Machine::default());
            assert_eq!(store.0.build(&own_id("my_level")), None);
            level.title = "New name".into();
            let new = store.0.rename_level(name, &level).unwrap();
            assert_eq!(store.0.build(&own_id(&new)), Some(Machine::default()));
            store.0.delete_level(&new);
            assert_eq!(titles(&store), [("my_level".into(), "Precious".into())]);
        }
        // Nothing gets out of the folder.
        let level = Level::empty("Outside", "");
        store.0.save_level("../outside", &level).unwrap();
        assert_eq!(titles(&store).len(), 2);
    }

    #[test]
    fn unsaved_work_is_found_again() {
        let store = Temporary::new("unsaved").0.clone();
        assert_eq!(store.unsaved(), None);
        let unsaved = Unsaved {
            file: Some("one".into()),
            level: Level::empty("One", ""),
        };
        store.keep_unsaved(&unsaved);
        assert_eq!(store.unsaved(), Some(unsaved.clone()));
        assert_eq!(store.adopt_unsaved().as_deref(), Some("One"));
        assert_eq!(store.unsaved(), None);
        assert_eq!(store.own_levels(), [("one".to_owned(), unsaved.level)]);
    }

    #[test]
    fn levels_are_not_named_like_devices() {
        for (title, name) in [
            ("Con", "level-con"),
            ("LPT1", "level-lpt1"),
            ("Comet", "comet"),
        ] {
            assert_eq!(title_name(title), name);
        }
    }

    fn solved(store: &Store, progress: &mut Progress, level: &str) {
        store.update_progress(progress, |p| {
            let solved = Achieved {
                solved: true,
                ..Achieved::default()
            };
            p.levels.insert(level.to_owned(), solved);
        });
    }

    #[test]
    fn damaged_progress_is_put_aside() {
        let store = Temporary::new("damaged");
        let text = r#"{"levels":{"a":{"solved":true},"b":{"sol"#;
        store.put("progress.json", text);
        let mut progress = store.0.progress();
        assert_eq!(progress, Progress::default());
        solved(&store.0, &mut progress, "c");
        assert_eq!(store.0.progress().levels.len(), 1);
        let folder = store.0.folder.clone().unwrap();
        let kept = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(kept("progress.damaged"), text);
        store.put("progress.json", "");
        solved(&store.0, &mut progress, "d");
        assert_eq!(kept("progress.damaged"), text);
        assert_eq!(kept("progress.damaged-2"), "");
        assert_eq!(store.0.progress().levels.len(), 2);
        store.put("settings.json", "\0\0\0");
        store.0.save_settings(&store.0.settings());
        assert_eq!(kept("settings.damaged"), "\0\0\0");
    }

    #[test]
    fn two_games_add_to_the_same_progress() {
        let first = Temporary::new("two");
        let second = Store::new(first.0.folder.clone());
        let (mut a, mut b) = (first.0.progress(), second.progress());
        solved(&second, &mut b, "over_the_wall");
        solved(&first.0, &mut a, "mind_the_gap");
        assert_eq!(first.0.progress().levels.len(), 2);
        // What is removed stays away.
        first.0.update_progress(&mut a, |p| {
            p.levels.remove("over_the_wall");
        });
        assert_eq!(first.0.progress().levels.len(), 1);
    }

    #[test]
    fn two_games_keep_their_unsaved_work_apart() {
        let temporary = Temporary::new("slots");
        let folder = &temporary.0.folder;
        let unsaved = |title: &str| Unsaved {
            file: None,
            level: Level::empty(title, ""),
        };
        let first = Store::new(folder.clone()).claim();
        assert!(first.keep_unsaved(&unsaved("One")));
        let second = Store::new(folder.clone()).claim();
        assert_eq!(second.unsaved(), None);
        assert!(second.keep_unsaved(&unsaved("Two")));
        assert_eq!(first.unsaved(), Some(unsaved("One")));
        first.forget_unsaved();
        drop((first, second));
        // Work of a game that is gone comes back.
        let third = Store::new(folder.clone()).claim();
        assert_eq!(third.unsaved(), Some(unsaved("Two")));
    }

    #[test]
    fn the_command_line_does_not_change_the_settings() {
        let temporary = Temporary::new("overrides");
        let store = &temporary.0;
        let players = Settings {
            quality: Detail::High,
            fullscreen: true,
            music: 0.7,
            ..Settings::default()
        };
        store.save_settings(&players);
        let mut used = store.settings();
        assert_eq!(used, players);
        (used.quality, used.fullscreen) = (Detail::Low, false);
        store.use_settings(&used);
        used.music = 0.3;
        store.save_settings(&used);
        let music = Settings {
            music: 0.3,
            ..players
        };
        assert_eq!(Store::new(store.folder.clone()).settings(), music);
        // The player's own changes count, there and back.
        for quality in [Detail::Medium, Detail::Low] {
            used.quality = quality;
            store.save_settings(&used);
            let read = Store::new(store.folder.clone()).settings();
            assert_eq!((read.quality, read.fullscreen), (quality, true));
        }
    }

    #[test]
    fn failures_are_noticed_and_leave_nothing_behind() {
        let temporary = Temporary::new("failures");
        let folder = temporary.0.folder.clone().unwrap();
        // A file cannot take the place of a folder.
        std::fs::create_dir_all(folder.join("unsaved.json/x")).unwrap();
        let unsaved = Unsaved {
            file: None,
            level: Level::empty("One", ""),
        };
        assert!(!temporary.0.keep_unsaved(&unsaved));
        assert!(temporary.0.take_trouble().is_some());
        assert_eq!(temporary.0.take_trouble(), None);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder.join("unsaved.json")).unwrap();
        assert!(temporary.0.keep_unsaved(&unsaved));
        assert_eq!(temporary.0.take_trouble(), None);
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
