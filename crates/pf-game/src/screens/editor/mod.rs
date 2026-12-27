//! The level editor.
//!
//! The work goes through four modes: building the whole machine, choosing the
//! parts that the player has to supply, setting goals, and the room with its
//! texts. The level can be tried and checked at any time.

mod check;
mod draft;
pub mod files;
mod goals;
mod puzzle;
mod room;
mod texts;

use super::bin::Bin;
use super::my_levels::title_of;
use super::tips::{about, tip, tip_beside};
use super::workshop::Layout;
use super::{info_card, react, running, settings};
use crate::board::history::History;
use crate::board::{BoardEvent, Rules, Selection};
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{self, t, tf};
use crate::input::{Key, KeyPress};
use crate::performance::Place;
use crate::pictures;
use crate::save::Unsaved;
use crate::stage::Stage;
use check::Check;
pub use draft::cut;
use draft::{Draft, all_items};
use files::Dialog;
use glam::{Vec2, vec2};
use goals::Goals;
use pf_audio::{MusicPhase, MusicState, MusicTheme, Sfx, Stinger};
use pf_core::{Level, LevelProblem, SimEvent, StockKind};
use pf_models::Models;
use pf_scene::Scene;
use pf_ui::{Button, Icon, IconButton, Rect, Sense, Tabs, TextStyle, ToastKind, Ui};
use puzzle::Puzzle;

/// Seconds between copies of unsaved work.
const KEEP_EVERY: f32 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Build,
    Puzzle,
    Goals,
    Room,
}

impl Mode {
    const ALL: [Mode; 4] = [Mode::Build, Mode::Puzzle, Mode::Goals, Mode::Room];

    fn id(self) -> &'static str {
        match self {
            Mode::Build => "build",
            Mode::Puzzle => "puzzle",
            Mode::Goals => "goals",
            Mode::Room => "room",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Mode::Build => Icon::Wrench,
            Mode::Puzzle => Icon::Hand,
            Mode::Goals => Icon::Target,
            Mode::Room => Icon::Home,
        }
    }
}

/// Everything goes, and copies can be made.
struct Author;

impl Rules for Author {
    fn authoring(&self) -> bool {
        true
    }
}

pub struct Editor {
    draft: Draft,
    /// The draft after the last step that can be undone.
    settled: Draft,
    history: History<Draft>,
    /// The draft as it is in the file; `None` when the file is different or
    /// missing.
    saved: Option<Draft>,
    /// Name of the file, once there is one.
    file: Option<String>,
    /// Closing leads to the list of levels.
    from_list: bool,
    stage: Stage,
    mode: Mode,
    bin: Bin,
    puzzle: Puzzle,
    goals: Goals,
    check: Check,
    /// Gravity is set by hand.
    custom_gravity: bool,
    /// What is wrong with the settled draft.
    problems: Vec<LevelProblem>,
    dialog: Option<Dialog>,
    speed: f32,
    /// Seconds since unsaved work was kept.
    kept: f32,
    /// What was kept last.
    kept_draft: Option<Draft>,
}

impl Editor {
    /// Opens a level, or an empty one. The level must not be damaged.
    pub fn new(core: &Core, file: Option<String>, level: Option<Level>, from_list: bool) -> Self {
        // Work of an earlier session must not be overwritten by this one.
        core.store.adopt_unsaved();
        Self::open(core, file, level, from_list)
    }

    fn open(core: &Core, file: Option<String>, level: Option<Level>, from_list: bool) -> Self {
        let fresh = level.is_none() || file.is_some();
        let level = level
            .unwrap_or_else(|| Level::empty(t("editor.untitled"), core.settings.author.as_str()));
        let mut draft = Draft::new(level);
        draft.free_goal_parts();
        let mut stage = Stage::new(draft.level.room.clone(), draft.level.machine.clone());
        stage.board.multi = true;
        Self {
            stage,
            settled: draft.clone(),
            history: History::default(),
            saved: fresh.then(|| draft.clone()),
            file,
            from_list,
            mode: Mode::default(),
            bin: Bin::default(),
            puzzle: Puzzle::default(),
            goals: Goals::default(),
            check: Check::default(),
            custom_gravity: false,
            problems: draft.finished().validate(),
            dialog: None,
            speed: 1.0,
            kept: 0.0,
            kept_draft: None,
            draft,
        }
    }

