//! Decides where the decoration of a room goes, so that the machine covers
//! little of it. The same machine always gives the same room.

use super::decor::{Item, Placed};
use super::{Prop, TILE, structure};
use glam::{Vec2, Vec3};
use pf_core::level::Theme;
use pf_scene::WALL_Z;

/// Air around the parts of the machine.
const AIR: f32 = 0.12;
/// Distance of floor-standing things from a side post.
const CORNER: f32 = 0.36;
/// Windows and other things that are covered more than this are left out.
const HIDDEN_WINDOW: f32 = 0.40;
const HIDDEN_THING: f32 = 0.22;

/// Where the parts of a machine are, seen from the front.
pub struct Space {
    /// Lower and upper corners on the plane of the wall.
    boxes: Vec<(Vec2, Vec2)>,
    room: Vec2,
    seed: u32,
}

impl Space {
    /// `occupied` are opposite corners of the parts in the machine plane.
    pub fn new(room: Vec2, occupied: &[(Vec2, Vec2)]) -> Self {
        // What is farther back looks smaller. That moves it towards the
        // middle, by this much when the whole room is in view.
        let grow = 1.0 - WALL_Z / (room.y * 2.0);
        let behind = |p: Vec2| room * 0.5 + (p - room * 0.5) * grow;
        let boxes: Vec<_> = occupied
            .iter()
            .map(|&(a, b)| (behind(a.min(b)) - AIR, behind(a.max(b)) + AIR))
            .filter(|(low, high)| low.is_finite() && high.is_finite())
            .collect();
        let seed = occupied
            .iter()
            .flat_map(|(a, b)| [a.x, a.y, b.x, b.y])
            .fold(0, |seed, v| mix(seed, (v * 100.0).round() as i32 as u32));
        Self { boxes, room, seed }
    }

    /// Share of a rectangle that is behind parts. Those that overlap count
    /// more than once, which does not matter here.
    fn covered(&self, middle: Vec2, size: Vec2) -> f32 {
        let (low, high) = (middle - size * 0.5, middle + size * 0.5);
        let area: f32 = self
            .boxes
            .iter()
            .map(|&(a, b)| {
                let both = (high.min(b) - low.max(a)).max(Vec2::ZERO);
                both.x * both.y
            })
            .sum();
        (area / (size.x * size.y)).min(1.0)
    }

    /// How bad it is to have a prop here, from 0 to about 1.
    fn trouble(&self, prop: &Prop, at: Vec2) -> f32 {
        let things = prop.items.iter().map(|item| {
            let size = item.item.size().truncate();
            self.covered(at + item.at.truncate() + Vec2::Y * size.y * 0.5, size)
        });
        let worst = things.fold(0.0, f32::max);
        self.covered(at, prop.size).max(worst * 0.8)
    }

    /// A number from 0 to 1 that depends on the machine.
    fn chance(&self, what: u32) -> f32 {
        (mix(self.seed, what) >> 8) as f32 / (1 << 24) as f32
    }
}

fn mix(seed: u32, value: u32) -> u32 {
    let h = (seed ^ value).wrapping_mul(0x9E37_79B9);
    (h ^ (h >> 15)).wrapping_mul(0x85EB_CA6B) ^ (h >> 13)
}

/// A prop of a theme and the middle of its mounting face on the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hung {
    pub window: bool,
    pub index: usize,
    pub at: Vec2,
}

/// The free wall between two uprights below the lamps.
struct Bay {
    left: f32,
    right: f32,
    /// Below the lamp.
    middle: f32,
    /// Machines can cover it.
    inside: bool,
}

