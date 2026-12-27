//! Embeds the game data, the licences and the Windows resources, and sets the linker options
//! that Android needs.

use std::path::{Path, PathBuf};
use std::{env, fs, io::Write};

/// Collects all files below `dir` as `(name, path)`, with names relative to
/// `root` and `/` as separator.
fn walk(root: &Path, dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    // Watching the folder notices new and deleted files.
    println!("cargo:rerun-if-changed={}", dir.display());
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, prefix, out);
        } else if let Ok(name) = path.strip_prefix(root) {
            println!("cargo:rerun-if-changed={}", path.display());
            let name = name.to_string_lossy().replace('\\', "/");
            out.push((format!("{prefix}{name}"), path));
        }
    }
}

/// The licences of others require that their text comes with the program.
fn pack_notices(workspace: &Path) {
    let path = workspace.join("docs/licenses/NOTICES.txt");
    println!("cargo:rerun-if-changed={}", path.display());
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{}: {e}; run `cargo xtask licenses`", path.display()));
    // Git may have changed the ends of the lines.
    let text = text.replace('\r', "");
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 9);
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("notices.z");
    fs::write(out, packed).unwrap();
}

fn main() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace = manifest_dir.join("../..");
    if target_os == "android" {
        // Phones with 16 KB memory pages refuse libraries aligned to 4 KB.
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,max-page-size=16384");
        // Fail here instead of on the phone when anything is missing.
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,defs");
    }

    let windows = workspace.join("windows");
    println!("cargo:rerun-if-changed={}", windows.display());
    if target_os == "windows" {
        embed_resource::compile_for(
            windows.join("puzzle-factory.rc"),
            ["puzzle-factory"],
            embed_resource::NONE,
        )
        .manifest_optional()
        .unwrap();
    }

    let mut files = Vec::new();
    for (folder, prefix) in [("assets", ""), ("levels", "levels/")] {
        let root = workspace.join(folder);
        walk(&root, &root, prefix, &mut files);
    }
    // Phones read other textures than desktop graphics cards, and Direct3D
    // shaders are dead weight there.
    let foreign = |name: &str| {
        if target_os == "android" {
            [".dxil", ".jpg", ".png"].iter().any(|e| name.ends_with(e))
        } else {
            name.starts_with("astc/")
        }
    };
    files.retain(|(name, _)| {
        let hidden = name.rsplit('/').next().is_some_and(|n| n.starts_with('.'));
        !hidden && !name.ends_with(".md") && !foreign(name)
    });
    files.sort();
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("embedded.rs");
    let mut code = fs::File::create(out).unwrap();
    writeln!(code, "pub static FILES: &[(&str, &[u8])] = &[").unwrap();
    for (name, path) in files {
        let path = path.canonicalize().unwrap();
        writeln!(code, "    ({name:?}, include_bytes!({path:?})),").unwrap();
    }
    writeln!(code, "];").unwrap();
    pack_notices(&workspace);
}
