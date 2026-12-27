//! What the player gets for solving the whole campaign: a congratulation, a
//! tour of the machines, the numbers, and where to go from here.
//!
//! Everything is a function of the time since it began, so a touch only has to
//! move that forward.

use super::credits::Credits;
use super::editor::Editor;
use super::flourish::{award, moving, rays, shutter};
use super::medals::around;
use super::tour::{self, Crew, Subject, Take};
use super::workshop::{Source, Workshop, added_parts, built, theme_of};
use crate::game::{Context, Core, Go, Screen};
use crate::i18n::{self, t, tf};
use crate::input::Key;
use crate::stage::Stage;
use glam::{Vec2, vec2};
use pf_audio::{MusicPhase, MusicState, MusicTheme, Play, Sfx, Stinger};
use pf_models::Models;
use pf_scene::{Camera, Color, Scene};
use pf_ui::{
    Anchor, Button, Icon, IconButton, Motion, Rect, TextStyle, Ui, ease_in_out, ease_out,
    ease_out_back, segment,
};

/// Lengths of the parts, in seconds.
const OPENING: f32 = 3.9;
const TOUR: f32 = 12.5;
const NUMBERS: f32 = 4.0;
const CREDIT: f32 = 2.8;
/// How long the shutter takes to pass between two scenes.
const SWEEP: f32 = 0.62;
/// Seconds that the machine behind the last card goes on, and slows down.
const REST: (f32, f32) = (9.0, 3.0);
/// When a number begins to count, how much later the next one does, and how
/// long that takes.
const COUNT: (f32, f32, f32) = (0.55, 0.32, 1.25);
const FOV: f32 = 0.5;
/// How long the last card does not listen, for whoever taps through what comes
/// before it.
const DEAF: f32 = 0.5;

/// What the player has achieved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sums {
    levels: u32,
    stars: u32,
    of: u32,
    /// Parts and links in the machines that were kept.
    parts: u32,
}

impl Sums {
    fn is_perfect(self) -> bool {
        self.stars == self.of
    }
}

/// When what happens, in seconds from the start.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    /// Scenes of the tour, and the length of each.
    scenes: usize,
    length: f32,
}

/// Part of the ending at some moment, with the time since it began.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Opening(f32),
    Tour(usize, f32),
    Numbers(f32),
    Credit(f32),
    /// Stays until the player decides.
    Card(f32),
}

impl Plan {
    fn new(scenes: usize) -> Self {
        Self {
            scenes,
            length: (TOUR / scenes.max(1) as f32).clamp(2.1, 3.0),
        }
    }

    /// When the scene with this number begins. The one after the last is where
    /// the tour ends.
    fn cut(&self, scene: usize) -> f32 {
        OPENING + self.length * scene as f32
    }

    fn numbers(&self) -> f32 {
        self.cut(self.scenes)
    }

    fn credit(&self) -> f32 {
        self.numbers() + NUMBERS
    }

    fn card(&self) -> f32 {
        self.credit() + CREDIT
    }

    fn part(&self, time: f32) -> Part {
        if time >= self.card() {
            Part::Card(time - self.card())
        } else if time >= self.credit() {
            Part::Credit(time - self.credit())
        } else if time >= self.numbers() {
            Part::Numbers(time - self.numbers())
        } else if time >= OPENING {
            let scene = ((time - OPENING) / self.length) as usize;
            let scene = scene.min(self.scenes.saturating_sub(1));
            Part::Tour(scene, time - self.cut(scene))
        } else {
            Part::Opening(time)
        }
    }

    /// Where a touch leads: to the next part, just before it is hidden by the
    /// shutter.
    fn skip(&self, time: f32) -> f32 {
        let cuts = (0..=self.scenes).map(|scene| self.cut(scene) - 0.5 * SWEEP);
        let ends = [self.credit(), self.card()];
        let mut stops = cuts.chain(ends).filter(|stop| *stop > time + 0.05);
        // A second touch while the shutter is there does not count.
        let is_passing = (0..=self.scenes).any(|s| (time - self.cut(s)).abs() <= 0.5 * SWEEP);
        if is_passing {
            return time;
        }
        stops.next().unwrap_or(time)
    }
}

/// A machine with the way of the camera around it.
struct Shot {
    take: Take,
    stage: Stage,
    /// Title of the level and name of its chapter.
    title: String,
    chapter: String,
    /// Seconds for which it was seen.
    age: f32,
    /// The camera comes from the left or from the right.
    side: f32,
    /// Whether it is behind the words at the start and at the end.
    is_frame: bool,
}

impl Shot {
    fn new(mut take: Take, core: &Core, golden: bool, is_frame: bool) -> Self {
        let level = &core.campaign.entries[take.level].level;
        let chapter = core.campaign.chapter_of(take.level);
        let chapter = chapter.map(|c| core.campaign.chapters[c].name.text().to_owned());
        let mut stage = Stage::new(take.room.clone(), take.machine.clone());
        stage.decorate_for(&level.solved_machine());
        stage.effects.golden = golden;
        // Nothing is left of it here.
        let run = crate::runner::Runner::new(&take.room, &Default::default(), &[]);
        stage.go_on(std::mem::replace(&mut take.run, run));
        Self {
            title: level.text(i18n::current().code()).title.to_string(),
            chapter: chapter.unwrap_or_default(),
            side: if take.level.is_multiple_of(2) {
                1.0
            } else {
                -1.0
            },
            stage,
            take,
            age: 0.0,
            is_frame,
        }
    }

    /// Lets time pass. Returns whether the goal was met just now.
    fn update(&mut self, dt: f32, core: &mut Core, volume: f32) -> bool {
        let before = self.age;
        self.age += dt;
        let events = self.stage.update(dt, &mut core.sound, volume);
        if volume > 0.3 {
            let machine = &self.stage.board.machine;
            let width = self.take.room.width.max(1.0);
            core.sound
                .machine(&events, machine, |x| (x / width * 2.0 - 1.0) * 0.6);
        }
        match self.take.climax {
            Some((time, at)) if before < time && self.age >= time => {
                let gold = glam::vec3(1.0, 0.8, 0.35);
                self.stage.effects.twinkle(at, 22, gold);
                true
            }
            _ => false,
        }
    }

