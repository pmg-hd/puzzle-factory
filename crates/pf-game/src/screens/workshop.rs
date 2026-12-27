//! Playing a level: completing the machine and setting it in motion.

use super::bin::Bin;
use super::tips::tip_beside;
use super::{bar_height, dialog_size, info_card, react, running, settings};
use crate::board::BoardEvent;
use crate::board::Rules;
use crate::campaign;
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{self, t};
use crate::input::Key;
use crate::performance::Place;
use crate::pictures;
use crate::save::{Achieved, own_id};
use crate::stage::Stage;
use glam::{Vec2, vec2};
use pf_audio::{MusicPhase, MusicState, MusicTheme, Sfx};
use pf_core::edit;
use pf_core::{Goal, Level, LinkKind, Machine, PartId, PartKind, SimEvent, StockKind};
use pf_models::Models;
use pf_scene::{Color, Scene};
use pf_ui::{
    Button, ButtonKind, Icon, IconButton, Modal, Rect, StarRating, TextStyle, ToastKind, Ui,
};

/// Where a level comes from.
#[derive(Clone)]
pub enum Source {
    /// Position in the campaign.
    Campaign(usize),
    /// A level of the player with its file name, which is empty for a level
    /// that is not kept.
    Own(String, Box<Level>),
}

/// Music of a level of the campaign.
pub fn theme_of(index: usize) -> MusicTheme {
    MusicTheme::GAMEPLAY[index % MusicTheme::GAMEPLAY.len()]
}

/// The parts of the level stay where they are, and the bin is limited.
pub struct LevelRules {
    fixed: Vec<PartId>,
    fixed_links: usize,
    stock: Vec<pf_core::StockItem>,
}

impl LevelRules {
    pub fn new(level: &Level) -> Self {
        Self {
            fixed: level.machine.parts.iter().map(|p| p.id).collect(),
            fixed_links: level.machine.links.len(),
            stock: level.stock.clone(),
        }
    }

    /// What the player added to the level.
    pub fn added(&self, machine: &Machine) -> Machine {
        Machine {
            parts: machine
                .parts
                .iter()
                .filter(|p| self.part_editable(p.id))
                .copied()
                .collect(),
            links: machine
                .links
                .iter()
                .skip(self.fixed_links)
                .cloned()
                .collect(),
        }
    }

    /// Puts a saved build back into the level. Whatever the level no longer
    /// allows is left out.
    fn restore(&self, level: &Level, saved: &Machine) -> Machine {
        let mut machine = level.machine.clone();
        for part in &saved.parts {
            let allowed = machine.part(part.id).is_none()
                && self.remaining(&machine, StockKind::Part(part.kind)) != Some(0)
                && edit::can_place(&machine, part, &level.room).is_ok();
            if allowed {
                machine.parts.push(*part);
            }
        }
        for link in &saved.links {
            if self.remaining(&machine, StockKind::Link(link.kind)) != Some(0)
                && edit::can_link(&machine, link).is_ok()
            {
                machine.links.push(link.clone());
            }
        }
        machine
    }
}

impl Rules for LevelRules {
    fn part_editable(&self, id: PartId) -> bool {
        !self.fixed.contains(&id)
    }

    fn link_editable(&self, index: usize) -> bool {
        index >= self.fixed_links
    }

    fn remaining(&self, machine: &Machine, item: StockKind) -> Option<u32> {
        let stock: u32 = self
            .stock
            .iter()
            .filter(|s| s.item == item)
            .map(|s| s.count)
            .sum();
        let used = match item {
            StockKind::Part(kind) => machine
                .parts
                .iter()
                .filter(|p| p.kind == kind && self.part_editable(p.id))
                .count(),
            StockKind::Link(kind) => machine
                .links
                .iter()
                .skip(self.fixed_links)
                .filter(|l| l.kind == kind)
                .count(),
        };
        Some(stock.saturating_sub(used as u32))
    }
}

/// Seconds from solving the level to the result, in real time.
const APPLAUSE: f32 = 2.1;
/// How long time runs slowly at that moment, and how slowly.
const SLOW: (f32, f32) = (1.3, 0.3);
/// Seconds without any movement after which the machine seems to be done.
const STILL: f32 = 3.5;

