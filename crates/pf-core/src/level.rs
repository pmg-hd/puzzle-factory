//! The JSON level format.

use crate::edit::{self, LinkProblem};
use crate::math::{rotate, unit_deg};
use crate::part::{PartId, PartKind};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Current value of [`Level::format`].
pub const FORMAT_VERSION: u32 = 1;

/// Limits that keep shared levels playable on any device.
pub const MAX_PARTS: usize = 400;
pub const MAX_LINKS: usize = 400;
pub const MAX_GOALS: usize = 20;
pub const MAX_TRANSLATIONS: usize = 20;
pub const MIN_ROOM: Vec2 = Vec2::new(6.0, 4.0);
pub const MAX_ROOM: Vec2 = Vec2::new(80.0, 45.0);
pub const MAX_GRAVITY: f32 = 30.0;
/// Largest accepted level file in bytes.
pub const MAX_JSON_BYTES: usize = 2 << 20;

/// A part as positioned in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub id: PartId,
    pub kind: PartKind,
    /// Centre of the bounding box.
    pub pos: Vec2,
    /// Counter-clockwise rotation in degrees.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
    /// Length of resizable parts; 0 selects the default.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub length: f32,
}

impl Placed {
    pub fn new(id: u32, kind: PartKind, x: f32, y: f32) -> Self {
        Self {
            id: PartId(id),
            kind,
            pos: Vec2::new(x, y),
            angle: 0.0,
            flip: false,
            length: 0.0,
        }
    }

    pub fn angled(mut self, degrees: f32) -> Self {
        self.angle = degrees;
        self
    }

    pub fn flipped(mut self) -> Self {
        self.flip = true;
        self
    }

    pub fn with_length(mut self, length: f32) -> Self {
        self.length = length;
        self
    }

    /// Bounding box size in the local frame.
    pub fn size(&self) -> Vec2 {
        self.kind.size_for(self.length)
    }

    /// Maps a point of the local frame to the world.
    pub fn to_world(&self, local: Vec2) -> Vec2 {
        let local = if self.flip {
            Vec2::new(-local.x, local.y)
        } else {
            local
        };
        self.pos + rotate(unit_deg(self.angle), local)
    }

    /// World position of a socket, or `None` if the index does not exist.
    pub fn socket_pos(&self, socket: u8) -> Option<Vec2> {
        let def = self.kind.def();
        let mut local = def.sockets.get(socket as usize)?.pos;
        local.x *= self.size().x / def.size.x;
        Some(self.to_world(local))
    }
}

/// One end of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SocketRef {
    pub part: PartId,
    /// Index into [`crate::part::PartDef::sockets`].
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub socket: u8,
}

impl SocketRef {
    pub fn new(part: u32, socket: u8) -> Self {
        Self {
            part: PartId(part),
            socket,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// Connects two `Rope` sockets, optionally through `RopeGuide` sockets.
    Rope,
    /// Connects two `Shaft` sockets, which then turn the same way.
    Belt,
    /// Connects a `PowerOut` socket (`a`) to a `PowerIn` socket (`b`).
    Wire,
}

/// A rope, drive belt or electric wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub kind: LinkKind,
    pub a: SocketRef,
    pub b: SocketRef,
    /// Rope guides between `a` and `b`, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<SocketRef>,
}

/// Parts and links; what the player builds and what a level starts with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    #[serde(default)]
    pub parts: Vec<Placed>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
}

impl Machine {
    pub fn part(&self, id: PartId) -> Option<&Placed> {
        self.parts.iter().find(|p| p.id == id)
    }

    pub fn part_mut(&mut self, id: PartId) -> Option<&mut Placed> {
        self.parts.iter_mut().find(|p| p.id == id)
    }

    /// The parts and links of `self` followed by those of `other`, so that
    /// link indices of `self` stay valid.
    pub fn merged(&self, other: &Machine) -> Machine {
        Machine {
            parts: self.parts.iter().chain(&other.parts).copied().collect(),
            links: self.links.iter().chain(&other.links).cloned().collect(),
        }
    }

