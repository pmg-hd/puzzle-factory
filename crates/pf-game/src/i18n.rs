//! Translated text. Code only holds keys; the words live in
//! `assets/i18n/<code>.json`.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Es,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Es];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    /// Name of the language in that language, for the settings.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
        }
    }

    /// Accepts `es`, `es-AR`, `es_419` and so on.
    pub fn from_code(code: &str) -> Option<Lang> {
        let base = code.split(['-', '_']).next()?.to_ascii_lowercase();
        Self::ALL.into_iter().find(|l| l.code() == base)
    }
}

type Table = HashMap<String, String>;

static TABLES: LazyLock<[Table; 2]> = LazyLock::new(|| {
    Lang::ALL.map(|lang| {
        let path = format!("i18n/{}.json", lang.code());
        crate::assets::text(&path)
            .and_then(|text| Ok(serde_json::from_str(&text)?))
            .unwrap_or_else(|error| {
                log::error!("{path}: {error:#}");
                Table::new()
            })
    })
});
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    Lang::ALL[CURRENT.load(Ordering::Relaxed) as usize]
}

/// Text in the current language, else in English, else the key itself: a
/// missing text is visible instead of fatal.
pub fn t(key: &str) -> &str {
    t_in(current(), key)
}

/// Text in a certain language.
pub fn t_in(lang: Lang, key: &str) -> &str {
    let tables: &'static [Table; 2] = &TABLES;
    tables[lang as usize]
        .get(key)
        .or_else(|| tables[0].get(key))
        .map_or(key, String::as_str)
}

/// Replaces `{name}` placeholders: `tf("play.count", &[("n", "3")])`.
pub fn tf(key: &str, args: &[(&str, &str)]) -> String {
    tf_in(current(), key, args)
}

pub fn tf_in(lang: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let text = t_in(lang, key).to_owned();
    args.iter().fold(text, |text, (name, value)| {
        text.replace(&format!("{{{name}}}"), value)
    })
}

/// A number with up to `decimals` digits after the decimal separator of the
/// current language.
pub fn number(value: f32, decimals: usize) -> String {
    number_in(current(), value, decimals)
}

pub fn number_in(lang: Lang, value: f32, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    match lang {
        Lang::En => text,
        Lang::Es => text.replace('.', ","),
    }
}

/// Whether a text for a key put together at run time exists.
pub fn has(key: &str) -> bool {
    TABLES[0].contains_key(key)
}

/// First language of the system that the game speaks, else English. Works
/// once SDL is initialised.
pub fn detect() -> Lang {
    use sdl3::sys::{locale::SDL_GetPreferredLocales, stdinc::SDL_free};
    let mut count = 0;
    // SAFETY: SDL returns `count` valid pointers in one allocation, which is
    // freed after the last use.
    unsafe {
        let list = SDL_GetPreferredLocales(&mut count);
        if list.is_null() {
            return Lang::En;
        }
        let found = (0..count as usize).find_map(|i| {
            let locale = *list.add(i);
            if locale.is_null() || (*locale).language.is_null() {
                return None;
            }
            let language = std::ffi::CStr::from_ptr((*locale).language);
            Lang::from_code(&language.to_string_lossy())
        });
        SDL_free(list.cast());
        found.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<_> = text
            .split('{')
            .skip(1)
            .filter_map(|part| part.split('}').next())
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn languages_have_the_same_keys_and_placeholders() {
        let english = &TABLES[0];
        assert!(english.len() > 100);
        for lang in Lang::ALL {
            let table = &TABLES[lang as usize];
            let missing: Vec<_> = english
                .keys()
                .filter(|k| !table.contains_key(*k))
                .chain(table.keys().filter(|k| !english.contains_key(*k)))
                .collect();
            assert!(
                missing.is_empty(),
                "{}: not shared: {missing:?}",
                lang.code()
            );
            for (key, text) in table {
                assert!(!text.trim().is_empty(), "{}: {key} is empty", lang.code());
                assert_eq!(
                    placeholders(text),
                    placeholders(&english[key]),
                    "{}: placeholders of {key}",
                    lang.code()
                );
            }
        }
    }

    /// Quoted strings that look like keys, outside comments.
    fn keys_in(source: &str) -> Vec<&str> {
        source
            .lines()
            .map(|line| line.split("//").next().unwrap_or_default())
            .flat_map(|line| line.split('"').skip(1).step_by(2))
            .filter(|text| {
                let families = TABLES[0].keys().filter_map(|k| k.split('.').next());
                let mut families = families.collect::<Vec<_>>();
                families.sort_unstable();
                families.dedup();
                text.split_once('.').is_some_and(|(family, rest)| {
                    families.contains(&family)
                        && !rest.is_empty()
                        && !["json", "png", "txt", "ogg", "ttf"].contains(&rest)
                        && rest.chars().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || "._".contains(c)
                        })
                })
            })
            .collect()
    }

    fn sources(folder: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn every_key_in_the_code_has_a_text() {
        let mut files = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        assert!(files.len() > 10);
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap_or_default();
            // Test modules use made-up keys.
            let shipped = source.split("#[cfg(test)]").next().unwrap_or_default();
            let missing: Vec<_> = keys_in(shipped)
                .into_iter()
                .filter(|key| !TABLES[0].contains_key(*key))
                .collect();
            assert!(
                missing.is_empty(),
                "{}: no text for {missing:?}",
                file.display()
            );
        }
    }

    #[test]
    fn numbers_follow_the_language() {
        assert_eq!(number_in(Lang::En, 7.25, 1), "7.2");
        assert_eq!(number_in(Lang::Es, 11.25, 2), "11,25");
        assert_eq!(number_in(Lang::Es, 8.0, 0), "8");
    }

    #[test]
    fn every_part_and_category_has_a_name() {
        for def in pf_core::part::CATALOG {
            for what in ["name", "blurb"] {
                let key = format!("part.{}.{what}", def.id);
                assert!(TABLES[0].contains_key(&key), "{key}");
            }
        }
        for category in pf_core::Category::ALL {
            assert!(has(&format!("category.{}", category.id())));
        }
    }

    #[test]
    fn region_codes_resolve() {
        assert_eq!(Lang::from_code("es-AR"), Some(Lang::Es));
        assert_eq!(Lang::from_code("es_419"), Some(Lang::Es));
        assert_eq!(Lang::from_code("fr"), None);
    }
}
