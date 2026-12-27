//! Release packages for desktop platforms and game data for Android.

use crate::{fsutil, workspace_root};
use anyhow::{Context, Result, bail, ensure};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const NAME: &str = "puzzle-factory";
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
}

impl Platform {
    fn is_host(self) -> bool {
        match self {
            Platform::Windows => cfg!(target_os = "windows"),
            Platform::Linux => cfg!(target_os = "linux"),
        }
    }

    /// Compilation target, or `None` to build for the host.
    fn target(self) -> Option<&'static str> {
        match self {
            _ if self.is_host() => None,
            Platform::Windows => Some("x86_64-pc-windows-gnu"),
            Platform::Linux => Some("x86_64-unknown-linux-gnu"),
        }
    }

    fn executable(self) -> &'static str {
        match self {
            Platform::Windows => "puzzle-factory.exe",
            Platform::Linux => "puzzle-factory",
        }
    }

    fn package_name(self) -> String {
        let arch = if self.is_host() {
            std::env::consts::ARCH
        } else {
            "x86_64"
        };
        match self {
            Platform::Windows => format!("{NAME}-{VERSION}-windows-{arch}"),
            Platform::Linux => format!("{NAME}-{VERSION}-linux-{arch}"),
        }
    }
}

/// Builds the game and packages it in `dist/`, as a directory and an archive.
pub fn run(platform: Platform, build: bool) -> Result<()> {
    let root = workspace_root();
    if build {
        compile(&root, platform)?;
    }
    let mut binary = target_directory(&root)?;
    binary.extend(platform.target());
    binary.extend(["release", platform.executable()]);
    ensure!(
        binary.is_file(),
        "{} does not exist; build it first or drop --no-build",
        binary.display()
    );
    if platform == Platform::Windows {
        check_runtime_libraries(&binary)?;
    }

    let name = platform.package_name();
    let staging = root.join("dist").join(&name);
    stage(&root, &binary, platform, &staging)?;
    let archive = match platform {
        Platform::Windows => write_zip(&staging, &name)?,
        Platform::Linux => write_tar_gz(&staging, &name)?,
    };
    println!(
        "{} ({:.1} MiB)",
        archive.display(),
        fs::metadata(&archive)?.len() as f64 / 1048576.0
    );
    Ok(())
}

fn compile(root: &Path, platform: Platform) -> Result<()> {
    let mut command = Command::new(cargo());
    command
        .current_dir(root)
        .args(["build", "--release", "--package", "pf-game", "--bin", NAME]);
    if let Some(target) = platform.target() {
        command.args(["--target", target]);
    }
    let status = command.status().context("cannot run cargo")?;
    if !status.success() {
        match platform.target() {
            Some(target) => bail!(
                "building for {target} failed. Cross compiling needs `rustup target add \
                 {target}`, CMake and a C/C++ cross compiler (package mingw-w64 for Windows)"
            ),
            None => bail!("building the game failed"),
        }
    }
    Ok(())
}

