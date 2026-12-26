//! Replays simple input for interface tests.
//!
//! One command per line; `#` starts a comment. A place is a pair of pixels, a
//! point of the machine in metres (`world:3.5,2`), or the name of a control
//! (`play`, `part:bowling_ball`).
//!
//! ```text
//! wait 30                      # frames
//! move 640 360 [frames]        # glides there
//! down
//! up
//! tap play
//! drag part:wood_plank world:5,3
//! key r                        # letters, digits, space, escape, left, ctrl+z ...
//! wheel 1                      # notches away from the user
//! text Hello
//! hold shift                   # until `release shift`
//! paste some text              # as if it came from the clipboard
//! shot out.png
//! ```

use glam::{Vec2, vec2};
use std::collections::VecDeque;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Pixels(Vec2),
    World(Vec2),
    Control(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Wait(u32),
    Move(Place, u32),
    Do(Action),
}

/// Something that happens in one frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// The pointer moves to this pixel.
    Point(Vec2),
    Down,
    Up,
    Key(String),
    Wheel(f32),
    Text(String),
    /// Holds or releases the shift key.
    Shift(bool),
    /// Contents of the clipboard arrive.
    Paste(String),
    Shot(PathBuf),
}

/// Frames that a scripted drag takes.
const DRAG_FRAMES: u32 = 14;

#[derive(Clone, Debug, Default)]
pub struct Script {
    steps: VecDeque<Step>,
    position: Vec2,
    /// Start of the current movement and frames spent on it.
    moving: Option<(Vec2, u32)>,
}

impl Script {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut steps = VecDeque::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if !line.is_empty() {
                parse_line(line, &mut steps)
                    .map_err(|why| format!("script line {}: {why}: {line}", index + 1))?;
            }
        }
        Ok(Self {
            steps,
            ..Self::default()
        })
    }

    pub fn finished(&self) -> bool {
        self.steps.is_empty()
    }

    /// What happens in the next frame. `locate` finds named places.
    pub fn frame(
        &mut self,
        locate: impl Fn(&Place) -> Option<Vec2>,
    ) -> Result<Vec<Action>, String> {
        let mut actions = Vec::new();
        while let Some(step) = self.steps.front_mut() {
            match step {
                Step::Wait(0) => {}
                Step::Wait(frames) => {
                    *frames -= 1;
                    return Ok(actions);
                }
                Step::Move(place, frames) => {
                    let to = match place {
                        Place::Pixels(p) => *p,
                        other => locate(other).ok_or(format!("cannot find {other:?}"))?,
                    };
                    let (from, done) = self.moving.unwrap_or((self.position, 0));
                    let t = (done + 1) as f32 / (*frames).max(1) as f32;
                    self.position = from.lerp(to, t.min(1.0));
                    actions.push(Action::Point(self.position));
                    if t < 1.0 {
                        self.moving = Some((from, done + 1));
                        return Ok(actions);
                    }
                    self.moving = None;
                }
                Step::Do(action) => {
                    actions.push(action.clone());
                    self.steps.pop_front();
                    // One thing per frame, as with a real hand.
                    return Ok(actions);
                }
            }
            self.steps.pop_front();
        }
        Ok(actions)
    }
}