    /// Goes on with work that was not saved.
    pub fn recover(core: &Core, unsaved: Unsaved) -> Self {
        let mut editor = Self::open(core, unsaved.file, Some(unsaved.level), false);
        editor.saved = None;
        // It stays where it was found until there is something newer.
        editor.kept_draft = Some(editor.draft.clone());
        editor
    }

    fn is_changed(&self) -> bool {
        self.saved.as_ref() != Some(&self.draft)
    }

    pub fn start(&mut self, core: &mut Core) {
        self.goals.stop();
        self.stage.start(&self.draft.level.goals);
        core.sound.play(Sfx::MachineStart);
    }

    fn stop(&mut self, core: &mut Core) {
        self.stage.stop();
        core.sound.hush();
        core.sound.play(Sfx::MachineStop);
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.goals.stop();
        self.puzzle.back();
        self.stage.board.stop();
        self.stage.board.select(None);
        self.stage.board.point_at(None, |_| false);
    }

    // --- Changes ------------------------------------------------------------

    /// Takes over what happened on the board, and makes a step for undo of
    /// what changed once the user lets go.
    fn settle(&mut self, cx: &mut Context) {
        let machine = &self.stage.board.machine;
        if self.draft.level.machine != *machine {
            self.draft.level.machine.clone_from(machine);
        }
        let lost = self.draft.tidy();
        if lost > 0 {
            cx.ui.toast(ToastKind::Info, t("goals.lost"));
        }
        room::apply(&self.draft.level.room, &mut self.stage.board);
        if cx.frame.ui.down || cx.ui.wants_keyboard() || self.draft == self.settled {
            return;
        }
        self.draft.follow_goals(&self.settled);
        self.history.record(self.settled.clone());
        self.settle_now();
    }

    fn settle_now(&mut self) {
        self.settled.clone_from(&self.draft);
        self.problems = self.draft.finished().validate();
    }

    fn undo(&mut self, core: &Core, redo: bool) {
        self.goals.stop();
        let done = if redo {
            self.history.redo(&mut self.draft)
        } else {
            self.history.undo(&mut self.draft)
        };
        if done {
            let board = &mut self.stage.board;
            board.set_machine(self.draft.level.machine.clone());
            room::apply(&self.draft.level.room, board);
            self.settle_now();
            core.sound.play(Sfx::UiRotate);
        }
    }

    /// Adds copies of parts to the board, with the marks of the originals.
    fn insert(&mut self, cx: &mut Context, copied: &Copied, at: Option<Vec2>) {
        match self.stage.board.insert(&copied.machine, at) {
            Ok(ids) => {
                self.draft
                    .level
                    .machine
                    .clone_from(&self.stage.board.machine);
                for (old, new) in ids {
                    if copied.supplied.contains(&old) {
                        // New parts are in no goal yet.
                        let _ = self.draft.supply(new, true);
                    }
                }
                cx.core.sound.play(Sfx::UiPlace);
            }
            Err(refusal) => react(cx.ui, cx.core, &[BoardEvent::Refused(refusal)]),
        }
    }

    fn copy(&self) -> Option<Copied> {
        let machine = self.stage.board.selected_machine();
        let ids = machine.parts.iter().map(|p| p.id);
        let supplied = ids.filter(|id| self.draft.is_supplied(*id)).collect();
        (!machine.parts.is_empty()).then_some(Copied { machine, supplied })
    }