pub struct Workshop {
    source: Source,
    level: Level,
    /// Name under which progress and the build are kept.
    id: String,
    stage: Stage,
    rules: LevelRules,
    bin: Bin,
    speed: f32,
    /// Whether a tip is shown.
    reading: bool,
    hint_open: bool,
    hint_used: bool,
    /// Real time since the level was solved in this run.
    solved: Option<f32>,
    /// What this solution earned; shown in the result.
    earned: Achieved,
    result_closed: bool,
    still: f32,
    /// Seconds since the level was opened or stopped, for the goal markers.
    fresh: f32,
}

impl Workshop {
    pub fn new(core: &mut Core, source: Source) -> Option<Self> {
        let (id, level) = match &source {
            Source::Campaign(index) => {
                let entry = core.campaign.entries.get(*index)?;
                (entry.id.clone(), entry.level.clone())
            }
            Source::Own(name, level) if name.is_empty() => (String::new(), (**level).clone()),
            Source::Own(name, level) => (own_id(name), (**level).clone()),
        };
        let rules = LevelRules::new(&level);
        let saved = Some(&id)
            .filter(|id| !id.is_empty())
            .and_then(|id| core.store.build(id));
        let machine = match saved {
            Some(saved) => rules.restore(&level, &saved),
            None => level.machine.clone(),
        };
        let mut stage = Stage::new(level.room.clone(), machine);
        // Not for what the player has built so far, so that a level always
        // looks the same.
        stage.decorate_for(&level.solved_machine());
        Some(Self {
            stage,
            source,
            level,
            id,
            rules,
            bin: Bin::default(),
            speed: 1.0,
            reading: false,
            hint_open: false,
            hint_used: false,
            solved: None,
            earned: Achieved::default(),
            result_closed: false,
            still: 0.0,
            fresh: 0.0,
        })
    }

    /// Builds the reference solution.
    pub fn solve(&mut self) {
        self.stage.board.machine = self.level.solved_machine();
    }

    pub fn start(&mut self, core: &mut Core) {
        self.save(core);
        self.stage.start(&self.level.goals);
        self.solved = None;
        self.result_closed = false;
        self.still = 0.0;
        core.sound.play(Sfx::MachineStart);
    }

    fn stop(&mut self, core: &mut Core) {
        self.stage.stop();
        self.solved = None;
        self.fresh = 10.0;
        core.sound.hush();
        core.sound.play(Sfx::MachineStop);
    }

    fn is_running(&self) -> bool {
        self.stage.run.is_some()
    }

    fn music_theme(&self) -> MusicTheme {
        theme_of(match &self.source {
            Source::Campaign(index) => *index,
            Source::Own(name, _) => name.len(),
        })
    }

    fn earn(&mut self, core: &mut Core) {
        let added = self.rules.added(&self.stage.board.machine);
        self.earned = Achieved {
            solved: true,
            frugal: added.parts.len() + added.links.len() <= campaign::par(&self.level),
            unaided: !self.hint_used,
        };
        if !self.id.is_empty() {
            let (id, earned) = (&self.id, self.earned);
            core.change_progress(|p| {
                let best = p.of(id).merge(earned);
                p.levels.insert(id.clone(), best);
            });
        }
    }

    fn tick(&mut self, dt: f32, core: &mut Core) {
        self.fresh += dt;
        let slow = self.solved.is_some_and(|t| t < SLOW.0);
        if let Some(run) = &mut self.stage.run {
            run.speed = if slow {
                SLOW.1
            } else if self.solved.is_some() {
                1.0
            } else {
                self.speed
            };
        }
        let volume = if self.solved.is_some() { 0.5 } else { 1.0 };
        let events = self.stage.update(dt, &mut core.sound, volume);
        let stage = &self.stage;
        core.sound
            .machine(&events, &stage.board.machine, |x| stage.pan(x));
        if let Some(run) = &self.stage.run {
            let moving = run.sim().activity() > 0.02;
            self.still = if moving { 0.0 } else { self.still + dt };
        }
        for event in &events {
            match event {
                SimEvent::GoalMet { index } => {
                    if let Some(at) = self.goal_position(*index) {
                        let gold = glam::vec3(1.0, 0.8, 0.35);
                        self.stage.effects.twinkle(at, 14, gold);
                    }
                }
                SimEvent::Solved if self.solved.is_none() => {
                    self.solved = Some(0.0);
                    self.earn(core);
                    self.celebrate(130);
                }
                _ => {}
            }
        }
        if let Some(time) = &mut self.solved {
            let before = *time;
            *time += dt;
            if before < 0.9 && *time >= 0.9 {
                self.celebrate(90);
            }
        }
    }