    /// An id larger than all ids in use.
    pub fn next_id(&self) -> PartId {
        let max = self.parts.iter().map(|p| p.id.0).max();
        match max.map_or(Some(1), |id| id.checked_add(1)) {
            Some(id) => PartId(id),
            // A hostile level used the largest id: look for a gap instead.
            None => {
                let used: BTreeSet<u32> = self.parts.iter().map(|p| p.id.0).collect();
                PartId((1..).find(|id| !used.contains(id)).unwrap_or_default())
            }
        }
    }

    /// Removes a part and every link attached to it.
    pub fn remove_part(&mut self, id: PartId) -> Option<Placed> {
        let index = self.parts.iter().position(|p| p.id == id)?;
        self.links.retain(|link| !link.touches(id));
        Some(self.parts.remove(index))
    }
}

impl Link {
    /// Whether the link is attached to or runs through the part.
    pub fn touches(&self, id: PartId) -> bool {
        self.a.part == id || self.b.part == id || self.via.iter().any(|s| s.part == id)
    }
}

/// Something the player can take from the parts bin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StockKind {
    Part(PartKind),
    Link(LinkKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockItem {
    pub item: StockKind,
    pub count: u32,
}

/// A condition the player must achieve. Once met, a goal stays met until the
/// machine is reset. A level is solved when all its goals are met.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Goal {
    /// `part` rests inside `container` (a basket or bucket).
    Inside { part: PartId, container: PartId },
    /// At least `count` parts of `kind` are inside `container` at once.
    Collect {
        kind: PartKind,
        count: u32,
        container: PartId,
    },
    /// `part` does its thing: lamp or flashlight lit, bell rung, motor, fan,
    /// gear or conveyor turning, button pressed, switch on, fuse lit, mouse
    /// running, glove or scissors fired.
    Activate { part: PartId },
    /// `part` no longer exists: balloon popped, wall blown up, rocket burst.
    Destroy { part: PartId },
    /// The centre of `part` enters an axis-aligned area.
    Reach { part: PartId, min: Vec2, max: Vec2 },
}

impl Goal {
    /// Whether [`Goal::Activate`] can be achieved with this kind of part.
    pub fn can_activate(kind: PartKind) -> bool {
        use PartKind::*;
        matches!(
            kind,
            Trampoline
                | Conveyor
                | SmallGear
                | LargeGear
                | Motor
                | HamsterWheel
                | Windmill
                | Generator
                | Switch
                | Button
                | SolarPanel
                | Fan
                | Lamp
                | Flashlight
                | Dynamite
                | Rocket
                | Cannon
                | Scissors
                | BoxingGlove
                | ToyMouse
                | Bell
        )
    }

    /// Whether [`Goal::Destroy`] can be achieved with this kind of part.
    pub fn can_destroy(kind: PartKind) -> bool {
        use PartKind::*;
        matches!(
            kind,
            Balloon | WoodPlank | BrickWall | Crate | Domino | Dynamite | Rocket
        )
    }

    /// Whether things can be collected in this kind of part.
    pub fn is_container(kind: PartKind) -> bool {
        matches!(kind, PartKind::Basket | PartKind::Bucket)
    }

    fn check(&self, machine: &Machine) -> Result<(), String> {
        let find = |id: PartId| {
            machine
                .part(id)
                .ok_or_else(|| format!("refers to part {}, which does not exist", id.0))
        };
        let container = |id: PartId| match find(id)?.kind {
            kind if Self::is_container(kind) => Ok(()),
            kind => Err(format!("{} cannot hold anything", kind.def().name)),
        };
        let movable = |id: PartId| match find(id)?.kind {
            kind if kind.def().dynamic => Ok(()),
            kind => Err(format!("{} never moves", kind.def().name)),
        };
        match self {
            Goal::Inside { part, container: c } => {
                if part == c {
                    return Err("puts a part inside itself".into());
                }
                movable(*part).and_then(|()| container(*c))
            }
            Goal::Collect {
                kind,
                count,
                container: c,
            } => {
                if !kind.def().dynamic {
                    return Err(format!("{} never moves", kind.def().name));
                }
                if !(1..=100).contains(count) {
                    return Err(format!("asks for {count} parts"));
                }
                container(*c)
            }
            Goal::Activate { part } => match find(*part)?.kind {
                kind if Self::can_activate(kind) => Ok(()),
                kind => Err(format!("{} cannot be activated", kind.def().name)),
            },
            Goal::Destroy { part } => match find(*part)?.kind {
                kind if Self::can_destroy(kind) => Ok(()),
                kind => Err(format!("{} cannot be destroyed", kind.def().name)),
            },
            Goal::Reach { part, min, max } => {
                if !(min.is_finite() && max.is_finite() && min.cmplt(*max).all()) {
                    return Err("has an empty target area".into());
                }
                movable(*part)
            }
        }
    }
}

