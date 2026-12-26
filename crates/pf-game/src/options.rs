//! Command line, mostly for automated screenshots and tests.

use crate::i18n::Lang;
use pf_render::Quality;
use pf_ui::Insets;
use std::path::PathBuf;

/// Screen to start with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartScreen {
    #[default]
    Title,
    Levels,
    Play,
    Editor,
    MyLevels,
    Settings,
    Credits,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// Runs without a window and saves a picture there at the end.
    pub shot: Option<PathBuf>,
    /// Size of the picture or of the window.
    pub size: Option<(u32, u32)>,
    pub screen: Option<StartScreen>,
    /// A level file, or the position in the campaign counted from 1.
    pub level: Option<String>,
    /// Frames to simulate before the picture is taken, or before quitting.
    pub frames: Option<u32>,
    /// Starts the machine at once.
    pub run: bool,
    /// Adds the reference solution of the level.
    pub solution: bool,
    /// Defaults to the choice of the player or the system language.
    pub lang: Option<Lang>,
    pub quality: Option<Quality>,
    /// Shows the interface as on a touch screen.
    pub touch: bool,
    /// Pixels per logical pixel of the interface.
    pub scale: Option<f32>,
    /// Screen edges to leave free, to test phones with cut-outs.
    pub insets: Option<Insets>,
    /// Scripted input, see [`crate::script`].
    pub script: Option<PathBuf>,
    /// Overrides the choice of the player.
    pub fullscreen: Option<bool>,
    /// Where settings and levels are kept instead of the usual folder.
    pub data: Option<PathBuf>,
    /// A level file to offer, as when it is opened with the game.
    pub file: Option<PathBuf>,
}

fn number<T: std::str::FromStr>(text: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("invalid number: {text}"))
}

impl Options {
    pub fn from_args(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut o = Self::default();
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(format!("missing value for {arg}"));
            match arg.as_str() {
                "--shot" => o.shot = Some(value()?.into()),
                "--size" => {
                    let text = value()?;
                    let (w, h) = text.split_once('x').ok_or("--size: use WIDTHxHEIGHT")?;
                    let size: (u32, u32) = (number(w)?, number(h)?);
                    if !(16..=8192).contains(&size.0) || !(16..=8192).contains(&size.1) {
                        return Err(format!("--size: {text} is out of range"));
                    }
                    o.size = Some(size);
                }
                "--screen" => {
                    o.screen = Some(match value()?.as_str() {
                        "title" => StartScreen::Title,
                        "levels" => StartScreen::Levels,
                        "play" => StartScreen::Play,
                        "editor" => StartScreen::Editor,
                        "my-levels" => StartScreen::MyLevels,
                        "settings" => StartScreen::Settings,
                        "credits" => StartScreen::Credits,
                        other => return Err(format!("unknown screen: {other}")),
                    });
                }
                "--level" => o.level = Some(value()?),
                "--frames" => o.frames = Some(number(&value()?)?),
                "--run" => o.run = true,
                "--solution" => o.solution = true,
                "--lang" => {
                    let code = value()?;
                    let lang = Lang::from_code(&code);
                    o.lang = Some(lang.ok_or(format!("unknown language: {code}"))?);
                }
                "--quality" => {
                    o.quality = Some(match value()?.as_str() {
                        "low" => Quality::Low,
                        "medium" => Quality::Medium,
                        "high" => Quality::High,
                        other => return Err(format!("unknown quality: {other}")),
                    });
                }
                "--touch" => o.touch = true,
                "--scale" => {
                    let scale: f32 = number(&value()?)?;
                    if !(0.25..=8.0).contains(&scale) {
                        return Err(format!("--scale: {scale} is out of range"));
                    }
                    o.scale = Some(scale);
                }
                "--insets" => {
                    let text = value()?;
                    let sides: Result<Vec<f32>, _> = text.split(',').map(number).collect();
                    let [left, top, right, bottom] = sides?[..] else {
                        return Err("--insets: use LEFT,TOP,RIGHT,BOTTOM".into());
                    };
                    o.insets = Some(Insets {
                        left,
                        top,
                        right,
                        bottom,
                    });
                }
                "--script" => o.script = Some(value()?.into()),
                "--fullscreen" => o.fullscreen = Some(true),
                "--windowed" => o.fullscreen = Some(false),
                "--data" => o.data = Some(value()?.into()),
                file if !file.starts_with('-') && !file.is_empty() && o.file.is_none() => {
                    o.file = Some(file.into());
                }
                _ => return Err(format!("unknown option: {arg}")),
            }
        }
        if o.level.is_some() && o.screen.is_none() {
            o.screen = Some(StartScreen::Play);
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, String> {
        Options::from_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn options_are_understood() {
        let o = parse("--shot a.png --size 2400x1080 --screen settings --frames 30 --lang es-MX")
            .unwrap();
        assert_eq!(o.size, Some((2400, 1080)));
        assert_eq!(o.screen, Some(StartScreen::Settings));
        assert_eq!((o.frames, o.lang), (Some(30), Some(Lang::Es)));
        assert_eq!(parse("--windowed").unwrap().fullscreen, Some(false));
        assert_eq!(
            parse("--level 3 --run").unwrap().screen,
            Some(StartScreen::Play)
        );
        let o = parse("--data /tmp/x my.json").unwrap();
        assert_eq!(o.file, Some("my.json".into()));
        assert_eq!(o.data, Some("/tmp/x".into()));
        assert_eq!(parse("").unwrap(), Options::default());
    }

    #[test]
    fn mistakes_are_reported() {
        for line in [
            "--size 800",
            "--size 0x5",
            "--frames x",
            "--screen nowhere",
            "--shot",
            "--scale NaN",
            "--insets 1,2",
            "--what",
            "a.json b.json",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