    fn celebrate(&mut self, count: usize) {
        let camera = &self.stage.board.camera;
        let view = camera.view();
        let (a, b) = (camera.to_world(view.min()), camera.to_world(view.max()));
        let (lo, hi) = (a.min(b), a.max(b));
        self.stage.effects.poppers(lo, hi, count);
        self.stage.effects.confetti(lo, hi, count / 2);
    }

    /// Where something about a goal is best shown.
    fn goal_position(&self, index: usize) -> Option<Vec2> {
        let part = match *self.level.goals.get(index)? {
            Goal::Inside { container, .. } | Goal::Collect { container, .. } => container,
            Goal::Activate { part } | Goal::Destroy { part } | Goal::Reach { part, .. } => part,
        };
        if let Some(run) = &self.stage.run
            && let Some(view) = run.sim().parts().find(|v| v.id == part)
        {
            return Some(view.pos);
        }
        Some(self.stage.board.machine.part(part)?.pos)
    }

    /// Areas to reach, and markers on what matters while the level is new.
    fn draw_goals(&self, ui: &mut Ui) {
        let camera = &self.stage.board.camera;
        let time = ui.time() as f32;
        let color = ui.theme.accent;
        let met = |index: usize| {
            self.stage
                .run
                .as_ref()
                .is_some_and(|r| r.goals().get(index).is_some_and(|g| g.met))
        };
        ui.clipped(camera.view(), |ui| {
            for (index, goal) in self.level.goals.iter().enumerate() {
                let color = if met(index) { ui.theme.success } else { color };
                if let Goal::Reach { min, max, .. } = *goal {
                    let area = camera.rect(min, max);
                    ui.paint.rect(area, 8.0, color.alpha(0.10));
                    dashes(ui, area, color.alpha(0.75), time * 12.0);
                    let flag = Rect::from_center(area.center(), Vec2::splat(30.0));
                    ui.paint.icon(Icon::Flag, flag, 26.0, color.alpha(0.55));
                    continue;
                }
                if self.is_running() || self.fresh > 6.0 {
                    continue;
                }
                let Some(at) = self.goal_position(index) else {
                    continue;
                };
                let fade = (self.fresh * 2.0).min(1.0) * (6.0 - self.fresh).min(1.0);
                let at = camera.to_screen(at);
                let wave = (time * 0.9 + index as f32 * 0.3).fract();
                ui.paint.ring(
                    at,
                    26.0 + 22.0 * wave,
                    3.0,
                    color.alpha(fade * (1.0 - wave)),
                );
                ui.paint.ring(at, 26.0, 3.0, color.alpha(fade));
            }
        });
    }

    fn undo_redo(&mut self, core: &Core, redo: bool) {
        let done = if redo {
            self.stage.board.redo()
        } else {
            self.stage.board.undo()
        };
        if done {
            core.sound.play(Sfx::UiRotate);
        }
    }

