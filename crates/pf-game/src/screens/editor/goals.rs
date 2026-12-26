//! Setting goals by pointing at parts on the board.

use super::draft::Draft;
use crate::board::{Board, Selection};
use crate::game::Context;
use crate::i18n::t;
use crate::input::Frame;
use crate::screens::tips::placeholder;
use crate::screens::workshop::dashes;
use crate::words;
use glam::{Vec2, vec2};
use pf_audio::Sfx;
use pf_core::edit::GRID;
use pf_core::level::{MAX_COLLECT, MAX_GOALS};
use pf_core::{Goal, GoalProblem, PartId};
use pf_scene::Color;
use pf_ui::{
    Button, ButtonKind, Icon, IconButton, Rect, ScrollArea, Stepper, TextStyle, ToastKind, Ui,
};

/// A place for a mark near `at` that does not hide the marks there are.
fn beside(at: Vec2, taken: &[Vec2]) -> Vec2 {
    let free = |at: &Vec2| taken.iter().all(|t| t.distance(*at) >= 20.0);
    // Each mark is in the way of two places at most.
    (0..=2 * taken.len())
        .map(|n| at + vec2(24.0 * n as f32, 0.0))
        .find(free)
        .unwrap_or(at)
}

/// The kinds of goals there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Inside,
    Collect,
    Activate,
    Destroy,
    Reach,
}

impl Kind {
    const ALL: [Kind; 5] = [
        Kind::Inside,
        Kind::Collect,
        Kind::Activate,
        Kind::Destroy,
        Kind::Reach,
    ];

    fn of(goal: &Goal) -> Self {
        match goal {
            Goal::Inside { .. } => Kind::Inside,
            Goal::Collect { .. } => Kind::Collect,
            Goal::Activate { .. } => Kind::Activate,
            Goal::Destroy { .. } => Kind::Destroy,
            Goal::Reach { .. } => Kind::Reach,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Kind::Inside => "inside",
            Kind::Collect => "collect",
            Kind::Activate => "activate",
            Kind::Destroy => "destroy",
            Kind::Reach => "reach",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Kind::Inside => Icon::Download,
            Kind::Collect => Icon::Layers,
            Kind::Activate => Icon::Bolt,
            Kind::Destroy => Icon::Flame,
            Kind::Reach => Icon::Flag,
        }
    }

    fn step_after(self, step: Step) -> Option<Step> {
        match (self, step) {
            (Kind::Inside | Kind::Collect, Step::Part) => Some(Step::Container),
            (Kind::Reach, Step::Part) => Some(Step::Area),
            _ => None,
        }
    }
}

/// What the user is asked to point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Part,
    Container,
    Area,
}

/// A goal in the making, or a detail of one that is being replaced.
#[derive(Clone, Copy, Debug)]
struct Pick {
    kind: Kind,
    step: Step,
    part: Option<PartId>,
    /// The goal to change; `None` makes a new one.
    goal: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    /// Draws a new area.
    New,
    Move,
    /// Which side moves, -1 or 1 in both directions.
    Corner(i8, i8),
}

/// An area being drawn or changed. World coordinates.
#[derive(Clone, Copy, Debug)]
struct AreaDrag {
    grip: Grip,
    from: Vec2,
    before: (Vec2, Vec2),
    now: (Vec2, Vec2),
}

/// Smallest side of an area.
const SMALLEST: f32 = 2.0 * GRID;
/// Area made by a tap.
const USUAL: f32 = 2.0;

#[derive(Default)]
pub struct Goals {
    /// The goal whose details are shown.
    open: Option<usize>,
    /// The kinds of goals are offered.
    choosing: bool,
    pick: Option<Pick>,
    area: Option<AreaDrag>,
}

