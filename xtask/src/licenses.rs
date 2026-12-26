//! Lists the Rust crates in the game with their licences.
//!
//! `docs/licenses/RUST_CRATES.md` is for reading. `docs/licenses/NOTICES.txt`
//! holds every notice that has to accompany the program in one plain text, with
//! the hand-written files of `docs/licenses` first.

use crate::{fsutil, workspace_root};
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The platforms that the game is made for; each may need other crates.
const TARGETS: [&str; 3] = [
    "x86_64-pc-windows-gnu",
    "aarch64-linux-android",
    "x86_64-unknown-linux-gnu",
];

/// Licences that allow shipping a crate in a program under the MIT licence with
/// nothing but its notice. Anything else has to be looked at by a person.
const ACCEPTED: [&str; 11] = [
    "0BSD",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "ISC",
    "MIT",
    "Unicode-3.0",
    "Unlicense",
    "Zlib",
];

/// Notices of crates that were published without a licence file.
const SUPPLIED: [(&str, &str); 1] = [("tono-core", "docs/licenses/audio/tono-MIT.txt")];

const LIST: &str = "docs/licenses/RUST_CRATES.md";
const NOTICES: &str = "docs/licenses/NOTICES.txt";

/// `(heading, folder or file)` of what [`NOTICES`] takes from the repository.
const OTHER_NOTICES: [(&str, &str); 5] = [
    ("Puzzle Factory", "LICENSE"),
    ("Libraries", "docs/licenses/software"),
    ("Sound", "docs/licenses/audio"),
    ("Fonts", "docs/licenses/fonts"),
    ("Textures and light", "docs/licenses/textures"),
];

struct Crate {
    name: String,
    version: String,
    license: String,
    /// Part of the executable, and not only of the compiler's work.
    shipped: bool,
    /// Positions in [`Texts`].
    texts: Vec<usize>,
}

/// Licence texts, each of them once. Many crates share the same.
#[derive(Default)]
struct Texts(Vec<String>);

impl Texts {
    fn add(&mut self, text: &str) -> usize {
        let text = tidy(text);
        // Line breaks and indentation are no difference.
        let same = |other: &String| text.split_whitespace().eq(other.split_whitespace());
        match self.0.iter().position(same) {
            Some(index) => index,
            None => {
                self.0.push(text);
                self.0.len() - 1
            }
        }
    }
}

/// Writes both files, or with `check` only compares them.
pub fn run(check: bool) -> Result<()> {
    let root = workspace_root();
    let (crates, texts) = collect(&root)?;
    let mut outdated = Vec::new();
    for (name, content) in [
        (LIST, markdown(&crates, &texts)),
        (NOTICES, notices(&root, &crates, &texts)?),
    ] {
        let path = root.join(name);
        if !check {
            fsutil::write(&path, content.as_bytes())?;
            println!("{name} ({} KiB)", content.len() / 1024);
        } else if fs::read_to_string(&path)
            .unwrap_or_default()
            .replace('\r', "")
            != content
        {
            outdated.push(name);
        }
    }
    ensure!(
        outdated.is_empty(),
        "outdated: {}; run `cargo xtask licenses` and commit the result",
        outdated.join(", ")
    );
    println!(
        "{} crates, {} of them in the game, all under accepted licences",
        crates.len(),
        crates.iter().filter(|c| c.shipped).count()
    );
    Ok(())
}