    /// Leaves what is selected to the player, or takes all of it back.
    fn toggle_supply(&mut self, cx: &mut Context) {
        let board = &self.stage.board;
        let mut kept = None;
        let on;
        if let Some(Selection::Link(index)) = board.selection() {
            let links = &board.machine.links;
            on = links
                .get(index)
                .is_some_and(|l| !self.draft.is_link_supplied(l));
            kept = self.draft.supply_link(index, on).err();
        } else {
            let ids = board.selected_parts();
            on = !ids.iter().all(|id| self.draft.is_supplied(*id));
            for id in ids {
                kept = self.draft.supply(id, on).err().or(kept);
            }
        }
        match kept {
            Some(kept) => {
                cx.core.sound.play(Sfx::UiInvalid);
                cx.ui.toast(ToastKind::Warning, kept.text());
            }
            None => {
                cx.core.sound.play(Sfx::UiPlace);
                let text = t(if on {
                    "puzzle.marked"
                } else {
                    "puzzle.unmarked"
                });
                cx.ui.toast(ToastKind::Info, text);
            }
        }
    }

    // --- Interface ----------------------------------------------------------

    fn top_bar(&mut self, cx: &mut Context, layout: &Layout) -> Go {
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        layout.draw_bar(ui);
        let margin = vec2(
            if compact { 4.0 } else { 10.0 },
            if compact { 4.0 } else { 7.0 },
        );
        let mut row = layout.bar.inset_xy(margin.x, margin.y);
        let size = row.h;
        let button = row.cut_left(size);
        let leave = IconButton::new(Icon::Back, t("workshop.leave"))
            .show(ui, button)
            .clicked;
        cx.core.mark("back", button);
        row.cut_left(10.0);

        let running = self.stage.run.is_some();
        let mut buttons = vec![("menu", Icon::Menu, "editor.menu", true)];
        if !running {
            buttons.push(("save", Icon::Save, "editor.save", self.is_changed()));
            let (undo, redo) = (self.history.can_undo(), self.history.can_redo());
            buttons.push(("redo", Icon::Redo, "workshop.redo", redo));
            buttons.push(("undo", Icon::Undo, "workshop.undo", undo));
        }
        let zoomed = !self.stage.board.camera.is_fitted();
        if zoomed || !compact {
            buttons.push(("fit", Icon::ZoomOut, "workshop.fit", zoomed));
        }
        let mut chosen = None;
        for (name, icon, tip, enabled) in buttons {
            let rect = row.cut_right(size);
            row.cut_right(6.0);
            let button = IconButton::new(icon, t(tip)).enabled(enabled);
            if button.show(ui, rect).clicked {
                chosen = Some(name);
            }
            cx.core.mark(name, rect);
        }
        row.cut_right(4.0);

        let title = TextStyle::new(if compact { 14.0 } else { 17.0 }).bold();
        if running {
            ui.label(row, t("editor.testing"), title);
        } else {
            let keys = Mode::ALL.map(|m| format!("editor.mode.{}", m.id()));
            let names = keys.each_ref().map(|key| t(key));
            let icons = Mode::ALL.map(Mode::icon);
            let wanted = if compact { 420.0 } else { 560.0 };
            let tabs = row.cut_right((row.w - 90.0).min(wanted));
            row.cut_right(10.0);
            let mut index = Mode::ALL.iter().position(|m| *m == self.mode).unwrap_or(0);
            Tabs::new("mode", &mut index, &names)
                .icons(&icons)
                .show(ui, tabs);
            for (rect, mode) in tabs.columns(4, 0.0).zip(Mode::ALL) {
                cx.core.mark(format!("mode:{}", mode.id()), rect);
            }
            // The name leads to the form with all texts.
            let id = ui.id("level name");
            let response = ui.interact(id, row, Sense::Click);
            cx.core.mark("title", row);
            let mut lines = row.center_fit(vec2(row.w, if compact { 34.0 } else { 40.0 }));
            let color = if response.hovered {
                ui.theme.accent_light
            } else {
                ui.theme.text
            };
            let first = lines.cut_top(lines.h * 0.56);
            ui.label(first, &title_of(&self.draft.level), title.color(color));
            let state = t(if self.is_changed() {
                "editor.changed"
            } else if self.file.is_some() {
                "editor.is_saved"
            } else {
                "editor.is_new"
            });
            let dim = TextStyle::new(if compact { 11.0 } else { 12.5 });
            ui.label(lines, state, dim.color(ui.theme.text_dim));
            ui.tooltip(&response, t("room.texts"));
            if response.clicked {
                chosen = Some("title");
            }
            let mode = Mode::ALL[index];
            self.set_mode(mode);
        }
        match chosen {
            Some("menu") => self.dialog = Some(Dialog::Menu),
            Some("title") => self.dialog = Some(Dialog::Texts { tab: 0 }),
            Some("undo") => self.undo(cx.core, false),
            Some("redo") => self.undo(cx.core, true),
            Some("fit") => self.stage.board.camera.fit(),
            Some("save") => return self.save_or_ask(cx, None),
            _ => {}
        }
        if leave {
            if self.stage.run.is_some() {
                self.stop(cx.core);
                return Go::Stay;
            }
            return self.leave(cx, files::After::Leave);
        }
        Go::Stay
    }