    /// Bar at the top. Returns where to go.
    fn top_bar(&mut self, cx: &mut Context, layout: &Layout) -> Go {
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        let mut go = Go::Stay;
        layout.draw_bar(ui);
        let mut row = layout.bar.inset_xy(
            if compact { 6.0 } else { 10.0 },
            if compact { 4.0 } else { 7.0 },
        );
        let size = row.h;
        let button = row.cut_left(size);
        if IconButton::new(Icon::Back, t("workshop.leave"))
            .show(ui, button)
            .clicked
        {
            go = Go::Back;
        }
        cx.core.mark("back", button);
        row.cut_left(14.0);

        let running = self.stage.run.is_some();
        let mut buttons = vec![("settings", Icon::Settings, "title.settings", true)];
        if !running {
            let board = &self.stage.board;
            let built = board.machine.parts.len() + board.machine.links.len()
                > self.level.machine.parts.len() + self.level.machine.links.len();
            buttons.push(("clear", Icon::Reset, "workshop.clear", built));
            buttons.push(("redo", Icon::Redo, "workshop.redo", board.can_redo()));
            buttons.push(("undo", Icon::Undo, "workshop.undo", board.can_undo()));
        }
        let zoomed = !self.stage.board.camera.is_fitted();
        buttons.push(("fit", Icon::ZoomOut, "workshop.fit", zoomed));
        let text = self.level.text(i18n::current().code());
        // The hint is only shown while building.
        if !running && !text.hint.is_empty() {
            buttons.push(("hint", Icon::Hint, "workshop.hint", true));
        }
        let mut chosen = None;
        for (name, icon, tip, enabled) in buttons {
            let rect = row.cut_right(size);
            row.cut_right(6.0);
            // What is open needs no name, which would hide a part of it.
            let is_open = name == "hint" && self.hint_open;
            let id = ui.id(("top", name));
            let button = IconButton::new(icon, if is_open { "" } else { t(tip) })
                .id(id)
                .enabled(enabled)
                .selected(is_open);
            if button.show(ui, rect).clicked {
                chosen = Some(name);
            }
            cx.core.mark(name, rect);
        }
        row.cut_right(8.0);

        let title = match &self.source {
            Source::Campaign(index) => format!("{}. {}", index + 1, text.title),
            Source::Own(..) => text.title.to_string(),
        };
        let heading = TextStyle::new(if compact { 15.0 } else { 18.0 }).bold();
        let body = TextStyle::new(if compact { 12.0 } else { 14.0 }).color(ui.theme.text_dim);
        let line = if compact { 19.0 } else { 23.0 };
        let mut lines = row.center_fit(vec2(row.w, 2.0 * line));
        ui.label(lines.cut_top(line), &title, heading);
        ui.label(lines, &text.objective, body);

        if matches!(chosen, Some("undo" | "redo" | "hint")) {
            // What a message says about the parts is no longer true, and the
            // hint appears in the same place.
            cx.ui.retire_toasts();
        }
        match chosen {
            Some("settings") => go = Go::Open(Box::new(settings::SettingsScreen::new())),
            Some("undo") => self.undo_redo(cx.core, false),
            Some("redo") => self.undo_redo(cx.core, true),
            Some("fit") => self.stage.board.camera.fit(),
            Some("clear") => {
                let start = self.level.machine.clone();
                self.stage.board.stop();
                self.stage.board.select(None);
                self.stage.board.change(|machine| *machine = start);
                cx.ui.toast(ToastKind::Info, t("workshop.cleared"));
            }
            Some("hint") => {
                self.hint_open = !self.hint_open;
                // The star cannot be lost once it was earned.
                self.hint_used |= cx.core.progress.of(&self.id).unaided;
            }
            _ => {}
        }
        go
    }

    fn side_panel(&mut self, cx: &mut Context, layout: &Layout) {
        let compact = cx.ui.is_compact();
        layout.draw_panel(cx.ui);
        let mut area = layout.panel.inset(if compact { 8.0 } else { 12.0 });
        let run_height = if compact { 52.0 } else { 64.0 };
        let button = area.cut_bottom(run_height);
        area.cut_bottom(if compact { 8.0 } else { 12.0 });
        cx.core.mark("play", button);
        let size = if compact { 19.0 } else { 23.0 };
        if self.is_running() {
            let stop = Button::danger(t("workshop.stop"))
                .icon(Icon::Stop)
                .text_size(size);
            if stop.show(cx.ui, button).clicked || cx.frame.pressed(Key::Space) {
                self.stop(cx.core);
                return;
            }
            let quiet = self.still > STILL && self.solved.is_none();
            if let Some(run) = &self.stage.run {
                let goals = (&self.level.goals[..], &self.level.machine);
                running::panel(cx, area, run, goals, &mut self.speed, quiet);
            }
        } else {
            let play = Button::primary(t("workshop.start"))
                .icon(Icon::Play)
                .text_size(size);
            if play.show(cx.ui, button).clicked || cx.frame.pressed(Key::Space) {
                self.start(cx.core);
                return;
            }
            let ui = &mut *cx.ui;
            ui.section(area.cut_top(24.0), t("workshop.parts"));
            area.cut_top(6.0);
            let items: Vec<StockKind> = self.rules.stock.iter().map(|s| s.item).collect();
            if items.is_empty() {
                let style = TextStyle::new(14.0).color(ui.theme.text_dim);
                ui.label(area, t("workshop.no_parts"), style.wrap().centered());
            }
            self.bin
                .show(cx, area, &items, &mut self.stage.board, &self.rules);
        }
    }