fn cargo() -> std::ffi::OsString {
    std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

fn target_directory(root: &Path) -> Result<PathBuf> {
    let output = Command::new(cargo())
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .context("cannot run cargo metadata")?;
    ensure!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let directory = metadata["target_directory"]
        .as_str()
        .context("cargo metadata has no target directory")?;
    Ok(PathBuf::from(directory))
}

/// The package has no DLLs, so an executable that needs the MinGW runtime would
/// not start on a player's machine.
fn check_runtime_libraries(binary: &Path) -> Result<()> {
    let bytes = fs::read(binary).with_context(|| format!("cannot read {}", binary.display()))?;
    for library in [
        "libgcc_s_seh-1.dll",
        "libstdc++-6.dll",
        "libwinpthread-1.dll",
        "SDL3.dll",
    ] {
        let needle = library.as_bytes();
        ensure!(
            !bytes.windows(needle.len()).any(|window| window == needle),
            "{} depends on {library}; it has to be linked statically",
            binary.display()
        );
    }
    Ok(())
}

/// Collects everything a player needs in `staging`.
fn stage(root: &Path, binary: &Path, platform: Platform, staging: &Path) -> Result<()> {
    fsutil::remove_dir(staging)?;
    fsutil::copy_file(binary, &staging.join(platform.executable()))?;
    for directory in ["assets", "levels"] {
        // The compressed textures are for phones.
        fsutil::copy_tree(&root.join(directory), &staging.join(directory), |file| {
            !file.starts_with("astc")
        })?;
    }
    fsutil::copy_file(&root.join("LICENSE"), &staging.join("LICENSE.txt"))?;
    fsutil::copy_file(&root.join("README.md"), &staging.join("README.md"))?;
    fsutil::copy_file(
        &root.join("docs/THIRD_PARTY.md"),
        &staging.join("THIRD_PARTY.md"),
    )?;
    // THIRD_PARTY.md links to the licence texts relative to itself.
    fsutil::copy_tree(
        &root.join("docs/licenses"),
        &staging.join("licenses"),
        |_| true,
    )?;
    Ok(())
}

/// Archives sit next to the staged directory. `with_extension` would cut the
/// version number.
fn archive_path(staging: &Path, name: &str, extension: &str) -> PathBuf {
    staging.with_file_name(format!("{name}.{extension}"))
}

fn write_zip(staging: &Path, name: &str) -> Result<PathBuf> {
    use zip::write::SimpleFileOptions;

    let path = archive_path(staging, name, "zip");
    let file = File::create(&path).with_context(|| format!("cannot create {}", path.display()))?;
    let mut archive = zip::ZipWriter::new(BufWriter::new(file));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for relative in fsutil::files_below(staging)? {
        archive.start_file(entry_name(name, &relative), options)?;
        archive.write_all(&fs::read(staging.join(&relative))?)?;
    }
    archive.finish()?.flush()?;
    Ok(path)
}

fn write_tar_gz(staging: &Path, name: &str) -> Result<PathBuf> {
    let path = archive_path(staging, name, "tar.gz");
    let file = File::create(&path).with_context(|| format!("cannot create {}", path.display()))?;
    let encoder = flate2::write::GzEncoder::new(BufWriter::new(file), flate2::Compression::best());
    let mut archive = tar::Builder::new(encoder);
    for relative in fsutil::files_below(staging)? {
        let bytes = fs::read(staging.join(&relative))?;
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        // Modes come from the content instead of the file system, so packages
        // built on Windows work too.
        let is_executable = relative == Path::new(Platform::Linux.executable());
        header.set_mode(if is_executable { 0o755 } else { 0o644 });
        archive.append_data(&mut header, entry_name(name, &relative), bytes.as_slice())?;
    }
    archive.into_inner()?.finish()?.flush()?;
    Ok(path)
}

/// Archive members always use forward slashes.
fn entry_name(package: &str, relative: &Path) -> String {
    let mut name = package.to_owned();
    for part in relative.components() {
        name.push('/');
        name.push_str(&part.as_os_str().to_string_lossy());
    }
    name
}

/// Copies the contents of `assets/` to the root of the APK's assets, and
/// `levels/` next to them.
pub fn android_assets() -> Result<()> {
    let root = workspace_root();
    let destination = root.join("android/app/src/main/assets");
    let count = copy_android_assets(&root, &destination)?;
    println!("{count} files copied to {}", destination.display());
    Ok(())
}

fn copy_android_assets(root: &Path, destination: &Path) -> Result<usize> {
    fsutil::remove_dir(destination)?;
    // Direct3D shaders and the textures of the desktop builds are of no use
    // there.
    let assets = fsutil::copy_tree(&root.join("assets"), destination, |file| {
        file.extension()
            .is_none_or(|e| e != "dxil" && e != "jpg" && e != "png")
    })?;
    let levels = fsutil::copy_tree(&root.join("levels"), &destination.join("levels"), |_| true)?;
    Ok(assets + levels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsutil::testing::TempDir;
    use std::io::Read;

    fn project(temp: &TempDir) -> PathBuf {
        let root = temp.path().join("project");
        for (path, content) in [
            ("bin", "binary"),
            ("LICENSE", "MIT"),
            ("README.md", "readme"),
            ("docs/THIRD_PARTY.md", "credits"),
            ("docs/licenses/fonts/ofl.txt", "OFL"),
            ("assets/env/environment.bin", "env"),
            ("assets/shaders/a.dxil", "dxil"),
            ("assets/shaders/a.spv", "spirv"),
            ("assets/textures/a.jpg", "jpeg"),
            ("assets/astc/a.bin", "blocks"),
            ("levels/campaign/01.json", "{}"),
        ] {
            fsutil::write(&root.join(path), content.as_bytes()).unwrap();
        }
        root
    }

    #[test]
    fn zip_contains_the_whole_game() {
        let temp = TempDir::new("zip");
        let root = project(&temp);
        let name = Platform::Windows.package_name();
        assert_eq!(name, format!("puzzle-factory-{VERSION}-windows-x86_64"));
        let staging = root.join("dist").join(&name);
        stage(&root, &root.join("bin"), Platform::Windows, &staging).unwrap();
        let path = write_zip(&staging, &name).unwrap();
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            format!("{name}.zip")
        );

        let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
        for (file, content) in [
            ("puzzle-factory.exe", "binary"),
            ("LICENSE.txt", "MIT"),
            ("THIRD_PARTY.md", "credits"),
            ("licenses/fonts/ofl.txt", "OFL"),
            ("assets/shaders/a.dxil", "dxil"),
            ("levels/campaign/01.json", "{}"),
        ] {
            let mut text = String::new();
            archive
                .by_name(&format!("{name}/{file}"))
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
            assert_eq!(text, content);
        }
        let phone = format!("{name}/assets/astc/a.bin");
        assert!(archive.by_name(&phone).is_err());
    }

    #[test]
    fn tarball_keeps_the_game_executable() {
        let temp = TempDir::new("tar");
        let root = project(&temp);
        let staging = root.join("dist/game");
        stage(&root, &root.join("bin"), Platform::Linux, &staging).unwrap();
        let path = write_tar_gz(&staging, "game").unwrap();
        let decoder = flate2::read::GzDecoder::new(File::open(path).unwrap());
        let mut archive = tar::Archive::new(decoder);
        let modes: Vec<(String, u32)> = archive
            .entries()
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let path = entry.path().unwrap().to_string_lossy().into_owned();
                (path, entry.header().mode().unwrap())
            })
            .collect();
        assert!(modes.contains(&("game/puzzle-factory".into(), 0o755)));
        assert!(modes.contains(&("game/assets/env/environment.bin".into(), 0o644)));
    }

    #[test]
    fn android_assets_replace_old_ones() {
        let temp = TempDir::new("android");
        let root = project(&temp);
        let destination = root.join("android/app/src/main/assets");
        fsutil::write(&destination.join("stale.txt"), b"old").unwrap();
        copy_android_assets(&root, &destination).unwrap();
        let files = fsutil::files_below(&destination).unwrap();
        let expected: Vec<PathBuf> = [
            "astc/a.bin",
            "env/environment.bin",
            "levels/campaign/01.json",
            "shaders/a.spv",
        ]
        .map(PathBuf::from)
        .into();
        assert_eq!(files, expected);
    }

    #[test]
    fn executables_with_foreign_libraries_are_refused() {
        let temp = TempDir::new("dll");
        let path = temp.path().join("game.exe");
        fsutil::write(&path, b"..KERNEL32.dll..").unwrap();
        check_runtime_libraries(&path).unwrap();
        fsutil::write(&path, b"..libwinpthread-1.dll..").unwrap();
        assert!(check_runtime_libraries(&path).is_err());
    }
}