    fn side_panel(&mut self, cx: &mut Context, layout: &Layout) {
        let compact = cx.ui.is_compact();
        layout.draw_panel(cx.ui);
        let mut area = layout.panel.inset(if compact { 8.0 } else { 12.0 });
        let mut row = area.cut_bottom(if compact { 50.0 } else { 60.0 });
        area.cut_bottom(if compact { 8.0 } else { 12.0 });
        let size = if compact { 18.0 } else { 22.0 };
        let toggled =
            cx.frame.pressed(Key::Space) && !cx.ui.wants_keyboard() && !cx.ui.is_modal_open();
        if let Some(run) = &self.stage.run {
            cx.core.mark("play", row);
            let stop = Button::danger(t("workshop.stop"))
                .icon(Icon::Stop)
                .text_size(size);
            if stop.show(cx.ui, row).clicked || toggled {
                self.stop(cx.core);
                return;
            }
            let level = &self.draft.level;
            let goals = (&level.goals[..], &level.machine);
            running::panel(cx, area, run, goals, &mut self.speed, false);
            return;
        }
        let rect = row.cut_right(row.h);
        row.cut_right(8.0);
        cx.core.mark("check", rect);
        let verified = self.problems.is_empty() && self.check.is_verified(&self.draft);
        let button = IconButton::new(Icon::Shield, t("editor.check"));
        if button.show(cx.ui, rect).clicked {
            self.dialog = Some(Dialog::Check);
        }
        let corner = vec2(rect.right() - 7.0, rect.y + 7.0);
        if verified {
            let color = cx.ui.theme.success;
            cx.ui.paint.circle(corner, 10.0, color);
            let place = Rect::from_center(corner, Vec2::splat(20.0));
            cx.ui
                .paint
                .icon(Icon::Check, place, 13.0, pf_scene::Color::WHITE);
        } else if !self.problems.is_empty() {
            cx.ui.count_badge(corner, self.problems.len() as u32);
        }
        cx.core.mark("play", row);
        let play = Button::primary(t("editor.test"))
            .icon(Icon::Play)
            .text_size(size);
        if play.show(cx.ui, row).clicked || toggled {
            self.start(cx.core);
            return;
        }
        match self.mode {
            Mode::Build => {
                let items: Vec<StockKind> = all_items().collect();
                self.bin
                    .show(cx, area, &items, &mut self.stage.board, &Author);
            }
            Mode::Puzzle => self.puzzle.panel(cx, area, &mut self.draft),
            Mode::Goals => self.goals.panel(cx, area, &mut self.draft),
            Mode::Room => {
                if room::panel(cx, area, &mut self.draft, &mut self.custom_gravity) {
                    self.dialog = Some(Dialog::Texts { tab: 0 });
                }
            }
        }
    }

