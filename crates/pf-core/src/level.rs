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
/// Different items in the parts bin, and how many of each.
pub const MAX_STOCK: usize = 100;
pub const MAX_STOCK_COUNT: u32 = 99;
/// Largest number of parts that a goal can ask to collect.
pub const MAX_COLLECT: u32 = 100;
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

    /// Actual length of resizable parts, which is the height of upright ones.
    /// The width of all others.
    pub fn extent(&self) -> f32 {
        self.kind.extent_for(self.length)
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
        if self.kind.is_upright() {
            local.y -= 0.5 * (self.size().y - def.size.y);
        } else {
            local.x *= self.size().x / def.size.x;
        }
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

    /// How many of each item the machine consists of, in order of appearance.
    pub fn items(&self) -> Vec<(StockKind, u32)> {
        let mut items: Vec<(StockKind, u32)> = Vec::new();
        let parts = self.parts.iter().map(|p| StockKind::Part(p.kind));
        for item in parts.chain(self.links.iter().map(|l| StockKind::Link(l.kind))) {
            match items.iter_mut().find(|(other, _)| *other == item) {
                Some((_, count)) => *count += 1,
                None => items.push((item, 1)),
            }
        }
        items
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
                | Lift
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
                | Electromagnet
                | Timer
                | Dynamite
                | Rocket
                | Cannon
                | Scissors
                | BoxingGlove
                | ToyMouse
                | RobotCat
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

    /// Whether the goal makes sense with the parts of a machine.
    pub fn check(&self, machine: &Machine) -> Result<(), GoalProblem> {
        let find = |id: PartId| machine.part(id).ok_or(GoalProblem::MissingPart(id));
        let container = |id: PartId| match find(id)?.kind {
            kind if Self::is_container(kind) => Ok(()),
            kind => Err(GoalProblem::NotAContainer(kind)),
        };
        let movable = |id: PartId| match find(id)?.kind {
            kind if kind.def().dynamic => Ok(()),
            kind => Err(GoalProblem::NeverMoves(kind)),
        };
        match self {
            Goal::Inside { part, container: c } => {
                if part == c {
                    return Err(GoalProblem::InsideItself);
                }
                movable(*part).and_then(|()| container(*c))
            }
            Goal::Collect {
                kind,
                count,
                container: c,
            } => {
                if !kind.def().dynamic {
                    return Err(GoalProblem::NeverMoves(*kind));
                }
                if !(1..=MAX_COLLECT).contains(count) {
                    return Err(GoalProblem::BadCount(*count));
                }
                container(*c)
            }
            Goal::Activate { part } => match find(*part)?.kind {
                kind if Self::can_activate(kind) => Ok(()),
                kind => Err(GoalProblem::CannotActivate(kind)),
            },
            Goal::Destroy { part } => match find(*part)?.kind {
                kind if Self::can_destroy(kind) => Ok(()),
                kind => Err(GoalProblem::CannotDestroy(kind)),
            },
            Goal::Reach { part, min, max } => {
                if !(is_near(*min) && is_near(*max) && min.cmplt(*max).all()) {
                    return Err(GoalProblem::EmptyArea);
                }
                movable(*part)
            }
        }
    }

    /// The parts that the goal is about, the one that moves first.
    pub fn parts(&self) -> impl Iterator<Item = PartId> {
        let (first, second) = match *self {
            Goal::Inside { part, container } => (part, Some(container)),
            Goal::Collect { container, .. } => (container, None),
            Goal::Activate { part } | Goal::Destroy { part } | Goal::Reach { part, .. } => {
                (part, None)
            }
        };
        std::iter::once(first).chain(second)
    }
}

/// Why a goal cannot be achieved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalProblem {
    MissingPart(PartId),
    InsideItself,
    NotAContainer(PartKind),
    NeverMoves(PartKind),
    CannotActivate(PartKind),
    CannotDestroy(PartKind),
    BadCount(u32),
    /// The area has no size, or lies where no room reaches.
    EmptyArea,
}

