//! The levels that come with the game.

use crate::assets;
use crate::i18n;
use crate::save::Progress;
use pf_core::Level;
use pf_core::level::Theme;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Unsolved levels a player may skip before the next one stays locked.
const SKIPS: usize = 3;

#[derive(Clone, Debug)]
pub struct Entry {
    /// File name without extension. Progress is kept under it, so that levels
    /// can be moved around.
    pub id: String,
    pub level: Level,
}

impl Entry {
    /// Parts and links that the reference solution adds.
    pub fn par(&self) -> usize {
        par(&self.level)
    }
}

/// See [`Entry::par`].
pub fn par(level: &Level) -> usize {
    level
        .solution
        .as_ref()
        .map_or(usize::MAX, |s| s.parts.len() + s.links.len())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Name {
    /// Translation key.
    Key(String),
    Text {
        title: String,
        translations: BTreeMap<String, String>,
    },
}

impl Name {
    /// In the current language.
    pub fn text(&self) -> &str {
        match self {
            Name::Key(key) => i18n::t(key),
            Name::Text {
                title,
                translations,
            } => translations.get(i18n::current().code()).unwrap_or(title),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub name: Name,
    /// Positions in [`Campaign::entries`].
    pub levels: std::ops::Range<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Campaign {
    pub entries: Vec<Entry>,
    pub chapters: Vec<Chapter>,
}

#[derive(Deserialize)]
struct Index {
    chapters: Vec<IndexChapter>,
}

#[derive(Deserialize)]
struct IndexChapter {
    title: String,
    #[serde(default)]
    translations: BTreeMap<String, String>,
    /// File names without extension.
    levels: Vec<String>,
}

pub fn theme_id(theme: Theme) -> &'static str {
    match theme {
        Theme::Workshop => "workshop",
        Theme::Loft => "loft",
        Theme::Factory => "factory",
        Theme::Night => "night",
    }
}

impl Campaign {
    pub fn load() -> Self {
        let mut files = Vec::new();
        for path in assets::list("levels/campaign/") {
            let Some(name) = path
                .strip_prefix("levels/campaign/")
                .and_then(|p| p.strip_suffix(".json"))
            else {
                continue;
            };
            if name == "index" || name.contains('/') {
                continue;
            }
            let level = assets::text(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| Level::from_json(&text).map_err(|e| e.to_string()));
            match level {
                Ok(level) => files.push((name.to_owned(), level)),
                Err(error) => log::error!("{path}: {error}"),
            }
        }
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let index = assets::text("levels/campaign/index.json").ok();
        let index = index.and_then(|text| match serde_json::from_str(&text) {
            Ok(index) => Some(index),
            Err(error) => {
                log::error!("levels/campaign/index.json: {error}");
                None
            }
        });
        Self::arrange(files, index)
    }

    fn arrange(mut files: Vec<(String, Level)>, index: Option<Index>) -> Self {
        let mut campaign = Self::default();
        let mut add = |name: Name, levels: Vec<(String, Level)>| {
            if levels.is_empty() {
                return;
            }
            let start = campaign.entries.len();
            campaign.entries.extend(
                levels
                    .into_iter()
                    .map(|(file, level)| Entry { id: file, level }),
            );
            let end = campaign.entries.len();
            match campaign.chapters.last_mut() {
                Some(last) if last.name == name => last.levels.end = end,
                _ => campaign.chapters.push(Chapter {
                    name,
                    levels: start..end,
                }),
            }
        };
        for chapter in index.into_iter().flat_map(|i| i.chapters) {
            let levels = chapter
                .levels
                .iter()
                .filter_map(|name| {
                    let found = files.iter().position(|(file, _)| file == name);
                    found.map(|at| files.remove(at))
                })
                .collect();
            let name = Name::Text {
                title: chapter.title,
                translations: chapter.translations,
            };
            add(name, levels);
        }
        // Whatever the index does not mention follows by theme.
        for (file, level) in files {
            let name = Name::Key(format!("theme.{}", theme_id(level.room.theme)));
            add(name, vec![(file, level)]);
        }
        campaign
    }

    /// Whether a level may be played.
    pub fn is_open(&self, index: usize, progress: &Progress) -> bool {
        let solved = |e: &Entry| progress.of(&e.id).solved;
        let Some(entry) = self.entries.get(index) else {
            return false;
        };
        if solved(entry) || progress.opened.contains(&entry.id) {
            return true;
        }
        // Whoever got into a chapter may go on there, even if levels were added
        // to the ones before.
        let chapter = self.chapters.iter().find(|c| c.levels.contains(&index));
        let reached = chapter.filter(|c| self.entries[c.levels.clone()].iter().any(solved));
        let first = reached.map_or(0, |c| c.levels.start);
        let before = &self.entries[first..index];
        before.iter().filter(|e| !solved(e)).take(SKIPS).count() < SKIPS
    }

    /// Notes which levels are open, so that they stay it.
    pub fn note_open(&self, progress: &mut Progress) {
        let open = (0..self.entries.len()).filter(|index| self.is_open(*index, progress));
        let ids: Vec<String> = open.map(|index| self.entries[index].id.clone()).collect();
        progress.opened.extend(ids);
    }

    /// The first level that is still to be solved.
    pub fn next_unsolved(&self, progress: &Progress) -> Option<usize> {
        self.entries.iter().position(|e| !progress.of(&e.id).solved)
    }

    /// Stars collected and stars there are.
    pub fn stars(&self, progress: &Progress) -> (u32, u32) {
        let collected = self
            .entries
            .iter()
            .map(|e| progress.of(&e.id).stars())
            .sum();
        (collected, 3 * self.entries.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::{Achieved, FIRST_ORDER};

    fn files(count: usize) -> Vec<(String, Level)> {
        (1..=count)
            .map(|n| {
                let mut level = Level::empty("", "");
                level.room.theme = Theme::ALL[(n - 1) / 2 % Theme::ALL.len()];
                (format!("level-{n}"), level)
            })
            .collect()
    }

    #[test]
    fn chapters_follow_the_themes() {
        let campaign = Campaign::arrange(files(5), None);
        let names: Vec<&Name> = campaign.chapters.iter().map(|c| &c.name).collect();
        let key = |id: &str| Name::Key(format!("theme.{id}"));
        assert_eq!(names, [&key("workshop"), &key("loft"), &key("factory")]);
        assert_eq!(campaign.chapters[1].levels, 2..4);
        assert_eq!(campaign.entries[0].id, "level-1");
    }

    #[test]
    fn an_index_sets_the_order() {
        let index = Index {
            chapters: vec![IndexChapter {
                title: "Basics".into(),
                translations: BTreeMap::new(),
                levels: vec!["level-3".into(), "nothing".into(), "level-1".into()],
            }],
        };
        let campaign = Campaign::arrange(files(4), Some(index));
        assert_eq!(campaign.chapters[0].name.text(), "Basics");
        assert_eq!(campaign.chapters[0].levels, 0..2);
        assert_eq!(campaign.entries.len(), 4);
        assert_eq!(campaign.entries[0].id, "level-3");
    }

    #[test]
    fn three_levels_can_be_left_out() {
        let campaign = Campaign::arrange(files(6), None);
        let mut progress = Progress::default();
        assert!(campaign.is_open(2, &progress) && !campaign.is_open(3, &progress));
        let solved = Achieved {
            solved: true,
            ..Achieved::default()
        };
        progress.levels.insert("level-1".into(), solved);
        assert!(campaign.is_open(3, &progress) && !campaign.is_open(4, &progress));
        progress.levels.insert("level-6".into(), solved);
        assert!(campaign.is_open(5, &progress));
        assert_eq!(campaign.next_unsolved(&progress), Some(1));
        assert_eq!(campaign.stars(&progress), (2, 18));
    }

    fn solve(progress: &mut Progress, id: &str) {
        let solved = Achieved {
            solved: true,
            ..Achieved::default()
        };
        progress.levels.insert(id.into(), solved);
    }

    #[test]
    fn new_and_moved_levels_lock_nothing() {
        let order = |ids: &[&str]| {
            let level = |id: &&str| (id.to_string(), Level::empty("", ""));
            Campaign::arrange(ids.iter().map(level).collect(), None)
        };
        let mut progress = Progress::default();
        solve(&mut progress, "a");
        order(&["a", "b", "c", "d", "e"]).note_open(&mut progress);
        let open = ["a", "b", "c", "d"];
        assert_eq!(progress.opened.iter().collect::<Vec<_>>(), open);
        let moved = order(&["n1", "n2", "n3", "e", "d", "c", "b", "a"]);
        let is_open = |index| moved.is_open(index, &progress);
        assert!((0..3).chain(4..8).all(is_open) && !is_open(3));
        // Chapters of two levels each; the third one was reached.
        let campaign = Campaign::arrange(files(8), None);
        let mut progress = Progress::default();
        solve(&mut progress, "level-5");
        assert!(campaign.is_open(5, &progress) && !campaign.is_open(3, &progress));
        assert!(!campaign.is_open(6, &progress) && !campaign.is_open(8, &progress));
    }

    #[test]
    fn progress_of_the_first_version_fits_the_campaign() {
        let campaign = Campaign::load();
        let at = |id: &str| campaign.entries.iter().position(|e| e.id == id);
        for solved in 0..=FIRST_ORDER.len() {
            let text: Vec<String> = FIRST_ORDER[..solved]
                .iter()
                .map(|id| format!(r#""{id}":{{"solved":true,"frugal":true,"unaided":true}}"#))
                .collect();
            let text = format!(r#"{{"levels":{{{}}}}}"#, text.join(","));
            let progress = Progress::read(&serde_json::from_str(&text).unwrap()).unwrap();
            for id in &FIRST_ORDER[..FIRST_ORDER.len().min(solved + 3)] {
                let index = at(id).unwrap_or_else(|| panic!("{id} is gone"));
                assert!(campaign.is_open(index, &progress), "{id} after {solved}");
            }
            assert_eq!(campaign.stars(&progress).0, 3 * solved as u32);
        }
    }

    #[test]
    fn every_level_of_the_game_works() {
        let campaign = Campaign::load();
        assert_eq!(
            campaign.entries.len(),
            assets::list("levels/campaign/")
                .iter()
                .filter(|p| p.ends_with(".json") && !p.ends_with("/index.json"))
                .count()
        );
        assert!(!campaign.entries.is_empty());
        for chapter in &campaign.chapters {
            if let Name::Key(key) = &chapter.name {
                assert!(i18n::has(key), "{key}");
            }
        }
        for entry in &campaign.entries {
            let problems = entry.level.validate();
            assert!(problems.is_empty(), "{}: {problems:?}", entry.id);
            assert!(entry.level.solution.is_some(), "{}", entry.id);
        }
    }
}
