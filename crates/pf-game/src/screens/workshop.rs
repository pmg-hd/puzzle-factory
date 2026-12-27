//! Playing a level: completing the machine and setting it in motion.

use super::bin::Bin;
use super::ending::Ending;
use super::intro::{self, Intro, Item, Landing, Spot};
use super::medals::{self, Medal, Row, comet, medal};
use super::tips::{about, tip_beside};
use super::zone::Zone;
use super::{bar_height, dialog_size, info_card, react, running, settings, stars};
use crate::board::BoardEvent;
use crate::board::Rules;
use crate::campaign::{self, Campaign};
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{self, t, tf};
use crate::input::Key;
use crate::performance::Place;
use crate::pictures;
use crate::save::{Achieved, Progress, Store, own_id};
use crate::stage::Stage;
use crate::words;
use glam::{Vec2, vec2};
use pf_audio::{MusicPhase, MusicState, MusicTheme, Sfx};
use pf_core::edit;
use pf_core::{Goal, Level, LinkKind, Machine, PartId, PartKind, SimEvent, StockKind};
use pf_models::Models;
use pf_scene::{Color, Scene};
use pf_ui::{
    Button, ButtonKind, Icon, IconButton, Modal, Rect, Sense, SoundCue, Spring, TextStyle,
    ToastKind, Ui, segment,
};
use std::ops::Range;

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

    /// Whether everything of the saved build is there.
    fn is_whole(&self, machine: &Machine, saved: &Machine) -> bool {
        let added = self.added(machine);
        (added.parts.len(), added.links.len()) == (saved.parts.len(), saved.links.len())
    }
}

/// The machine with which the player solved a level, if that was kept and still
/// fits the level.
pub fn built(store: &Store, id: &str, level: &Level) -> Option<Machine> {
    let saved = store.build(id)?;
    if saved.parts.is_empty() && saved.links.is_empty() {
        return None;
    }
    let rules = LevelRules::new(level);
    let machine = rules.restore(level, &saved);
    rules.is_whole(&machine, &saved).then_some(machine)
}

/// Parts and connections that a machine has more than its level.
pub fn added_parts(level: &Level, machine: &Machine) -> usize {
    let added = LevelRules::new(level).added(machine);
    added.parts.len() + added.links.len()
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

/// What a level can complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Completed {
    Chapter,
    Campaign,
}

