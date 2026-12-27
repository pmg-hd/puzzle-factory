//! The change between building and running, measured through the real director.
//!
//! It should feel as if one piece gained energy: an answer at once, everything
//! there after a few seconds, and hardly any more level.

use pf_audio::music::director::{Deck, MusicPlayer};
use pf_audio::music::loudness::track;
use pf_audio::music::render::{ThemeAudio, render_theme};
use pf_audio::music::{MUSIC_RATE, Stinger};
use pf_audio::{MusicPhase, MusicState, MusicTheme};
use std::sync::Arc;

const RATE: usize = MUSIC_RATE as usize;
/// Measurements a second.
const HOPS: usize = 20;
/// Frames between two looks at the gains.
const BLOCK: usize = 160;
/// Starts at many places of the bar, the phrase and the building phase.
const STARTS: [f32; 5] = [11.9, 17.45, 24.0, 41.15, 53.8];
/// How long the machine runs, and how long it is watched after it stopped.
const RUN: f32 = 11.0;
const AFTER: f32 = 7.0;

/// What was played, and the gains every [`BLOCK`] frames.
struct Take {
    frames: Vec<[f32; 2]>,
    gains: Vec<Vec<(&'static str, f32)>>,
}

struct Session {
    theme: MusicTheme,
    player: MusicPlayer,
    take: Take,
}

impl Session {
    fn new(audio: &Arc<ThemeAudio>) -> Self {
        let state = MusicState {
            theme: audio.theme,
            phase: MusicPhase::Build,
            intensity: 0.3,
            progress: 0.0,
        };
        let mut player = MusicPlayer::new();
        player.set_state(state);
        player.insert(Box::new(Deck::new(Arc::clone(audio), state)));
        player.retire();
        Self {
            theme: audio.theme,
            player,
            take: Take {
                frames: Vec::new(),
                gains: Vec::new(),
            },
        }
    }

    fn play(&mut self, phase: MusicPhase, intensity: f32, progress: f32, seconds: f32) {
        self.player.set_state(MusicState {
            theme: self.theme,
            phase,
            intensity,
            progress,
        });
        for _ in 0..(seconds * RATE as f32) as usize / BLOCK {
            let mut block = [0.0; BLOCK * 2];
            self.player.fill(&mut block);
            self.take.frames.extend_from_slice(block.as_chunks::<2>().0);
            self.take.gains.push(self.player.gains());
        }
    }

    fn build(&mut self, seconds: f32) {
        self.play(MusicPhase::Build, 0.3, 0.0, seconds);
    }
}

impl Take {
    fn loudness(&self, window: f32) -> Vec<f32> {
        track(&self.frames, (window * RATE as f32) as usize, RATE / HOPS)
    }

    /// Loudness of the seconds from `from` to `to`.
    fn mean(&self, from: f32, to: f32) -> f32 {
        let part = &self.frames[index(from)..index(to)];
        track(part, part.len(), 1)[0]
    }