    /// Explains the things that nobody can guess, until they were done.
    /// Returns whether there is something to read.
    fn tips(&self, cx: &mut Context, view: Rect, events: &[BoardEvent]) -> bool {
        for event in events {
            let done = match event {
                BoardEvent::Placed(_) => "drag",
                BoardEvent::Linked(_) => "link",
                _ => continue,
            };
            let links = &self.stage.board.machine.links;
            let guided = done == "link" && links.last().is_some_and(|l| !l.via.is_empty());
            for id in [Some(done), guided.then_some("pulley")]
                .into_iter()
                .flatten()
            {
                if !cx.core.settings.tips.contains(id) {
                    cx.core.settings.tips.insert(id.to_owned());
                }
            }
        }
        let board = &self.stage.board;
        // One thing to read at a time, and nothing in the way of a part that is
        // about to be put somewhere.
        if self.hint_open || board.is_dragging() || board.armed().is_some() {
            return false;
        }
        let hidden = |rect: Rect| board.hidden_by(rect);
        let mut parts = board.machine.parts.iter();
        if board.tool() == Some(LinkKind::Rope) && parts.any(|p| p.kind == PartKind::Pulley) {
            return tip_beside(cx, view, "pulley", hidden);
        }
        let has = |link: bool| {
            let mut stock = self.rules.stock.iter();
            stock.any(|s| matches!(s.item, StockKind::Link(_)) == link)
        };
        has(false) && tip_beside(cx, view, "drag", hidden)
            || has(true) && tip_beside(cx, view, "link", hidden)
    }

    fn hint(&mut self, cx: &mut Context, view: Rect) {
        if !self.hint_open || self.is_running() {
            return;
        }
        let ui = &mut *cx.ui;
        let text = self.level.text(i18n::current().code());
        let asking = !self.hint_used;
        let words = if asking {
            t("workshop.hint_cost")
        } else {
            &text.hint
        };
        let width = 380.0f32.min(view.w - 24.0);
        const BUTTON: f32 = 44.0;
        let around = 36.0 + if asking { BUTTON + 8.0 } else { 0.0 };
        let style = TextStyle::new(15.0).wrap().within(view.h - 24.0 - around);
        let height = ui.measure(words, &style, width - 108.0).y + around;
        let rect = Rect::new(
            view.right() - width - 12.0,
            view.y + 12.0,
            width,
            height.max(60.0),
        );
        ui.panel(rect);
        let mut row = rect.inset(12.0);
        if asking {
            let show = Button::primary(t("workshop.hint_show")).icon(Icon::Hint);
            let bottom = row.cut_bottom(BUTTON);
            row.cut_bottom(8.0);
            let place = bottom.place(pf_ui::Anchor::Right, vec2(show.width(ui, BUTTON), BUTTON));
            cx.core.mark("hint:show", place);
            if show.show(ui, place).clicked {
                self.hint_used = true;
            }
        }
        let accent = ui.theme.accent;
        let icon = row.cut_left(30.0);
        ui.paint.icon(Icon::Hint, icon, 26.0, accent);
        row.cut_left(10.0);
        let close = row.cut_right(36.0);
        let close = close.center_fit(Vec2::splat(36.0));
        row.cut_right(8.0);
        ui.label(row, words, style);
        let button = IconButton::new(Icon::Close, t("common.close")).kind(ButtonKind::Ghost);
        if button.show(ui, close).clicked {
            self.hint_open = false;
        }
    }