    /// Buttons at the edge of the board for selecting and pasting.
    fn tools(&mut self, cx: &mut Context, view: Rect) {
        let size = if cx.ui.is_compact() { 44.0 } else { 46.0 };
        let mut rect = Rect::new(view.x + 10.0, view.y + 10.0, size, size);
        let selecting = self.stage.board.selecting;
        let select = IconButton::new(Icon::Select, t("editor.select")).selected(selecting);
        cx.core.mark("select", rect);
        if select.show(cx.ui, rect).clicked {
            self.stage.board.stop();
            self.stage.board.selecting = !selecting;
        }
        let has_selection = !self.stage.board.selected_parts().is_empty();
        if self.stage.board.selecting && !has_selection {
            Self::banner(cx.ui, view, t("editor.selecting"));
        }
        if has_selection && cx.ui.is_touch() {
            rect.y += size + 6.0;
            cx.core.mark("copy", rect);
            let copy = IconButton::new(Icon::Copy, t("editor.copy"));
            if copy.show(cx.ui, rect).clicked {
                cx.core.copied = self.copy();
                cx.ui.toast(ToastKind::Info, t("editor.copied"));
            }
        }
        if let Some(copied) = cx.core.copied.clone() {
            rect.y += size + 6.0;
            cx.core.mark("paste", rect);
            let paste = IconButton::new(Icon::Paste, t("editor.paste"));
            if paste.show(cx.ui, rect).clicked {
                let middle = self.stage.board.camera.to_world(view.center());
                self.insert(cx, &copied, Some(middle));
            }
        }
    }

    /// A line of text at the top of the board.
    fn banner(ui: &mut Ui, view: Rect, text: &str) {
        let compact = ui.is_compact();
        let style = TextStyle::new(if compact { 14.0 } else { 16.0 }).bold();
        let width = (ui.measure(text, &style, f32::MAX).x + 60.0).min(view.w - 130.0);
        let lines = ui.measure(text, &style.wrap(), width - 58.0).y;
        let size = vec2(width, lines.max(22.0) + 18.0);
        let rect = view.inset(10.0).place(pf_ui::Anchor::Top, size);
        ui.panel(rect);
        let accent = ui.theme.accent;
        let mut row = rect.inset_xy(12.0, 0.0);
        ui.paint.icon(Icon::Hand, row.cut_left(24.0), 20.0, accent);
        row.cut_left(8.0);
        ui.label(row, text, style.wrap());
    }

    fn build_events(&mut self, cx: &mut Context, events: &[BoardEvent]) {
        react(cx.ui, cx.core, events);
        for event in events {
            match event {
                BoardEvent::WantsCopy => {
                    if let Some(copied) = self.copy() {
                        self.insert(cx, &copied, None);
                    }
                }
                BoardEvent::WantsToggle => self.toggle_supply(cx),
                _ => {}
            }
        }
    }

    fn keys(&mut self, cx: &mut Context) -> Go {
        let frame = cx.frame;
        let mut go = Go::Stay;
        for press in &frame.keys {
            match press.key {
                Key::Char('z') if press.ctrl => self.undo(cx.core, press.shift),
                Key::Char('y') if press.ctrl => self.undo(cx.core, true),
                Key::Char('s') if press.ctrl => go = self.save_or_ask(cx, None),
                Key::Char(c @ '1'..='4') if !press.ctrl => {
                    self.set_mode(Mode::ALL[c as usize - '1' as usize]);
                }
                _ if self.mode == Mode::Build => self.build_key(cx, press),
                _ => {}
            }
        }
        go
    }

    fn build_key(&mut self, cx: &mut Context, press: &KeyPress) {
        let mut events = Vec::new();
        match press.key {
            Key::Char('a') if press.ctrl => self.stage.board.select_all(),
            Key::Char('c' | 'x') if press.ctrl => {
                if let Some(copied) = self.copy() {
                    cx.core.copied = Some(copied);
                    if press.key == Key::Char('x') {
                        events.extend(self.stage.board.delete(&Author));
                    } else {
                        cx.ui.toast(ToastKind::Info, t("editor.copied"));
                    }
                }
            }
            Key::Char('v') if press.ctrl => {
                if let Some(copied) = cx.core.copied.clone() {
                    let camera = &self.stage.board.camera;
                    let pointer = cx.frame.ui.pointer.map(|p| p / cx.ui.scale());
                    let at = pointer.filter(|p| camera.view().contains(*p));
                    let at = camera.to_world(at.unwrap_or(camera.view().center()));
                    self.insert(cx, &copied, Some(at));
                }
            }
            Key::Char('d') if press.ctrl => events.push(BoardEvent::WantsCopy),
            Key::Char('p') if !press.ctrl => events.push(BoardEvent::WantsToggle),
            _ => {
                self.stage.board.key(press, &Author, &mut events);
            }
        }
        if events.contains(&BoardEvent::WantsToggle)
            && self.stage.board.selection().is_none()
            && self.stage.board.selected_parts().is_empty()
        {
            events.clear();
        }
        self.build_events(cx, &events);
    }