/// Look of the workshop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Warm wooden workshop.
    #[default]
    Workshop,
    /// Bright whitewashed brick loft.
    Loft,
    /// Industrial concrete factory hall.
    Factory,
    /// Dim attic at night, lit mostly by the machine's own lights.
    Night,
}

impl Theme {
    pub const ALL: [Theme; 4] = [Theme::Workshop, Theme::Loft, Theme::Factory, Theme::Night];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Room {
    /// The playable area spans `0..width` by `0..height` metres and is closed
    /// by a floor, two walls and a ceiling.
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub theme: Theme,
    /// Downward acceleration in m/s².
    #[serde(default = "default_gravity")]
    pub gravity: f32,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            width: 20.0,
            height: 11.25,
            theme: Theme::Workshop,
            gravity: default_gravity(),
        }
    }
}

/// The words of a level in one language.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelText {
    pub title: String,
    pub objective: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

/// A complete puzzle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub format: u32,
    pub title: String,
    #[serde(default)]
    pub author: String,
    /// What the player has to achieve, in plain words.
    pub objective: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
    /// The same texts in other languages, by language code such as `es`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub translations: BTreeMap<String, LevelText>,
    #[serde(default)]
    pub room: Room,
    /// Fixed parts and links that the player cannot change.
    pub machine: Machine,
    /// What the player can add.
    #[serde(default)]
    pub stock: Vec<StockItem>,
    pub goals: Vec<Goal>,
    /// Reference solution: the parts and links the player would add. Part ids
    /// must not clash with those in `machine`; links may refer to both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solution: Option<Machine>,
}

impl Level {
    pub fn empty(title: impl Into<String>, author: impl Into<String>) -> Self {
        Self {
            format: FORMAT_VERSION,
            title: title.into(),
            author: author.into(),
            objective: String::new(),
            hint: String::new(),
            translations: BTreeMap::new(),
            room: Room::default(),
            machine: Machine::default(),
            stock: Vec::new(),
            goals: Vec::new(),
            solution: None,
        }
    }

    /// Title, objective and hint in a language, or as the author wrote them
    /// when there is no translation.
    pub fn text(&self, language: &str) -> LevelText {
        self.translations
            .get(language)
            .cloned()
            .unwrap_or_else(|| LevelText {
                title: self.title.clone(),
                objective: self.objective.clone(),
                hint: self.hint.clone(),
            })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("levels always serialize")
    }

    /// Reads a level file. The result is well-formed but not necessarily
    /// sensible: use [`Level::validate`] before playing levels from others.
    pub fn from_json(text: &str) -> Result<Level, LevelError> {
        /// Reads only the version, so that files from newer releases give a
        /// better message than a complaint about unknown content.
        #[derive(Deserialize)]
        struct Header {
            format: Option<u32>,
        }
        if text.len() > MAX_JSON_BYTES {
            return Err(LevelError::TooLarge);
        }
        let text = text.trim_start_matches('\u{feff}');
        let header: Header = serde_json::from_str(text).map_err(LevelError::from_serde)?;
        match header.format {
            None => return Err(LevelError::NotALevel),
            Some(FORMAT_VERSION) => {}
            Some(version) => return Err(LevelError::UnsupportedFormat(version)),
        }
        serde_json::from_str(text).map_err(LevelError::from_serde)
    }

    /// The level's own machine plus the reference solution.
    pub fn solved_machine(&self) -> Machine {
        self.solution
            .as_ref()
            .map_or_else(|| self.machine.clone(), |s| self.machine.merged(s))
    }