    fn result(&mut self, cx: &mut Context) -> Go {
        if self.result_closed || !self.solved.is_some_and(|t| t > APPLAUSE) {
            return Go::Stay;
        }
        let compact = cx.ui.is_compact();
        let next = match self.source {
            Source::Campaign(index) if index + 1 < cx.core.campaign.entries.len() => {
                Some(index + 1)
            }
            _ => None,
        };
        let finished = next.is_none()
            && matches!(self.source, Source::Campaign(_))
            && cx.core.campaign.next_unsolved(&cx.core.progress).is_none();
        let time = self.solved.unwrap_or_default() - APPLAUSE;
        let size = dialog_size(cx.ui, vec2(470.0, if compact { 372.0 } else { 440.0 }));
        let earned = self.earned;
        let mut chosen = None;
        let mut marks = Vec::new();
        let response = Modal::new("result", size)
            .dismissable(true)
            .show(cx.ui, |ui, mut area| {
                let title = TextStyle::new(if compact { 27.0 } else { 34.0 })
                    .display()
                    .centered()
                    .gradient(ui.theme.accent_light, ui.theme.accent);
                let heading = area.cut_top(if compact { 40.0 } else { 54.0 });
                ui.label(heading, t("result.title"), title);
                let stars = area.cut_top(if compact { 56.0 } else { 76.0 });
                // One star after the other.
                let shown = (time / 0.35).clamp(0.0, earned.stars() as f32);
                StarRating::progress(shown, 3)
                    .show(ui, stars.center_fit(vec2(stars.h * 3.4, stars.h)));
                area.cut_top(if compact { 6.0 } else { 14.0 });
                let mut buttons = area.cut_bottom(if compact { 46.0 } else { 52.0 });
                area.cut_bottom(10.0);
                let body = TextStyle::new(if compact { 14.0 } else { 16.0 });
                if finished {
                    let style = body.bold().wrap().centered().color(ui.theme.accent_light);
                    ui.label(area.cut_bottom(48.0), t("result.finished"), style);
                }
                let lines = [
                    (earned.solved, "result.solved"),
                    (earned.frugal, "result.frugal"),
                    (earned.unaided, "result.unaided"),
                ];
                for (rect, (got, key)) in area.rows(3, 2.0).zip(lines) {
                    let mut row = rect.center_fit(vec2(rect.w.min(330.0), rect.h));
                    let (accent, faint) = (ui.theme.accent, ui.theme.text_faint);
                    let (icon, color) = if got {
                        (Icon::Star, accent)
                    } else {
                        (Icon::StarOutline, faint)
                    };
                    ui.paint.icon(icon, row.cut_left(26.0), 20.0, color);
                    row.cut_left(8.0);
                    let color = if got { ui.theme.text } else { faint };
                    ui.label(row, t(key), body.color(color));
                }
                let small = buttons.h;
                for (name, icon, tip) in [
                    ("result:levels", Icon::Grid, "result.levels"),
                    ("result:again", Icon::Wrench, "result.again"),
                ] {
                    // The big button does the same when nothing follows.
                    if next.is_none() && name == "result:levels" {
                        continue;
                    }
                    let rect = buttons.cut_left(small);
                    buttons.cut_left(8.0);
                    marks.push((name, rect));
                    if IconButton::new(icon, t(tip)).show(ui, rect).clicked {
                        chosen = Some(name);
                    }
                }
                marks.push(("result:next", buttons));
                let button = match next {
                    Some(_) => Button::primary(t("result.next")).icon_right(Icon::ArrowRight),
                    None => Button::primary(t("result.levels")).icon(Icon::Grid),
                };
                if button.show(ui, buttons).clicked {
                    chosen = Some(match next {
                        Some(_) => "result:next",
                        None => "result:levels",
                    });
                }
            });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if cx.frame.pressed(Key::Enter) && next.is_some() {
            chosen = Some("result:next");
        }
        if response.dismissed || cx.back_pressed() {
            chosen = Some("result:again");
        }
        match chosen {
            Some("result:next") => {
                let play = next.and_then(|i| Workshop::new(cx.core, Source::Campaign(i)));
                play.map_or(Go::Back, |play| Go::Replace(Box::new(play)))
            }
            Some("result:levels") => Go::Back,
            Some(_) => {
                self.result_closed = true;
                self.stop(cx.core);
                Go::Stay
            }
            None => Go::Stay,
        }
    }
}

/// A dashed outline whose dashes wander. Only what can be seen is drawn, so
/// that the size does not matter.
pub fn dashes(ui: &mut Ui, area: Rect, color: Color, offset: f32) {
    const DASH: f32 = 10.0;
    const PERIOD: f32 = 18.0;
    let clip = ui.paint.clip();
    // Lines beyond the edges stay beyond them.
    let (lo, hi) = (clip.min() - 4.0, clip.max() + 4.0);
    let corners = [
        area.min(),
        vec2(area.right(), area.y),
        area.max(),
        vec2(area.x, area.bottom()),
    ];
    for side in 0..4 {
        let (corner, b) = (corners[side], corners[(side + 1) % 4]);
        let a = corner.max(lo).min(hi);
        let b = b.max(lo).min(hi);
        let skipped = corner.distance(a);
        let length = a.distance(b);
        let along = (b - a).normalize_or_zero();
        let mut at = (offset - skipped).rem_euclid(PERIOD) - PERIOD;
        while at < length {
            let (from, to) = (at.max(0.0), (at + DASH).min(length));
            if to > from {
                ui.paint.line(a + along * from, a + along * to, 2.5, color);
            }
            at += PERIOD;
        }
    }
}

