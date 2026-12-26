//! Game data embedded in the executable: the same code on Windows and Android,
//! no loose files.
//!
//! For development, the environment variable `PF_ASSETS` may name a directory
//! whose files replace the embedded ones. It mirrors `assets/`, plus a folder
//! `levels/` for the files of the repository's `levels/`.

use anyhow::{Context, Result};
use pf_scene::AssetSource;
use std::path::PathBuf;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/embedded.rs"));

fn override_dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("PF_ASSETS").map(PathBuf::from))
        .as_ref()
}

fn embedded(name: &str) -> Option<&'static [u8]> {
    let index = FILES.binary_search_by(|(n, _)| (*n).cmp(name)).ok()?;
    Some(FILES[index].1)
}

/// The embedded data as an [`AssetSource`] for the other crates.
#[derive(Clone, Copy, Debug, Default)]
pub struct GameAssets;

impl AssetSource for GameAssets {
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        if let Some(dir) = override_dir()
            && let Ok(bytes) = std::fs::read(dir.join(path))
        {
            return Ok(bytes);
        }
        embedded(path)
            .map(<[u8]>::to_vec)
            .with_context(|| format!("there is no game file {path}"))
    }
}

/// Reads a text file.
pub fn text(path: &str) -> Result<String> {
    let bytes = GameAssets.read(path)?;
    String::from_utf8(bytes).with_context(|| format!("{path} is not UTF-8"))
}

/// Names of the files that start with `prefix`, sorted.
pub fn list(prefix: &str) -> Vec<String> {
    let mut names: Vec<String> = FILES
        .iter()
        .filter(|(name, _)| name.starts_with(prefix))
        .map(|(name, _)| (*name).to_owned())
        .collect();
    if let Some(dir) = override_dir() {
        let entries = std::fs::read_dir(dir.join(prefix)).into_iter().flatten();
        for entry in entries.flatten().filter(|e| e.path().is_file()) {
            names.push(format!("{prefix}{}", entry.file_name().to_string_lossy()));
        }
        names.sort();
        names.dedup();
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_the_game_needs_is_embedded() {
        for name in [
            "i18n/en.json",
            "fonts/display.ttf",
            "shaders/ui.frag.spv",
            "env/environment.bin",
            "levels/title.json",
        ] {
            assert!(GameAssets.read(name).is_ok(), "{name}");
        }
        assert!(GameAssets.read("no/such/file").is_err());
        assert!(FILES.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert!(!list("sfx/").is_empty());
    }
}
