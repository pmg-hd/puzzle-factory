//! Access to packaged game data.

use anyhow::Result;

/// Reads game data by a `/`-separated path relative to the `assets` directory,
/// for example `textures/wood_light_albedo.jpg`.
///
/// Desktop builds read plain files and Android reads from the APK, so callers
/// must not assume that a path exists on a regular file system.
pub trait AssetSource: Send + Sync {
    fn read(&self, path: &str) -> Result<Vec<u8>>;
}

/// Reads assets from a directory. Used by tools, tests and desktop builds.
#[derive(Clone, Debug)]
pub struct DirAssets {
    root: std::path::PathBuf,
}

impl DirAssets {
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl AssetSource for DirAssets {
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        let full = self.root.join(path);
        std::fs::read(&full).map_err(|e| anyhow::anyhow!("cannot read {}: {e}", full.display()))
    }
}