/// How the workshop and the editor divide the screen.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    screen: Rect,
    pub bar: Rect,
    pub panel: Rect,
    /// What remains for the board.
    pub view: Rect,
}

impl Layout {
    pub fn new(ui: &Ui) -> Self {
        Self::with_panel(ui, if ui.is_compact() { 206.0 } else { 244.0 })
    }

    pub fn with_panel(ui: &Ui, width: f32) -> Self {
        let mut view = ui.safe();
        let bar = view.cut_top(bar_height(ui));
        let panel = view.cut_right(width);
        Self {
            screen: ui.screen(),
            bar,
            panel,
            view,
        }
    }

    /// Draws the bar up to the edges of the screen, below any cut-out.
    pub fn draw_bar(&self, ui: &mut Ui) {
        let corner = vec2(self.screen.right(), self.bar.bottom());
        ui.panel_radius(Rect::from_min_max(self.screen.min(), corner), 0.0);
    }

    pub fn draw_panel(&self, ui: &mut Ui) {
        ui.panel_radius(Rect::from_min_max(self.panel.min(), self.screen.max()), 0.0);
    }
}

impl Screen for Workshop {
    fn show(&mut self, cx: &mut Context) -> Go {
        self.tick(cx.dt(), cx.core);
        let layout = Layout::new(cx.ui);
        let view = layout.view;
        self.stage.board.camera.layout(cx.ui.screen(), view);
        cx.ui.toasts_below(view.y + 6.0);
        let running = self.is_running();
        self.draw_goals(cx.ui);
        let mut events = Vec::new();
        if !running {
            events = self.stage.board.overlay(cx.ui, &self.rules);
            for (name, rect) in &self.stage.board.buttons {
                cx.core.mark(*name, *rect);
            }
            // A tip leaves no room for more words on a phone.
            if !(self.reading && cx.ui.is_compact()) {
                info_card(cx.ui, &mut self.stage.board, view);
            }
        }
        self.hint(cx, view);
        self.side_panel(cx, &layout);
        let mut go = self.top_bar(cx, &layout);
        if !running && !self.is_running() {
            self.stage.board.draw_carried(cx.ui, pictures::icon);
        }
        if matches!(go, Go::Stay) {
            go = self.result(cx);
        }
        if cx.ui.is_modal_open() {
            return go;
        }
        if self.is_running() {
            self.stage.board.update_view(cx.ui, cx.frame);
            if cx.back_pressed() {
                self.stop(cx.core);
            }
        } else {
            let board = &mut self.stage.board;
            events.extend(board.update(cx.ui, cx.frame, &self.rules));
            for press in &cx.frame.keys {
                board.key(press, &self.rules, &mut events);
            }
            if cx.back_pressed() && !board.back() {
                go = Go::Back;
            }
            react(cx.ui, cx.core, &events);
            self.reading = self.tips(cx, view, &events);
        }
        go
    }

    fn has_scene(&self) -> bool {
        true
    }

    fn scene(&self, models: &Models, _aspect: f32, scene: &mut Scene) -> bool {
        self.stage.scene(models, scene);
        true
    }

    fn is_lively(&self) -> bool {
        self.stage.is_lively()
    }

    fn place(&self) -> Option<Place> {
        Some(match &self.source {
            Source::Campaign(index) => Place::Level(index + 1),
            Source::Own(..) => Place::OwnLevel,
        })
    }

    fn music(&self) -> Option<MusicState> {
        let (phase, intensity, progress) = match (&self.stage.run, self.solved) {
            (_, Some(_)) => (MusicPhase::Solved, 0.6, 1.0),
            (Some(run), None) => (MusicPhase::Run, run.sim().activity(), run.progress()),
            (None, None) => (MusicPhase::Build, 0.3, 0.0),
        };
        Some(MusicState {
            theme: self.music_theme(),
            phase,
            // Coarse steps are enough, and spare the engine an update a frame.
            intensity: (intensity * 20.0).round() / 20.0,
            progress,
        })
    }

