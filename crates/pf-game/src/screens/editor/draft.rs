//! The level under construction.
//!
//! A finished level keeps the machine, the reference solution and the parts
//! bin apart. While building, all parts are in one machine and those that the
//! player has to add are merely marked, so that solution and bin follow from
//! the marks and can never contradict each other.

use crate::i18n::Lang;
use crate::words;
use pf_core::level::{MAX_STOCK_COUNT, TextField};
use pf_core::{Goal, Level, Link, LinkKind, Machine, PartId, PartKind, SocketRef, StockItem};
use pf_core::{LevelText, StockKind};
use std::collections::BTreeSet;

/// Links have no id: their ends tell them apart.
type LinkKey = (LinkKind, SocketRef, SocketRef);

fn key(link: &Link) -> LinkKey {
    (link.kind, link.a, link.b)
}

/// Every part and link there is, in the order of the catalogue.
pub fn all_items() -> impl Iterator<Item = StockKind> {
    let links = [LinkKind::Rope, LinkKind::Belt, LinkKind::Wire];
    PartKind::all()
        .map(StockKind::Part)
        .chain(links.map(StockKind::Link))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    /// `machine` holds all parts; `stock` and `solution` are empty.
    pub level: Level,
    /// Parts and links that the player has to add.
    supplied: BTreeSet<PartId>,
    supplied_links: Vec<LinkKey>,
    /// What is in the bin beyond what the solution needs.
    extras: Vec<StockItem>,
}

/// Why a part cannot be left to the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// Goals only make sense with parts that are there from the start.
    ByGoal,
    /// It is attached to a part of the player.
    ByPart,
}

impl Draft {
    pub fn new(mut level: Level) -> Self {
        shorten(&mut level);
        let machine = level.solved_machine();
        let solution = level.solution.clone().unwrap_or_default();
        let needed = solution.items();
        let extras = level
            .stock
            .iter()
            .map(|stock| {
                let used = needed.iter().find(|(item, _)| *item == stock.item);
                StockItem {
                    count: stock.count.saturating_sub(used.map_or(0, |u| u.1)),
                    ..*stock
                }
            })
            .filter(|extra| extra.count > 0)
            .collect();
        Self {
            supplied: solution.parts.iter().map(|p| p.id).collect(),
            supplied_links: solution.links.iter().map(key).collect(),
            extras,
            level: Level {
                machine,
                stock: Vec::new(),
                solution: None,
                ..level
            },
        }
    }

    pub fn is_supplied(&self, id: PartId) -> bool {
        self.supplied.contains(&id)
    }

    /// A link to a part of the player belongs to the player as well.
    pub fn is_link_supplied(&self, link: &Link) -> bool {
        self.follows_part(link) || self.supplied_links.contains(&key(link))
    }

    fn follows_part(&self, link: &Link) -> bool {
        self.supplied.iter().any(|id| link.touches(*id))
    }

    fn is_in_goal(&self, id: PartId) -> bool {
        self.level
            .goals
            .iter()
            .any(|g| g.parts().any(|part| part == id))
    }

    /// Leaves a part to the player, or makes it part of the level again.
    pub fn supply(&mut self, id: PartId, on: bool) -> Result<(), Kept> {
        if !on {
            self.supplied.remove(&id);
            // Links of that part followed it, and do so on the way back.
            let kept = std::mem::take(&mut self.supplied_links);
            let machine = &self.level.machine;
            self.supplied_links = kept
                .into_iter()
                .filter(|k| !machine.links.iter().any(|l| key(l) == *k && l.touches(id)))
                .collect();
            return Ok(());
        }
        if self.is_in_goal(id) {
            return Err(Kept::ByGoal);
        }
        self.supplied.insert(id);
        Ok(())
    }

    pub fn supply_link(&mut self, index: usize, on: bool) -> Result<(), Kept> {
        let Some(link) = self.level.machine.links.get(index) else {
            return Ok(());
        };
        if !on && self.follows_part(link) {
            return Err(Kept::ByPart);
        }
        let key = key(link);
        self.supplied_links.retain(|other| *other != key);
        if on {
            self.supplied_links.push(key);
        }
        Ok(())
    }

    /// Forgets marks and goals of parts that are gone. Returns how many goals
    /// that cost.
    pub fn tidy(&mut self) -> usize {
        let machine = &self.level.machine;
        self.supplied.retain(|id| machine.part(*id).is_some());
        self.supplied_links
            .retain(|k| machine.links.iter().any(|l| key(l) == *k));
        let before = self.level.goals.len();
        self.level
            .goals
            .retain(|g| g.parts().all(|id| machine.part(id).is_some()));
        before - self.level.goals.len()
    }