impl fmt::Display for GoalProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GoalProblem::MissingPart(id) => {
                write!(f, "refers to part {}, which does not exist", id.0)
            }
            GoalProblem::InsideItself => write!(f, "puts a part inside itself"),
            GoalProblem::NotAContainer(kind) => write!(f, "{} cannot hold anything", kind.def().id),
            GoalProblem::NeverMoves(kind) => write!(f, "{} never moves", kind.def().id),
            GoalProblem::CannotActivate(kind) => {
                write!(f, "{} cannot be activated", kind.def().id)
            }
            GoalProblem::CannotDestroy(kind) => {
                write!(f, "{} cannot be destroyed", kind.def().id)
            }
            GoalProblem::BadCount(count) => write!(f, "asks for {count} parts"),
            GoalProblem::EmptyArea => write!(f, "has an empty or unreachable target area"),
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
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

    /// The words in a language (`en`, `es`, ...). What was not translated is
    /// taken from the texts of the level itself.
    pub fn text(&self, language: &str) -> LevelText {
        let translated = self.translations.get(language);
        let pick = |own: &String, get: fn(&LevelText) -> &String| {
            let text = translated.map(get);
            text.filter(|t| !t.trim().is_empty()).unwrap_or(own).clone()
        };
        LevelText {
            title: pick(&self.title, |t| &t.title),
            objective: pick(&self.objective, |t| &t.objective),
            hint: pick(&self.hint, |t| &t.hint),
        }
    }

    /// Changes the title in every language.
    pub fn rename(&mut self, title: String) {
        self.title = title;
        for text in self.translations.values_mut() {
            text.title.clear();
        }
        self.translations.retain(|_, t| *t != LevelText::default());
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

    /// Everything that is wrong with the level; empty when it is fine. Never
    /// panics, whatever the file contained.
    pub fn validate(&self) -> Vec<LevelProblem> {
        let mut problems = Vec::new();
        if self.format != FORMAT_VERSION {
            problems.push(LevelProblem::UnsupportedFormat(self.format));
        }
        if self.title.trim().is_empty() {
            problems.push(LevelProblem::NoTitle);
        }
        for (what, text) in [
            (TextField::Title, &self.title),
            (TextField::Author, &self.author),
            (TextField::Objective, &self.objective),
            (TextField::Hint, &self.hint),
        ] {
            if text.chars().count() > what.max_chars() {
                problems.push(LevelProblem::TextTooLong(what));
            }
        }

        if self.translations.len() > MAX_TRANSLATIONS {
            problems.push(LevelProblem::TooManyTranslations);
        }
        for (language, text) in self.translations.iter().take(MAX_TRANSLATIONS) {
            let too_long = [
                (TextField::Title, &text.title),
                (TextField::Objective, &text.objective),
                (TextField::Hint, &text.hint),
            ]
            .iter()
            .any(|(what, t)| t.chars().count() > what.max_chars());
            if too_long {
                problems.push(LevelProblem::TranslationTooLong(language.clone()));
            }
        }

        let room = &self.room;
        let size = Vec2::new(room.width, room.height);
        // Comparisons are written so that NaN fails them.
        if !(size.cmpge(MIN_ROOM).all() && size.cmple(MAX_ROOM).all()) {
            problems.push(LevelProblem::BadRoomSize);
        }
        if !(0.0..=MAX_GRAVITY).contains(&room.gravity) {
            problems.push(LevelProblem::BadGravity);
        }

        let all = self.solved_machine();
        // Pairwise checks would take too long on absurdly large machines.
        for (what, count, max) in [
            (Countable::Parts, all.parts.len(), MAX_PARTS),
            (Countable::Links, all.links.len(), MAX_LINKS),
            (Countable::Goals, self.goals.len(), MAX_GOALS),
            (Countable::Stock, self.stock.len(), MAX_STOCK),
        ] {
            if count > max {
                problems.push(LevelProblem::TooMany { what, count, max });
                return problems;
            }
        }
        check_parts(&all, room, &mut problems);
        for (index, link) in all.links.iter().enumerate() {
            if let Err(problem) = edit::check_link(&all, &all.links[..index], link) {
                problems.push(LevelProblem::Link {
                    kind: link.kind,
                    from: link.a.part,
                    to: link.b.part,
                    problem,
                });
            }
        }
        for link in &self.machine.links {
            if [link.a, link.b]
                .iter()
                .chain(&link.via)
                .any(|s| self.machine.part(s.part).is_none())
            {
                problems.push(LevelProblem::FixedLinkOnSolution);
            }
        }

        if self.goals.is_empty() {
            problems.push(LevelProblem::NoGoals);
        }
        for (index, goal) in self.goals.iter().enumerate() {
            // Goals must make sense before the player adds anything.
            if let Err(problem) = goal.check(&self.machine) {
                problems.push(LevelProblem::Goal { index, problem });
            }
        }
        self.check_stock(&mut problems);
        problems
    }

    fn check_stock(&self, problems: &mut Vec<LevelProblem>) {
        for (index, stock) in self.stock.iter().enumerate() {
            let item = stock.item;
            if stock.count > MAX_STOCK_COUNT {
                problems.push(LevelProblem::TooMuchStock {
                    item,
                    count: stock.count,
                });
            }
            if self.stock[..index].iter().any(|other| other.item == item) {
                problems.push(LevelProblem::StockListedTwice(item));
            }
        }
        let Some(solution) = &self.solution else {
            return;
        };
        for (item, needed) in solution.items() {
            let available = self
                .stock
                .iter()
                .filter(|s| s.item == item)
                .fold(0u32, |n, s| n.saturating_add(s.count));
            if needed > available {
                problems.push(LevelProblem::StockTooSmall {
                    item,
                    needed,
                    available,
                });
            }
        }
    }
}