    /// Everything on and around the board while the machine rests.
    fn edit(&mut self, cx: &mut Context, view: Rect, events: Vec<BoardEvent>) -> Go {
        let mut events = events;
        match self.mode {
            Mode::Build => {
                self.stage.board.draw_carried(cx.ui, pictures::icon);
                let board = &mut self.stage.board;
                events.extend(board.update(cx.ui, cx.frame, &Author));
                self.build_events(cx, &events);
            }
            Mode::Puzzle => {
                let board = &mut self.stage.board;
                self.puzzle.update(cx, board, &mut self.draft);
            }
            Mode::Goals => {
                let board = &mut self.stage.board;
                self.goals.update(cx, board, &mut self.draft);
            }
            Mode::Room => {
                self.stage.board.update_view(cx.ui, cx.frame);
            }
        }
        let mut go = Go::Stay;
        if !cx.ui.wants_keyboard() {
            go = self.keys(cx);
        }
        if cx.back_pressed() {
            let done = match self.mode {
                Mode::Build => self.stage.board.back(),
                Mode::Puzzle => self.puzzle.back(),
                Mode::Goals => self.goals.back(),
                Mode::Room => false,
            };
            if !done {
                go = self.leave(cx, files::After::Leave);
            }
        }
        // Not while something is being held or asked for.
        let busy = self.stage.board.is_dragging() || self.goals.question().is_some();
        if !busy && self.dialog.is_none() {
            let shown = tip(cx, view, &format!("editor.{}", self.mode.id()));
            let board = &self.stage.board;
            let part = board.selected_part().filter(|_| self.mode == Mode::Build);
            if let Some(id) = part.and_then(|p| about(p.kind)).filter(|_| !shown) {
                let view = view.inset_ltrb(58.0, 0.0, 0.0, 0.0);
                tip_beside(cx, view, id, |rect| board.hidden_by(rect));
            }
        }
        go
    }

    fn overlays(&mut self, cx: &mut Context, view: Rect) -> Vec<BoardEvent> {
        let mut events = Vec::new();
        let ui = &mut *cx.ui;
        let (mode, draft) = (self.mode, &self.draft);
        let board = &mut self.stage.board;
        board.lit.clear();
        if mode == Mode::Puzzle {
            let machine = &draft.level.machine;
            let parts = machine.parts.iter().map(|p| p.id);
            board.lit = parts
                .filter(|id| draft.is_supplied(*id))
                .map(Selection::Part)
                .collect();
            let links = machine.links.iter().enumerate();
            board.lit.extend(
                links
                    .filter(|(_, l)| draft.is_link_supplied(l))
                    .map(|(i, _)| Selection::Link(i)),
            );
        }
        if !board.is_dragging() {
            self.goals.draw(ui, board, draft, mode != Mode::Goals);
            puzzle::draw(ui, board, draft, mode != Mode::Puzzle);
        }
        match mode {
            Mode::Build => {
                events = board.overlay(ui, &Author);
                board.buttons.iter().for_each(|b| cx.core.mark(b.0, b.1));
                // The tools are at the left edge.
                info_card(ui, board, view.inset_ltrb(58.0, 0.0, 0.0, 0.0));
                self.tools(cx, view);
            }
            Mode::Goals => {
                if let Some(question) = self.goals.question() {
                    Self::banner(ui, view, &question);
                }
            }
            Mode::Puzzle | Mode::Room => {}
        }
        events
    }