/// Whether a part can take a role in a goal, else why not.
fn suits(draft: &Draft, pick: &Pick, id: PartId) -> Result<(), String> {
    let machine = &draft.level.machine;
    let Some(part) = machine.part(id) else {
        return Err(words::goal_problem(&GoalProblem::MissingPart(id)));
    };
    let kind = part.kind;
    // What is collected may well be what the player adds.
    let any = pick.kind == Kind::Collect && pick.step == Step::Part;
    let problem = match (pick.step, pick.kind) {
        (Step::Area, _) => None,
        (Step::Container, _) if pick.part == Some(id) => Some(GoalProblem::InsideItself),
        (Step::Container, _) => {
            (!Goal::is_container(kind)).then_some(GoalProblem::NotAContainer(kind))
        }
        (Step::Part, Kind::Activate) => {
            (!Goal::can_activate(kind)).then_some(GoalProblem::CannotActivate(kind))
        }
        (Step::Part, Kind::Destroy) => {
            (!Goal::can_destroy(kind)).then_some(GoalProblem::CannotDestroy(kind))
        }
        (Step::Part, _) => (!kind.def().dynamic).then_some(GoalProblem::NeverMoves(kind)),
    };
    if let Some(problem) = problem {
        return Err(words::goal_problem(&problem));
    }
    if draft.is_supplied(id) && !any {
        return Err(t("goals.supplied").to_owned());
    }
    Ok(())
}