/// The texts of a level that have a maximum length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextField {
    Title,
    Author,
    Objective,
    Hint,
}

impl TextField {
    pub fn max_chars(self) -> usize {
        match self {
            TextField::Title | TextField::Author => 80,
            TextField::Objective | TextField::Hint => 500,
        }
    }
}

/// Things a level can have too many of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Countable {
    Parts,
    Links,
    Goals,
    /// Different items in the parts bin.
    Stock,
}

/// Something that is wrong with a single part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PartProblem {
    DuplicateId,
    /// Position, angle or length is not a finite number, or the position is
    /// where no room reaches.
    NotFinite,
    BadLength {
        min: f32,
        max: f32,
    },
    CannotResize,
    CannotTurn,
    CannotFlip,
    OutsideRoom,
    Overlaps {
        kind: PartKind,
        id: PartId,
    },
}

/// Something that is wrong with a level. The `Display` texts are for tools
/// and logs; the game has its own, translated words.
#[derive(Clone, Debug, PartialEq)]
pub enum LevelProblem {
    UnsupportedFormat(u32),
    NoTitle,
    TextTooLong(TextField),
    TooManyTranslations,
    /// The language code.
    TranslationTooLong(String),
    BadRoomSize,
    BadGravity,
    TooMany {
        what: Countable,
        count: usize,
        max: usize,
    },
    Part {
        kind: PartKind,
        id: PartId,
        problem: PartProblem,
    },
    Link {
        kind: LinkKind,
        from: PartId,
        to: PartId,
        problem: LinkProblem,
    },
    FixedLinkOnSolution,
    NoGoals,
    /// `index` is the position in [`Level::goals`].
    Goal {
        index: usize,
        problem: GoalProblem,
    },
    TooMuchStock {
        item: StockKind,
        count: u32,
    },
    StockListedTwice(StockKind),
    StockTooSmall {
        item: StockKind,
        needed: u32,
        available: u32,
    },
}

impl LevelProblem {
    /// Whether the level is damaged rather than unfinished. No editor
    /// produces such a level, and none should have to cope with it.
    pub fn is_damage(&self) -> bool {
        match self {
            LevelProblem::UnsupportedFormat(_)
            | LevelProblem::TooManyTranslations
            | LevelProblem::BadRoomSize
            | LevelProblem::BadGravity
            | LevelProblem::TooMany { .. } => true,
            LevelProblem::Part { problem, .. } => !matches!(
                problem,
                PartProblem::Overlaps { .. } | PartProblem::OutsideRoom
            ),
            LevelProblem::Link { problem, .. } => !matches!(problem, LinkProblem::TooLong { .. }),
            LevelProblem::Goal { problem, .. } => *problem == GoalProblem::EmptyArea,
            _ => false,
        }
    }
}