    /// Middle and height of the picture `t` of the way through the scene.
    fn view(&self, t: f32, aspect: f32) -> (Vec2, f32) {
        let room = vec2(self.take.room.width, self.take.room.height);
        let height = if self.is_frame {
            room.y * (1.0 - 0.1 * t)
        } else {
            // As close as what happens allows, and a little closer.
            let reach = self.take.reach + vec2(7.0, 4.5);
            let needed = reach.y.max(reach.x / aspect.max(0.1));
            needed.clamp(0.56 * room.y, 0.94 * room.y) * (1.10 - 0.22 * t)
        };
        let height = height.max(5.0);
        let [from, way, to] = self.take.path;
        let wanted = if self.is_frame {
            room * 0.5
        } else {
            // In a bow past what happens on the way, and not all the way to the
            // goal, so that one still sees what led to it.
            let bow = from.lerp(way, t).lerp(way.lerp(to, t), t);
            bow.lerp(room * 0.5, 0.2)
        };
        // Rather too much of the machine than of the walls around it.
        const EDGE: f32 = 0.5;
        let half = vec2(height * aspect, height) * 0.5;
        let (mut lo, hi) = (half - EDGE, room + EDGE - half);
        if !self.is_frame {
            // The floor is above the name of the level.
            lo.y -= 0.12 * height;
        }
        let axis = |value: f32, lo: f32, hi: f32| {
            if lo < hi {
                value.clamp(lo, hi)
            } else {
                (lo + hi) * 0.5
            }
        };
        let middle = vec2(axis(wanted.x, lo.x, hi.x), axis(wanted.y, lo.y, hi.y));
        (middle, height)
    }

    fn camera(&self, t: f32, aspect: f32, is_still: bool) -> Camera {
        let t = if is_still { 0.5 } else { t };
        let (middle, height) = self.view(t, aspect);
        let mut camera = Camera::facing(middle, height, FOV);
        if !is_still {
            let reach = height * if self.is_frame { 0.10 } else { 0.24 };
            camera.eye.x += self.side * reach * (1.0 - 1.7 * t);
            camera.eye.y += reach * (0.55 - 0.35 * t);
        }
        camera
    }

    /// Paper from both corners of what is seen.
    fn celebrate(&mut self, t: f32, aspect: f32, count: usize) {
        let (middle, height) = self.view(t, aspect);
        let half = vec2(height * aspect, height) * 0.5;
        let (lo, hi) = (middle - half, middle + half);
        self.stage.effects.poppers(lo, hi, count);
        self.stage.effects.confetti(lo, hi, count / 2);
    }
}

pub struct Ending {
    sums: Sums,
    plan: Plan,
    crew: Option<Crew>,
    /// The machine at the start and at the end.
    frame: Option<Shot>,
    tour: Vec<Shot>,
    time: f32,
    /// Seconds since the machine of the frame came.
    lit: f32,
    theme: MusicTheme,
    /// Whether less moves, as noted in the last frame.
    is_still: bool,
}

impl Ending {
    pub fn new(core: &mut Core) -> Self {
        let progress = &core.progress;
        let campaign = &core.campaign;
        let last = campaign.entries.len().saturating_sub(1);
        // The machine that made it complete, or the last one there is.
        let solved = |i: &usize| {
            let entry = campaign.entries.get(*i);
            entry.is_some_and(|e| progress.of(&e.id).solved)
        };
        let frame = core.last_level.filter(solved).unwrap_or(last);
        let (stars, of) = campaign.stars(progress);
        let mut sums = Sums {
            levels: campaign.entries.len() as u32,
            stars,
            of,
            parts: 0,
        };
        let mut machines: Vec<Option<pf_core::Machine>> = Vec::new();
        for entry in &campaign.entries {
            let machine = built(&core.store, &entry.id, &entry.level);
            sums.parts += machine.as_ref().map_or(0, |m| added_parts(&entry.level, m)) as u32;
            machines.push(machine);
        }
        let chosen = tour::choose(campaign, frame);
        let plan = Plan::new(chosen.len());
        let mut subject = |level: usize, length: f32| {
            let entry = campaign.entries.get(level)?;
            Some(Subject {
                level,
                room: entry.level.room.clone(),
                goals: entry.level.goals.clone(),
                built: machines[level].take(),
                solution: entry.level.solved_machine(),
                length,
            })
        };
        let lengths = std::iter::repeat(plan.length);
        let wanted = [(frame, OPENING)]
            .into_iter()
            .chain(chosen.into_iter().zip(lengths));
        let subjects: Vec<Subject> = wanted
            .filter_map(|(level, length)| subject(level, length))
            .collect();
        let crew = Some(Crew::start(subjects));
        if campaign.is_ending_due(progress) {
            let campaign = campaign.clone();
            core.change_progress(|p| campaign.note_ending(p));
        }
        Self {
            sums,
            plan,
            crew,
            frame: None,
            tour: Vec::new(),
            time: 0.0,
            lit: 0.0,
            theme: theme_of(frame),
            is_still: false,
        }
    }

    /// Goes straight to the last card, for pictures.
    fn finish(&mut self) {
        self.time = self.time.max(self.plan.card() + 2.0);
        self.lit = self.lit.max(1.0);
    }

    /// Takes over the scenes that are ready, and lets them go after the tour.
    fn collect(&mut self, core: &Core) {
        if self.frame.is_some() && matches!(self.plan.part(self.time), Part::Card(_)) {
            self.crew = None;
            self.tour = Vec::new();
            return;
        }
        let golden = self.sums.is_perfect();
        while let Some(crew) = &self.crew {
            match crew.next(core.is_patient) {
                Ok(Some(take)) => {
                    let is_first = self.frame.is_none();
                    let shot = Shot::new(take, core, golden, is_first);
                    if is_first {
                        self.frame = Some(shot);
                    } else {
                        self.tour.push(shot);
                    }
                }
                Ok(None) => return,
                Err(()) => {
                    self.crew = None;
                    // All are there, unless something went wrong.
                    if self.tour.len() < self.plan.scenes {
                        self.plan = Plan {
                            scenes: self.tour.len(),
                            ..self.plan
                        };
                    }
                }
            }
        }
    }

