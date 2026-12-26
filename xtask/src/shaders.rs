//! Offline shader compilation.
//!
//! Every `crates/pf-render/shaders/<name>.<stage>.hlsl` becomes
//! `assets/shaders/<name>.<stage>.spv` for Vulkan and `.dxil` for Direct3D 12.
//! The results are checked in, so only people who change shaders need `dxc`.

use anyhow::{Context, Result, bail, ensure};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SOURCE_DIR: &str = "crates/pf-render/shaders";
const OUTPUT_DIR: &str = "assets/shaders";

const INSTALL_HINT: &str = "install the DirectX Shader Compiler from \
    https://github.com/microsoft/DirectXShaderCompiler/releases (or the Vulkan SDK, which includes it) \
    and put `dxc` on PATH, or point the DXC environment variable at the executable";

/// Compiles all shaders. Every failure is reported before giving up.
pub fn run() -> Result<()> {
    let root = workspace_root()?;
    let dxc = find_dxc()?;
    let output_dir = root.join(OUTPUT_DIR);
    fs::create_dir_all(&output_dir)
        .with_context(|| format!("cannot create {}", output_dir.display()))?;

    let sources = shader_sources(&root.join(SOURCE_DIR))?;
    let mut failures = Vec::new();
    for (path, stage) in &sources {
        for target in Target::ALL {
            let output = output_dir.join(output_name(path, target)?);
            match compile(&dxc, path, *stage, target, &output) {
                Ok(()) => println!(
                    "compiled {}",
                    output.strip_prefix(&root).unwrap_or(&output).display()
                ),
                Err(error) => {
                    eprintln!("error: {error:#}\n");
                    failures.push(output);
                }
            }
        }
    }
    ensure!(
        failures.is_empty(),
        "{} of {} shader builds failed",
        failures.len(),
        sources.len() * 2
    );
    println!("{} shaders are up to date in {OUTPUT_DIR}", sources.len());
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Vertex,
    Fragment,
}

impl Stage {
    /// `mesh.vert.hlsl` is a vertex shader and `mesh.frag.hlsl` a fragment shader.
    fn from_path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.strip_suffix(".hlsl")?;
        match name.rsplit_once('.')?.1 {
            "vert" => Some(Self::Vertex),
            "frag" => Some(Self::Fragment),
            _ => None,
        }
    }

    fn profile(self) -> &'static str {
        match self {
            Self::Vertex => "vs_6_0",
            Self::Fragment => "ps_6_0",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Target {
    SpirV,
    Dxil,
}

impl Target {
    const ALL: [Self; 2] = [Self::SpirV, Self::Dxil];

    fn extension(self) -> &'static str {
        match self {
            Self::SpirV => "spv",
            Self::Dxil => "dxil",
        }
    }

    fn arguments(self) -> &'static [&'static str] {
        match self {
            // Vulkan 1.0 is what the SDL GPU API and older phones support.
            Self::SpirV => &["-spirv", "-fspv-target-env=vulkan1.0"],
            Self::Dxil => &[],
        }
    }
}

fn workspace_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .context("xtask must live in a subdirectory of the workspace")
}

fn output_name(source: &Path, target: Target) -> Result<PathBuf> {
    let stem = source
        .file_stem()
        .with_context(|| format!("{} has no file name", source.display()))?;
    let mut name = OsString::from(stem);
    name.push(".");
    name.push(target.extension());
    Ok(name.into())
}

fn shader_sources(dir: &Path) -> Result<Vec<(PathBuf, Stage)>> {
    let entries = fs::read_dir(dir).with_context(|| format!("cannot list {}", dir.display()))?;
    let mut sources = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("cannot list {}", dir.display()))?
            .path();
        // `.hlsli` files are only included by others.
        if path.extension().is_none_or(|e| e != "hlsl") {
            continue;
        }
        let stage = Stage::from_path(&path).with_context(|| {
            format!(
                "{} must be named <name>.vert.hlsl or <name>.frag.hlsl",
                path.display()
            )
        })?;
        sources.push((path, stage));
    }
    ensure!(!sources.is_empty(), "no .hlsl files in {}", dir.display());
    sources.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(sources)
}

fn find_dxc() -> Result<PathBuf> {
    if let Some(path) = env::var_os("DXC") {
        let path = PathBuf::from(path);
        ensure!(
            path.is_file(),
            "DXC is set to {}, which is not a file; {INSTALL_HINT}",
            path.display()
        );
        return Ok(path);
    }
    let name = format!("dxc{}", env::consts::EXE_SUFFIX);
    env::var_os("PATH")
        .iter()
        .flat_map(env::split_paths)
        .map(|dir| dir.join(&name))
        .find(|candidate| candidate.is_file())
        .with_context(|| format!("cannot find `dxc`; {INSTALL_HINT}"))
}

fn compile(dxc: &Path, source: &Path, stage: Stage, target: Target, output: &Path) -> Result<()> {
    let result = Command::new(dxc)
        .args(["-T", stage.profile(), "-E", "main", "-O3", "-WX"])
        .args(target.arguments())
        .arg(source)
        .arg("-Fo")
        .arg(output)
        .output()
        .with_context(|| format!("cannot run {}; {INSTALL_HINT}", dxc.display()))?;
    if !result.status.success() {
        bail!(
            "{} to {} failed ({})\n{}",
            source.display(),
            target.extension(),
            result.status,
            String::from_utf8_lossy(&result.stderr).trim_end()
        );
    }
    let size = fs::metadata(output).map(|m| m.len()).unwrap_or(0);
    ensure!(
        size > 0,
        "dxc reported success but wrote nothing to {}",
        output.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_comes_from_the_file_name() {
        assert_eq!(
            Stage::from_path(Path::new("a/mesh.vert.hlsl")),
            Some(Stage::Vertex)
        );
        assert_eq!(
            Stage::from_path(Path::new("post.frag.hlsl")),
            Some(Stage::Fragment)
        );
        assert_eq!(Stage::from_path(Path::new("mesh.hlsl")), None);
        assert_eq!(Stage::from_path(Path::new("common.hlsli")), None);
    }

    #[test]
    fn output_keeps_name_and_stage() {
        let name = output_name(Path::new("x/ui.frag.hlsl"), Target::Dxil).unwrap();
        assert_eq!(name, Path::new("ui.frag.dxil"));
    }

    #[test]
    fn repository_shaders_are_all_named_correctly() {
        let dir = workspace_root().unwrap().join(SOURCE_DIR);
        assert!(shader_sources(&dir).unwrap().len() > 10);
    }
}