    /// Writes texts anew that were generated from goals which are different
    /// now. What the author wrote stays as it is.
    pub fn follow_goals(&mut self, before: &Draft) {
        let (old, new) = (&before.level, &mut self.level);
        if old.goals == new.goals || old.goals.is_empty() {
            return;
        }
        let texts = new.translations.values_mut().map(|t| &mut t.objective);
        for text in texts.chain([&mut new.objective]) {
            let written = |lang: &Lang| *text == words::objective(*lang, &old.goals, &old.machine);
            if let Some(lang) = Lang::ALL.into_iter().find(written) {
                *text = cut(
                    &words::objective(lang, &new.goals, &new.machine),
                    TextField::Objective,
                );
            }
        }
    }

    /// What the player has to add.
    pub fn solution(&self) -> Machine {
        self.split().1
    }

    /// The fixed machine and the solution.
    fn split(&self) -> (Machine, Machine) {
        let (theirs, ours) = self
            .level
            .machine
            .parts
            .iter()
            .partition(|p| self.is_supplied(p.id));
        let (their_links, our_links) = self
            .level
            .machine
            .links
            .iter()
            .cloned()
            .partition(|l| self.is_link_supplied(l));
        (
            Machine {
                parts: ours,
                links: our_links,
            },
            Machine {
                parts: theirs,
                links: their_links,
            },
        )
    }

    /// The parts bin of the player with the number that the solution needs.
    pub fn stock(&self) -> Vec<(StockItem, u32)> {
        let needed = self.solution().items();
        all_items()
            .filter_map(|item| {
                let used = needed.iter().find(|n| n.0 == item).map_or(0, |n| n.1);
                let count = used + self.extra(item);
                (count > 0).then_some((StockItem { item, count }, used))
            })
            .collect()
    }

    fn extra(&self, item: StockKind) -> u32 {
        self.extras
            .iter()
            .find(|e| e.item == item)
            .map_or(0, |e| e.count)
    }

    /// Sets how many of an item are offered beyond what is needed.
    pub fn set_extra(&mut self, item: StockKind, count: u32) {
        self.extras.retain(|e| e.item != item);
        let count = count.min(MAX_STOCK_COUNT);
        if count > 0 {
            self.extras.push(StockItem { item, count });
        }
        // The order must not make two equal drafts differ.
        let place = |item: StockKind| all_items().position(|other| other == item);
        self.extras.sort_by_key(|e| place(e.item));
    }

    pub fn add_extra(&mut self, item: StockKind) {
        self.set_extra(item, self.extra(item) + 1);
    }

    /// The level as it is saved and played.
    pub fn finished(&self) -> Level {
        let (machine, solution) = self.split();
        let mut level = Level {
            machine,
            stock: self.stock().into_iter().map(|(item, _)| item).collect(),
            solution: Some(solution).filter(|s| *s != Machine::default()),
            ..self.level.clone()
        };
        level.translations.retain(|_, text| !is_empty(text));
        level
    }

    /// Parts that a goal needs from the start but that the player has to add.
    /// Only levels from elsewhere can be like that.
    pub fn free_goal_parts(&mut self) {
        let ids: Vec<PartId> = self.level.goals.iter().flat_map(Goal::parts).collect();
        for id in ids {
            self.supplied.remove(&id);
        }
    }
}

fn is_empty(text: &LevelText) -> bool {
    [&text.title, &text.objective, &text.hint]
        .iter()
        .all(|t| t.trim().is_empty())
}

/// Cuts texts that are too long, which only levels from elsewhere have.
fn shorten(level: &mut Level) {
    let cut = |text: &mut String, field: TextField| {
        if let Some((end, _)) = text.char_indices().nth(field.max_chars()) {
            text.truncate(end);
        }
    };
    cut(&mut level.title, TextField::Title);
    cut(&mut level.author, TextField::Author);
    cut(&mut level.objective, TextField::Objective);
    cut(&mut level.hint, TextField::Hint);
    for text in level.translations.values_mut() {
        cut(&mut text.title, TextField::Title);
        cut(&mut text.objective, TextField::Objective);
        cut(&mut text.hint, TextField::Hint);
    }
}