/// Fills the bays from `first` up to `last`. `band` are the lower and upper
/// end of the wall that props may take.
pub fn hang(
    space: &Space,
    [windows, things]: &[Vec<Prop>; 2],
    first: i32,
    last: i32,
    band: [f32; 2],
) -> Vec<Hung> {
    let mut bays: Vec<(i32, Bay)> = (first..last)
        .filter_map(|number| {
            let left = number as f32 * TILE;
            let edge = structure::PIER;
            let bay = Bay {
                left: left + edge,
                right: left + TILE - edge,
                middle: left + TILE * 0.5,
                inside: left >= 0.0 && left < space.room.x,
            };
            let end = space.room.x;
            if !bay.inside {
                return Some((number, bay));
            }
            if left + TILE <= end + edge {
                return Some((number, bay));
            }
            // The post stands in front of the rest.
            let right = end - 0.30;
            let bay = Bay {
                right,
                middle: (bay.left + right) * 0.5,
                ..bay
            };
            (right - bay.left > 0.7).then_some((number, bay))
        })
        .collect();

    // The bay next to the right post is the narrowest and chooses first. Those
    // beyond the posts come last, near ones before far ones.
    let columns = (space.room.x / TILE).ceil() as i32;
    bays.sort_by_key(|(number, bay)| match bay.inside {
        true => (false, -number),
        false => (true, (-number).max(number - columns)),
    });

    // Windows take turns with other things. Which ones begin depends on what
    // fits better.
    let arrange = |parity: i32| {
        let mut used = vec![0u32; things.len()];
        let mut trouble = 0.0;
        let mut hung = Vec::new();
        for (number, bay) in &bays {
            let turn = (number + parity).rem_euclid(2) == 0;
            let window = turn
                .then(|| {
                    let start = (number.div_euclid(2) + parity)
                        .rem_euclid(windows.len().max(1) as i32)
                        as usize;
                    best(space, windows, bay, band, |i| {
                        0.05 * ((start + i) % windows.len()) as f32
                    })
                })
                .flatten()
                .filter(|found| found.1 < HIDDEN_WINDOW);
            let found = window.map(|w| (true, w)).or_else(|| {
                let thing = best(space, things, bay, band, |i| {
                    0.4 * used[i] as f32 + 0.15 * space.chance((number * 31 + i as i32) as u32)
                })?;
                Some((false, thing)).filter(|(_, found)| found.1 < HIDDEN_THING)
            });
            let Some((window, (index, covered, at))) = found else {
                trouble += if bay.inside { 0.8 } else { 0.0 };
                continue;
            };
            if !window {
                used[index] += 1;
            }
            trouble += covered + if turn && !window { 0.3 } else { 0.0 };
            hung.push(Hung { window, index, at });
        }
        (trouble + 0.1 * space.chance(parity as u32), hung)
    };
    let (even, odd) = (arrange(0), arrange(1));
    if odd.0 < even.0 { odd.1 } else { even.1 }
}

/// The prop that fits a bay best and how much of it is covered. `dislike`
/// tells which ones to avoid.
fn best(
    space: &Space,
    props: &[Prop],
    bay: &Bay,
    [low, high]: [f32; 2],
    dislike: impl Fn(usize) -> f32,
) -> Option<(usize, f32, Vec2)> {
    let mut best: Option<(f32, (usize, f32, Vec2))> = None;
    for (index, prop) in props.iter().enumerate() {
        let free = Vec2::new(bay.right - bay.left, high - low) - prop.size;
        if free.min_element() < 0.0 {
            continue;
        }
        let steps: &[f32] = if bay.inside {
            &[0.0, -0.5, 0.5, -1.0, 1.0]
        } else {
            &[0.0]
        };
        for &dy in steps {
            for &dx in steps {
                let middle = Vec2::new(bay.middle, (low + high) * 0.5);
                let at = middle + Vec2::new(dx * free.x.min(1.2), dy * free.y) * 0.5;
                let covered = if bay.inside {
                    space.trouble(prop, at)
                } else {
                    0.0
                };
                let score = covered + dislike(index) + 0.06 * (dx.abs() + dy.abs());
                if best.is_none_or(|(least, _)| score < least) {
                    best = Some((score, (index, covered, at)));
                }
            }
        }
    }
    best.map(|(_, found)| found)
}

/// What may stand on the floor of the play area, by preference.
fn standing(theme: Theme) -> &'static [Item] {
    match theme {
        Theme::Workshop => &[Item::Anvil],
        Theme::Loft => &[Item::Plant],
        Theme::Factory => &[Item::Drum, Item::Handtruck],
        Theme::Night => &[Item::Telescope],
    }
}

