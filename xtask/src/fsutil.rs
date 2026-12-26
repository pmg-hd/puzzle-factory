//! Small file system helpers with readable errors.

use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Every regular file below `dir`, relative to it, sorted so that archives are
/// reproducible. Hidden files are skipped.
pub fn files_below(dir: &Path) -> Result<Vec<PathBuf>> {
    fn visit(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
        for entry in fs::read_dir(dir).with_context(|| format!("cannot list {}", dir.display()))? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                visit(root, &path, out)?;
            } else {
                out.push(path.strip_prefix(root)?.to_path_buf());
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    visit(dir, dir, &mut files)?;
    files.sort();
    Ok(files)
}

pub fn copy_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        create_dir(parent)?;
    }
    fs::copy(from, to)
        .with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))?;
    Ok(())
}

/// Copies the files of a directory tree for which `keep` returns true and
/// returns how many there were.
pub fn copy_tree(from: &Path, to: &Path, keep: impl Fn(&Path) -> bool) -> Result<usize> {
    let mut count = 0;
    for file in files_below(from)? {
        if keep(&file) {
            copy_file(&from.join(&file), &to.join(&file))?;
            count += 1;
        }
    }
    Ok(count)
}

pub fn create_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))
}

/// Removes a directory if it exists.
pub fn remove_dir(dir: &Path) -> Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir).with_context(|| format!("cannot remove {}", dir.display()))?;
    }
    Ok(())
}

pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        create_dir(parent)?;
    }
    fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
pub mod testing {
    use std::path::{Path, PathBuf};

    /// A directory below the system's temporary one, removed on drop.
    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("xtask-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_tree_filters_and_skips_hidden_files() {
        let temp = testing::TempDir::new("copy");
        let (from, to) = (temp.path().join("from"), temp.path().join("to"));
        write(&from.join("a/one.txt"), b"1").unwrap();
        write(&from.join("two.bin"), b"2").unwrap();
        write(&from.join(".hidden"), b"3").unwrap();
        let copied = copy_tree(&from, &to, |file| {
            file.extension().is_some_and(|extension| extension == "txt")
        })
        .unwrap();
        assert_eq!(copied, 1);
        assert_eq!(files_below(&to).unwrap(), [PathBuf::from("a/one.txt")]);
        assert_eq!(files_below(&from).unwrap().len(), 2);
    }
}