impl Goals {
    /// Whether something is asked for that the back button would call off.
    pub fn back(&mut self) -> bool {
        if self.area.take().is_some() || self.pick.take().is_some() {
            return true;
        }
        if self.choosing {
            self.choosing = false;
            return true;
        }
        self.open.take().is_some()
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// Goals may have gone away since the last frame.
    fn check(&mut self, draft: &Draft) {
        let count = draft.level.goals.len();
        if self.open.is_some_and(|i| i >= count) {
            self.open = None;
        }
        if self
            .pick
            .is_some_and(|p| p.goal.is_some_and(|i| i >= count))
        {
            self.pick = None;
        }
    }

    // --- Panel --------------------------------------------------------------

    pub fn panel(&mut self, cx: &mut Context, mut area: Rect, draft: &mut Draft) {
        self.check(draft);
        let compact = cx.ui.is_compact();
        let height = if compact { 44.0 } else { 46.0 };
        let button = area.cut_top(height);
        area.cut_top(8.0);
        cx.core.mark("add-goal", button);
        if self.pick.is_some() || self.choosing {
            let cancel = Button::secondary(t("common.cancel")).icon(Icon::Close);
            if cancel.show(cx.ui, button).clicked {
                self.back();
            }
        } else {
            let full = draft.level.goals.len() >= MAX_GOALS;
            let add = Button::secondary(t("goals.add"))
                .icon(Icon::Plus)
                .enabled(!full);
            if add.show(cx.ui, button).clicked {
                self.choosing = true;
                self.open = None;
            }
        }
        if self.choosing {
            self.kinds(cx, area, draft);
        } else if let Some(pick) = self.pick {
            placeholder(cx.ui, area, pick.kind.icon(), &question(&pick));
        } else if draft.level.goals.is_empty() {
            placeholder(cx.ui, area, Icon::Target, t("goals.empty"));
        } else {
            self.list(cx, area, draft);
        }
    }

    fn kinds(&mut self, cx: &mut Context, area: Rect, draft: &Draft) {
        let compact = cx.ui.is_compact();
        let height = if compact { 50.0 } else { 62.0 };
        let content = 5.0 * (height + 6.0);
        let mut chosen = None;
        let mut marks = Vec::new();
        ScrollArea::vertical("goal kinds", content).show(cx.ui, area, |ui, content| {
            let mut column = content.column(6.0);
            for kind in Kind::ALL {
                let rect = column.next(height);
                marks.push((format!("goal:{}", kind.id()), rect));
                let pick = Pick {
                    kind,
                    step: Step::Part,
                    part: None,
                    goal: None,
                };
                let machine = &draft.level.machine;
                let possible = machine
                    .parts
                    .iter()
                    .any(|p| suits(draft, &pick, p.id).is_ok());
                let (response, face) = ui.tile(("kind", kind.id()), rect, false, possible);
                if response.clicked && possible {
                    chosen = Some(pick);
                } else if response.clicked {
                    ui.toast(ToastKind::Info, t("goals.impossible"));
                }
                let mut row = face.inset_xy(10.0, 4.0);
                let color = if possible {
                    ui.theme.accent
                } else {
                    ui.theme.text_faint
                };
                ui.paint.icon(kind.icon(), row.cut_left(26.0), 22.0, color);
                row.cut_left(10.0);
                let style = TextStyle::new(if compact { 13.0 } else { 14.5 })
                    .bold()
                    .wrap();
                let color = if possible {
                    ui.theme.text
                } else {
                    ui.theme.text_faint
                };
                let name = t(&format!("goals.kind.{}", kind.id())).to_owned();
                ui.label(row, &name, style.color(color));
                if !possible {
                    ui.tooltip(&response, t("goals.impossible"));
                }
            }
        });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if chosen.is_some() {
            self.pick = chosen;
            self.choosing = false;
        }
    }

    fn list(&mut self, cx: &mut Context, area: Rect, draft: &mut Draft) {
        let compact = cx.ui.is_compact();
        let style = TextStyle::new(if compact { 13.0 } else { 14.0 }).wrap();
        let machine = &draft.level.machine;
        let texts: Vec<String> = draft
            .level
            .goals
            .iter()
            .map(|g| words::goal(g, machine))
            .collect();
        let buttons = 44.0;
        let heights: Vec<f32> = texts
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let text = cx.ui.measure(text, &style, area.w - 58.0).y.max(28.0) + 18.0;
                if self.open != Some(index) {
                    return text;
                }
                let count = matches!(draft.level.goals.get(index), Some(Goal::Collect { .. }));
                text + buttons + 8.0 + if count { 48.0 } else { 0.0 }
            })
            .collect();
        let content = heights.iter().sum::<f32>() + 8.0 * heights.len() as f32;
        let mut marks = Vec::new();
        let mut removed = None;
        let mut tapped = None;
        ScrollArea::vertical("goal list", content).show(cx.ui, area, |ui, content| {
            let mut column = content.column(8.0);
            for (index, goal) in draft.level.goals.iter_mut().enumerate() {
                let rect = column.next(heights[index]);
                let open = self.open == Some(index);
                let (response, face) = ui.tile(("goal", index), rect, open, true);
                marks.push((
                    format!("goal:{}", index + 1),
                    rect.inset_ltrb(0.0, 0.0, 0.0, rect.h - 30.0),
                ));
                if response.clicked {
                    tapped = Some(index);
                }
                let mut inner = face.inset_xy(8.0, 8.0);
                let mut details = if open {
                    let extra = if matches!(goal, Goal::Collect { .. }) {
                        48.0
                    } else {
                        0.0
                    };
                    inner.cut_bottom(buttons + extra)
                } else {
                    Rect::default()
                };
                if open {
                    inner.cut_bottom(8.0);
                }
                let place = inner.cut_left(26.0);
                number(ui, vec2(place.x + 13.0, inner.y + 14.0), index, 13.0);
                inner.cut_left(8.0);
                ui.label(inner, &texts[index], style);
                if !open {
                    continue;
                }
                ui.scope(("goal details", index), |ui| {
                    if let Goal::Collect { count, .. } = goal {
                        let row = details.cut_top(44.0);
                        details.cut_top(4.0);
                        let mut value = *count as f32;
                        Stepper::new("count", &mut value, 1.0..=MAX_COLLECT as f32).show(ui, row);
                        *count = value.round().clamp(1.0, MAX_COLLECT as f32) as u32;
                    }
                    let kind = Kind::of(goal);
                    let mut row = details.row(6.0);
                    let mut actions = vec![(Step::Part, Icon::Ball, "goals.change_part")];
                    match kind.step_after(Step::Part) {
                        Some(Step::Container) => {
                            actions.push((
                                Step::Container,
                                Icon::Download,
                                "goals.change_container",
                            ));
                        }
                        Some(Step::Area) => {
                            actions.push((Step::Area, Icon::Select, "goals.change_area"));
                        }
                        _ => {}
                    }
                    for (step, icon, tip) in actions {
                        let button = IconButton::new(icon, t(tip));
                        if button.show(ui, row.next(buttons)).clicked {
                            self.pick = Some(Pick {
                                kind,
                                step,
                                part: goal.parts().next().filter(|_| step != Step::Part),
                                goal: Some(index),
                            });
                        }
                    }
                    let trash = IconButton::new(Icon::Trash, t("goals.remove"));
                    let rect = row.next_back(buttons);
                    marks.push(("remove-goal".to_owned(), rect));
                    if trash.kind(ButtonKind::Danger).show(ui, rect).clicked {
                        removed = Some(index);
                    }
                });
            }
        });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if let Some(index) = tapped {
            self.open = (self.open != Some(index)).then_some(index);
        }
        if let Some(index) = removed {
            draft.level.goals.remove(index);
            self.open = None;
            cx.core.sound.play(Sfx::UiBack);
        }
    }

    // --- Board --------------------------------------------------------------

    /// Reacts to the pointer on the board.
    pub fn update(&mut self, cx: &mut Context, board: &mut Board, draft: &mut Draft) {
        self.check(draft);
        if self.drag_area(cx.ui, cx.frame, board, draft) {
            board.camera.update(cx.dt());
            return;
        }
        let tap = board.update_view(cx.ui, cx.frame);
        let pointer = cx.frame.ui.pointer.map(|p| p / cx.ui.scale());
        let free = pointer.filter(|_| !cx.ui.pointer_over_ui());
        let Some(pick) = self.pick else {
            board.point_at(None, |_| false);
            if let Some(Selection::Part(id)) = tap.and_then(|at| board.target_at(at)) {
                let about = |goal: &Goal| goal.parts().any(|part| part == id);
                self.open = draft.level.goals.iter().position(about).or(self.open);
                self.choosing = false;
            }
            return;
        };
        if pick.step == Step::Area {
            return;
        }
        board.point_at(free, |target| match target {
            Selection::Part(id) => suits(draft, &pick, id).is_ok(),
            Selection::Link(_) => false,
        });
        let Some(Selection::Part(id)) = tap.and_then(|at| board.target_at(at)) else {
            return;
        };
        match suits(draft, &pick, id) {
            Ok(()) => {
                cx.core.sound.play(Sfx::UiPlace);
                self.picked(id, draft);
            }
            Err(why) => {
                cx.core.sound.play(Sfx::UiInvalid);
                cx.ui.toast(ToastKind::Warning, why);
            }
        }
    }

    fn picked(&mut self, id: PartId, draft: &mut Draft) {
        let Some(pick) = self.pick else { return };
        let kind = draft.level.machine.part(id).map(|p| p.kind);
        if let Some(goal) = pick.goal.and_then(|i| draft.level.goals.get_mut(i)) {
            match (goal, pick.step) {
                (Goal::Inside { container, .. }, Step::Container)
                | (Goal::Collect { container, .. }, Step::Container) => *container = id,
                (Goal::Collect { kind: old, .. }, _) => *old = kind.unwrap_or(*old),
                (
                    Goal::Inside { part, .. }
                    | Goal::Activate { part }
                    | Goal::Destroy { part }
                    | Goal::Reach { part, .. },
                    _,
                ) => *part = id,
            }
            self.pick = None;
            return;
        }
        if pick.step == Step::Part
            && let Some(next) = pick.kind.step_after(Step::Part)
        {
            let pick = Pick {
                step: next,
                part: Some(id),
                ..pick
            };
            self.pick = Some(pick);
            // There is nothing to choose with a single basket.
            if next == Step::Container {
                let parts = &draft.level.machine.parts;
                let mut fitting = parts.iter().filter(|p| suits(draft, &pick, p.id).is_ok());
                if let (Some(only), None) = (fitting.next().map(|p| p.id), fitting.next()) {
                    self.picked(only, draft);
                }
            }
            return;
        }
        let goal = match (pick.kind, pick.part) {
            (Kind::Inside, Some(part)) => Goal::Inside {
                part,
                container: id,
            },
            (Kind::Collect, Some(part)) => {
                let Some(kind) = draft.level.machine.part(part).map(|p| p.kind) else {
                    return;
                };
                let parts = &draft.level.machine.parts;
                let there = parts.iter().filter(|p| p.kind == kind).count() as u32;
                Goal::Collect {
                    kind,
                    count: there.clamp(1, MAX_COLLECT),
                    container: id,
                }
            }
            (Kind::Destroy, _) => Goal::Destroy { part: id },
            _ => Goal::Activate { part: id },
        };
        self.add(goal, draft);
    }

    fn add(&mut self, goal: Goal, draft: &mut Draft) {
        self.pick = None;
        self.open = match draft.level.goals.iter().position(|g| *g == goal) {
            // Asking twice for the same makes no sense.
            Some(index) => Some(index),
            None => {
                draft.level.goals.push(goal);
                Some(draft.level.goals.len() - 1)
            }
        };
    }

    /// The area that can be changed by its corners.
    fn open_area(&self, draft: &Draft) -> Option<(usize, Vec2, Vec2)> {
        let index = self.open.filter(|_| self.pick.is_none())?;
        match draft.level.goals.get(index)? {
            Goal::Reach { min, max, .. } => Some((index, *min, *max)),
            _ => None,
        }
    }

    /// Draws a new area or changes the open one. Returns whether the pointer
    /// is busy with that.
    fn drag_area(&mut self, ui: &Ui, frame: &Frame, board: &Board, draft: &mut Draft) -> bool {
        let camera = &board.camera;
        let input = &frame.ui;
        if input.cancelled {
            self.area = None;
            return false;
        }
        let Some(at) = input.pointer.map(|p| p / ui.scale()) else {
            return false;
        };
        let world = camera.to_world(at);
        let room = vec2(board.room.width, board.room.height);
        if input.pressed && !ui.wants_pointer() {
            let grip = if self.pick.is_some_and(|p| p.step == Step::Area) {
                Some((Grip::New, (world, world)))
            } else {
                self.open_area(draft).and_then(|(_, min, max)| {
                    let reach = if ui.is_touch() { 26.0 } else { 14.0 };
                    let area = camera.rect(min, max);
                    let corner = [(-1, -1), (1, -1), (-1, 1), (1, 1)]
                        .into_iter()
                        .map(|(x, y)| (x, y, camera.to_screen(corner_of(min, max, x, y))))
                        .find(|(_, _, corner)| corner.distance(at) <= reach);
                    let grip = match corner {
                        Some((x, y, _)) => Grip::Corner(x, y),
                        None if area.contains(at) => Grip::Move,
                        None => return None,
                    };
                    Some((grip, (min, max)))
                })
            };
            self.area = grip.map(|(grip, before)| AreaDrag {
                grip,
                from: world,
                before,
                now: before,
            });
        }
        let Some(drag) = &mut self.area else {
            return false;
        };
        let snap = |v: Vec2| (v / GRID).round() * GRID;
        let (min, max) = drag.before;
        let moved = snap(world - drag.from);
        drag.now = match drag.grip {
            Grip::New => {
                let to = world.clamp(Vec2::ZERO, room);
                let from = drag.from.clamp(Vec2::ZERO, room);
                (snap(from.min(to)), snap(from.max(to)))
            }
            Grip::Move => {
                let moved = moved.clamp(-min, room - max);
                (min + moved, max + moved)
            }
            Grip::Corner(x, y) => {
                let side = |lo: f32, hi: f32, moved: f32, which: i8, end: f32| {
                    if which < 0 {
                        ((lo + moved).clamp(0.0, (hi - SMALLEST).max(0.0)), hi)
                    } else {
                        (lo, (hi + moved).clamp((lo + SMALLEST).min(end), end))
                    }
                };
                let (x0, x1) = side(min.x, max.x, moved.x, x, room.x);
                let (y0, y1) = side(min.y, max.y, moved.y, y, room.y);
                (vec2(x0, y0), vec2(x1, y1))
            }
        };
        let (grip, now) = (drag.grip, drag.now);
        if !input.down && !input.released {
            self.area = None;
            return false;
        }
        if !input.released {
            return true;
        }
        self.area = None;
        if grip == Grip::New {
            let (mut min, mut max) = now;
            if (max - min).min_element() < SMALLEST {
                // A tap stands for an area of the usual size.
                let middle = (min + max) * 0.5;
                let size = (max - min).max(Vec2::splat(USUAL)).min(room);
                min = snap((middle - size * 0.5).clamp(Vec2::ZERO, room - size));
                max = min + size;
            }
            self.place_area(min, max, draft);
        } else if let Some((index, ..)) = self.open_area(draft)
            && let Some(Goal::Reach { min, max, .. }) = draft.level.goals.get_mut(index)
        {
            (*min, *max) = now;
        }
        true
    }

    fn place_area(&mut self, lo: Vec2, hi: Vec2, draft: &mut Draft) {
        let Some(pick) = self.pick.take() else { return };
        match pick.goal.and_then(|i| draft.level.goals.get_mut(i)) {
            Some(Goal::Reach { min, max, .. }) => (*min, *max) = (lo, hi),
            Some(_) => {}
            None => {
                if let Some(part) = pick.part {
                    let goal = Goal::Reach {
                        part,
                        min: lo,
                        max: hi,
                    };
                    self.add(goal, draft);
                }
            }
        }
    }

    /// Marks the areas while the machine runs.
    pub fn draw_areas(ui: &mut Ui, board: &Board, draft: &Draft) {
        let camera = &board.camera;
        let accent = ui.theme.accent;
        ui.clipped(camera.view(), |ui| {
            for goal in &draft.level.goals {
                if let Goal::Reach { min, max, .. } = *goal {
                    let area = camera.rect(min, max);
                    ui.paint.rect(area, 6.0, accent.alpha(0.08));
                    dashes(ui, area, accent.alpha(0.7), ui.time() as f32 * 12.0);
                }
            }
        });
    }

    /// Shows what the goals are about. `quiet` is for while something else is
    /// being done.
    pub fn draw(&self, ui: &mut Ui, board: &Board, draft: &Draft, quiet: bool) {
        let camera = &board.camera;
        let machine = &draft.level.machine;
        let time = ui.time() as f32;
        let accent = ui.theme.accent;
        let place = |id: PartId| machine.part(id).map(|p| camera.to_screen(p.pos));
        // Several goals may be about the same part.
        let mut taken: Vec<Vec2> = Vec::new();
        ui.clipped(camera.view(), |ui| {
            for (index, goal) in draft.level.goals.iter().enumerate() {
                let open = self.open == Some(index) && !quiet;
                let faint = if quiet || self.pick.is_some() {
                    0.45
                } else {
                    1.0
                };
                let mut from = goal.parts().next().and_then(place);
                let mut to = goal.parts().nth(1).and_then(place);
                if let Goal::Collect { container, .. } = goal {
                    (from, to) = (None, place(*container));
                }
                if let Goal::Reach { min, max, .. } = *goal {
                    let (min, max) = match self.area {
                        Some(drag) if open && drag.grip != Grip::New => drag.now,
                        _ => (min, max),
                    };
                    let area = camera.rect(min, max);
                    ui.paint.rect(area, 6.0, accent.alpha(0.10 * faint));
                    let wander = if open { time * 12.0 } else { 0.0 };
                    dashes(ui, area, accent.alpha(0.8 * faint), wander);
                    to = Some(area.center());
                    if open {
                        for (x, y) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                            grip(ui, camera.to_screen(corner_of(min, max, x, y)));
                        }
                    }
                }
                if let (Some(from), Some(to), false) = (from, to, quiet) {
                    arrow(
                        ui,
                        from,
                        to,
                        accent.alpha(if open { 0.9 } else { 0.45 * faint }),
                    );
                }
                if let Some(to) = to {
                    let icon = Kind::of(goal).icon();
                    ui.paint.circle(to, 15.0, Color::BLACK.alpha(0.6 * faint));
                    ui.paint.ring(to, 15.0, 2.0, accent.alpha(faint));
                    let rect = Rect::from_center(to, Vec2::splat(30.0));
                    ui.paint.icon(icon, rect, 18.0, accent.alpha(faint));
                }
                if let Some(mut at) = from.or(to.map(|to| to - vec2(20.0, 14.0))) {
                    at = beside(at, &taken);
                    taken.push(at);
                    ui.faded(faint, |ui| {
                        number(ui, at, index, if open { 15.0 } else { 12.0 })
                    });
                }
            }
            if quiet {
                return;
            }
            if let Some(drag) = self.area.filter(|d| d.grip == Grip::New) {
                let area = camera.rect(drag.now.0, drag.now.1);
                ui.paint.rect(area, 6.0, accent.alpha(0.2));
                dashes(ui, area, accent, time * 12.0);
            }
            let Some(pick) = self.pick.filter(|p| p.step != Step::Area) else {
                return;
            };
            let pulse = 0.5 + 0.5 * (time * 4.5).sin();
            for part in &machine.parts {
                if suits(draft, &pick, part.id).is_ok() {
                    let at = camera.to_screen(part.pos);
                    ui.paint
                        .ring(at, 21.0 + 4.0 * pulse, 5.0, Color::BLACK.alpha(0.4));
                    ui.paint.ring(at, 20.0 + 4.0 * pulse, 3.0, ui.theme.success);
                }
            }
            if let Some(at) = pick.part.filter(|_| pick.goal.is_none()).and_then(place) {
                ui.paint.ring(at, 20.0, 4.0, accent);
            }
        });
    }

    /// What to do next, shown at the top of the board.
    pub fn question(&self) -> Option<String> {
        self.pick.map(|pick| question(&pick))
    }

    #[cfg(test)]
    fn begin(&mut self, kind: Kind) {
        self.pick = Some(Pick {
            kind,
            step: Step::Part,
            part: None,
            goal: None,
        });
    }
}