/// What solving a level has completed: with the last level that was open, or
/// with the last star that was missing.
fn completed(
    campaign: &Campaign,
    level: usize,
    before: &Progress,
    after: &Progress,
) -> Option<Completed> {
    let whole = 0..campaign.entries.len();
    let is_new = |levels: Range<usize>| {
        let state = |progress: &Progress| {
            let mut entries = campaign.entries[levels.clone()].iter();
            let is_done = entries.all(|e| progress.of(&e.id).solved);
            let (stars, of) = campaign.stars_in(levels.clone(), progress);
            (is_done, stars == of)
        };
        let after = state(after);
        after.0 && after != state(before)
    };
    let chapter = campaign.chapters.get(campaign.chapter_of(level)?)?;
    if campaign.is_ending_due(after) || is_new(whole) {
        Some(Completed::Campaign)
    } else {
        is_new(chapter.levels.clone()).then_some(Completed::Chapter)
    }
}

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
    /// What was completed with this level since it was opened, and still has to
    /// be celebrated.
    completed: Option<Completed>,
    /// Whether the level was solved before and has just earned another star.
    gained: bool,
    /// The celebration of a chapter, while it is shown.
    zone: Option<Zone>,
    /// Whether the player still has to be told which stars are missing.
    remind: bool,
    still: f32,
    /// Seconds since the level was opened or stopped, for the goal markers.
    fresh: f32,
    /// Announces the level when it is opened, or once more when asked to.
    intro: Option<Intro>,
    /// Where the level is described in the bar.
    landing: Landing,
    /// Seconds since each goal was met in this run.
    met: Vec<f32>,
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
        if let Source::Campaign(index) = source {
            core.last_level = Some(index);
        }
        let rules = LevelRules::new(&level);
        let saved = Some(&id)
            .filter(|id| !id.is_empty())
            .and_then(|id| core.store.build(id));
        let machine = saved.and_then(|saved| {
            let machine = rules.restore(&level, &saved);
            // Half a build only confuses after an update has changed the level.
            // Whoever changes a level of their own knows about it.
            let keep = matches!(source, Source::Own(..)) || rules.is_whole(&machine, &saved);
            keep.then_some(machine)
        });
        let machine = machine.unwrap_or_else(|| level.machine.clone());
        let achieved = core.progress.of(&id);
        let mut stage = Stage::new(level.room.clone(), machine);
        // Not for what the player has built so far, so that a level always
        // looks the same.
        stage.decorate_for(&level.solved_machine());
        let mut workshop = Self {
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
            completed: None,
            gained: false,
            zone: None,
            remind: achieved.solved && achieved.stars() < 3,
            still: 0.0,
            fresh: 0.0,
            intro: None,
            landing: Landing::default(),
            met: Vec::new(),
        };
        workshop.announce(core);
        Some(workshop)
    }

    /// Tells what has to be done.
    fn announce(&mut self, core: &Core) {
        let text = self.level.text(i18n::current().code());
        let place = match &self.source {
            Source::Campaign(index) => {
                let mut chapters = core.campaign.chapters.iter();
                let chapter = chapters.find(|c| c.levels.contains(index));
                let name = chapter.map_or("", |c| c.name.text());
                let number = (index + 1).to_string();
                tf("intro.place", &[("chapter", name), ("number", &number)]).to_uppercase()
            }
            Source::Own(..) => String::new(),
        };
        let machine = &self.level.machine;
        let items = self.level.goals.iter().filter_map(|goal| {
            Some(Item {
                medal: Medal::new(goal, machine)?,
                text: words::goal(goal, machine),
            })
        });
        self.intro = Some(Intro::new(intro::Words {
            place,
            title: text.title.to_string(),
            objective: text.objective.to_string(),
            items: items.collect(),
        }));
    }

    /// Builds the reference solution.
    pub fn solve(&mut self) {
        self.stage.board.machine = self.level.solved_machine();
    }

    pub fn start(&mut self, core: &mut Core) {
        self.save(core);
        if self.is_announcing() {
            // Started by the command line, before anybody could read it.
            self.intro = None;
        }
        self.stage.start(&self.level.goals);
        self.met = vec![0.0; self.level.goals.len()];
        self.solved = None;
        self.result_closed = false;
        self.still = 0.0;
        core.sound.play(Sfx::MachineStart);
    }

    fn stop(&mut self, core: &mut Core) {
        self.stage.stop();
        self.met.clear();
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
        if self.id.is_empty() {
            return;
        }
        let (id, earned) = (&self.id, self.earned);
        let before = core.progress.clone();
        core.change_progress(|p| {
            let best = p.of(id).merge(earned);
            p.levels.insert(id.clone(), best);
        });
        let old = before.of(&self.id);
        self.gained |= old.solved && core.progress.of(&self.id).stars() > old.stars();
        if let Source::Campaign(index) = self.source {
            let completed = completed(&core.campaign, index, &before, &core.progress);
            self.completed = completed.or(self.completed);
        }
    }

    /// The level to go on with after this one.
    fn next_level(&self, core: &Core) -> Option<usize> {
        let Source::Campaign(index) = self.source else {
            return None;
        };
        let follows = index + 1;
        // Whoever collects the missing stars goes on to the next of them.
        if self.gained && core.campaign.is_finished(&core.progress) {
            return core.campaign.next_star(&core.progress);
        }
        if self.completed.is_some() {
            // The rest of the chapter is done.
            let next = core.campaign.next_place(&core.progress, Some(index));
            let entry = core.campaign.entries.get(next)?;
            return (!core.progress.of(&entry.id).solved).then_some(next);
        }
        (follows < core.campaign.entries.len()).then_some(follows)
    }

    fn tick(&mut self, dt: f32, core: &mut Core) {
        if !self.is_announcing() {
            self.fresh += dt;
        }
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
            for (time, goal) in self.met.iter_mut().zip(run.goals()) {
                *time = if goal.met { *time + dt } else { 0.0 };
            }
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
        self.stage.position(part)
    }

    fn is_announcing(&self) -> bool {
        self.intro.as_ref().is_some_and(Intro::is_open)
    }

    /// Where the goals are on the screen, for the announcement.
    fn spots(&self) -> Vec<Spot> {
        let camera = &self.stage.board.camera;
        let machine = &self.stage.board.machine;
        let around = |id: PartId| {
            let part = machine.part(id)?;
            let (lo, hi) = edit::bounds(part);
            let middle = (lo + hi) * 0.5 - part.pos;
            let size = camera.rect(lo, hi).size();
            let radius = (size.max_element() * 0.5 + 12.0).clamp(30.0, 120.0);
            Some((self.stage.position(id)? + middle, radius))
        };
        let mut spots = Vec::new();
        for (index, goal) in self.level.goals.iter().enumerate() {
            let (what, place) = match *goal {
                Goal::Inside { part, container } => (Some(part), Some(container)),
                Goal::Collect { container, .. } => (None, Some(container)),
                Goal::Activate { part } | Goal::Destroy { part } => (None, Some(part)),
                Goal::Reach { part, .. } => (Some(part), None),
            };
            if let Goal::Reach { min, max, .. } = *goal {
                spots.push(Spot {
                    rect: camera.rect(min, max).expand(6.0),
                    radius: 14.0,
                    goal: Some(index),
                });
            }
            for (id, goal) in [(what, None), (place, Some(index))] {
                let Some((at, radius)) = id.and_then(around) else {
                    continue;
                };
                spots.push(Spot {
                    rect: medals::around(camera.to_screen(at), radius),
                    radius,
                    goal,
                });
            }
        }
        spots.retain(|spot| spot.rect.intersects(camera.view()));
        spots
    }

    /// Answers a goal that was met: at the thing itself and with a light that
    /// flies to its medal.
    fn draw_met(&self, ui: &mut Ui) {
        const RIPPLE: f32 = 0.7;
        let camera = &self.stage.board.camera;
        let success = ui.theme.success;
        for (index, time) in self.met.iter().enumerate() {
            if *time <= 0.0 || *time > 1.0 {
                continue;
            }
            let Some(at) = self.goal_position(index) else {
                continue;
            };
            let at = camera
                .to_screen(at)
                .clamp(camera.view().min(), camera.view().max());
            for delay in [0.0, 0.16] {
                let t = segment(*time, delay, RIPPLE);
                ui.ripple(medals::around(at, 26.0), 26.0, t, success);
            }
            let to = self.landing.medals.center(index);
            ui.popup(|ui| comet(ui, at, to, *time, success));
        }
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
                if self.is_running() || self.fresh > 6.0 || self.is_announcing() {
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
        let objective = text.objective.to_string();
        // A tap that sends the announcement away does not call it back.
        if self.describe(ui, row, &title, &objective) && self.intro.is_none() {
            self.announce(cx.core);
        }
        cx.core.mark("objective", row);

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

    /// Title, objective and goals in the bar. Returns whether the player wants
    /// to hear about them again.
    fn describe(&mut self, ui: &mut Ui, area: Rect, title: &str, objective: &str) -> bool {
        let compact = ui.is_compact();
        let id = ui.id("objective");
        let response = ui.interact(id, area, Sense::Click);
        let hover = ui.animate(id, 0, f32::from(response.hovered), 16.0);
        let light = ui.theme.text;
        ui.paint.rect(area, 10.0, light.alpha(0.05 * hover));
        if response.clicked {
            ui.cue(SoundCue::Click);
        }
        // The announcement brings the medals along.
        let arrived = self.intro.is_none();
        let landed = self.intro.as_ref().map_or(1.0, Intro::landed);

        let machine = &self.level.machine;
        let goals = &self.level.goals;
        let radius = if compact { 15.0 } else { 18.0 };
        let mut row = area;
        let (medals, width) = Row::left(area.inset_xy(4.0, 0.0), radius, goals.len());
        row.cut_left(if width > 0.0 { width + 10.0 } else { 4.0 });
        let landing = ui.bump(id, 1, u64::from(arrived));
        let done = |index: usize| self.met.get(index).is_some_and(|t| *t > 0.0);
        for (index, goal) in goals.iter().enumerate().take(medals.count) {
            let Some(shown) = Medal::new(goal, machine) else {
                continue;
            };
            // Those that share the last medal are done together.
            let met = if index + 1 == medals.count {
                (index..goals.len()).all(done)
            } else {
                done(index)
            };
            // The check comes with the light from the room.
            let met = met && (!ui.is_motion_full() || self.met[index] > medals::FLIGHT * 0.9);
            let id = ui.id(("medal", index));
            let check = ui.spring(id, 0, f32::from(met), Spring::BOUNCY);
            let pop = ui.bump(id, 1, u64::from(met));
            let since = ui.since(id, 2, u64::from(met), 0.6);
            if arrived {
                let at = medals.center(index);
                let size = radius * (1.0 + 0.6 * landing + pop);
                medal(ui, at, size, shown.target, check.max(0.0));
                if met {
                    let success = ui.theme.success;
                    ui.ripple(medals::around(at, radius), radius, since / 0.6, success);
                }
            }
        }
        if goals.len() > 1 && self.is_running() {
            let count = (0..goals.len()).filter(|index| done(*index)).count();
            let text = format!("{count}/{}", goals.len());
            let style = TextStyle::new(if compact { 15.0 } else { 18.0 })
                .bold()
                .tabular();
            let width = ui.measure(&text, &style, f32::MAX).x;
            let pop = ui.bump(id, 2, count as u64);
            let all = count == goals.len();
            let color = if all {
                ui.theme.success
            } else {
                ui.theme.accent
            };
            let place = row.cut_left(width + 2.0);
            row.cut_left(12.0);
            ui.zoomed(place.center(), 1.0 + pop, |ui| {
                ui.label(place, &text, style.color(color));
            });
        }

        let sizes = if compact {
            vec2(12.0, 15.5)
        } else {
            vec2(14.0, 18.5)
        };
        let heading = TextStyle::new(sizes.x).bold().color(ui.theme.accent);
        let body = TextStyle::new(sizes.y).bold().fit(0.68);
        let (first, second) = (sizes.x * 1.35, sizes.y * 1.35);
        let mut lines = row.center_fit(vec2(row.w, first + second));
        let place = lines.cut_top(first);
        self.landing = Landing {
            title: place,
            objective: lines,
            sizes,
            medals,
        };
        ui.faded(landed, |ui| {
            ui.label(place, title, heading);
            ui.label(lines, objective, body);
        });
        response.clicked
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
        let busy = self.intro.is_some() || self.hint_open;
        if busy || board.is_dragging() || board.armed().is_some() {
            return false;
        }
        let hidden = |rect: Rect| board.hidden_by(rect);
        let mut parts = board.machine.parts.iter();
        if board.tool() == Some(LinkKind::Rope) && parts.any(|p| p.kind == PartKind::Pulley) {
            return tip_beside(cx, view, "pulley", hidden);
        }
        if let Some(id) = board.selected_part().and_then(|p| about(p.kind))
            && tip_beside(cx, view, id, hidden)
        {
            return true;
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
        ui.toasts_below(rect.bottom());
        let card = ui.id(("hint", asking));
        ui.entrance(card, 0.0, vec2(0.0, -16.0), |ui| {
            ui.panel(rect);
            let mut row = rect.inset(12.0);
            if asking {
                let show = Button::primary(t("workshop.hint_show")).icon(Icon::Hint);
                let bottom = row.cut_bottom(BUTTON);
                row.cut_bottom(8.0);
                let place =
                    bottom.place(pf_ui::Anchor::Right, vec2(show.width(ui, BUTTON), BUTTON));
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
        });
    }

    fn result(&mut self, cx: &mut Context) -> Go {
        if self.zone.is_some() {
            return self.celebrate_zone(cx);
        }
        if self.result_closed || !self.solved.is_some_and(|t| t > APPLAUSE) {
            return Go::Stay;
        }
        let compact = cx.ui.is_compact();
        let ends = self.completed == Some(Completed::Campaign);
        let next = self.next_level(cx.core);
        let time = self.solved.unwrap_or_default() - APPLAUSE;
        // What the stars are is said once, where the first ones come.
        let explain = !cx.core.settings.tips.contains("stars");
        let note = match (explain, compact) {
            (false, _) => 0.0,
            (true, false) => 54.0,
            (true, true) => 40.0,
        };
        let height = note + if compact { 328.0 } else { 420.0 };
        let size = dialog_size(cx.ui, vec2(470.0, height));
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
                let list = ui.id("lines");
                let bounce = ui.id("heading");
                let size = ui.spring_from(bounce, 0, 0.6, 1.0, Spring::BOUNCY);
                ui.zoomed(heading.center(), size, |ui| {
                    ui.label(heading, t("result.title"), title);
                });
                let stars = area.cut_top(if compact { 56.0 } else { 76.0 });
                stars::result(ui, stars, earned, time);
                area.cut_top(if compact { 6.0 } else { 14.0 });
                let mut buttons = area.cut_bottom(if compact { 46.0 } else { 52.0 });
                area.cut_bottom(10.0);
                let body = TextStyle::new(if compact { 14.0 } else { 16.0 });
                if explain {
                    let place = area.cut_bottom(note);
                    let id = list.with("note");
                    ui.entrance(id, 0.3 + 3.0 * stars::STEP, vec2(0.0, 14.0), |ui| {
                        let (accent, radius) = (ui.theme.accent, ui.theme.radius_control);
                        let mut row = place;
                        row.cut_bottom(if compact { 4.0 } else { 8.0 });
                        ui.paint.rect(row, radius, accent.alpha(0.10));
                        ui.paint.border(row, radius, 1.0, accent.alpha(0.35));
                        let style = TextStyle::new(if compact { 13.0 } else { 15.0 });
                        let style = style.wrap().centered().color(ui.theme.accent_light);
                        ui.label(row.inset_xy(12.0, 0.0), t("result.stars"), style);
                    });
                }
                let lines = stars::STARS.iter().zip(stars::got(earned));
                for (index, (rect, (star, got))) in area.rows(3, 2.0).zip(lines).enumerate() {
                    // Each line comes with its star.
                    let delay = 0.2 + stars::STEP * index as f32;
                    let line = list.with(index);
                    ui.entrance(line, delay, vec2(-18.0, 0.0), |ui| {
                        let mut row = rect.center_fit(vec2(rect.w.min(290.0), rect.h));
                        let (accent, faint) = (ui.theme.accent, ui.theme.text_faint);
                        let (icon, color) = if got {
                            (star.full, accent)
                        } else {
                            (star.outline, faint)
                        };
                        ui.paint.icon(icon, row.cut_left(28.0), 26.0, color);
                        row.cut_left(10.0);
                        let color = if got { ui.theme.text } else { faint };
                        ui.label(row, t(star.key), body.color(color));
                    });
                }
                let small = buttons.h;
                for (name, icon, tip) in [
                    ("result:levels", Icon::Grid, "result.levels"),
                    ("result:again", Icon::Wrench, "result.again"),
                ] {
                    // The big button does the same when nothing follows.
                    if next.is_none() && !ends && name == "result:levels" {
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
                    _ if ends => Button::primary(t("result.ending")).icon(Icon::Trophy),
                    Some(_) => Button::primary(t("result.next")).icon_right(Icon::ArrowRight),
                    None => Button::primary(t("result.levels")).icon(Icon::Grid),
                };
                if button.show(ui, buttons).clicked {
                    chosen = Some(match next {
                        _ if ends => "result:next",
                        Some(_) => "result:next",
                        None => "result:levels",
                    });
                }
            });
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if cx.frame.pressed(Key::Enter) && (ends || next.is_some()) {
            chosen = Some("result:next");
        }
        if response.dismissed || cx.back_pressed() {
            chosen = Some("result:again");
        }
        if chosen.is_some() && explain {
            cx.core.settings.tips.insert("stars".to_owned());
        }
        match chosen {
            Some("result:next") if ends => {
                // It shows what was just built as well.
                self.save(cx.core);
                Go::Replace(Box::new(Ending::new(cx.core)))
            }
            Some(way @ ("result:next" | "result:levels")) => {
                let next = next.filter(|_| way == "result:next");
                if self.completed.take() == Some(Completed::Chapter)
                    && let Source::Campaign(index) = self.source
                {
                    let (campaign, progress) = (&cx.core.campaign, &cx.core.progress);
                    self.zone = Zone::new(campaign, progress, index, next);
                }
                if self.zone.is_some() {
                    return Go::Stay;
                }
                self.leave(cx.core, next)
            }
            Some(_) => {
                self.result_closed = true;
                self.stop(cx.core);
                Go::Stay
            }
            None => Go::Stay,
        }
    }

    /// Goes on to another level, or to the list of them.
    fn leave(&self, core: &mut Core, next: Option<usize>) -> Go {
        let play = next.and_then(|i| Workshop::new(core, Source::Campaign(i)));
        play.map_or(Go::Back, |play| Go::Replace(Box::new(play)))
    }

    fn celebrate_zone(&mut self, cx: &mut Context) -> Go {
        let (frame, dt) = (cx.frame, cx.dt());
        let touched = frame.ui.released
            || cx.back_pressed()
            || frame.pressed(Key::Space)
            || frame.pressed(Key::Enter);
        let Some(zone) = &mut self.zone else {
            return Go::Stay;
        };
        let mut over = false;
        cx.ui
            .popup(|ui| over = zone.show(ui, dt, &cx.core.sound, touched));
        if !over {
            return Go::Stay;
        }
        let next = zone.then;
        self.leave(cx.core, next)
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

    /// A line of light along the edges of the room while the machine runs. It
    /// sets out from the corner in which the machine is started.
    pub fn draw_power(&self, ui: &mut Ui, running: bool) {
        const WIDTH: f32 = 2.5;
        let id = ui.id("power");
        let on = ui.animate(id, 0, f32::from(running), if running { 6.0 } else { 14.0 });
        if on <= 0.0 {
            return;
        }
        let t = &ui.theme;
        let (color, glow) = (t.accent, t.accent_light.alpha(0.16 * on));
        let (panel, bar) = (self.panel, self.bar);
        // First up the panel, then along the bar.
        let up = segment(on, 0.0, 0.45) * panel.h;
        let along = segment(on, 0.4, 0.6) * (panel.x - self.screen.x);
        let side = Rect::new(panel.x - WIDTH, panel.bottom() - up, WIDTH, up);
        let top = Rect::new(panel.x - along, bar.bottom(), along, WIDTH);
        for line in [side, top] {
            ui.paint.rect(line, 0.0, color);
        }
        ui.paint.gradient(
            Rect {
                h: 14.0,
                ..top.translate(vec2(0.0, WIDTH))
            },
            0.0,
            glow,
            glow.alpha(0.0),
        );
    }

    pub fn draw_panel(&self, ui: &mut Ui) {
        ui.panel_radius(Rect::from_min_max(self.panel.min(), self.screen.max()), 0.0);
    }
}

impl Screen for Workshop {
    fn show(&mut self, cx: &mut Context) -> Go {
        // Whatever the player does counts, and the announcement makes room. Only
        // the way back just ends it.
        let mut spare_back = false;
        if self.is_announcing()
            && intro::is_touched(cx.frame)
            && let Some(intro) = &mut self.intro
        {
            intro.hurry(cx.ui);
            spare_back = cx.back_pressed();
        }
        if let Some(intro) = &mut self.intro
            && !intro.update(cx.ui, cx.dt(), &cx.core.sound)
        {
            self.intro = None;
        }
        if cx.frame.is_used() {
            self.stage.touched();
        }
        if self.remind && !self.is_announcing() {
            self.remind = false;
            // Whoever comes back wants to know what for.
            if !self.is_running()
                && let Some(text) = stars::missing(cx.core.progress.of(&self.id))
            {
                cx.ui.toast(ToastKind::Info, text);
            }
        }
        self.tick(cx.dt(), cx.core);
        let layout = Layout::new(cx.ui);
        let view = layout.view;
        self.stage.board.camera.layout(cx.ui.screen(), view);
        cx.ui.toasts_below(view.y + 6.0);
        let running = self.is_running();
        self.stage.draw_signs(cx.ui);
        self.draw_goals(cx.ui);
        self.draw_met(cx.ui);
        let mut spots = Vec::new();
        if let Some(intro) = &self.intro {
            spots = self.spots();
            let mut lit = spots.clone();
            intro.draw_room(cx.ui, view, &mut lit);
        }
        let mut events = Vec::new();
        if !running {
            events = self.stage.board.overlay(cx.ui, &self.rules);
            for (name, rect) in &self.stage.board.buttons {
                cx.core.mark(*name, *rect);
            }
            // A tip leaves no room for more words on a phone.
            if self.reading && cx.ui.is_compact() {
                self.stage.board.info_card = None;
            } else {
                info_card(cx.ui, &mut self.stage.board, view);
            }
        }
        self.hint(cx, view);
        self.side_panel(cx, &layout);
        let mut go = self.top_bar(cx, &layout);
        layout.draw_power(cx.ui, self.is_running());
        if let Some(intro) = &mut self.intro {
            let hidden = |rect: Rect| {
                let covered = spots.iter().map(|spot| {
                    let Rect { w, h, .. } = spot.rect.intersect(rect);
                    w.max(0.0) * h.max(0.0)
                });
                covered.sum()
            };
            intro.draw_card(cx.ui, view, &self.landing, &spots, hidden);
        }
        if !running && !self.is_running() {
            self.stage.board.draw_carried(cx.ui, pictures::icon);
        }
        if matches!(go, Go::Stay) {
            go = self.result(cx);
        }
        if cx.ui.is_modal_open() || self.zone.is_some() {
            return go;
        }
        if self.is_running() {
            self.stage.board.update_view(cx.ui, cx.frame);
            if cx.back_pressed() && !spare_back {
                self.stop(cx.core);
            }
        } else {
            let board = &mut self.stage.board;
            events.extend(board.update(cx.ui, cx.frame, &self.rules));
            for press in &cx.frame.keys {
                board.key(press, &self.rules, &mut events);
            }
            if cx.back_pressed() && !spare_back && !board.back() {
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

    fn resume(&mut self, _core: &mut Core) {
        // It was on its way out when another screen came.
        self.intro = None;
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
    use crate::game::Game;
    use crate::input::InputState;
    use crate::options::Pretend;
    use crate::save::{Settings, Store};
    use crate::script::{self, Script};
    use pf_core::{Link, Placed, SocketRef, StockItem};
    use pf_ui::Motion;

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

    /// Builds of the first published version, for levels that were changed since
    /// and for one that was not.
    #[test]
    fn builds_of_changed_levels_fit_whole_or_start_anew() {
        let folder = std::env::temp_dir().join(format!("pf-builds-{}", std::process::id()));
        let ui = Ui::new(pf_ui::Fonts::load(&crate::assets::GameAssets).unwrap());
        let store = Store::new(Some(folder.clone()));
        let mut game = Game::new(ui, Models::build(), Settings::default(), store);
        let saved = [
            // Kept, although the level has moved.
            (
                "hamster_power",
                r#"{"parts":[{"id":101,"kind":"generator","pos":[6.5,0.5]}],"links":[]}"#,
                1,
            ),
            // The wire has become too long.
            (
                "lights_on",
                r#"{"parts":[{"id":101,"kind":"switch","pos":[11.75,0.5]}],
                    "links":[{"kind":"wire","a":{"part":4},"b":{"part":6}}]}"#,
                0,
            ),
            // A part that is no longer in the bin, and an id in use.
            (
                "night_light",
                r#"{"parts":[{"id":3,"kind":"switch","pos":[7.5,2.5]}],"links":[]}"#,
                0,
            ),
        ];
        for (id, build, expected) in saved {
            let core = &mut game.core;
            core.store
                .save_build(id, &serde_json::from_str(build).unwrap());
            let index = core.campaign.entries.iter().position(|e| e.id == id);
            let workshop = Workshop::new(core, Source::Campaign(index.unwrap())).unwrap();
            let added = workshop.rules.added(&workshop.stage.board.machine);
            assert_eq!(added.parts.len(), expected, "{id}");
            assert!(added.links.is_empty(), "{id}");
        }
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A level of the campaign as somebody plays it who does not reduce motion.
    struct Play {
        game: Game,
        input: InputState,
        workshop: Workshop,
        /// Whether a frame wanted to leave the level.
        left: bool,
    }

    impl Play {
        fn new(index: usize, motion: Motion) -> Self {
            let mut ui = Ui::new(pf_ui::Fonts::load(&crate::assets::GameAssets).unwrap());
            ui.set_motion(motion);
            let settings = Settings {
                tips: ["drag", "link"].map(str::to_owned).into(),
                ..Settings::default()
            };
            let store = Store::new(None).claim();
            let mut game = Game::new(ui, Models::build(), settings, store);
            let workshop = Workshop::new(&mut game.core, Source::Campaign(index)).unwrap();
            Self {
                game,
                input: InputState::new((1280, 720), 1.0),
                workshop,
                left: false,
            }
        }

        fn frames(&mut self, count: usize) {
            for _ in 0..count {
                let frame = self.input.take(1.0 / 60.0);
                let Game { ui, core, .. } = &mut self.game;
                ui.begin(&frame.ui);
                let mut cx = Context {
                    ui,
                    frame: &frame,
                    core,
                };
                self.left |= !matches!(self.workshop.show(&mut cx), Go::Stay);
                self.game.ui.end();
            }
        }

        fn run(&mut self, script: &str) {
            let mut script = Script::parse(script).unwrap();
            while !script.finished() {
                let actions = script
                    .frame(|place| match place {
                        script::Place::Control(name) => {
                            self.game.core.anchors.get(name.as_str()).copied()
                        }
                        script::Place::World(at) => self.workshop.to_screen(*at),
                        script::Place::Pixels(at) => Some(*at),
                    })
                    .unwrap();
                for action in &actions {
                    self.input.act(action, false);
                }
                self.frames(1);
            }
        }
    }

    #[test]
    fn a_level_is_announced_once() {
        let mut play = Play::new(12, Motion::Full);
        play.frames(100);
        assert!(play.workshop.is_announcing());
        play.frames(500);
        assert!(play.workshop.intro.is_none());
        // Not after a run, but whenever the player asks for it.
        play.run("tap play\nwait 5\ntap play\nwait 5");
        assert!(play.workshop.intro.is_none());
        play.run("tap objective\nwait 5");
        assert!(play.workshop.is_announcing());
        // Coming back from the settings does not start it over.
        play.workshop.resume(&mut play.game.core);
        play.frames(5);
        assert!(play.workshop.intro.is_none());
        // Pictures made by a script show the room at once.
        let mut still = Play::new(12, Motion::Off);
        still.frames(1);
        assert!(still.workshop.intro.is_none());
    }

    /// Solves the level that is open, and closes the result with a button.
    fn solve_and_go(play: &mut Play, button: &str) {
        play.workshop.solve();
        play.workshop.start(&mut play.game.core);
        for _ in 0..60 * 60 {
            play.frames(1);
            if play.game.core.anchors.contains_key(button) {
                break;
            }
        }
        play.frames(20);
        play.run(&format!("tap {button}"));
    }

    #[test]
    fn the_last_level_leads_to_the_ending_whichever_it_is() {
        for open in [0, 4] {
            let mut play = Play::new(open, Motion::Off);
            let core = &mut play.game.core;
            core.progress = core.campaign.pretend(Pretend::Last, Some(open));
            assert!(!core.campaign.is_finished(&core.progress));
            solve_and_go(&mut play, "result:next");
            assert!(play.left && play.workshop.zone.is_none());
            let core = &play.game.core;
            assert!(core.campaign.is_finished(&core.progress));
            assert!(!core.campaign.is_ending_due(&core.progress));
            // Once more, it is a level like any other.
            let core = &mut play.game.core;
            play.workshop = Workshop::new(core, Source::Campaign(open)).unwrap();
            solve_and_go(&mut play, "result:next");
            assert_eq!(play.workshop.completed, None);
        }
    }

    #[test]
    fn a_chapter_is_celebrated_when_its_last_level_is_solved() {
        let mut play = Play::new(2, Motion::Full);
        let core = &mut play.game.core;
        core.progress = core.campaign.pretend(Pretend::Zone, Some(2));
        let after = core.campaign.chapters[0].levels.end;
        solve_and_go(&mut play, "result:next");
        assert!(!play.left);
        assert_eq!(play.workshop.zone.as_ref().unwrap().then, Some(after));
        // It ends by itself.
        play.workshop.save(&mut play.game.core);
        let mut frames = 0;
        while !play.left {
            play.frames(1);
            frames += 1;
            assert!(frames < 4 * 60);
        }
        assert!(frames > 2 * 60);
        assert_eq!(play.game.core.last_level, Some(after));

        // Whoever collects stars is led to the next one that is missing.
        let mut play = Play::new(2, Motion::Off);
        let core = &mut play.game.core;
        core.progress = core.campaign.pretend(Pretend::Full, None);
        let (first, last) = (0, core.campaign.entries.len() - 1);
        for index in [2, last] {
            let id = &core.campaign.entries[index].id;
            core.progress.levels.get_mut(id).unwrap().frugal = false;
        }
        let campaign = core.campaign.clone();
        campaign.note_ending(&mut core.progress);
        assert_eq!(campaign.next_star(&core.progress), Some(2));
        solve_and_go(&mut play, "result:next");
        let zone = play.workshop.zone.as_ref().unwrap();
        assert_ne!(campaign.chapter_of(last), campaign.chapter_of(first));
        assert_eq!(zone.then, Some(last));

        // Whoever is in a hurry needs two touches.
        let mut play = Play::new(2, Motion::Full);
        let core = &mut play.game.core;
        core.progress = core.campaign.pretend(Pretend::Zone, Some(2));
        solve_and_go(&mut play, "result:levels");
        assert!(play.workshop.zone.as_ref().unwrap().then.is_none());
        play.run("wait 20\ntap 300 300");
        play.frames(1);
        assert!(play.left);
    }

    #[test]
    fn the_last_star_is_celebrated_as_well() {
        let campaign = Campaign::load();
        let last = campaign.entries.len() - 1;
        let full = campaign.pretend(Pretend::Full, None);
        let mut seen = full.clone();
        campaign.note_ending(&mut seen);
        let without = |progress: &Progress, levels: &[usize]| {
            let mut progress = progress.clone();
            for level in levels {
                let id = &campaign.entries[*level].id;
                progress.levels.get_mut(id).unwrap().frugal = false;
            }
            progress
        };
        let after = |before: &Progress, after: &Progress| completed(&campaign, 0, before, after);
        let (one, two) = (without(&seen, &[0]), without(&seen, &[0, last]));
        assert_eq!(after(&one, &seen), Some(Completed::Campaign));
        let other = without(&seen, &[last]);
        assert_eq!(after(&two, &other), Some(Completed::Chapter));
        // Nothing new, or not all that is missing.
        assert_eq!(after(&seen, &seen), None);
        let more = without(&seen, &[0, 1]);
        assert_eq!(after(&more, &without(&seen, &[1])), None);
        // Whoever has not seen the ending yet is told at the next occasion.
        assert_eq!(after(&full, &full), Some(Completed::Campaign));
    }

    #[test]
    fn stars_are_explained_with_the_first_ones() {
        let mut play = Play::new(0, Motion::Off);
        assert!(!play.game.core.settings.tips.contains("stars"));
        solve_and_go(&mut play, "result:next");
        assert!(play.left && play.game.core.settings.tips.contains("stars"));
        assert_eq!(play.workshop.completed, None);
    }

    #[test]
    fn the_announcement_is_in_nobodys_way() {
        let mut play = Play::new(0, Motion::Full);
        play.frames(5);
        play.run("tap play\nwait 1");
        assert!(play.workshop.is_running() && !play.workshop.is_announcing());

        let mut play = Play::new(0, Motion::Full);
        let before = play.workshop.stage.board.machine.parts.len();
        play.frames(60);
        let item = play.workshop.rules.stock[0].item;
        let StockKind::Part(kind) = item else {
            panic!("the first level begins with a part");
        };
        let room = &play.workshop.level.room;
        let at = vec2(room.width * 0.5, room.height * 0.7);
        let place = format!("world:{},{}", at.x, at.y);
        play.game.core.settings.tips.clear();
        play.run(&format!("drag part:{} {place}\nwait 1", kind.def().id));
        assert_eq!(play.workshop.stage.board.machine.parts.len(), before + 1);
        // Nobody needs to be told any more how that is done.
        assert!(play.game.core.settings.tips.contains("drag"));
    }

    #[test]
    fn the_way_back_ends_the_announcement_first() {
        let mut play = Play::new(12, Motion::Full);
        play.frames(60);
        play.run("key escape");
        assert!(!play.left && !play.workshop.is_announcing());
        play.run("key escape");
        assert!(play.left);
    }

    #[test]
    fn nothing_moves_for_ever_while_building() {
        for motion in [Motion::Full, Motion::Reduced] {
            let mut play = Play::new(12, motion);
            play.frames(2);
            assert!(play.game.ui.is_moving() && play.workshop.is_announcing());
            // The announcement, and the rings around the goals after it.
            play.frames(60 * 14);
            for _ in 0..30 {
                play.frames(1);
                assert!(!play.game.ui.is_moving() && !play.game.ui.has_changed());
            }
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