impl fmt::Display for LevelProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LevelProblem::UnsupportedFormat(version) => {
                write!(f, "{}", LevelError::UnsupportedFormat(*version))
            }
            LevelProblem::NoTitle => write!(f, "The level has no title"),
            LevelProblem::TextTooLong(what) => {
                let name = match what {
                    TextField::Title => "title",
                    TextField::Author => "author",
                    TextField::Objective => "objective",
                    TextField::Hint => "hint",
                };
                write!(
                    f,
                    "The {name} is longer than {} characters",
                    what.max_chars()
                )
            }
            LevelProblem::TooManyTranslations => {
                write!(f, "There are more than {MAX_TRANSLATIONS} translations")
            }
            LevelProblem::TranslationTooLong(language) => {
                write!(f, "The translation {language:?} is too long")
            }
            LevelProblem::BadRoomSize => write!(
                f,
                "The room must be between {} x {} m and {} x {} m",
                MIN_ROOM.x, MIN_ROOM.y, MAX_ROOM.x, MAX_ROOM.y
            ),
            LevelProblem::BadGravity => {
                write!(f, "Gravity must be between 0 and {MAX_GRAVITY} m/s²")
            }
            LevelProblem::TooMany { what, count, max } => {
                let what = match what {
                    Countable::Parts => "parts",
                    Countable::Links => "links",
                    Countable::Goals => "goals",
                    Countable::Stock => "kinds of parts in the bin",
                };
                write!(f, "There are {count} {what}; the maximum is {max}")
            }
            LevelProblem::Part { kind, id, problem } => {
                write!(f, "{} (part {})", kind.def().id, id.0)?;
                match problem {
                    PartProblem::DuplicateId => write!(f, ": the id is used more than once"),
                    PartProblem::NotFinite => {
                        write!(f, " has an invalid position, angle or length")
                    }
                    PartProblem::BadLength { min, max } => {
                        write!(f, " must be {min} to {max} m long")
                    }
                    PartProblem::CannotResize => write!(f, " cannot be resized"),
                    PartProblem::CannotTurn => write!(f, " cannot be rotated"),
                    PartProblem::CannotFlip => write!(f, " cannot be flipped"),
                    PartProblem::OutsideRoom => write!(f, " is outside the room"),
                    PartProblem::Overlaps { kind, id } => {
                        write!(f, " overlaps {} (part {})", kind.def().id, id.0)
                    }
                }
            }
            LevelProblem::Link {
                kind,
                from,
                to,
                problem,
            } => {
                let what = match kind {
                    LinkKind::Rope => "rope",
                    LinkKind::Belt => "belt",
                    LinkKind::Wire => "wire",
                };
                let why = match problem {
                    LinkProblem::Missing => "a part or socket does not exist".into(),
                    LinkProblem::WrongSocket => "it does not fit those sockets".into(),
                    LinkProblem::SocketInUse => "a socket is already in use".into(),
                    other => other.to_string().to_lowercase(),
                };
                let (from, to) = (from.0, to.0);
                write!(
                    f,
                    "The {what} from part {from} to part {to} is invalid: {why}"
                )
            }
            LevelProblem::FixedLinkOnSolution => {
                write!(f, "A fixed link is attached to a part of the solution")
            }
            LevelProblem::NoGoals => write!(f, "The level has no goals"),
            LevelProblem::Goal { index, problem } => write!(f, "Goal {} {problem}", index + 1),
            LevelProblem::TooMuchStock { item, count } => {
                write!(f, "There are {count} of {} in the bin", stock_name(*item))
            }
            LevelProblem::StockListedTwice(item) => {
                write!(f, "{} is listed twice in the bin", stock_name(*item))
            }
            LevelProblem::StockTooSmall {
                item,
                needed,
                available,
            } => write!(
                f,
                "The solution uses {needed} of {} but the bin has {available}",
                stock_name(*item)
            ),
        }
    }
}

fn stock_name(item: StockKind) -> &'static str {
    match item {
        StockKind::Part(kind) => kind.def().id,
        StockKind::Link(LinkKind::Rope) => "Rope",
        StockKind::Link(LinkKind::Belt) => "Drive Belt",
        StockKind::Link(LinkKind::Wire) => "Wire",
    }
}

/// Whether a point is inside or around the largest room. Numbers beyond that
/// are no slip of an author, and computing with them can take forever.
fn is_near(point: Vec2) -> bool {
    // Written so that NaN fails it.
    point.cmpge(-MAX_ROOM).all() && point.cmple(2.0 * MAX_ROOM).all()
}

