//! Belts and gears: which shafts turn together and how fast.

use crate::edit::are_meshed;
use crate::level::{Link, LinkKind, Placed};
use crate::math::approach;
use crate::part::SocketKind;
use crate::shape::gear_radius;
use std::collections::VecDeque;

/// Shaft speed of everything that drives, in rad/s.
pub(super) const DRIVE_SPEED: f32 = 2.5;
/// Fast enough for any useful gear train, slow enough for any absurd one.
const MAX_SPEED: f32 = 30.0;
/// Angular acceleration of a train in rad/s².
const ACCELERATION: f32 = 6.0;

/// Shafts that are connected by belts and gears.
struct Train {
    members: Vec<usize>,
    /// Speed of the reference shaft; others turn at a fixed ratio to it.
    speed: f32,
    /// A loop demands contradictory speeds.
    contradictory: bool,
    /// The jam has been reported.
    reported: bool,
    /// Steps since drives began to oppose each other.
    opposed: Option<u32>,
    /// Stuck until nothing drives it any more.
    stuck: bool,
}

/// All trains of a machine.
#[derive(Default)]
pub(super) struct Rotary {
    trains: Vec<Train>,
    /// Train and speed ratio of every part that has a shaft.
    place: Vec<Option<(usize, f32)>>,
}