    /// Goes on to the next part, but not past a scene that is not ready yet.
    fn skip(&mut self) {
        let mut to = self.plan.skip(self.time);
        if self.crew.is_some() && self.tour.len() < self.plan.scenes {
            to = to.min(self.plan.cut(self.tour.len()) - 0.5 * SWEEP);
        }
        self.time = to.max(self.time);
    }

    fn advance(&mut self, dt: f32, aspect: f32, core: &mut Core) {
        let before = self.time;
        let mut now = before + dt;
        // A scene that is not ready yet is waited for.
        if let Part::Tour(scene, _) = self.plan.part(now + 0.5 * SWEEP)
            && scene >= self.tour.len()
        {
            now = now.min(self.plan.cut(scene) - 0.5 * SWEEP).max(before);
        }
        self.time = now;
        let passed = |at: f32| before < at && now >= at;
        for scene in 0..=self.plan.scenes {
            let cut = self.plan.cut(scene);
            if passed(cut - 0.5 * SWEEP) {
                core.sound
                    .play_with(Sfx::UiTab, Play::gain(0.9).pitched(0.6));
            }
            if passed(cut) {
                core.sound.hush();
            }
        }
        let start = self.plan.numbers();
        for (index, value) in self.numbers().iter().enumerate() {
            let begin = start + COUNT.0 + COUNT.1 * index as f32;
            let shown = |time: f32| counted(value.count, time - begin);
            if !self.is_still && shown(before) != shown(now) && passed_step(before, now, 0.06) {
                let pitch = 1.0 + 0.5 * segment(now, begin, COUNT.2);
                core.sound
                    .play_with(Sfx::UiHover, Play::gain(1.0).pitched(pitch));
            }
            if passed(begin + COUNT.2) {
                core.sound.stinger(Stinger::GoalMet);
            }
        }
        if passed(self.plan.card()) {
            core.sound.stinger(Stinger::Solved);
        }

        let part = self.plan.part(now);
        match part {
            Part::Tour(scene, _) => {
                if let Some(shot) = self.tour.get_mut(scene)
                    && shot.update(dt, core, 0.7)
                {
                    core.sound.stinger(Stinger::GoalMet);
                }
            }
            _ => {
                let card = match part {
                    Part::Card(time) => time,
                    _ => 0.0,
                };
                let Some(shot) = &mut self.frame else {
                    return;
                };
                let first = self.lit;
                self.lit += dt;
                // It comes to rest, and with it the whole picture.
                let speed = 1.0 - segment(card, REST.0, REST.1);
                if speed > 0.0 {
                    let volume = if card > 0.0 { 0.2 } else { 0.5 };
                    shot.update(dt * speed, core, volume * speed);
                } else if passed(self.plan.card() + REST.0 + REST.1) {
                    core.sound.hush();
                }
                let begun = |at: f32| first < at && first + dt >= at;
                let view = glide(card);
                if matches!(part, Part::Opening(_)) && (begun(0.35) || begun(1.5)) {
                    shot.celebrate(0.0, aspect, 110);
                }
                let first = passed(self.plan.card() + 0.15);
                if first || passed(self.plan.card() + 1.4) {
                    shot.celebrate(view, aspect, if first { 130 } else { 90 });
                }
            }
        }
    }

    fn numbers(&self) -> Vec<Number> {
        let Sums {
            levels,
            stars,
            of,
            parts,
        } = self.sums;
        let mut numbers = vec![
            Number {
                icon: Icon::Check,
                count: levels,
                of: None,
                key: "ending.levels",
            },
            Number {
                icon: Icon::Star,
                count: stars,
                of: Some(of),
                key: "ending.stars",
            },
        ];
        // Only what is known for sure.
        if parts > 0 {
            numbers.push(Number {
                icon: Icon::Wrench,
                count: parts,
                of: None,
                key: "ending.parts",
            });
        }
        numbers
    }