fn cargo(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()
        .context("cannot run cargo")?;
    ensure!(
        output.status.success(),
        "cargo {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

/// `(name, version)` of the crates below the game for a platform. `cargo
/// metadata` cannot tell: it mixes in the features that other members of the
/// workspace need.
fn tree(root: &Path, target: &str, edges: &str) -> Result<Vec<(String, String)>> {
    let args = [
        "tree",
        "--locked",
        "--package",
        "pf-game",
        "--edges",
        edges,
        "--target",
        target,
        "--prefix",
        "none",
        "--no-dedupe",
        "--format",
        "{p}",
    ];
    let output = String::from_utf8(cargo(root, &args)?)?;
    let mut found: Vec<(String, String)> = output.lines().filter_map(parse_package).collect();
    found.sort();
    found.dedup();
    ensure!(!found.is_empty(), "cargo tree lists nothing for {target}");
    Ok(found)
}

/// Reads `name v1.2.3 (more)`.
fn parse_package(line: &str) -> Option<(String, String)> {
    let mut words = line.split_whitespace();
    let name = words.next()?;
    let version = words.next()?.strip_prefix('v')?;
    Some((name.to_owned(), version.to_owned()))
}

fn collect(root: &Path) -> Result<(Vec<Crate>, Texts)> {
    // Whether each crate is part of the executable.
    let mut wanted: BTreeMap<(String, String), bool> = BTreeMap::new();
    for target in TARGETS {
        for package in tree(root, target, "normal")? {
            wanted.entry(package).or_default();
        }
        for package in tree(root, target, "normal,no-proc-macro")? {
            wanted.insert(package, true);
        }
    }
    let metadata = cargo(root, &["metadata", "--locked", "--format-version", "1"])?;
    let metadata: Value = serde_json::from_slice(&metadata)?;
    let packages = metadata["packages"]
        .as_array()
        .context("cargo metadata lists no packages")?;

    let mut texts = Texts::default();
    let mut crates = Vec::new();
    let mut problems = Vec::new();
    for ((name, version), shipped) in wanted {
        let package = packages
            .iter()
            .find(|p| p["name"] == name.as_str() && p["version"] == version.as_str())
            .with_context(|| format!("cargo metadata does not know {name} {version}"))?;
        if package["source"].is_null() {
            // Our own crates.
            continue;
        }
        let license = package["license"].as_str().unwrap_or_default().to_owned();
        match is_accepted(&license) {
            Some(true) => {}
            Some(false) => problems.push(format!("{name} {version} is under {license}")),
            None => problems.push(format!("{name} {version}: unclear licence `{license}`")),
        }
        let manifest = package["manifest_path"].as_str().unwrap_or_default();
        let folder = Path::new(manifest)
            .parent()
            .with_context(|| format!("{name} has no manifest"))?;
        let mut files = license_files(folder)?;
        if let Some(named) = package["license_file"].as_str() {
            files.push(folder.join(named));
        }
        for (_, path) in SUPPLIED.iter().filter(|(supplied, _)| *supplied == name) {
            files.push(root.join(path));
        }
        let mut found = Vec::new();
        for file in files {
            let bytes =
                fs::read(&file).with_context(|| format!("cannot read {}", file.display()))?;
            found.push(texts.add(&String::from_utf8_lossy(&bytes)));
        }
        found.sort_unstable();
        found.dedup();
        crates.push(Crate {
            name,
            version,
            license,
            shipped,
            texts: found,
        });
    }
    // The terms of the Apache License are the same for everybody, so any copy
    // will do for the crates that forgot theirs.
    let apache = texts.0.iter().position(|text| is_apache(text));
    for entry in crates.iter_mut().filter(|c| c.texts.is_empty()) {
        match apache {
            Some(index) if allows(&entry.license, "Apache-2.0") => entry.texts.push(index),
            _ => problems.push(format!(
                "{} {} has no licence file; add its notice to SUPPLIED in xtask/src/licenses.rs",
                entry.name, entry.version
            )),
        }
    }
    if !problems.is_empty() {
        bail!("these crates need attention:\n  {}", problems.join("\n  "));
    }
    Ok((crates, texts))
}

/// Licence and notice files at the top of a crate, sorted by name.
fn license_files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in
        fs::read_dir(folder).with_context(|| format!("cannot list {}", folder.display()))?
    {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_uppercase();
        let named = ["LICENSE", "LICENCE", "UNLICENSE", "COPYING", "COPYRIGHT"]
            .iter()
            .chain(&["NOTICE"])
            .any(|start| name.starts_with(start));
        if named && entry.path().is_file() {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn is_apache(text: &str) -> bool {
    text.contains("TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION")
        && text.contains("Apache License")
}

/// Without trailing spaces and surrounding empty lines.
fn tidy(text: &str) -> String {
    let lines: Vec<&str> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
        .collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

/// Whether a licence expression can be met with accepted licences only. `None`
/// if it cannot be read.
fn is_accepted(expression: &str) -> Option<bool> {
    evaluate(expression, &|name| ACCEPTED.contains(&name))
}

/// Whether a crate can be used under this licence alone.
fn allows(expression: &str, license: &str) -> bool {
    evaluate(expression, &|name| name == license) == Some(true)
}

/// Evaluates an SPDX licence expression, or one in the old form `MIT/ISC`.
fn evaluate(expression: &str, accept: &dyn Fn(&str) -> bool) -> Option<bool> {
    let spaced = expression
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace('/', " OR ");
    let words: Vec<&str> = spaced.split_whitespace().collect();
    let mut rest = &words[..];
    let result = any_of(&mut rest, accept)?;
    rest.is_empty().then_some(result)
}

fn any_of(rest: &mut &[&str], accept: &dyn Fn(&str) -> bool) -> Option<bool> {
    let mut result = all_of(rest, accept)?;
    while rest.first() == Some(&"OR") {
        *rest = &rest[1..];
        result |= all_of(rest, accept)?;
    }
    Some(result)
}

fn all_of(rest: &mut &[&str], accept: &dyn Fn(&str) -> bool) -> Option<bool> {
    let mut result = single(rest, accept)?;
    while rest.first() == Some(&"AND") {
        *rest = &rest[1..];
        result &= single(rest, accept)?;
    }
    Some(result)
}

fn single(rest: &mut &[&str], accept: &dyn Fn(&str) -> bool) -> Option<bool> {
    let (first, after) = rest.split_first()?;
    *rest = after;
    match *first {
        "(" => {
            let result = any_of(rest, accept)?;
            (rest.first() == Some(&")")).then(|| *rest = &rest[1..])?;
            Some(result)
        }
        ")" | "AND" | "OR" | "WITH" => None,
        name => {
            // Exceptions only ever permit more.
            if rest.first() == Some(&"WITH") {
                rest.get(1)?;
                *rest = &rest[2..];
            }
            Some(accept(name))
        }
    }
}

fn markdown(crates: &[Crate], texts: &Texts) -> String {
    let mut out = String::from(
        "# Rust crates\n\n\
         Written by `cargo xtask licenses`; do not edit it by hand. It covers the Windows,\n\
         Android and Linux builds. The numbers lead to the licence texts below, as found\n\
         in the sources of the crates. Of several licences joined with \"OR\" any one may be\n\
         chosen.\n",
    );
    for (title, about, shipped) in [
        ("In the game", "These crates are part of the program.", true),
        (
            "Only for building",
            "Procedural macros and what they need. They run in the compiler and are not part of\nthe program.",
            false,
        ),
    ] {
        let _ = write!(
            out,
            "\n## {title}\n\n{about}\n\n| Crate | Version | Licence | Texts |\n| --- | --- | --- | --- |\n"
        );
        for entry in crates.iter().filter(|c| c.shipped == shipped) {
            let links: Vec<String> = entry
                .texts
                .iter()
                .map(|index| format!("[{0}](#text-{0})", index + 1))
                .collect();
            let _ = writeln!(
                out,
                "| [{0}](https://crates.io/crates/{0}) | {1} | {2} | {3} |",
                entry.name,
                entry.version,
                entry.license,
                links.join(", ")
            );
        }
    }
    out.push_str("\n## Licence texts\n");
    for (index, text) in texts.0.iter().enumerate() {
        // Some texts are written in Markdown and may contain fences.
        let _ = write!(out, "\n### Text {}\n\n````text\n{text}\n````\n", index + 1);
    }
    out
}

fn notices(root: &Path, crates: &[Crate], texts: &Texts) -> Result<String> {
    let line = "=".repeat(78);
    let mut out = String::from(
        "Licences and notices of Puzzle Factory and of everything in it.\n\
         Written by `cargo xtask licenses`; do not edit it by hand.\n",
    );
    for (title, source) in OTHER_NOTICES {
        let path = root.join(source);
        let files = if path.is_dir() {
            let below = fsutil::files_below(&path)?;
            below.iter().map(|file| path.join(file)).collect()
        } else {
            vec![path]
        };
        for file in files {
            let text = fs::read_to_string(&file)
                .with_context(|| format!("cannot read {}", file.display()))?;
            let name = file.file_stem().unwrap_or_default().to_string_lossy();
            let _ = write!(
                out,
                "\n{line}\n{title}: {name}\n{line}\n\n{}\n",
                tidy(&text)
            );
        }
    }
    let shipped = || crates.iter().filter(|c| c.shipped);
    let _ = write!(out, "\n{line}\nRust crates\n{line}\n\n");
    for entry in shipped() {
        let _ = writeln!(out, "{} {}: {}", entry.name, entry.version, entry.license);
    }
    for (index, text) in texts.0.iter().enumerate() {
        let users: Vec<&str> = shipped()
            .filter(|c| c.texts.contains(&index))
            .map(|c| c.name.as_str())
            .collect();
        if users.is_empty() {
            continue;
        }
        let _ = write!(out, "\n{line}\n{}\n{line}\n\n{text}\n", wrap(&users));
    }
    Ok(out)
}

/// Joins names with commas into lines of at most 78 letters.
fn wrap(names: &[&str]) -> String {
    let (mut out, mut width) = (String::new(), 0);
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push(',');
            if width + name.len() + 3 > 78 {
                out.push('\n');
                width = 0;
            } else {
                out.push(' ');
                width += 2;
            }
        }
        out.push_str(name);
        width += name.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licence_expressions_are_understood() {
        for good in [
            "MIT",
            "MIT OR Apache-2.0",
            "MIT/Apache-2.0",
            "(MIT OR Apache-2.0) AND Unicode-3.0",
            "GPL-3.0 OR MIT",
            "Apache-2.0 WITH LLVM-exception",
        ] {
            assert_eq!(is_accepted(good), Some(true), "{good}");
        }
        for bad in ["GPL-3.0", "MIT AND GPL-3.0", "MPL-2.0"] {
            assert_eq!(is_accepted(bad), Some(false), "{bad}");
        }
        for broken in ["", "(MIT", "MIT)", "MIT Zlib", "OR MIT", "MIT WITH"] {
            assert_eq!(is_accepted(broken), None, "{broken}");
        }
        assert!(allows("MIT OR Apache-2.0", "Apache-2.0"));
        assert!(!allows("MIT AND Apache-2.0", "Apache-2.0"));
    }

    #[test]
    fn equal_texts_are_kept_once() {
        let mut texts = Texts::default();
        assert_eq!(texts.add("Permission is\n  granted. \n\n"), 0);
        assert_eq!(texts.add("Permission is granted."), 0);
        assert_eq!(texts.add("Copyright A. Permission is granted."), 1);
        assert_eq!(texts.0[0], "Permission is\n  granted.");
    }

    #[test]
    fn packages_are_read_from_the_tree() {
        let package = |line| parse_package(line);
        let glam = Some(("glam".to_owned(), "0.33.12".to_owned()));
        assert_eq!(package("glam v0.33.12"), glam);
        assert_eq!(package("glam v0.33.12 (/home/me/glam)"), glam);
        assert_eq!(package(""), None);
    }

    #[test]
    fn long_lists_of_names_are_wrapped() {
        let names = vec!["abcdefgh"; 20];
        let text = wrap(&names);
        assert!(text.lines().count() > 1 && text.lines().all(|l| l.len() <= 78));
        assert_eq!(text.matches("abcdefgh").count(), 20);
    }
}