impl Rotary {
    /// `parts` and belt ends are indices into the simulation's part list.
    pub fn new(parts: &[Placed], links: &[(Link, [usize; 2])]) -> Self {
        let has_shaft = |p: &Placed| {
            p.kind
                .def()
                .sockets
                .iter()
                .any(|s| s.kind == SocketKind::Shaft)
        };
        let mut neighbours: Vec<Vec<(usize, f32)>> = vec![Vec::new(); parts.len()];
        for (_, [a, b]) in links.iter().filter(|(link, _)| link.kind == LinkKind::Belt) {
            neighbours[*a].push((*b, 1.0));
            neighbours[*b].push((*a, 1.0));
        }
        let gears: Vec<(usize, f32)> = parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, gear_radius(p.kind)?)))
            .collect();
        for (n, &(i, ri)) in gears.iter().enumerate() {
            for &(j, rj) in &gears[n + 1..] {
                if are_meshed(&parts[i], &parts[j]) {
                    neighbours[i].push((j, -ri / rj));
                    neighbours[j].push((i, -rj / ri));
                }
            }
        }

        let mut rotary = Rotary {
            trains: Vec::new(),
            place: vec![None; parts.len()],
        };
        for start in 0..parts.len() {
            if rotary.place[start].is_some() || !has_shaft(&parts[start]) {
                continue;
            }
            let index = rotary.trains.len();
            let mut train = Train {
                members: Vec::new(),
                speed: 0.0,
                contradictory: false,
                reported: false,
                opposed: None,
                stuck: false,
            };
            rotary.place[start] = Some((index, 1.0));
            let mut queue = VecDeque::from([(start, 1.0f32)]);
            while let Some((part, ratio)) = queue.pop_front() {
                train.members.push(part);
                for &(next, step) in &neighbours[part] {
                    let wanted = (ratio * step).clamp(-1e6, 1e6);
                    match rotary.place[next] {
                        None => {
                            rotary.place[next] = Some((index, wanted));
                            queue.push_back((next, wanted));
                        }
                        Some((_, known)) => {
                            let tolerance = 1e-3 * known.abs().max(wanted.abs());
                            train.contradictory |= (known - wanted).abs() > tolerance;
                        }
                    }
                }
            }
            rotary.trains.push(train);
        }
        rotary
    }

    /// Current speed of a part's shaft, counter-clockwise positive.
    pub fn speed(&self, part: usize) -> f32 {
        match self.place.get(part).copied().flatten() {
            Some((train, ratio)) => (self.trains[train].speed * ratio).clamp(-MAX_SPEED, MAX_SPEED),
            None => 0.0,
        }
    }

    pub fn train_count(&self) -> usize {
        self.trains.len()
    }

    pub fn train_of(&self, part: usize) -> Option<usize> {
        self.place
            .get(part)
            .copied()
            .flatten()
            .map(|(train, _)| train)
    }

    /// Whether the given shaft demands hold the train still.
    pub fn is_jammed(&self, train: usize, drives: &[(usize, f32)]) -> bool {
        let state = &self.trains[train];
        state.contradictory || state.stuck || self.target(train, drives).is_none()
    }

    /// Reference speed that satisfies all drives of a train, `None` when they
    /// oppose each other. The fastest one wins, as if the others freewheel.
    fn target(&self, train: usize, drives: &[(usize, f32)]) -> Option<f32> {
        let mut target = 0.0f32;
        for &(part, speed) in drives {
            let Some((index, ratio)) = self.place[part] else {
                continue;
            };
            if index != train {
                continue;
            }
            let wanted = speed / ratio;
            if target * wanted < 0.0 {
                return None;
            }
            if wanted.abs() > target.abs() {
                target = wanted;
            }
        }
        Some(target)
    }

    /// Advances all trains, given the shafts that are driven and at which
    /// speed. Returns a member of every train that has just jammed.
    pub fn step(&mut self, drives: &[(usize, f32)], dt: f32) -> Vec<usize> {
        let mut jams = Vec::new();
        for index in 0..self.trains.len() {
            let driver = drives
                .iter()
                .map(|d| d.0)
                .find(|part| self.train_of(*part) == Some(index));
            let target = self.target(index, drives);
            let train = &mut self.trains[index];
            if driver.is_none() {
                (train.opposed, train.stuck) = (None, false);
            } else if target.is_none() {
                train.opposed = Some(train.opposed.map_or(0, |n| n.saturating_add(1)));
            } else if train.opposed.take().is_some_and(|steps| steps < 3) {
                // The jam cut off the power of the motor that caused it. It
                // would come back as soon as the train turned again.
                train.stuck = true;
            }
            let jammed =
                driver.is_some() && (train.contradictory || train.stuck || target.is_none());
            if jammed && !train.reported {
                train.reported = true;
                // Report the first gear, where the visible trouble is.
                jams.extend(train.members.first().copied().or(driver));
            }
            if jammed {
                train.speed = 0.0;
            } else {
                let step = if driver.is_some() {
                    ACCELERATION
                } else {
                    0.5 * ACCELERATION
                };
                train.speed = approach(train.speed, target.unwrap_or(0.0), step * dt);
            }
        }
        jams
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::SocketRef;
    use crate::part::PartKind::{self, *};

    fn build(parts: &[(PartKind, f32, f32)], belts: &[(usize, usize)]) -> Rotary {
        let parts: Vec<Placed> = parts
            .iter()
            .enumerate()
            .map(|(i, (kind, x, y))| Placed::new(i as u32, *kind, *x, *y))
            .collect();
        let links: Vec<_> = belts
            .iter()
            .map(|(a, b)| {
                let (sa, sb) = (SocketRef::new(*a as u32, 0), SocketRef::new(*b as u32, 0));
                (
                    Link {
                        kind: LinkKind::Belt,
                        a: sa,
                        b: sb,
                        via: vec![],
                    },
                    [*a, *b],
                )
            })
            .collect();
        Rotary::new(&parts, &links)
    }

    fn run(rotary: &mut Rotary, drives: &[(usize, f32)]) -> usize {
        (0..240)
            .map(|_| rotary.step(drives, 1.0 / 120.0).len())
            .sum()
    }

    #[test]
    fn ratios() {
        // Motor - belt - large gear - small gear.
        let mut r = build(
            &[
                (Motor, 0.0, 0.0),
                (LargeGear, 3.0, 0.0),
                (SmallGear, 4.35, 0.0),
            ],
            &[(0, 1)],
        );
        assert_eq!(run(&mut r, &[(0, -2.5)]), 0);
        assert_eq!(r.speed(0), -2.5);
        assert_eq!(r.speed(1), -2.5);
        assert!((r.speed(2) - 5.0).abs() < 1e-4);
        run(&mut r, &[]);
        assert_eq!(r.speed(2), 0.0);
    }

    #[test]
    fn three_gears_in_a_ring_jam_once() {
        let mut r = build(
            &[
                (SmallGear, 0.0, 0.0),
                (SmallGear, 0.9, 0.0),
                (SmallGear, 0.45, 0.7794),
            ],
            &[],
        );
        assert_eq!(run(&mut r, &[]), 0);
        assert_eq!(run(&mut r, &[(0, 2.5)]), 1);
        assert_eq!(r.speed(1), 0.0);
    }

    #[test]
    fn consistent_loops_turn() {
        let ring = [
            (SmallGear, 0.0, 0.0),
            (SmallGear, 0.9, 0.0),
            (SmallGear, 0.9, 0.9),
            (SmallGear, 0.0, 0.9),
        ];
        let mut r = build(&ring, &[(0, 2)]);
        assert_eq!(run(&mut r, &[(0, 2.5)]), 0);
        assert_eq!(r.speed(3), -2.5);
    }

    #[test]
    fn opposing_drives_jam() {
        let mut r = build(&[(Motor, 0.0, 0.0), (Motor, 3.0, 0.0)], &[(0, 1)]);
        assert_eq!(run(&mut r, &[(0, 2.5), (1, 2.5)]), 0);
        assert_eq!(run(&mut r, &[(0, 2.5), (1, -2.5)]), 1);
    }
}