fn parse_line(line: &str, steps: &mut VecDeque<Step>) -> Result<(), &'static str> {
    let (command, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    let mut words = rest.split_whitespace().peekable();
    match command {
        "wait" => steps.push_back(Step::Wait(
            words
                .next()
                .unwrap_or("1")
                .parse()
                .map_err(|_| "not a number")?,
        )),
        "move" => {
            let place = parse_place(&mut words)?;
            let frames = words.next().unwrap_or("1").parse();
            steps.push_back(Step::Move(place, frames.map_err(|_| "not a number")?));
        }
        "down" => steps.push_back(Step::Do(Action::Down)),
        "up" => steps.push_back(Step::Do(Action::Up)),
        "tap" => {
            steps.push_back(Step::Move(parse_place(&mut words)?, 1));
            // Controls need a frame to notice the pointer.
            steps.extend([
                Step::Wait(2),
                Step::Do(Action::Down),
                Step::Wait(1),
                Step::Do(Action::Up),
                Step::Wait(3),
            ]);
        }
        "drag" => {
            let (from, to) = (parse_place(&mut words)?, parse_place(&mut words)?);
            steps.push_back(Step::Move(from, 1));
            steps.extend([Step::Wait(2), Step::Do(Action::Down), Step::Wait(1)]);
            steps.push_back(Step::Move(to, DRAG_FRAMES));
            steps.extend([Step::Wait(3), Step::Do(Action::Up), Step::Wait(3)]);
        }
        "key" if !rest.is_empty() => steps.push_back(Step::Do(Action::Key(rest.to_lowercase()))),
        "wheel" => {
            let notches = rest.parse().map_err(|_| "not a number")?;
            steps.push_back(Step::Do(Action::Wheel(notches)));
        }
        "hold" if rest == "shift" => steps.push_back(Step::Do(Action::Shift(true))),
        "release" if rest == "shift" => steps.push_back(Step::Do(Action::Shift(false))),
        "paste" if !rest.is_empty() => steps.push_back(Step::Do(Action::Paste(rest.to_owned()))),
        "text" if !rest.is_empty() => steps.push_back(Step::Do(Action::Text(rest.to_owned()))),
        "shot" if !rest.is_empty() => steps.push_back(Step::Do(Action::Shot(rest.into()))),
        _ => return Err("unknown command"),
    }
    Ok(())
}

fn parse_place<'a>(words: &mut impl Iterator<Item = &'a str>) -> Result<Place, &'static str> {
    let word = words.next().ok_or("a place is missing")?;
    let number = |text: &str| {
        let value: f32 = text.parse().map_err(|_| "not a number")?;
        value.is_finite().then_some(value).ok_or("not a number")
    };
    if let Some(point) = word.strip_prefix("world:") {
        let (x, y) = point.split_once(',').ok_or("use world:X,Y")?;
        return Ok(Place::World(vec2(number(x)?, number(y)?)));
    }
    if word.starts_with(|c: char| c.is_ascii_digit() || c == '-') {
        let y = words.next().ok_or("the second coordinate is missing")?;
        return Ok(Place::Pixels(vec2(number(word)?, number(y)?)));
    }
    Ok(Place::Control(word.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Vec<Vec<Action>> {
        let mut script = Script::parse(text).unwrap();
        let mut frames = Vec::new();
        while !script.finished() {
            let locate = |place: &Place| match place {
                Place::World(p) => Some(*p * 10.0),
                Place::Control(name) if name == "play" => Some(vec2(7.0, 8.0)),
                _ => None,
            };
            frames.push(script.frame(locate).unwrap());
            assert!(frames.len() < 1000);
        }
        frames
    }

    #[test]
    fn a_drag_presses_moves_and_releases() {
        let actions: Vec<Action> = run("drag play world:3,2").concat();
        assert_eq!(actions[..2], [Action::Point(vec2(7.0, 8.0)), Action::Down]);
        assert_eq!(actions[actions.len() - 2], Action::Point(vec2(30.0, 20.0)));
        assert_eq!(actions.last(), Some(&Action::Up));
        assert_eq!(actions.len(), 3 + DRAG_FRAMES as usize);
    }

    #[test]
    fn movements_glide() {
        let frames = run("move 0 0\nmove 10 20 4 # slowly\nkey Ctrl+Z\nwait 2\nshot a.png");
        let last_of_glide = &frames[3];
        assert_eq!(last_of_glide[0], Action::Point(vec2(10.0, 20.0)));
        assert!(frames.concat().contains(&Action::Key("ctrl+z".into())));
        assert_eq!(frames.last().unwrap(), &[Action::Shot("a.png".into())]);
    }

    #[test]
    fn mistakes_name_the_line() {
        assert!(
            Script::parse("wait 3\njump")
                .unwrap_err()
                .contains("line 2")
        );
        for text in [
            "move 3",
            "move x:",
            "wait soon",
            "tap",
            "drag play",
            "world:1",
            "wheel",
        ] {
            let parsed = Script::parse(text);
            let missing = parsed.is_ok_and(|mut s| s.frame(|_| None).is_ok());
            assert!(!missing, "{text}");
        }
    }
}