/// Shortens a text to what a level may contain.
pub fn cut(text: &str, field: TextField) -> String {
    text.trim().chars().take(field.max_chars()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::Placed;

    fn rope(a: u32, b: u32) -> Link {
        Link {
            kind: LinkKind::Rope,
            a: SocketRef::new(a, 0),
            b: SocketRef::new(b, 0),
            via: Vec::new(),
        }
    }

    fn draft() -> Draft {
        let mut level = Level::empty("Test", "Me");
        level.machine.parts = vec![
            Placed::new(1, PartKind::Hook, 3.0, 9.0),
            Placed::new(2, PartKind::Bucket, 3.0, 6.0),
            Placed::new(3, PartKind::TennisBall, 8.0, 6.0),
            Placed::new(4, PartKind::WoodPlank, 8.0, 3.0),
            Placed::new(5, PartKind::Hook, 13.0, 9.0),
        ];
        level.machine.links = vec![rope(1, 2)];
        level.goals = vec![Goal::Inside {
            part: PartId(3),
            container: PartId(2),
        }];
        Draft::new(level)
    }

    fn count(draft: &Draft, item: StockKind) -> Option<(u32, u32)> {
        let stock = draft.stock();
        let found = stock.iter().find(|(s, _)| s.item == item)?;
        Some((found.0.count, found.1))
    }

    const PLANK: StockKind = StockKind::Part(PartKind::WoodPlank);

    #[test]
    fn generated_texts_follow_the_goals() {
        let mut draft = draft();
        let level = &mut draft.level;
        level.objective = words::objective(Lang::En, &level.goals, &level.machine);
        level.hint = "Mine".into();
        let spanish = LevelText {
            objective: "¡Por mí!".into(),
            ..LevelText::default()
        };
        level.translations.insert("es".into(), spanish.clone());
        let before = draft.clone();
        draft.level.goals.push(Goal::Destroy { part: PartId(3) });
        draft.follow_goals(&before);
        let level = &draft.level;
        let both = words::objective(Lang::En, &level.goals, &level.machine);
        assert_eq!(level.objective, both);
        assert_ne!(level.objective, before.level.objective);
        assert_eq!(level.translations["es"], spanish);
        assert_eq!(level.hint, "Mine");
    }

    #[test]
    fn marks_become_solution_and_stock() {
        let mut draft = draft();
        assert_eq!(draft.finished().solution, None);
        draft.supply(PartId(4), true).unwrap();
        draft.supply_link(0, true).unwrap();
        draft.add_extra(PLANK);
        draft.add_extra(StockKind::Part(PartKind::Fan));
        assert_eq!(count(&draft, PLANK), Some((2, 1)));
        let level = draft.finished();
        assert_eq!(level.validate(), []);
        assert_eq!(level.machine.parts.len(), 4);
        assert!(level.machine.links.is_empty());
        assert_eq!(level.stock.len(), 3);
        // Opening it again leads to the same draft.
        let again = Draft::new(level.clone());
        assert_eq!(again.finished(), level);
        assert_eq!(again.stock(), draft.stock());
        // Taking the mark back leaves the extra plank.
        draft.supply(PartId(4), false).unwrap();
        assert_eq!(count(&draft, PLANK), Some((1, 0)));
    }

    #[test]
    fn links_follow_the_parts_of_the_player() {
        let mut draft = draft();
        draft.supply(PartId(1), true).unwrap();
        assert!(draft.is_link_supplied(&rope(1, 2)));
        assert_eq!(draft.supply_link(0, false), Err(Kept::ByPart));
        assert_eq!(draft.finished().validate(), []);
        draft.supply(PartId(1), false).unwrap();
        assert!(!draft.is_link_supplied(&rope(1, 2)));
    }

    #[test]
    fn goals_keep_their_parts() {
        let mut draft = draft();
        assert_eq!(draft.supply(PartId(3), true), Err(Kept::ByGoal));
        assert_eq!(draft.supply(PartId(2), true), Err(Kept::ByGoal));
        draft.supply(PartId(5), true).unwrap();
        draft.level.machine.remove_part(PartId(3));
        draft.level.machine.remove_part(PartId(5));
        assert_eq!(draft.tidy(), 1);
        assert!(draft.level.goals.is_empty() && draft.stock().is_empty());
    }

    #[test]
    fn empty_translations_are_left_out() {
        let mut draft = draft();
        let texts = &mut draft.level.translations;
        texts.insert("es".into(), LevelText::default());
        texts.insert(
            "en".into(),
            LevelText {
                objective: "Go".into(),
                ..LevelText::default()
            },
        );
        let level = draft.finished();
        assert_eq!(level.translations.len(), 1);
        assert_eq!(level.text("en").title, "Test");
    }
}
