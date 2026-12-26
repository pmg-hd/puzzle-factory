//! Tells what is still wrong with a level, and tries it out.

use super::draft::Draft;
use crate::game::Context;
use crate::i18n::{self, t, tf};
use crate::screens::dialog_size;
use crate::trial::{Outcome, Trial};
use crate::words;
use glam::{Vec2, vec2};
use pf_core::{Goal, Level, LevelProblem, Machine, level::Room};
use pf_scene::Color;
use pf_ui::{Button, Icon, Modal, ProgressBar, Rect, ScrollArea, Spinner, TextStyle, Ui};

/// What the result of a trial depends on.
#[derive(Clone, PartialEq)]
struct Subject {
    room: Room,
    fixed: Machine,
    solution: Option<Machine>,
    goals: Vec<Goal>,
}

impl Subject {
    fn of(level: &Level) -> Self {
        Self {
            room: level.room.clone(),
            fixed: level.machine.clone(),
            solution: level.solution.clone(),
            goals: level.goals.clone(),
        }
    }
}

/// Runs of the level with and without the parts of the player.
struct Trials {
    subject: Subject,
    /// Missing when the player has nothing to add.
    solved: Option<Trial>,
    alone: Trial,
}

#[derive(Default)]
pub struct Check {
    trials: Option<Trials>,
}

/// How a line of the list looks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Good,
    /// Worth a thought.
    Advice,
    Bad,
    Running(f32),
}

impl Check {
    /// Whether the current level was tried and is fine.
    pub fn is_verified(&mut self, draft: &Draft) -> bool {
        let Some(trials) = &mut self.trials else {
            return false;
        };
        let solved = trials.solved.as_mut().and_then(Trial::outcome);
        matches!(solved, Some(Outcome::Solved(_)))
            && matches!(trials.alone.outcome(), Some(Outcome::Unsolved(_)))
            && trials.subject == Subject::of(&draft.finished())
    }

    /// Starts the trials that are missing.
    fn run(&mut self, level: &Level) {
        let subject = Subject::of(level);
        if self.trials.as_ref().is_some_and(|t| t.subject == subject) {
            return;
        }
        let start = |machine| Trial::start(level.room.clone(), machine, level.goals.clone());
        self.trials = Some(Trials {
            solved: level
                .solution
                .is_some()
                .then(|| start(level.solved_machine())),
            alone: start(level.machine.clone()),
            subject,
        });
    }

    fn lines(&mut self, draft: &Draft, problems: &[LevelProblem]) -> Vec<(Mark, String)> {
        let mut lines: Vec<(Mark, String)> = problems
            .iter()
            .map(|p| (Mark::Bad, words::problem(p)))
            .collect();
        if lines.is_empty() {
            lines.push((Mark::Good, t("check.complete").to_owned()));
        }
        let level = draft.finished();
        if level.objective.trim().is_empty() {
            lines.push((Mark::Advice, t("check.no_objective").to_owned()));
        }
        if level.solution.is_none() {
            lines.push((Mark::Advice, t("check.no_solution").to_owned()));
        }
        // Without goals there is nothing to solve, and a damaged machine
        // behaves in ways that say nothing.
        if level.goals.is_empty()
            || problems
                .iter()
                .any(|p| matches!(p, LevelProblem::Part { .. }))
        {
            return lines;
        }
        self.run(&level);
        let Some(trials) = &mut self.trials else {
            return lines;
        };
        let seconds = |time: f32| i18n::number(time, 1);
        if let Some(trial) = &mut trials.solved {
            let progress = trial.progress();
            lines.push(match trial.outcome() {
                None => (Mark::Running(progress), t("check.solving").to_owned()),
                Some(Outcome::Solved(time)) => {
                    let text = tf("check.solved", &[("seconds", &seconds(*time))]);
                    (Mark::Good, text)
                }
                Some(Outcome::Unsolved(met)) => {
                    let missing: Vec<String> = met
                        .iter()
                        .enumerate()
                        .filter(|(_, met)| !**met)
                        .map(|(index, _)| (index + 1).to_string())
                        .collect();
                    let text = tf("check.unsolved", &[("goals", &missing.join(", "))]);
                    (Mark::Bad, text)
                }
                Some(Outcome::Failed) => (Mark::Bad, t("check.failed").to_owned()),
            });
        }
        let progress = trials.alone.progress();
        lines.push(match trials.alone.outcome() {
            None => (Mark::Running(progress), t("check.trying_alone").to_owned()),
            Some(Outcome::Solved(time)) => {
                let text = tf("check.solves_itself", &[("seconds", &seconds(*time))]);
                (Mark::Bad, text)
            }
            Some(Outcome::Unsolved(_)) => (Mark::Good, t("check.needs_player").to_owned()),
            Some(Outcome::Failed) => (Mark::Bad, t("check.failed").to_owned()),
        });
        lines
    }