    fn gain(&self, name: &str, at: f32) -> f32 {
        let gains = &self.gains[index(at) / BLOCK];
        gains.iter().find(|g| g.0 == name).map_or(0.0, |g| g.1)
    }
}

fn index(seconds: f32) -> usize {
    (seconds * RATE as f32) as usize
}

fn themes(check: impl Fn(&Arc<ThemeAudio>) + Sync) {
    // One after the other, since each is rendered on two threads already.
    for theme in MusicTheme::GAMEPLAY {
        check(&Arc::new(render_theme(theme, &|| false).unwrap().unwrap()));
    }
}

/// Loudest moment of the last beat or two: what a listener takes for the level,
/// whatever gaps the notes leave.
fn held(momentary: &[f32]) -> Vec<f32> {
    (0..momentary.len())
        .map(|i| {
            let last = &momentary[i.saturating_sub(HOPS * 9 / 10)..=i];
            last.iter().copied().fold(f32::NEG_INFINITY, f32::max)
        })
        .collect()
}

/// By how much each value exceeds the lowest one of the half second before.
fn rises(values: &[f32]) -> Vec<f32> {
    (0..values.len())
        .map(|i| {
            let last = &values[i.saturating_sub(HOPS / 2)..=i];
            values[i] - last.iter().copied().fold(f32::INFINITY, f32::min)
        })
        .collect()
}

#[test]
fn a_run_is_hardly_louder_than_the_building_phase() {
    themes(|audio| {
        let theme = audio.theme;
        let total = STARTS[STARTS.len() - 1] + RUN + AFTER;
        let mut session = Session::new(audio);
        session.build(total);
        // The same bars without a machine that starts.
        let calm = session.take;
        let calm_rise = rises(&held(&calm.loudness(0.4)));
        let own_rise = calm_rise[3 * HOPS..].iter().copied().fold(0.0, f32::max);
        for (intensity, progress) in [(0.2, 0.0), (1.0, 1.0)] {
            let mut differences = Vec::new();
            for start in STARTS {
                let mut session = Session::new(audio);
                session.build(start);
                session.play(MusicPhase::Run, intensity / 2.0, 0.0, 1.5);
                session.play(MusicPhase::Run, intensity, progress, RUN - 1.5);
                session.build(AFTER);
                let take = session.take;
                let what = format!("{theme:?} from {start} at {intensity}");

                let run = take.mean(start + 4.0, start + RUN);
                differences.push(run - calm.mean(start + 4.0, start + RUN));

                // From the last seconds of building through the run and back.
                let short = take.loudness(3.0);
                let at = |seconds: f32| (seconds * HOPS as f32) as usize;
                let short = &short[at(start - 3.0)..];
                let low = short.iter().copied().fold(f32::INFINITY, f32::min);
                let high = short.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                println!("{what}: {run:.1} LUFS, short-term {low:.1} to {high:.1}");
                assert!(high - low < 2.4, "{what}: {low} to {high} LUFS");

                // Melodies rise and fall by themselves, so only what goes beyond
                // counts.
                let momentary = rises(&held(&take.loudness(0.4)));
                let around = at(start - 0.4)..at(start + 5.0);
                let most = momentary[around].iter().copied().fold(0.0, f32::max);
                assert!(most < own_rise.max(1.3) + 1.2, "{what}: +{most} LU");
            }
            let mean = differences.iter().sum::<f32>() / differences.len() as f32;
            println!("{theme:?} at {intensity}: {mean:+.2} LU, own rises {own_rise:.1}");
            assert!((0.3..1.5).contains(&mean), "{theme:?}: {mean} LU louder");
            assert!(differences.iter().all(|d| (-0.2..1.8).contains(d)));
        }
    });
}

#[test]
fn layers_come_one_after_the_other_and_nothing_jumps() {
    themes(|audio| {
        let theme = audio.theme;
        for start in STARTS {
            let mut session = Session::new(audio);
            session.build(start);
            session.play(MusicPhase::Run, 0.3, 0.0, RUN);
            session.build(AFTER);
            let take = session.take;
            let what = format!("{theme:?} from {start}");
            check_steps(&take, &what);

            // What was heard goes on.
            for name in ["bed", "lead", "counter"] {
                let before = take.gain(name, start - 0.01);
                if before > 0.1 {
                    for i in 0..60 {
                        let gain = take.gain(name, start + i as f32 * 0.1);
                        assert!(gain > 0.7 * before, "{what}: {name} breaks off");
                    }
                }
            }
            // The bed makes room for the rest and still carries it.
            let bed = |at: f32| take.gain("bed", at) * take.gain("balance", at);
            for i in 0..100 {
                let part = bed(start + i as f32 * 0.1) / bed(start - 0.01);
                assert!(part > 0.47, "{what}: the bed falls to {part}");
            }
            // New layers, and the pulse, begin apart from each other.
            let mut entries = Vec::new();
            for name in ["drums", "rhythm", "lead", "counter", "extra"] {
                if take.gain(name, start - 0.01) > 0.0 {
                    continue;
                }
                let first = (0..90).find(|i| take.gain(name, start + *i as f32 * 0.1) > 0.02);
                entries.extend(first.map(|i| (name, i as f32 * 0.1)));
            }
            for (i, (name, at)) in entries.iter().enumerate() {
                assert!(*at >= 0.3, "{what}: {name} at once");
                for (other, then) in &entries[..i] {
                    let apart = (at - then).abs();
                    assert!(
                        apart >= 0.25,
                        "{what}: {name} with {other}, {apart} s apart"
                    );
                }
            }
            // All of it is there after a few seconds.
            for name in ["drums", "rhythm", "lead"] {
                let there = take.gain(name, start + 7.2);
                let end = take.gain(name, start + RUN - 0.1);
                assert!(there >= 0.9 * end, "{what}: {name} is late");
            }
            assert!(take.gain("lead", start + 7.2) > 0.7, "{what}: no melody");
            // And gone again, not at once.
            let stop = start + RUN;
            assert!(
                take.gain("drums", stop + 0.8) > 0.8,
                "{what}: the kit stops"
            );
            assert!(
                take.gain("drums", stop + 4.5) <= 0.0,
                "{what}: the kit goes on"
            );
            for name in ["rhythm", "lead"] {
                let (before, soon) = (take.gain(name, stop), take.gain(name, stop + 0.8));
                assert!(soon >= 0.4 * before, "{what}: {name} breaks off");
            }
            assert!(
                take.gain("rhythm", stop + 5.0) <= 0.0,
                "{what}: the rhythm stays"
            );
        }
    });
}

/// No gain moves fast enough for a step to be heard.
fn check_steps(take: &Take, what: &str) {
    for pair in take.gains.windows(2) {
        for ((name, before), (_, after)) in pair[0].iter().zip(&pair[1]) {
            let step = (after - before).abs();
            assert!(step < 0.03, "{what}: {name} from {before} to {after}");
        }
    }
}

#[test]
fn start_and_stop_in_quick_succession_only_turn_around() {
    themes(|audio| {
        let mut session = Session::new(audio);
        session.build(9.0);
        for wait in [
            0.1, 0.35, 0.2, 0.9, 1.6, 0.5, 2.7, 0.15, 0.05, 1.1, 3.4, 0.6,
        ] {
            session.play(MusicPhase::Run, 0.5, 0.0, wait);
            session.build(wait * 0.8);
        }
        session.build(8.0);
        let take = session.take;
        let what = format!("{:?} in nervous hands", audio.theme);
        check_steps(&take, &what);
        let short = take.loudness(3.0);
        let low = short.iter().copied().fold(f32::INFINITY, f32::min);
        let high = short.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(high - low < 3.0, "{what}: {low} to {high} LUFS");
        assert!(take.gains.last().unwrap().contains(&("drums", 0.0)));
        // Nothing clicks: the strokes of the full kit are the sharpest there is.
        let sharpest = |frames: &[[f32; 2]]| {
            let steps = frames.windows(2).map(|w| (w[1][0] - w[0][0]).abs());
            steps.fold(0.0, f32::max)
        };
        let mut steady = Session::new(audio);
        steady.play(MusicPhase::Run, 0.5, 0.0, 40.0);
        let (nervous, steady) = (sharpest(&take.frames), sharpest(&steady.take.frames));
        assert!(
            nervous < 1.25 * steady,
            "{what}: {nervous}, {steady} usually"
        );
    });
}

#[test]
fn a_fanfare_stands_out_a_little() {
    themes(|audio| {
        let theme = audio.theme;
        let mut session = Session::new(audio);
        session.build(5.0);
        session.play(MusicPhase::Run, 0.6, 0.0, 12.0);
        session.player.stinger(Stinger::GoalMet);
        session.play(MusicPhase::Run, 0.6, 0.5, 6.0);
        session.play(MusicPhase::Solved, 0.6, 1.0, 14.0);
        let take = session.take;
        let loudest = |from: f32, to: f32| {
            let part = &take.frames[index(from)..index(to)];
            let momentary = track(part, RATE * 2 / 5, RATE / HOPS);
            momentary.into_iter().fold(f32::NEG_INFINITY, f32::max)
        };
        let run = loudest(9.0, 17.0);
        let (goal, fanfare) = (loudest(17.0, 19.0), loudest(23.6, 26.5));
        println!("{theme:?}: run {run:.1}, goal {goal:.1}, fanfare {fanfare:.1} LUFS");
        assert!(
            (-1.0..2.5).contains(&(goal - run)),
            "{theme:?}: goal {goal}, {run}"
        );
        assert!(
            (0.3..3.0).contains(&(fanfare - run)),
            "{theme:?}: {fanfare}, {run}"
        );
        let (run, after) = (take.mean(9.0, 17.0), take.mean(29.0, 37.0));
        assert!(
            (0.8..3.0).contains(&(after - run)),
            "{theme:?}: {after}, {run}"
        );
    });
}
