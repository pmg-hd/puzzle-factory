//! Sentences about goals, levels and what is wrong with them.

use crate::board::Refusal;
use crate::i18n::{self, Lang, t, t_in, tf, tf_in};
use crate::screens::tips::short;
use crate::screens::{item_name, part_name};
use crate::share::ShareError;
use pf_core::level::{Countable, FORMAT_VERSION, PartProblem, TextField};
use pf_core::{Goal, GoalProblem, LevelError, LevelProblem, Machine, PartId, PartKind, StockKind};

/// The name of a part with its article, for use within a sentence.
fn the_part(lang: Lang, kind: PartKind) -> String {
    t_in(lang, &format!("part.{}.the", kind.def().id)).to_owned()
}

/// One sentence that says what a goal asks for, without a full stop.
pub fn goal(goal: &Goal, machine: &Machine) -> String {
    goal_in(i18n::current(), goal, machine)
}

pub fn goal_in(lang: Lang, goal: &Goal, machine: &Machine) -> String {
    let kind = |id: PartId| machine.part(id).map(|p| p.kind);
    let name = |id| kind(id).map_or_else(|| "?".to_owned(), |kind| the_part(lang, kind));
    match *goal {
        Goal::Inside { part, container } => tf_in(
            lang,
            "goal.inside",
            &[("part", &name(part)), ("container", &name(container))],
        ),
        Goal::Collect {
            kind,
            count,
            container,
        } => tf_in(
            lang,
            "goal.collect",
            &[
                ("count", &count.to_string()),
                ("part", t_in(lang, &format!("part.{}.name", kind.def().id))),
                ("container", &name(container)),
            ],
        ),
        Goal::Activate { part } => {
            use PartKind::*;
            let key = match kind(part) {
                Some(Bell) => "goal.ring",
                Some(Lamp | Flashlight | Switch | Electromagnet) => "goal.switch_on",
                Some(Button) => "goal.press",
                Some(Dynamite | Rocket | Cannon) => "goal.light",
                Some(BoxingGlove | Scissors) => "goal.trigger",
                Some(Timer) => "goal.time",
                Some(RobotCat) => "goal.rouse",
                _ => "goal.activate",
            };
            tf_in(lang, key, &[("part", &name(part))])
        }
        Goal::Destroy { part } => {
            let key = match kind(part) {
                Some(PartKind::Balloon) => "goal.pop",
                Some(PartKind::Dynamite | PartKind::Rocket) => "goal.explode",
                _ => "goal.destroy",
            };
            tf_in(lang, key, &[("part", &name(part))])
        }
        Goal::Reach { part, .. } => tf_in(lang, "goal.reach", &[("part", &name(part))]),
    }
}

/// What a player has to achieve, put together from all goals.
pub fn objective(lang: Lang, goals: &[Goal], machine: &Machine) -> String {
    let mut sentences: Vec<String> = Vec::new();
    for goal in goals {
        let sentence = goal_in(lang, goal, machine) + ".";
        // Three equal bells need no three equal sentences.
        if !sentences.contains(&sentence) {
            sentences.push(sentence);
        }
    }
    sentences.join(" ")
}

pub fn goal_problem(problem: &GoalProblem) -> String {
    let about = |key: &str, kind: PartKind| tf(key, &[("part", &part_name(kind))]);
    match *problem {
        GoalProblem::MissingPart(_) => t("problem.goal.missing").to_owned(),
        GoalProblem::InsideItself => t("problem.goal.itself").to_owned(),
        GoalProblem::NotAContainer(kind) => about("problem.goal.container", kind),
        GoalProblem::NeverMoves(kind) => about("problem.goal.never_moves", kind),
        GoalProblem::CannotActivate(kind) => about("problem.goal.activate", kind),
        GoalProblem::CannotDestroy(kind) => about("problem.goal.destroy", kind),
        GoalProblem::BadCount(count) => tf("problem.goal.count", &[("count", &count.to_string())]),
        GoalProblem::EmptyArea => t("problem.goal.area").to_owned(),
    }
}

fn field(what: TextField) -> &'static str {
    match what {
        TextField::Title => "problem.long.title",
        TextField::Author => "problem.long.author",
        TextField::Objective => "problem.long.objective",
        TextField::Hint => "problem.long.hint",
    }
}