    fn title(&self) -> &'static str {
        if self.sums.is_perfect() {
            t("ending.title_gold")
        } else {
            t("ending.title")
        }
    }

    fn draw_opening(&self, ui: &mut Ui, time: f32) {
        let screen = ui.screen();
        let compact = ui.is_compact();
        let big = big(ui);
        let shade = Color::hex(0x07080a);
        ui.paint.rect(screen, 0.0, shade.alpha(0.20));
        let center = screen.center() - vec2(0.0, 0.03 * screen.h);
        if self.sums.is_perfect() {
            let strength = ease_out(segment(time, 0.5, 0.9));
            let turn = moving(ui, 0.10 * time, 0.0);
            rays(ui, center, 0.62 * screen.h, turn, strength);
        }
        glow(ui, center, vec2(0.46 * screen.w, 0.26 * screen.h));
        let width = ui.safe().w - 40.0;
        let title = Rect::from_center(center, vec2(width, big * 1.3));
        let shown = segment(time, 0.30, 0.55);
        let pop = moving(ui, 0.55 + 0.45 * ease_out_back(shown), 1.0);
        let style = headline(ui, big);
        ui.faded(ease_out(shown * 1.5), |ui| {
            ui.zoomed(title.center(), pop, |ui| {
                ui.label(title, self.title(), style);
            });
        });
        let rule = ease_out(segment(time, 0.85, 0.5));
        let line = vec2(title.center().x, title.bottom() + 0.10 * big);
        draw_rule(ui, line, big * 3.4 * rule);
        let count = self.sums.levels.to_string();
        let key = if self.sums.is_perfect() {
            "ending.opening_gold"
        } else {
            "ending.opening"
        };
        let of = self.sums.of.to_string();
        let text = tf(key, &[("count", &count), ("stars", &of)]);
        let shown = ease_out(segment(time, 1.05, 0.5));
        let style = TextStyle::new(if compact { 19.0 } else { big * 0.36 })
            .bold()
            .centered()
            .fit(0.6)
            .shadow(Color::BLACK.alpha(0.7));
        let below = Rect::new(title.x, line.y + 0.16 * big, title.w, 0.62 * big);
        ui.faded(shown, |ui| {
            rising(ui, 14.0 * (1.0 - shown), |ui| {
                ui.label(below, &text, style);
            });
        });
    }

    /// Name of the level that is shown, at the bottom.
    fn draw_caption(&self, ui: &mut Ui, shot: &Shot, time: f32, bars: f32) {
        let screen = ui.screen();
        let compact = ui.is_compact();
        let size = if compact {
            25.0
        } else {
            0.62 * big(ui).max(60.0)
        };
        let shade = Color::hex(0x07080a);
        let low = Rect::new(
            screen.x,
            screen.bottom() - 0.42 * screen.h,
            screen.w,
            0.42 * screen.h,
        );
        ui.paint
            .gradient(low, 0.0, shade.alpha(0.0), shade.alpha(0.88));
        let side = if compact { 22.0 } else { 46.0 };
        let safe = ui.safe();
        let bottom = safe.bottom().min(screen.bottom() - bars) - if compact { 12.0 } else { 24.0 };
        let mut lines = Rect::new(
            safe.x + side,
            bottom - 1.75 * size,
            0.68 * safe.w,
            1.75 * size,
        );
        let shown = ease_out(segment(time, 0.16, 0.45));
        ui.faded(shown, |ui| {
            ui.moved(vec2(moving(ui, -34.0 * (1.0 - shown), 0.0), 0.0), |ui| {
                let small = (0.42 * size).max(12.5);
                let (accent, dim) = (ui.theme.accent, ui.theme.text_dim);
                let mut row = lines.cut_top(1.4 * small);
                let style = TextStyle::new(small).bold().tracking(0.09).color(accent);
                let place = shot.chapter.to_uppercase();
                let used = ui.label(row, &place, style);
                if shot.take.is_own {
                    row.cut_left(used.w + 14.0);
                    let icon = small * 1.15;
                    ui.paint.icon(Icon::Wrench, row.cut_left(icon), icon, dim);
                    row.cut_left(5.0);
                    ui.label(row, t("ending.own"), TextStyle::new(small).color(dim));
                }
                let style = TextStyle::new(size)
                    .display()
                    .fit(0.6)
                    .shadow(Color::BLACK.alpha(0.6));
                ui.label(lines, &shot.title, style);
            });
        });
    }

    fn draw_numbers(&self, ui: &mut Ui, time: f32) {
        let screen = ui.screen();
        let compact = ui.is_compact();
        let big = big(ui);
        let shade = Color::hex(0x07080a);
        let leave = 1.0 - ease_out(segment(time, NUMBERS - 0.35, 0.35));
        ui.paint.rect(screen, 0.0, shade.alpha(0.54));
        let numbers = self.numbers();
        let width = (big * 3.9).min((ui.safe().w - 40.0) / numbers.len() as f32);
        let whole = width * numbers.len() as f32;
        let height = big * 2.7;
        let area = Rect::from_center(screen.center(), vec2(whole, height));
        for (index, (number, cell)) in numbers
            .iter()
            .zip(area.columns(numbers.len(), 0.0))
            .enumerate()
        {
            let begin = COUNT.0 + COUNT.1 * index as f32;
            let shown = segment(time, begin - 0.35, 0.45);
            let value = if self.is_still {
                number.count
            } else {
                counted(number.count, time - begin)
            };
            let done = segment(time, begin + COUNT.2, 0.5);
            ui.faded(ease_out(shown) * leave, |ui| {
                rising(ui, 26.0 * (1.0 - ease_out(shown)), |ui| {
                    let mut rows = cell;
                    let top = rows.cut_top(0.85 * big);
                    let light = ui.theme.accent_light;
                    let radius = 0.36 * big;
                    ui.paint
                        .circle(top.center(), radius, Color::hex(0x15171a).alpha(0.85));
                    ui.paint.ring(top.center(), radius, 2.0, ui.theme.accent);
                    ui.paint.icon(
                        number.icon,
                        around(top.center(), radius),
                        radius * 1.15,
                        light,
                    );
                    ui.ripple(around(top.center(), radius), radius, done, light);
                    let row = rows.cut_top(1.15 * big);
                    let pop = 1.0 + 0.14 * (std::f32::consts::PI * segment(done, 0.0, 0.6)).sin();
                    let pop = moving(ui, pop, 1.0);
                    ui.zoomed(row.center(), pop, |ui| {
                        draw_count(ui, row, number, value, big)
                    });
                    let style = TextStyle::new(if compact { 15.0 } else { 0.28 * big })
                        .bold()
                        .centered()
                        .top()
                        .wrap()
                        .max_lines(2)
                        .line_height(1.2)
                        .color(ui.theme.text_dim);
                    ui.label(rows.inset_xy(8.0, 0.0), t(number.key), style);
                });
            });
        }
    }

    fn draw_credit(&self, ui: &mut Ui, time: f32) {
        let screen = ui.screen();
        let big = big(ui);
        let shade = Color::hex(0x07080a);
        ui.paint.rect(screen, 0.0, shade.alpha(0.54));
        let leave = 1.0 - ease_out(segment(time, CREDIT - 0.35, 0.35));
        let center = screen.center();
        let width = ui.safe().w - 40.0;
        let shown = ease_out(segment(time, 0.10, 0.5));
        let name = Rect::from_center(center, vec2(width, 1.2 * big));
        let above = Rect::from_center(center - vec2(0.0, 0.92 * big), vec2(width, 0.5 * big));
        let below = Rect::from_center(center + vec2(0.0, 1.05 * big), vec2(width, 0.5 * big));
        let small = TextStyle::new(0.32 * big).centered().fit(0.6);
        ui.faded(shown * leave, |ui| {
            rising(ui, 12.0 * (1.0 - shown), |ui| {
                let dim = ui.theme.text_dim;
                ui.label(above, t("ending.by"), small.color(dim));
            });
        });
        let shown = ease_out(segment(time, 0.32, 0.6));
        ui.faded(shown * leave, |ui| {
            ui.zoomed(center, moving(ui, 0.92 + 0.08 * shown, 1.0), |ui| {
                let style = headline(ui, 0.92 * big);
                ui.label(name, AUTHOR, style);
            });
            draw_rule(ui, center + vec2(0.0, 0.66 * big), 3.0 * big * shown);
        });
        let shown = ease_out(segment(time, 0.75, 0.5));
        ui.faded(shown * leave, |ui| {
            ui.label(below, t("credits.thanks"), small.bold());
        });
    }

    /// The last card. Returns what was chosen.
    fn draw_card(&self, cx: &mut Context, time: f32) -> Option<&'static str> {
        let missing = self.sums.of - self.sums.stars;
        let gold = self.sums.is_perfect();
        let ui = &mut *cx.ui;
        let screen = ui.screen();
        let compact = ui.is_compact();
        let grow = (screen.h / 760.0).clamp(1.0, 1.4);
        let pick = |small: f32, large: f32| if compact { small } else { large * grow };
        ui.paint.rect(screen, 0.0, Color::hex(0x07080a).alpha(0.66));
        let width = pick(560.0, 660.0).min(ui.safe().w - 32.0);
        let radius = pick(42.0, 72.0);
        let title = pick(33.0, 50.0);
        let line = pick(22.0, 30.0);
        let first = pick(50.0, 60.0);
        let second = pick(46.0, 54.0);
        let gaps = [
            pick(6.0, 14.0),
            pick(4.0, 6.0),
            pick(12.0, 26.0),
            pick(10.0, 12.0),
        ];
        let height =
            2.0 * radius + 1.2 * title + 2.0 * line + first + second + gaps.iter().sum::<f32>();
        let mut area = ui.safe().center_fit(vec2(width, height));

        let top = area.cut_top(2.0 * radius).center();
        // Turns more and more slowly, and then no more.
        let turn = moving(ui, 0.9 * ease_out(time / 9.0), 0.0);
        if gold {
            rays(
                ui,
                top,
                0.62 * screen.h,
                turn,
                ease_out(segment(time, 0.1, 0.9)),
            );
        }
        if ui.is_motion_full() && time < 9.0 {
            ui.keep_moving();
        }
        let pop = moving(ui, ease_out_back(segment(time, 0.0, 0.5)), 1.0);
        ui.faded(ease_out(segment(time, 0.0, 0.25)), |ui| {
            ui.zoomed(top, 0.4 + 0.6 * pop, |ui| {
                let icon = if gold { Icon::Star } else { Icon::Trophy };
                award(ui, top, radius, icon, 2.0 * turn);
            });
        });
        area.cut_top(gaps[0]);
        let come = |index: usize| ease_out(segment(time, 0.18 + 0.09 * index as f32, 0.4));
        let place = area.cut_top(1.2 * title);
        let style = headline(ui, title);
        rise(ui, come(0), |ui| {
            ui.label(place, self.title(), style);
        });
        area.cut_top(gaps[1]);
        let count = self.sums.levels.to_string();
        let (stars, of) = (self.sums.stars.to_string(), self.sums.of.to_string());
        let words = [("count", &*count), ("stars", &*stars), ("of", &*of)];
        let sums = tf("ending.sums", &words);
        let style = TextStyle::new(pick(15.5, 20.0)).centered().fit(0.6);
        let place = area.cut_top(line);
        rise(ui, come(1), |ui| {
            ui.label(place, &sums, style.bold());
        });
        let place = area.cut_top(line);
        rise(ui, come(2), |ui| {
            let dim = ui.theme.text_dim;
            ui.label(place, t("ending.more"), style.color(dim));
        });
        area.cut_top(gaps[2]);

        let many = missing.to_string();
        let more = match missing {
            1 => t("ending.star").to_owned(),
            _ => tf("ending.stars_left", &[("count", &many)]),
        };
        let size = pick(18.0, 21.0);
        let mut chosen = None;
        let mut marks = Vec::new();
        let place = area.cut_top(first);
        rise(ui, come(3), |ui| {
            let (name, button) = if missing > 0 {
                ("ending:stars", Button::primary(&more).icon(Icon::Star))
            } else {
                let build = Button::primary(t("ending.build"));
                ("ending:editor", build.icon(Icon::Wrench))
            };
            if button.text_size(size).show(ui, place).clicked {
                chosen = Some(name);
            }
            marks.push((name, place));
        });
        area.cut_top(gaps[3]);
        let row = area.cut_top(second);
        let mut rest = vec![
            ("ending:levels", t("ending.list"), Icon::Grid),
            ("ending:credits", t("title.credits"), Icon::Info),
        ];
        if missing > 0 {
            rest.insert(0, ("ending:editor", t("ending.build"), Icon::Wrench));
        }
        rise(ui, come(4), |ui| {
            // The longest text gets the most room.
            let size = pick(14.5, 16.0);
            let style = TextStyle::new(size).bold();
            let widths: Vec<f32> = rest
                .iter()
                .map(|(_, text, _)| ui.measure(text, &style, f32::MAX).x + 58.0)
                .collect();
            let cells = row.columns_weighted(&widths, 10.0);
            for ((name, text, icon), cell) in rest.iter().zip(cells) {
                let button = Button::secondary(text).icon(*icon).text_size(size);
                if button.show(ui, cell).clicked {
                    chosen = Some(*name);
                }
                marks.push((*name, cell));
            }
        });
        let corner = ui.safe().inset(if compact { 12.0 } else { 20.0 });
        let again = corner.place(Anchor::TopRight, Vec2::splat(pick(44.0, 48.0)));
        rise(ui, come(6), |ui| {
            let button = IconButton::new(Icon::Reset, t("ending.again"));
            if button.show(ui, again).clicked {
                chosen = Some("ending:again");
            }
        });
        marks.push(("ending:again", again));
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        chosen
    }
}