    /// Everything that is wrong with the level, in plain words; empty when
    /// it is fine. Never panics, whatever the file contained.
    pub fn validate(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.format != FORMAT_VERSION {
            problems.push(LevelError::UnsupportedFormat(self.format).to_string());
        }
        if self.title.trim().is_empty() {
            problems.push("The level has no title".into());
        }
        for (what, text, max) in [
            ("title", &self.title, 80),
            ("author", &self.author, 80),
            ("objective", &self.objective, 500),
            ("hint", &self.hint, 500),
        ] {
            if text.chars().count() > max {
                problems.push(format!("The {what} is longer than {max} characters"));
            }
        }

        if self.translations.len() > MAX_TRANSLATIONS {
            problems.push(format!(
                "There are more than {MAX_TRANSLATIONS} translations"
            ));
        }
        for (language, text) in self.translations.iter().take(MAX_TRANSLATIONS) {
            let lengths = [(&text.title, 80), (&text.objective, 500), (&text.hint, 500)];
            if lengths.iter().any(|(t, max)| t.chars().count() > *max) {
                problems.push(format!("The translation {language:?} is too long"));
            }
        }

        let room = &self.room;
        let size = Vec2::new(room.width, room.height);
        // Comparisons are written so that NaN fails them.
        if !(size.cmpge(MIN_ROOM).all() && size.cmple(MAX_ROOM).all()) {
            problems.push(format!(
                "The room must be between {} x {} m and {} x {} m",
                MIN_ROOM.x, MIN_ROOM.y, MAX_ROOM.x, MAX_ROOM.y
            ));
        }
        if !(0.0..=MAX_GRAVITY).contains(&room.gravity) {
            problems.push(format!("Gravity must be between 0 and {MAX_GRAVITY} m/s²"));
        }

        let all = self.solved_machine();
        // Pairwise checks would take too long on absurdly large machines.
        for (what, count, max) in [
            ("parts", all.parts.len(), MAX_PARTS),
            ("links", all.links.len(), MAX_LINKS),
            ("goals", self.goals.len(), MAX_GOALS),
            ("kinds of parts in the bin", self.stock.len(), 100),
        ] {
            if count > max {
                problems.push(format!("There are {count} {what}; the maximum is {max}"));
                return problems;
            }
        }
        check_parts(&all, room, &mut problems);
        for (index, link) in all.links.iter().enumerate() {
            if let Err(problem) = edit::check_link(&all, &all.links[..index], link) {
                let what = match link.kind {
                    LinkKind::Rope => "rope",
                    LinkKind::Belt => "belt",
                    LinkKind::Wire => "wire",
                };
                let (a, b) = (link.a.part.0, link.b.part.0);
                let why = match problem {
                    LinkProblem::Missing => "a part or socket does not exist".into(),
                    LinkProblem::WrongSocket => "it does not fit those sockets".into(),
                    LinkProblem::SocketInUse => "a socket is already in use".into(),
                    other => other.to_string().to_lowercase(),
                };
                problems.push(format!(
                    "The {what} from part {a} to part {b} is invalid: {why}"
                ));
            }
        }
        for link in &self.machine.links {
            if [link.a, link.b]
                .iter()
                .any(|s| self.machine.part(s.part).is_none())
            {
                problems.push("A fixed link is attached to a part of the solution".into());
            }
        }

        if self.goals.is_empty() {
            problems.push("The level has no goals".into());
        }
        for (index, goal) in self.goals.iter().enumerate() {
            // Goals must make sense before the player adds anything.
            if let Err(why) = goal.check(&self.machine) {
                problems.push(format!("Goal {} {why}", index + 1));
            }
        }
        self.check_stock(&mut problems);
        problems
    }

    fn check_stock(&self, problems: &mut Vec<String>) {
        for (index, stock) in self.stock.iter().enumerate() {
            let name = stock_name(stock.item);
            if stock.count > 99 {
                problems.push(format!("There are {} of {name} in the bin", stock.count));
            }
            if self.stock[..index]
                .iter()
                .any(|other| other.item == stock.item)
            {
                problems.push(format!("{name} is listed twice in the bin"));
            }
        }
        let Some(solution) = &self.solution else {
            return;
        };
        let mut used: Vec<(StockKind, u32)> = Vec::new();
        let items = solution.parts.iter().map(|p| StockKind::Part(p.kind));
        for item in items.chain(solution.links.iter().map(|l| StockKind::Link(l.kind))) {
            match used.iter_mut().find(|(other, _)| *other == item) {
                Some((_, count)) => *count += 1,
                None => used.push((item, 1)),
            }
        }
        for (item, count) in used {
            let available = self
                .stock
                .iter()
                .filter(|s| s.item == item)
                .fold(0u32, |n, s| n.saturating_add(s.count));
            if count > available {
                let name = stock_name(item);
                problems.push(format!(
                    "The solution uses {count} of {name} but the bin has {available}"
                ));
            }
        }
    }
}