fn corner_of(min: Vec2, max: Vec2, x: i8, y: i8) -> Vec2 {
    vec2(
        if x < 0 { min.x } else { max.x },
        if y < 0 { min.y } else { max.y },
    )
}

fn question(pick: &Pick) -> String {
    match pick.step {
        Step::Part => t(&format!("goals.ask.{}", pick.kind.id())).to_owned(),
        Step::Container => t("goals.ask.container").to_owned(),
        Step::Area => t("goals.ask.area").to_owned(),
    }
}

/// The number of a goal in a disc.
fn number(ui: &mut Ui, at: Vec2, index: usize, radius: f32) {
    let (light, dark) = (ui.theme.accent_light, ui.theme.accent_dark);
    let ink = ui.theme.on_accent;
    ui.paint.circle(at, radius + 1.5, Color::BLACK.alpha(0.5));
    ui.paint.circle_gradient(at, radius, light, dark);
    let style = TextStyle::new(radius * 1.15).bold().centered().color(ink);
    let text = (index + 1).to_string();
    ui.label(
        Rect::from_center(at, Vec2::splat(radius * 2.2)),
        &text,
        style,
    );
}

fn grip(ui: &mut Ui, at: Vec2) {
    let radius = if ui.is_touch() { 13.0 } else { 9.0 };
    let (light, dark) = (ui.theme.accent_light, ui.theme.accent_dark);
    ui.paint.circle(at, radius + 2.0, Color::BLACK.alpha(0.45));
    ui.paint.circle_gradient(at, radius, light, dark);
}