/// How far the camera has gone behind the last card.
fn glide(card: f32) -> f32 {
    ease_out(card / (REST.0 + REST.1))
}

const AUTHOR: &str = "Pablo Medina";

/// Height of a bar at the edge of the picture.
fn narrow(ui: &Ui) -> f32 {
    ui.screen().h * if ui.is_compact() { 0.055 } else { 0.075 }
}

/// Size of the largest words.
fn big(ui: &Ui) -> f32 {
    let screen = ui.screen();
    (0.135 * screen.h).min(0.072 * screen.w).max(40.0)
}

fn headline(ui: &Ui, size: f32) -> TextStyle {
    TextStyle::new(size)
        .display()
        .centered()
        .fit(0.5)
        .gradient(ui.theme.accent_light, ui.theme.accent)
        .shadow(Color::BLACK.alpha(0.55))
}

/// Soft darkness behind words.
fn glow(ui: &mut Ui, center: Vec2, half: Vec2) {
    let area = Rect::from_center(center, half);
    let radius = half.min_element() * 0.5;
    ui.paint
        .shadow(area, radius, half.y * 0.9, Color::BLACK.alpha(0.5));
}

fn draw_rule(ui: &mut Ui, center: Vec2, width: f32) {
    let rule = Rect::from_center(center, vec2(width, 3.0));
    let (light, dark) = (ui.theme.accent_light, ui.theme.accent_dark);
    ui.paint.gradient(rule, 1.5, light, dark);
}