fn stock_name(item: StockKind) -> &'static str {
    match item {
        StockKind::Part(kind) => kind.def().name,
        StockKind::Link(LinkKind::Rope) => "Rope",
        StockKind::Link(LinkKind::Belt) => "Drive Belt",
        StockKind::Link(LinkKind::Wire) => "Wire",
    }
}

fn check_parts(machine: &Machine, room: &Room, problems: &mut Vec<String>) {
    let mut ids = BTreeSet::new();
    let mut sound = Vec::new();
    for part in &machine.parts {
        let name = format!("{} (part {})", part.kind.def().name, part.id.0);
        if !ids.insert(part.id) {
            problems.push(format!("{name}: the id is used more than once"));
        }
        if !(part.pos.is_finite() && part.angle.is_finite() && part.length.is_finite()) {
            problems.push(format!("{name} has an invalid position, angle or length"));
            continue;
        }
        let def = part.kind.def();
        match def.resize {
            Some(r) if part.length != 0.0 && !(r.min..=r.max).contains(&part.length) => {
                problems.push(format!("{name} must be {} to {} m long", r.min, r.max));
                continue;
            }
            None if part.length != 0.0 => {
                problems.push(format!("{name} cannot be resized"));
                continue;
            }
            _ => {}
        }
        if def.rotate_step == 0.0 && part.angle != 0.0 {
            problems.push(format!("{name} cannot be rotated"));
        }
        if part.flip && !def.can_flip {
            problems.push(format!("{name} cannot be flipped"));
        }
        if !edit::fits_room(part, room) {
            problems.push(format!("{name} is outside the room"));
            continue;
        }
        sound.push((part, name));
    }
    for (i, (a, name_a)) in sound.iter().enumerate() {
        for (b, name_b) in &sound[i + 1..] {
            if edit::overlaps(a, b) {
                problems.push(format!("{name_a} overlaps {name_b}"));
            }
        }
    }
}

/// Why a level file could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LevelError {
    TooLarge,
    /// The file has no format version.
    NotALevel,
    /// Made by a newer release of the game.
    UnsupportedFormat(u32),
    /// Not valid JSON, or a value has the wrong type.
    Malformed {
        line: usize,
        column: usize,
        message: String,
    },
}

impl LevelError {
    fn from_serde(error: serde_json::Error) -> Self {
        let full = error.to_string();
        // The position is reported separately.
        let message = full.split(" at line ").next().unwrap_or(&full).to_owned();
        LevelError::Malformed {
            line: error.line(),
            column: error.column(),
            message,
        }
    }
}

impl fmt::Display for LevelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LevelError::TooLarge => write!(f, "The file is too large to be a level"),
            LevelError::NotALevel => write!(f, "The file is not a Puzzle Factory level"),
            LevelError::UnsupportedFormat(version) if *version > FORMAT_VERSION => write!(
                f,
                "The level uses format {version}, but this version of the game only reads format \
                 {FORMAT_VERSION}. Please update the game"
            ),
            LevelError::UnsupportedFormat(version) => {
                write!(f, "Unknown level format {version}")
            }
            LevelError::Malformed {
                line,
                column,
                message,
            } => {
                write!(
                    f,
                    "The level file is damaged at line {line}, column {column}: {message}"
                )
            }
        }
    }
}

impl std::error::Error for LevelError {}

