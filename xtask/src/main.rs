//! Developer automation, run with `cargo xtask <command>`.

mod compress;
mod dist;
mod environment;
mod fsutil;
mod licenses;
mod models;
mod shaders;
mod textures;

use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

const USAGE: &str = "\
Usage: cargo xtask <command> [options]

Commands:
  shaders                     Compile the HLSL shaders to SPIR-V and DXIL
  textures <raw dir> [--only name,name] [--preview <dir>]
                              Build assets/textures from the downloaded scans.
                              --only rebuilds just the named textures and
                              --preview also writes 2x2 repeats for inspection
  compress [--only name,name] Make the ASTC textures of the Android build from
                              assets/textures. Run it after every change there
  models <name.glb>...        Reduce detailed models to assets/models and pack the
                              texture atlases they belong to
  environment <file.hdr|file.exr> [--rotate <degrees>] [--floor-chroma r,g,b]
              [--max-saturation <0..1>] [--preview <file.png>]
                              Prefilter an equirectangular HDR panorama into
                              assets/env/environment.bin
  dist-windows [--no-build]   Build and package the Windows x86_64 release
  dist-linux [--no-build]     Build and package the Linux release
  android-assets              Copy the game data into the Android project
  licenses [--check]          Write docs/licenses/RUST_CRATES.md and NOTICES.txt.
                              --check only tells whether they are up to date
  help                        Show this text

See docs/ASSETS.md for where the source files come from.";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    match command.as_str() {
        "shaders" => {
            no_arguments(command, rest)?;
            shaders::run()
        }
        "textures" => {
            let args = Arguments::parse(rest, &["--only", "--preview"], &[])?;
            let [raw_dir] = args.positional.as_slice() else {
                bail!("`textures` needs the directory with the source scans\n\n{USAGE}");
            };
            textures::run(
                Path::new(raw_dir),
                args.option("--only"),
                args.option("--preview").map(Path::new),
            )
        }
        "compress" => {
            let args = Arguments::parse(rest, &["--only"], &[])?;
            if !args.positional.is_empty() {
                bail!("`compress` takes only --only\n\n{USAGE}");
            }
            compress::run(args.option("--only"))
        }
        "models" => {
            let args = Arguments::parse(rest, &[], &[])?;
            let sources: Vec<PathBuf> = args.positional.iter().map(PathBuf::from).collect();
            models::run(&sources)
        }
        "environment" => {
            let args = Arguments::parse(
                rest,
                &[
                    "--rotate",
                    "--floor-chroma",
                    "--max-saturation",
                    "--preview",
                ],
                &[],
            )?;
            let [source] = args.positional.as_slice() else {
                bail!("`environment` needs exactly one .hdr or .exr file\n\n{USAGE}");
            };
            let options = environment::Options::parse(
                args.option("--rotate"),
                args.option("--floor-chroma"),
                args.option("--max-saturation"),
                args.option("--preview"),
            )?;
            environment::run(Path::new(source), &options)
        }
        "dist-windows" | "dist-linux" => {
            let args = Arguments::parse(rest, &[], &["--no-build"])?;
            if !args.positional.is_empty() {
                bail!("`{command}` takes no arguments\n\n{USAGE}");
            }
            let platform = if command == "dist-windows" {
                dist::Platform::Windows
            } else {
                dist::Platform::Linux
            };
            dist::run(platform, !args.flag("--no-build"))
        }
        "android-assets" => {
            no_arguments(command, rest)?;
            dist::android_assets()
        }
        "licenses" => {
            let args = Arguments::parse(rest, &[], &["--check"])?;
            if !args.positional.is_empty() {
                bail!("`licenses` takes only --check\n\n{USAGE}");
            }
            licenses::run(args.flag("--check"))
        }
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        other => bail!("unknown command `{other}`\n\n{USAGE}"),
    }
}

/// Root of the workspace, independent of the current directory.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the workspace")
        .to_path_buf()
}

fn no_arguments(command: &str, rest: &[String]) -> Result<()> {
    if !rest.is_empty() {
        bail!("`{command}` takes no arguments\n\n{USAGE}");
    }
    Ok(())
}

/// Command line split into positional arguments, `--name value` options and
/// `--name` flags.
#[derive(Debug, Default)]
struct Arguments {
    positional: Vec<String>,
    options: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Arguments {
    fn parse(args: &[String], options: &[&str], flags: &[&str]) -> Result<Self> {
        let mut parsed = Self::default();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            if options.contains(&arg.as_str()) {
                let Some(value) = iter.next() else {
                    bail!("option `{arg}` needs a value\n\n{USAGE}");
                };
                parsed.options.push((arg.clone(), value.clone()));
            } else if flags.contains(&arg.as_str()) {
                parsed.flags.push(arg.clone());
            } else if arg.starts_with("--") {
                bail!("unknown option `{arg}`\n\n{USAGE}");
            } else {
                parsed.positional.push(arg.clone());
            }
        }
        Ok(parsed)
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn arguments_are_split_by_kind() {
        let args = Arguments::parse(
            &strings(&["raw", "--only", "rope", "--no-build"]),
            &["--only"],
            &["--no-build"],
        )
        .unwrap();
        assert_eq!(args.positional, ["raw"]);
        assert_eq!(args.option("--only"), Some("rope"));
        assert_eq!(args.option("--preview"), None);
        assert!(args.flag("--no-build"));
    }

    #[test]
    fn bad_arguments_are_rejected() {
        assert!(Arguments::parse(&strings(&["--what"]), &[], &[]).is_err());
        assert!(Arguments::parse(&strings(&["--only"]), &["--only"], &[]).is_err());
    }
}