/// Lets something fade in on its way up.
fn rise(ui: &mut Ui, t: f32, f: impl FnOnce(&mut Ui)) {
    ui.faded(t, |ui| rising(ui, 18.0 * (1.0 - t), f));
}

/// Draws something that far below its place, unless less is to move.
fn rising(ui: &mut Ui, below: f32, f: impl FnOnce(&mut Ui)) {
    ui.moved(vec2(0.0, moving(ui, below, 0.0)), f);
}

/// One of the numbers that count up.
struct Number {
    icon: Icon,
    count: u32,
    of: Option<u32>,
    key: &'static str,
}

/// What a number has come to after `time` seconds.
fn counted(count: u32, time: f32) -> u32 {
    let t = segment(time, 0.0, COUNT.2);
    // Fast at first, and the last ones one by one.
    (count as f32 * (1.0 - (1.0 - t) * (1.0 - t))).round() as u32
}

/// Whether a clock that ticks every `step` seconds did so between two moments.
fn passed_step(before: f32, now: f32, step: f32) -> bool {
    (before / step).floor() != (now / step).floor()
}

fn draw_count(ui: &mut Ui, row: Rect, number: &Number, value: u32, big: f32) {
    let style = TextStyle::new(big)
        .display()
        .tabular()
        .gradient(ui.theme.accent_light, ui.theme.accent);
    // Placed by where it ends up, so that nothing wobbles.
    let text = value.to_string();
    let digits = number.count.to_string().len();
    let widest = (0..10).map(|d| {
        ui.measure(&d.to_string().repeat(digits), &style, f32::MAX)
            .x
    });
    let width = widest.fold(0.0, f32::max) + 1.0;
    let small = TextStyle::new(0.42 * big)
        .display()
        .tabular()
        .color(ui.theme.text_dim);
    let of = number.of.map(|of| format!("/{of}")).unwrap_or_default();
    let rest = ui.measure(&of, &small, f32::MAX).x;
    let gap = if of.is_empty() { 0.0 } else { 0.10 * big };
    let mut row = row.center_fit(vec2(width + gap + rest, row.h));
    ui.label(row.cut_left(width), &text, style.right());
    row.cut_left(gap);
    row.w += 2.0;
    let base = row.translate(vec2(0.0, 0.205 * big));
    ui.label(base, &of, small);
}

impl Screen for Ending {
    fn show(&mut self, cx: &mut Context) -> Go {
        self.is_still = !cx.ui.is_motion_full();
        self.collect(cx.core);
        if cx.ui.motion() == Motion::Off {
            self.finish();
        }
        let screen = cx.ui.screen();
        cx.ui.block_pointer(screen);
        let aspect = screen.w / screen.h.max(1.0);
        // Nothing passes unseen behind the curtain.
        if !cx.ui.is_holding() {
            self.advance(cx.dt(), aspect, cx.core);
        }
        let part = self.plan.part(self.time);
        let on_card = matches!(part, Part::Card(_));
        let listens = matches!(part, Part::Card(time) if time > DEAF);

        // Any touch leads on, and whoever wants to leave gets to the end.
        let begun = self.time > 0.6;
        let mut end = false;
        if !on_card {
            cx.ui.keep_moving();
            let frame = cx.frame;
            end = cx.back_pressed();
            let on = frame.ui.released || frame.pressed(Key::Space) || frame.pressed(Key::Enter);
            let skip = self.skip_place(cx.ui);
            cx.core.mark("ending:skip", skip);
            let pointer = frame.ui.pointer.map(|p| p / cx.ui.scale().max(1e-3));
            let over = pointer.is_some_and(|p| skip.expand(8.0).contains(p));
            if on && !over && begun {
                self.skip();
            }
        }

        // The veil in front of a machine that has just come.
        let curtain = match part {
            Part::Tour(..) => 0.0,
            _ => 1.0 - ease_out(self.lit / 0.8),
        };
        if curtain > 0.0 {
            let black = Color::hex(0x07080a).alpha(curtain);
            cx.ui.paint.rect(screen, 0.0, black);
        }
        // Bars at the top and the bottom, as in the cinema.
        let open = match part {
            Part::Card(time) => 1.0 - ease_in_out(segment(time, 0.0, 0.5)),
            _ => ease_in_out(segment(self.time, 0.0, 0.7)),
        };
        let bars = narrow(cx.ui) * open;

        let mut chosen = None;
        match part {
            Part::Opening(time) => self.draw_opening(cx.ui, time),
            Part::Tour(scene, time) => {
                if let Some(shot) = self.tour.get(scene) {
                    self.draw_caption(cx.ui, shot, time, bars);
                }
            }
            Part::Numbers(time) => self.draw_numbers(cx.ui, time),
            Part::Credit(time) => self.draw_credit(cx.ui, time),
            Part::Card(time) => chosen = self.draw_card(cx, time),
        }
        let ui = &mut *cx.ui;
        for cut in (0..=self.plan.scenes).map(|scene| self.plan.cut(scene)) {
            let passing = (self.time - cut) / SWEEP + 0.5;
            shutter(ui, passing, |_, _| {});
        }
        if bars > 0.5 {
            let black = Color::BLACK;
            for y in [screen.y, screen.bottom() - bars] {
                let bar = Rect::new(screen.x, y, screen.w, bars + 1.0);
                ui.paint.rect(bar, 0.0, black);
            }
        }
        if !on_card {
            let shown = ease_out(segment(self.time, 1.0, 0.5));
            let place = self.skip_place(ui);
            ui.faded(shown, |ui| {
                // To be read in front of a bright wall as well.
                let shade = place.inset_xy(2.0, 5.0);
                let black = Color::BLACK.alpha(0.42);
                ui.paint.rect(shade, 0.5 * shade.h, black);
                let button = Button::ghost(t("ending.skip")).icon_right(Icon::FastForward);
                end |= button.text_size(14.0).show(ui, place).clicked && begun;
            });
        }
        if end {
            self.time = self.plan.card();
            cx.core.sound.hush();
            cx.core.sound.stinger(Stinger::Solved);
            if let Some(shot) = &mut self.frame {
                shot.celebrate(0.0, aspect, 130);
            }
            return Go::Stay;
        }

        if listens && cx.back_pressed() {
            return Go::Back;
        }
        if let Some(name) = chosen.filter(|_| listens) {
            return match name {
                "ending:stars" => {
                    let next = cx.core.campaign.next_star(&cx.core.progress);
                    let play = next.and_then(|i| Workshop::new(cx.core, Source::Campaign(i)));
                    Go::Levels(play.map(|play| Box::new(play) as Box<dyn Screen>))
                }
                "ending:editor" => {
                    let editor = Editor::new(cx.core, None, None, false);
                    Go::Levels(Some(Box::new(editor)))
                }
                "ending:credits" => Go::Open(Box::new(Credits::after_ending())),
                "ending:again" => Go::Replace(Box::new(Ending::new(cx.core))),
                _ => Go::Levels(None),
            };
        }
        Go::Stay
    }