/// Explains what is wrong with a level.
pub fn problem(problem: &LevelProblem) -> String {
    match problem {
        LevelProblem::UnsupportedFormat(version) => {
            level_error(&LevelError::UnsupportedFormat(*version))
        }
        LevelProblem::NoTitle => t("problem.no_title").to_owned(),
        LevelProblem::TextTooLong(what) => {
            tf(field(*what), &[("max", &what.max_chars().to_string())])
        }
        LevelProblem::TooManyTranslations => t("problem.translations").to_owned(),
        LevelProblem::TranslationTooLong(language) => tf(
            "problem.long.translation",
            &[("language", &short(language))],
        ),
        LevelProblem::BadRoomSize => t("problem.room").to_owned(),
        LevelProblem::BadGravity => t("problem.gravity").to_owned(),
        LevelProblem::TooMany { what, max, .. } => {
            let key = match what {
                Countable::Parts => "problem.many.parts",
                Countable::Links => "problem.many.links",
                Countable::Goals => "problem.many.goals",
                Countable::Stock => "problem.many.stock",
            };
            tf(key, &[("max", &max.to_string())])
        }
        LevelProblem::Part { kind, problem, .. } => {
            let part = part_name(*kind);
            let key = match problem {
                PartProblem::Overlaps { kind, .. } => {
                    let other = part_name(*kind);
                    return tf(
                        "problem.part.overlaps",
                        &[("part", &part), ("other", &other)],
                    );
                }
                PartProblem::OutsideRoom => "problem.part.outside",
                PartProblem::DuplicateId
                | PartProblem::NotFinite
                | PartProblem::BadLength { .. }
                | PartProblem::CannotResize
                | PartProblem::CannotTurn
                | PartProblem::CannotFlip => "problem.part.damaged",
            };
            tf(key, &[("part", &part)])
        }
        LevelProblem::Link { kind, problem, .. } => tf(
            "problem.link",
            &[
                ("link", &item_name(StockKind::Link(*kind))),
                ("why", &Refusal::Link(*problem).text()),
            ],
        ),
        LevelProblem::FixedLinkOnSolution => t("problem.fixed_link").to_owned(),
        LevelProblem::NoGoals => t("problem.no_goals").to_owned(),
        LevelProblem::Goal { index, problem } => tf(
            "problem.goal",
            &[
                ("number", &(index + 1).to_string()),
                ("why", &goal_problem(problem)),
            ],
        ),
        LevelProblem::TooMuchStock { item, .. } => {
            tf("problem.stock.much", &[("part", &item_name(*item))])
        }
        LevelProblem::StockListedTwice(item) => {
            tf("problem.stock.twice", &[("part", &item_name(*item))])
        }
        LevelProblem::StockTooSmall {
            item,
            needed,
            available,
        } => tf(
            "problem.stock.small",
            &[
                ("part", &item_name(*item)),
                ("needed", &needed.to_string()),
                ("available", &available.to_string()),
            ],
        ),
    }
}

/// Why a file is not a level.
pub fn level_error(error: &LevelError) -> String {
    match error {
        LevelError::TooLarge => t("share.large").to_owned(),
        LevelError::NotALevel => t("share.nothing").to_owned(),
        LevelError::UnsupportedFormat(version) if *version > FORMAT_VERSION => {
            t("share.newer").to_owned()
        }
        LevelError::UnsupportedFormat(_) => t("share.damaged").to_owned(),
        LevelError::Malformed { line, .. } => tf("share.malformed", &[("line", &line.to_string())]),
    }
}

pub fn share_error(error: &ShareError) -> String {
    match error {
        ShareError::Nothing => t("share.nothing").to_owned(),
        ShareError::TooLarge => t("share.large").to_owned(),
        ShareError::Damaged => t("share.damaged").to_owned(),
        ShareError::Level(error) => level_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::Campaign;
    use pf_core::Level;

    #[test]
    fn every_part_has_an_article_in_every_language() {
        for lang in Lang::ALL {
            for kind in PartKind::all() {
                let text = the_part(lang, kind);
                assert!(!text.starts_with("part."), "{text}");
            }
        }
    }

    #[test]
    fn goals_become_an_objective() {
        for entry in &Campaign::load().entries {
            for lang in Lang::ALL {
                let text = objective(lang, &entry.level.goals, &entry.level.machine);
                let good = text.ends_with('.') && !text.contains(['{', '?']) && text.len() < 500;
                assert!(good, "{}: {text}", entry.id);
            }
        }
    }

    #[test]
    fn problems_have_words() {
        let mut level = Level::empty("", "");
        level.objective = "x".repeat(600);
        level.room.width = 1.0;
        level.goals.push(Goal::Activate { part: PartId(3) });
        let problems = level.validate();
        assert!(problems.len() >= 4);
        for text in problems.iter().map(problem) {
            assert!(!text.contains("problem.") && !text.contains('{'), "{text}");
        }
    }
}