    fn save(&mut self, core: &mut Core) {
        if !self.id.is_empty() {
            let added = self.rules.added(&self.stage.board.machine);
            core.store.save_build(&self.id, &added);
        }
    }

    fn to_screen(&self, world: Vec2) -> Option<Vec2> {
        Some(self.stage.board.camera.to_screen(world))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_core::{Link, Placed, SocketRef, StockItem};

    fn level() -> Level {
        let mut level = Level::empty("", "");
        level.machine.parts = vec![
            Placed::new(1, PartKind::Hook, 3.0, 8.0),
            Placed::new(2, PartKind::Bucket, 6.0, 5.0),
        ];
        level.stock = vec![
            StockItem {
                item: StockKind::Part(PartKind::Crate),
                count: 2,
            },
            StockItem {
                item: StockKind::Link(LinkKind::Rope),
                count: 1,
            },
        ];
        level
    }

    fn rope() -> Link {
        Link {
            kind: LinkKind::Rope,
            a: SocketRef::new(1, 0),
            b: SocketRef::new(2, 0),
            via: Vec::new(),
        }
    }

    #[test]
    fn outlines_of_any_size_are_drawn_quickly() {
        let mut ui = Ui::new(pf_ui::Fonts::load(&crate::assets::GameAssets).unwrap());
        let screen = Rect::new(0.0, 0.0, 1280.0, 720.0);
        let mut drawn = |area: Rect| {
            ui.begin(&pf_ui::Input {
                screen: screen.size(),
                scale: 1.0,
                ..pf_ui::Input::default()
            });
            dashes(&mut ui, area, Color::WHITE, 30.0);
            ui.end().quads.len()
        };
        let usual = drawn(screen.inset(100.0));
        assert!(usual > 0);
        let corner = Vec2::splat(200.0);
        for far in [1e4, 1e9, 1e20, f32::MAX] {
            let half = Rect::from_min_max(corner, Vec2::splat(far));
            assert!((1..2 * usual).contains(&drawn(half)), "{far}");
            drawn(Rect::from_min_max(Vec2::splat(-far), Vec2::splat(far)));
        }
    }

    #[test]
    fn the_bin_counts_what_is_used() {
        let level = level();
        let rules = LevelRules::new(&level);
        let mut machine = level.machine.clone();
        let crates = StockKind::Part(PartKind::Crate);
        let ropes = StockKind::Link(LinkKind::Rope);
        assert_eq!(rules.remaining(&machine, crates), Some(2));
        machine
            .parts
            .push(Placed::new(3, PartKind::Crate, 9.0, 1.0));
        machine.links.push(rope());
        assert_eq!(rules.remaining(&machine, crates), Some(1));
        assert_eq!(rules.remaining(&machine, ropes), Some(0));
        // Parts of the level do not count, others are not for sale.
        for kind in [PartKind::Hook, PartKind::Bell] {
            assert_eq!(rules.remaining(&machine, StockKind::Part(kind)), Some(0));
        }
        assert!(rules.link_editable(0) && !rules.part_editable(PartId(2)));
        let added = rules.added(&machine);
        assert_eq!((added.parts.len(), added.links.len()), (1, 1));
    }

    #[test]
    fn saved_builds_only_bring_back_what_is_allowed() {
        let level = level();
        let rules = LevelRules::new(&level);
        let saved = Machine {
            parts: vec![
                // Would replace a part of the level.
                Placed::new(1, PartKind::Crate, 9.0, 1.0),
                Placed::new(3, PartKind::Crate, 9.0, 1.0),
                // In the same place.
                Placed::new(4, PartKind::Crate, 9.0, 1.0),
                Placed::new(5, PartKind::Crate, 12.0, 1.0),
                // One too many, and something never offered.
                Placed::new(6, PartKind::Crate, 14.0, 1.0),
                Placed::new(7, PartKind::Bell, 16.0, 5.0),
            ],
            links: vec![rope(), rope()],
        };
        let machine = rules.restore(&level, &saved);
        let ids: Vec<u32> = machine.parts.iter().map(|p| p.id.0).collect();
        assert_eq!(ids, [1, 2, 3, 5]);
        assert_eq!(machine.links.len(), 1);
        assert_eq!(rules.restore(&level, &rules.added(&machine)), machine);
    }
}