fn default_gravity() -> f32 {
    9.81
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_zero_u8(value: &u8) -> bool {
    *value == 0
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Level {
        let mut level = Level::empty("Test", "Someone");
        level.machine.parts = vec![
            Placed::new(1, PartKind::TennisBall, 3.0, 5.0),
            Placed::new(2, PartKind::Basket, 10.0, 0.55),
        ];
        level.goals = vec![Goal::Inside {
            part: PartId(1),
            container: PartId(2),
        }];
        level.stock = vec![StockItem {
            item: StockKind::Part(PartKind::WoodPlank),
            count: 1,
        }];
        level.solution = Some(Machine {
            parts: vec![Placed::new(3, PartKind::WoodPlank, 4.0, 3.0).angled(-15.0)],
            links: vec![],
        });
        level
    }

    #[track_caller]
    fn complains(level: &Level, about: &str) {
        let problems = level.validate();
        assert!(problems.iter().any(|p| p.contains(about)), "{problems:?}");
    }

    #[test]
    fn round_trip() {
        let level = sample();
        assert_eq!(level.validate(), Vec::<String>::new());
        assert_eq!(Level::from_json(&level.to_json()), Ok(level));
    }

    #[test]
    fn reading_errors_are_friendly() {
        let error = |text: &str| Level::from_json(text).unwrap_err();
        assert_eq!(error("{}"), LevelError::NotALevel);
        assert_eq!(
            error(r#"{"format": 99}"#),
            LevelError::UnsupportedFormat(99)
        );
        assert!(
            error(r#"{"format": 99}"#)
                .to_string()
                .contains("update the game")
        );
        assert!(matches!(
            error("{\n!"),
            LevelError::Malformed { line: 2, .. }
        ));
        assert_eq!(error(&" ".repeat(MAX_JSON_BYTES + 1)), LevelError::TooLarge);
        let unknown = sample().to_json().replace("tennis_ball", "warp_drive");
        assert!(error(&unknown).to_string().contains("warp_drive"));
        // Deeply nested input must not overflow the stack.
        assert!(matches!(
            error(&"[".repeat(100_000)),
            LevelError::Malformed { .. }
        ));
    }

    #[test]
    fn validation_finds_problems() {
        let with = |change: &dyn Fn(&mut Level)| {
            let mut level = sample();
            change(&mut level);
            level
        };
        complains(&with(&|l| l.goals.clear()), "no goals");
        complains(
            &with(&|l| l.machine.parts[1].id = PartId(1)),
            "more than once",
        );
        complains(
            &with(&|l| l.solution.as_mut().unwrap().parts[0].id = PartId(1)),
            "more than once",
        );
        complains(
            &with(&|l| l.machine.parts[0].pos.x = -3.0),
            "outside the room",
        );
        complains(
            &with(&|l| l.machine.parts[0].pos.x = f32::NAN),
            "invalid position",
        );
        complains(
            &with(&|l| l.machine.parts[0].length = 1e30),
            "cannot be resized",
        );
        complains(
            &with(&|l| l.machine.parts[0].pos = Vec2::new(4.0, 3.1)),
            "overlaps",
        );
        complains(
            &with(&|l| l.solution.as_mut().unwrap().parts[0].length = 50.0),
            "long",
        );
        complains(&with(&|l| l.room.width = f32::INFINITY), "The room must be");
        complains(&with(&|l| l.room.gravity = -1.0), "Gravity");
        complains(&with(&|l| l.stock.clear()), "The solution uses");
        complains(
            &with(&|l| l.goals[0] = Goal::Destroy { part: PartId(1) }),
            "cannot be destroyed",
        );
        complains(
            &with(&|l| l.goals[0] = Goal::Activate { part: PartId(9) }),
            "does not exist",
        );
        complains(
            &with(&|l| {
                l.machine.links.push(Link {
                    kind: LinkKind::Rope,
                    a: SocketRef::new(1, 0),
                    b: SocketRef::new(2, 3),
                    via: vec![],
                });
            }),
            "The rope from part 1 to part 2",
        );
        complains(
            &with(&|l| {
                let part = l.machine.parts[0];
                l.machine.parts.extend((0..1000).map(|i| Placed {
                    id: PartId(i + 50),
                    ..part
                }));
            }),
            "maximum",
        );
    }

    #[test]
    fn machine_helpers() {
        let level = sample();
        let mut all = level.solved_machine();
        assert_eq!(all.parts.len(), 3);
        assert_eq!(all.next_id(), PartId(4));
        assert_eq!(Machine::default().next_id(), PartId(1));
        all.parts[0].id = PartId(u32::MAX);
        assert_eq!(all.next_id(), PartId(1));
        assert!(all.remove_part(PartId(3)).is_some() && all.remove_part(PartId(3)).is_none());
    }
}
