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
    /// File name without number and extension. Progress is kept under it, so
    /// that levels can be moved around.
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

fn id_of(file: &str) -> String {
    file.trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches(['_', '-'])
        .to_owned()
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
            campaign
                .entries
                .extend(levels.into_iter().map(|(file, level)| Entry {
                    id: id_of(&file),
                    level,
                }));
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
        let skipped = self.entries[..index.min(self.entries.len())]
            .iter()
            .filter(|e| !progress.of(&e.id).solved)
            .count();
        skipped < SKIPS
            || self
                .entries
                .get(index)
                .is_some_and(|e| progress.of(&e.id).solved)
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
    use crate::save::Achieved;

    fn files(count: usize) -> Vec<(String, Level)> {
        (1..=count)
            .map(|n| {
                let mut level = Level::empty("", "");
                level.room.theme = Theme::ALL[(n - 1) / 2 % Theme::ALL.len()];
                (format!("{n:02}_level-{n}"), level)
            })
            .collect()
    }

    #[test]
    fn chapters_follow_the_themes() {
        let campaign = Campaign::arrange(files(5), None);
        let names: Vec<&str> = campaign.chapters.iter().map(|c| c.name.text()).collect();
        assert_eq!(
            names,
            ["Workshop", "Loft", "Factory"]
                .map(|name| i18n::t(&format!("theme.{}", name.to_lowercase())))
        );
        assert_eq!(campaign.chapters[1].levels, 2..4);
        assert_eq!(campaign.entries[0].id, "level-1");
    }

    #[test]
    fn an_index_sets_the_order() {
        let index = Index {
            chapters: vec![IndexChapter {
                title: "Basics".into(),
                translations: BTreeMap::new(),
                levels: vec!["03_level-3".into(), "nothing".into(), "01_level-1".into()],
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