    /// The dialog. Returns whether it was closed.
    pub fn dialog(&mut self, cx: &mut Context, draft: &Draft, problems: &[LevelProblem]) -> bool {
        let lines = self.lines(draft, problems);
        let compact = cx.ui.is_compact();
        let size = dialog_size(cx.ui, vec2(600.0, 440.0));
        let all_good = lines.iter().all(|(mark, _)| *mark == Mark::Good);
        let mut done = Rect::default();
        let answer =
            Modal::new("check", size)
                .title(t("check.title"))
                .show(cx.ui, |ui, mut area| {
                    done = area.cut_bottom(46.0);
                    area.cut_bottom(10.0);
                    let style = TextStyle::new(if compact { 14.0 } else { 15.5 }).wrap();
                    let width = area.w - 52.0;
                    let height = |ui: &mut Ui, (mark, text): &(Mark, String)| {
                        let bar = if matches!(mark, Mark::Running(_)) {
                            14.0
                        } else {
                            0.0
                        };
                        ui.measure(text, &style, width).y.max(30.0) + bar + 10.0
                    };
                    let heights: Vec<f32> = lines.iter().map(|line| height(ui, line)).collect();
                    let content = heights.iter().sum();
                    ScrollArea::vertical("check list", content).show(ui, area, |ui, mut column| {
                        for ((mark, text), height) in lines.iter().zip(heights) {
                            let mut row = column.cut_top(height);
                            row.cut_bottom(10.0);
                            let place = row.cut_left(30.0);
                            let place = place.place(pf_ui::Anchor::TopLeft, Vec2::splat(30.0));
                            symbol(ui, place, *mark);
                            row.cut_left(12.0);
                            row.cut_right(8.0);
                            if let Mark::Running(progress) = mark {
                                let bar = row.cut_bottom(6.0);
                                row.cut_bottom(8.0);
                                ProgressBar::new(*progress).show(ui, bar);
                            }
                            ui.label(row, text, style);
                        }
                    });
                    let label = t(if all_good {
                        "check.great"
                    } else {
                        "common.done"
                    });
                    let width = 200.0f32.min(done.w);
                    done = done.center_fit(vec2(width, done.h));
                    Button::primary(label).show(ui, done).clicked
                });
        cx.core.mark("done", done);
        answer.inner || answer.dismissed || cx.back_pressed()
    }
}

fn symbol(ui: &mut Ui, rect: Rect, mark: Mark) {
    let theme = &ui.theme;
    let (icon, color) = match mark {
        Mark::Running(_) => {
            Spinner.show(ui, rect.inset(3.0));
            return;
        }
        Mark::Good => (Icon::Check, theme.success),
        Mark::Advice => (Icon::Hint, theme.warning),
        Mark::Bad => (Icon::Close, theme.danger),
    };
    ui.paint.circle(rect.center(), 13.0, color);
    ui.paint.icon(icon, rect, 17.0, Color::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::Campaign;

    fn settle(check: &mut Check, draft: &Draft) -> Vec<(Mark, String)> {
        let start = std::time::Instant::now();
        loop {
            let lines = check.lines(draft, &draft.finished().validate());
            if !lines.iter().any(|(m, _)| matches!(m, Mark::Running(_))) {
                return lines;
            }
            assert!(start.elapsed().as_secs() < 60);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn a_good_level_passes_and_a_broken_one_does_not() {
        let campaign = Campaign::load();
        let level = campaign.entries[0].level.clone();
        let mut draft = Draft::new(level);
        let mut check = Check::default();
        assert!(!check.is_verified(&draft));
        let lines = settle(&mut check, &draft);
        assert!(lines.iter().all(|(m, _)| *m == Mark::Good), "{lines:?}");
        assert!(check.is_verified(&draft));

        // Without marks the machine solves itself.
        for part in draft.solution().parts {
            draft.supply(part.id, false).unwrap();
        }
        assert!(!check.is_verified(&draft));
        let lines = settle(&mut check, &draft);
        let count = |mark| lines.iter().filter(|(m, _)| *m == mark).count();
        assert_eq!((count(Mark::Advice), count(Mark::Bad)), (1, 1), "{lines:?}");
    }
}