    fn tick(&mut self, cx: &mut Context) {
        if cx.frame.is_used() {
            self.stage.touched();
        }
        let events = self.stage.update(cx.dt(), &mut cx.core.sound, 1.0);
        let stage = &self.stage;
        cx.core
            .sound
            .machine(&events, &stage.board.machine, |x| stage.pan(x));
        if let Some(run) = &mut self.stage.run {
            run.speed = self.speed;
            if events.contains(&SimEvent::Solved) {
                let seconds = i18n::number(run.sim().time(), 1);
                cx.core.sound.stinger(Stinger::GoalMet);
                let text = tf("editor.test_solved", &[("seconds", &seconds)]);
                cx.ui.toast(ToastKind::Success, text);
            }
        }
        self.kept += cx.dt();
        if self.kept > KEEP_EVERY {
            self.keep(cx.core);
        }
    }

    /// Writes unsaved work where it is found after a crash.
    fn keep(&mut self, core: &Core) {
        self.kept = 0.0;
        if !self.is_changed() {
            // What was kept has been undone since.
            if self.kept_draft.take().is_some() {
                core.store.forget_unsaved();
            }
            return;
        }
        if self.kept_draft.as_ref() == Some(&self.draft) {
            return;
        }
        let done = core.store.keep_unsaved(&Unsaved {
            file: self.file.clone(),
            level: self.draft.finished(),
        });
        if done {
            self.kept_draft = Some(self.draft.clone());
        }
    }
}

/// Shortens a text to the length of a title.
pub fn cut_title(title: &str) -> String {
    draft::cut(title, pf_core::level::TextField::Title)
}

/// Parts with their links that were copied, for pasting.
#[derive(Clone, Debug)]
pub struct Copied {
    machine: pf_core::Machine,
    /// The parts that were left to the player.
    supplied: Vec<pf_core::PartId>,
}

impl Screen for Editor {
    fn show(&mut self, cx: &mut Context) -> Go {
        self.tick(cx);
        let compact = cx.ui.is_compact();
        let width = if compact || cx.ui.is_touch() {
            252.0
        } else {
            264.0
        };
        let layout = Layout::with_panel(cx.ui, width);
        let view = layout.view;
        self.stage.board.camera.layout(cx.ui.screen(), view);
        cx.ui.toasts_below(view.y + 6.0);
        let running = self.stage.run.is_some();
        let mut events = Vec::new();
        if running {
            let board = &self.stage.board;
            Goals::draw_areas(cx.ui, board, &self.draft);
            self.stage.draw_signs(cx.ui);
        } else {
            events = self.overlays(cx, view);
        }
        self.side_panel(cx, &layout);
        let mut go = self.top_bar(cx, &layout);
        layout.draw_power(cx.ui, self.stage.run.is_some());
        if self.dialog.is_some() {
            go = self.show_dialog(cx);
            self.settle(cx);
            return go;
        }
        if cx.ui.is_modal_open() {
            return go;
        }
        if self.stage.run.is_some() {
            self.stage.board.update_view(cx.ui, cx.frame);
            if cx.back_pressed() {
                self.stop(cx.core);
            }
            return go;
        }
        if running || !matches!(go, Go::Stay) {
            return go;
        }
        go = self.edit(cx, view, events);
        self.settle(cx);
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
        Some(Place::Editor)
    }

    fn music(&self) -> Option<MusicState> {
        let (phase, intensity) = match &self.stage.run {
            Some(run) => (MusicPhase::Run, run.sim().activity()),
            None => (MusicPhase::Build, 0.3),
        };
        Some(MusicState {
            theme: MusicTheme::Bossa,
            phase,
            intensity: (intensity * 20.0).round() / 20.0,
            progress: 0.0,
        })
    }

    /// The program may end or crash after this. The file of the level only
    /// changes when the user says so.
    fn save(&mut self, core: &mut Core) {
        self.keep(core);
    }

    fn to_screen(&self, world: Vec2) -> Option<Vec2> {
        Some(self.stage.board.camera.to_screen(world))
    }
}

#[cfg(test)]
mod tests;