    fn behind(&mut self, dt: f32, core: &mut Core) {
        self.advance(dt, 16.0 / 9.0, core);
    }

    fn has_scene(&self) -> bool {
        true
    }

    fn scene(&self, models: &Models, aspect: f32, scene: &mut Scene) -> bool {
        let part = self.plan.part(self.time);
        let (shot, t) = match part {
            Part::Tour(index, time) => {
                let t = ease_in_out(time / self.plan.length) * 0.5 + 0.5 * time / self.plan.length;
                (self.tour.get(index), t)
            }
            Part::Opening(time) => (self.frame.as_ref(), time / OPENING * 0.5),
            Part::Numbers(_) | Part::Credit(_) => (self.frame.as_ref(), 0.0),
            Part::Card(time) => (self.frame.as_ref(), glide(time)),
        };
        let Some(shot) = shot else {
            scene.clear();
            return true;
        };
        let camera = shot.camera(t.clamp(0.0, 1.0), aspect, self.is_still);
        let room = vec2(shot.take.room.width, shot.take.room.height);
        let shadows = (room * 0.5, room + 4.0);
        shot.stage.scene_from(models, camera, shadows, scene);
        true
    }

    fn is_lively(&self) -> bool {
        !matches!(self.plan.part(self.time), Part::Card(time) if time > REST.0 + REST.1)
    }

    fn music(&self) -> Option<MusicState> {
        Some(MusicState {
            theme: self.theme,
            phase: MusicPhase::Solved,
            intensity: 1.0,
            progress: 1.0,
        })
    }
}