fn check_parts(machine: &Machine, room: &Room, problems: &mut Vec<LevelProblem>) {
    let mut ids = BTreeSet::new();
    let mut sound = Vec::new();
    for part in &machine.parts {
        let mut report = |problem| {
            problems.push(LevelProblem::Part {
                kind: part.kind,
                id: part.id,
                problem,
            });
        };
        if !ids.insert(part.id) {
            report(PartProblem::DuplicateId);
        }
        if !(is_near(part.pos) && part.angle.is_finite() && part.length.is_finite()) {
            report(PartProblem::NotFinite);
            continue;
        }
        let def = part.kind.def();
        match def.resize {
            Some(r) if part.length != 0.0 && !(r.min..=r.max).contains(&part.length) => {
                report(PartProblem::BadLength {
                    min: r.min,
                    max: r.max,
                });
                continue;
            }
            None if part.length != 0.0 => {
                report(PartProblem::CannotResize);
                continue;
            }
            _ => {}
        }
        if def.rotate_step == 0.0 && part.angle != 0.0 {
            report(PartProblem::CannotTurn);
        }
        if part.flip && !def.can_flip {
            report(PartProblem::CannotFlip);
        }
        if !edit::fits_room(part, room) {
            report(PartProblem::OutsideRoom);
            continue;
        }
        sound.push(part);
    }
    for (i, a) in sound.iter().enumerate() {
        // One neighbour per part: with everything in a heap, all pairs would
        // make a list that nobody can read.
        if let Some(b) = sound[i + 1..].iter().find(|b| edit::overlaps(a, b)) {
            problems.push(LevelProblem::Part {
                kind: a.kind,
                id: a.id,
                problem: PartProblem::Overlaps {
                    kind: b.kind,
                    id: b.id,
                },
            });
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
        let found = problems.iter().any(|p| p.to_string().contains(about));
        assert!(found, "{problems:?}");
    }

    #[test]
    fn round_trip() {
        let level = sample();
        assert_eq!(level.validate(), []);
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
            &with(&|l| l.machine.parts[0].pos.x = 1e12),
            "invalid position",
        );
        for far in [1e3, 1e20, f32::MAX, f32::INFINITY] {
            let area = Goal::Reach {
                part: PartId(1),
                min: Vec2::splat(-far),
                max: Vec2::splat(far),
            };
            let level = with(&|l| l.goals[0] = area.clone());
            complains(&level, "target area");
            assert!(level.validate().iter().any(LevelProblem::is_damage));
        }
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
    fn unfinished_is_not_damaged() {
        let mut level = sample();
        level.goals.clear();
        level.title.clear();
        level.machine.parts[0].pos = Vec2::new(4.0, 3.1);
        assert_eq!(level.validate().len(), 3);
        assert!(!level.validate().iter().any(LevelProblem::is_damage));
        level.solution.as_mut().unwrap().parts[0].id = PartId(1);
        assert!(level.validate().iter().any(LevelProblem::is_damage));
    }

    #[test]
    fn fixed_ropes_need_fixed_pulleys() {
        let mut level = sample();
        level.machine.parts.extend([
            Placed::new(10, PartKind::Hook, 3.0, 9.0),
            Placed::new(11, PartKind::Hook, 8.0, 9.0),
        ]);
        let pulley = Placed::new(12, PartKind::Pulley, 5.5, 10.0);
        level.solution.as_mut().unwrap().parts.push(pulley);
        level.stock.push(StockItem {
            item: StockKind::Part(PartKind::Pulley),
            count: 1,
        });
        level.machine.links.push(Link {
            kind: LinkKind::Rope,
            a: SocketRef::new(10, 0),
            b: SocketRef::new(11, 0),
            via: vec![SocketRef::new(12, 0)],
        });
        assert!(
            level
                .validate()
                .contains(&LevelProblem::FixedLinkOnSolution)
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

    #[test]
    fn missing_translations_fall_back_one_by_one() {
        let mut level = Level::empty("Main", "");
        level.objective = "Do it".into();
        let text = LevelText {
            title: "Principal".into(),
            ..LevelText::default()
        };
        level.translations.insert("es".into(), text);
        let level = Level::from_json(&level.to_json()).unwrap();
        let spanish = level.text("es");
        assert_eq!(spanish.title, "Principal");
        assert_eq!(spanish.objective, "Do it");
        assert_eq!(level.text("en").title, "Main");
        let mut other = level.clone();
        other.rename("Other".into());
        assert_eq!(other.text("es").title, "Other");
        assert!(other.translations.is_empty());
    }
}