fn arrow(ui: &mut Ui, from: Vec2, to: Vec2, color: Color) {
    let along = (to - from).normalize_or_zero();
    let (from, to) = (from + along * 16.0, to - along * 20.0);
    if (to - from).dot(along) < 8.0 {
        return;
    }
    let across = along.perp() * 7.0;
    let ink = Color::BLACK.alpha(0.35 * color.a);
    let tip = [to - along * 11.0 + across, to, to - along * 11.0 - across];
    for (width, color) in [(5.5, ink), (2.5, color)] {
        ui.paint.line(from, to, width, color);
        ui.paint.polyline(&tip, false, width, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{Level, PartKind, Placed};

    fn draft(parts: Vec<Placed>) -> Draft {
        let mut level = Level::empty("Test", "");
        level.machine.parts = parts;
        Draft::new(level)
    }

    #[test]
    fn a_goal_is_made_by_pointing() {
        let mut draft = draft(vec![
            Placed::new(1, PartKind::TennisBall, 2.0, 5.0),
            Placed::new(2, PartKind::Basket, 9.0, 0.6),
            Placed::new(3, PartKind::Bucket, 14.0, 0.6),
        ]);
        let mut goals = Goals::default();
        goals.begin(Kind::Inside);
        let pick = goals.pick.unwrap();
        assert!(suits(&draft, &pick, PartId(1)).is_ok());
        goals.picked(PartId(1), &mut draft);
        // There are two containers, so that one has to be chosen.
        let pick = goals.pick.unwrap();
        assert_eq!(pick.step, Step::Container);
        assert!(suits(&draft, &pick, PartId(1)).is_err());
        goals.picked(PartId(2), &mut draft);
        let goal = Goal::Inside {
            part: PartId(1),
            container: PartId(2),
        };
        assert_eq!(draft.level.goals, [goal]);
        assert_eq!(goals.open, Some(0));
        // The same goal again does not appear twice.
        goals.begin(Kind::Inside);
        goals.picked(PartId(1), &mut draft);
        goals.picked(PartId(2), &mut draft);
        assert_eq!(draft.level.goals.len(), 1);
    }

    #[test]
    fn marks_do_not_hide_each_other() {
        let mut taken = Vec::new();
        for _ in 0..MAX_GOALS {
            let at = beside(vec2(100.0, 50.0), &taken);
            assert!(taken.iter().all(|t: &Vec2| t.distance(at) >= 20.0));
            taken.push(at);
        }
        // Where numbers are too coarse for a step to the side.
        let far = Vec2::splat(1e20);
        assert_eq!(beside(far, &[far, far]), far);
    }

    #[test]
    fn the_only_basket_is_taken_at_once() {
        let mut draft = draft(vec![
            Placed::new(1, PartKind::TennisBall, 2.0, 5.0),
            Placed::new(2, PartKind::Basket, 9.0, 0.6),
            Placed::new(3, PartKind::TennisBall, 4.0, 5.0),
        ]);
        let mut goals = Goals::default();
        goals.begin(Kind::Collect);
        goals.picked(PartId(1), &mut draft);
        let goal = Goal::Collect {
            kind: PartKind::TennisBall,
            count: 2,
            container: PartId(2),
        };
        assert_eq!(draft.level.goals, [goal]);
    }

    #[test]
    fn parts_of_the_player_are_no_targets() {
        let mut draft = draft(vec![Placed::new(1, PartKind::Crate, 2.0, 0.5)]);
        draft.supply(PartId(1), true).unwrap();
        let mut goals = Goals::default();
        goals.begin(Kind::Destroy);
        assert!(suits(&draft, &goals.pick.unwrap(), PartId(1)).is_err());
        goals.begin(Kind::Collect);
        assert!(suits(&draft, &goals.pick.unwrap(), PartId(1)).is_ok());
    }
}