/// Puts a few things on the floor close to the posts, if there is nothing of
/// the machine in front of them or just beside.
pub fn stand(space: &Space, theme: Theme) -> Vec<Placed> {
    let mut placed: Vec<Placed> = Vec::new();
    let first = usize::from(space.chance(77) < 0.5);
    for (i, &item) in standing(theme).iter().enumerate() {
        let size = item.size();
        let place = [first, 1 - first].into_iter().find_map(|side| {
            let taken = placed
                .iter()
                .any(|p| (p.at.x > space.room.x * 0.5) == (side == 1));
            if taken {
                return None;
            }
            [0.0, 0.25, 0.5].into_iter().find_map(|step| {
                let from_post = CORNER + size.x * 0.5 + step;
                let x = [from_post, space.room.x - from_post][side];
                let around = Vec2::new(size.x + 0.5, size.y + 0.4);
                let middle = Vec2::new(x, around.y * 0.5);
                (space.covered(middle, around) == 0.0).then_some((x, side))
            })
        });
        let Some((x, side)) = place else { continue };
        placed.push(Placed {
            item,
            at: Vec3::new(x, 0.0, WALL_Z + 0.04 + size.z * 0.5),
            // Towards the middle of the room.
            turn: [0.22, -0.22][side] * if i == 0 { 1.0 } else { 0.8 },
            lit: false,
        });
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Library;
    use crate::room::{PIPES, props};
    use pf_core::level::{Level, Room};

    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../levels/campaign");

    fn campaign() -> Vec<Level> {
        std::fs::read_dir(DIR)
            .unwrap()
            .filter_map(|entry| std::fs::read_to_string(entry.unwrap().path()).ok())
            .filter_map(|text| Level::from_json(&text).ok())
            .collect()
    }

    fn space(room: &Room, boxes: &[(Vec2, Vec2)]) -> Space {
        Space::new(Vec2::new(room.width, room.height), boxes)
    }

    fn arranged(space: &Space, props: &[Vec<Prop>; 2]) -> Vec<Hung> {
        let columns = (space.room.x / TILE).ceil() as i32;
        let top = space.room.y;
        let band = [top - structure::CROWN + 0.14, top - PIPES];
        hang(space, props, -2, columns + 2, band)
    }

    #[test]
    fn little_is_hidden_in_the_campaign() {
        let levels = campaign();
        assert!(levels.len() >= 30);
        let props = Theme::ALL.map(|theme| props::build(&mut Library::default(), theme));
        let (mut standing, mut hanging, mut hidden) = (0, 0, 0.0);
        for level in &levels {
            let machine = level.solved_machine();
            let boxes: Vec<_> = machine.parts.iter().map(pf_core::edit::bounds).collect();
            let space = space(&level.room, &boxes);
            let props = &props[level.room.theme as usize];
            let hung = arranged(&space, props);
            assert_eq!(hung, arranged(&space, props), "not always the same");
            for h in &hung {
                let covered = space.covered(h.at, props[usize::from(!h.window)][h.index].size);
                assert!(covered <= HIDDEN_WINDOW, "{}: {covered}", level.title);
                hidden += covered;
                hanging += usize::from(h.at.x > 0.0 && h.at.x < level.room.width);
            }
            let stood = stand(&space, level.room.theme);
            for placed in &stood {
                let size = placed.item.size().truncate();
                let at = Vec2::new(placed.at.x, size.y * 0.5);
                assert_eq!(space.covered(at, size), 0.0, "{}", level.title);
                assert!(at.x > size.x * 0.5 && at.x < level.room.width - size.x * 0.5);
            }
            standing += stood.len().min(1);
        }
        let count = levels.len();
        assert!(standing * 3 >= count * 2, "{standing} of {count}");
        assert!(hanging >= count * 3, "{hanging} in {count}");
        assert!(
            hidden / hanging as f32 <= 0.08,
            "{}",
            hidden / hanging as f32
        );
    }

    #[test]
    fn a_full_or_odd_room_is_no_problem() {
        let props = props::build(&mut Library::default(), Theme::Factory);
        let room = Room::default();
        let everything = [(Vec2::ZERO, Vec2::new(room.width, room.height))];
        let full = space(&room, &everything);
        assert!(stand(&full, Theme::Factory).is_empty());
        let size = room.width;
        let inside = |h: &&Hung| h.at.x > 0.0 && h.at.x < size;
        assert_eq!(arranged(&full, &props).iter().filter(inside).count(), 0);
        let odd = [(Vec2::NAN, Vec2::INFINITY), (Vec2::MAX, Vec2::MIN)];
        for (width, height) in [(0.5, 0.5), (3.0, 200.0), (200.0, 4.2)] {
            let space = Space::new(Vec2::new(width, height), &odd);
            arranged(&space, &props);
            stand(&space, Theme::Loft);
        }
    }

    #[test]
    fn one_of_each_thing_comes_before_the_second() {
        let props = props::build(&mut Library::default(), Theme::Loft);
        let hung = arranged(&space(&Room::default(), &[]), &props);
        let mut things: Vec<_> = hung.iter().filter(|h| !h.window).map(|h| h.index).collect();
        let count = things.len();
        things.sort_unstable();
        things.dedup();
        assert!(count >= 3 && things.len() == count, "{hung:?}");
    }
}