impl Ending {
    /// Below the bar at the top.
    fn skip_place(&self, ui: &Ui) -> Rect {
        let edge = if ui.is_compact() { 10.0 } else { 20.0 };
        let safe = ui.safe();
        let top = (ui.screen().y + narrow(ui) + 6.0).max(safe.y);
        let size = vec2(118.0, 44.0);
        Rect::new(safe.right() - edge - size.x, top, size.x, size.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::play_script;
    use crate::assets::GameAssets;
    use crate::game::Game;
    use crate::input::InputState;
    use crate::options::{Options, Pretend, StartScreen};
    use crate::save::{Settings, Store};
    use crate::script::Script;
    use pf_ui::Fonts;

    #[test]
    fn it_takes_as_long_as_one_likes_to_watch() {
        for scenes in 0..=6 {
            let plan = Plan::new(scenes);
            let whole = plan.card();
            assert!((10.0..=26.0).contains(&whole), "{scenes}: {whole}");
            assert!(scenes < 4 || whole > 20.0);
            // Every touch leads on, and not too many are needed.
            let (mut time, mut touches) = (0.7, 0);
            while !matches!(plan.part(time), Part::Card(_)) {
                let next = plan.skip(time);
                assert!(next > time || plan.part(time) != plan.part(time + 0.4));
                time = next.max(time + 0.35);
                touches += 1;
            }
            assert!(touches <= 2 * scenes + 8, "{scenes}: {touches}");
        }
        let plan = Plan::new(5);
        assert!(matches!(plan.part(0.0), Part::Opening(_)));
        assert!(matches!(plan.part(plan.cut(4) + 0.1), Part::Tour(4, _)));
        assert!(matches!(plan.part(plan.numbers()), Part::Numbers(_)));
        assert!(matches!(plan.part(plan.credit()), Part::Credit(_)));
    }

    #[test]
    fn numbers_end_where_they_should() {
        for count in [0, 1, 32, 960] {
            assert_eq!(counted(count, -1.0), 0);
            assert_eq!(counted(count, COUNT.2), count);
            assert_eq!(counted(count, 99.0), count);
        }
    }

    struct Film {
        game: Game,
        input: InputState,
    }

    impl Film {
        fn new(progress: Pretend, motion: bool) -> Self {
            let ui = Ui::new(Fonts::load(&GameAssets).unwrap());
            let store = Store::new(None).claim();
            let mut game = Game::new(ui, Models::build(), Settings::default(), store);
            let options = Options {
                screen: Some(StartScreen::Ending),
                progress: Some(progress),
                script: Some("test".into()),
                motion,
                ..Options::default()
            };
            game.open(&options).unwrap();
            let input = InputState::new((1280, 720), 1.0);
            Self { game, input }
        }

        fn run(&mut self, script: &str) {
            let mut script = Script::parse(script).unwrap();
            while !script.finished() {
                play_script(&mut script, &self.game, &mut self.input, false).unwrap();
                assert!(self.game.update(&self.input.take(1.0 / 60.0)));
            }
        }

        fn has(&self, name: &str) -> bool {
            self.game.locate(name).is_some()
        }
    }

    #[test]
    fn it_ends_with_the_way_to_the_missing_stars() {
        let mut film = Film::new(Pretend::Solved, true);
        film.run("wait 30");
        assert!(
            !film
                .game
                .core
                .campaign
                .is_ending_due(&film.game.core.progress)
        );
        assert!(film.has("ending:skip") && !film.has("ending:stars"));
        film.run("wait 1500");
        assert!(film.has("ending:stars") && film.has("ending:editor"));
        let core = &film.game.core;
        let missing = core.campaign.next_star(&core.progress).unwrap();
        film.run("tap ending:stars\nwait 60");
        assert_eq!(film.game.core.last_level, Some(missing));
        assert!(film.has("play") && !film.has("ending:stars"));
    }

    #[test]
    fn whoever_has_everything_is_not_sent_for_more() {
        let mut film = Film::new(Pretend::Full, false);
        film.run("wait 2");
        assert!(film.has("ending:editor") && !film.has("ending:stars"));
        film.run("tap ending:levels\nwait 5");
        assert!(film.has("chapter:1") && film.has("ending"));
        // And from there again.
        film.run("tap ending\nwait 5");
        assert!(film.has("ending:again"));
        film.run("tap ending:credits\nwait 5");
        assert!(film.has("notices") && !film.has("ending"));
        film.run("key escape\nwait 5");
        assert!(film.has("ending:again"));
    }

    #[test]
    fn it_can_be_left_at_any_time() {
        let mut film = Film::new(Pretend::Solved, true);
        film.run("wait 60\nkey escape\nwait 2");
        assert!(film.has("ending:stars"));
        film.run("wait 30\nkey escape\nwait 40");
        assert!(!film.has("ending:stars") && !film.has("ending:skip"));

        let mut film = Film::new(Pretend::Solved, true);
        film.run("wait 60\ntap 300 300\nwait 2");
        assert!(film.has("ending:skip"));
        film.run("tap ending:skip\nwait 2");
        assert!(film.has("ending:stars"));
    }

    #[test]
    fn whoever_taps_through_it_does_not_choose_by_accident() {
        let mut film = Film::new(Pretend::Solved, true);
        film.run("wait 60\nkey escape\nwait 5\nkey escape\nwait 40");
        assert!(film.has("ending:stars"));
        let mut film = Film::new(Pretend::Solved, true);
        film.run("wait 60");
        for _ in 0..60 {
            film.run("tap 640 500\nwait 6");
            if film.has("ending:stars") {
                break;
            }
        }
        film.run("tap ending:stars\nwait 40");
        assert!(film.has("ending:stars"));
        film.run("tap ending:stars\nwait 60");
        assert!(!film.has("ending:stars") && film.has("play"));
    }

    #[test]
    fn a_scene_that_is_late_is_waited_for() {
        let ui = Ui::new(Fonts::load(&GameAssets).unwrap());
        let store = Store::new(None).claim();
        let mut game = Game::new(ui, Models::build(), Settings::default(), store);
        let core = &mut game.core;
        core.is_patient = true;
        core.progress = core.campaign.pretend(Pretend::Solved, None);
        let mut ending = Ending::new(core);
        ending.collect(core);
        let mut late = std::mem::take(&mut ending.tour);
        late.reverse();
        // It never brings anything, and nobody asks it.
        ending.crew = Some(Crew::start(Vec::new()));
        for ready in 0..3 {
            assert_eq!(ending.tour.len(), ready);
            for frame in 0..600 {
                ending.advance(1.0 / 60.0, 1.8, core);
                if frame % 7 == 0 {
                    ending.skip();
                }
                if let Part::Tour(scene, _) = ending.plan.part(ending.time) {
                    assert!(scene < ready);
                }
            }
            assert!(ending.time < ending.plan.cut(ready));
            ending.tour.push(late.pop().unwrap());
        }
        ending.tour.extend(late.into_iter().rev());
        for _ in 0..600 {
            ending.advance(1.0 / 60.0, 1.8, core);
            ending.skip();
        }
        assert!(matches!(ending.plan.part(ending.time), Part::Card(_)));
    }

    #[test]
    fn builds_that_are_lost_or_damaged_do_not_matter() {
        let folder = std::env::temp_dir().join(format!("pf-ending-{}", std::process::id()));
        let ui = Ui::new(Fonts::load(&GameAssets).unwrap());
        let store = Store::new(Some(folder.clone()));
        let mut game = Game::new(ui, Models::build(), Settings::default(), store);
        let core = &mut game.core;
        core.is_patient = true;
        core.progress = core.campaign.pretend(Pretend::Full, None);
        let first = core.campaign.entries[0].clone();
        let build = first.level.solution.clone().unwrap();
        core.store.save_build(&first.id, &build);
        let mut damaged = build.clone();
        damaged.parts.iter_mut().for_each(|p| p.pos.x = 900.0);
        core.store
            .save_build(&core.campaign.entries[1].id, &damaged);
        let mut ending = Ending::new(core);
        let parts = (build.parts.len() + build.links.len()) as u32;
        assert_eq!(ending.sums.parts, parts);
        ending.collect(core);
        assert!(ending.frame.is_some() && ending.crew.is_none());
        assert_eq!(ending.tour.len(), ending.plan.scenes);
        let _ = std::fs::remove_dir_all(folder);
    }
}
