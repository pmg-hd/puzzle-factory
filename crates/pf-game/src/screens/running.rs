//! What the side panel shows while a machine runs.

use crate::game::Context;
use crate::i18n::t;
use crate::runner::Runner;
use crate::words;
use glam::{Vec2, vec2};
use pf_core::sim::GoalProgress;
use pf_core::{Goal, Machine};
use pf_scene::Color;
use pf_ui::{Button, Icon, Rect, ScrollArea, Spring, TextStyle};

/// Goals and speed. `quiet` tells that nothing happens any more.
pub fn panel(
    cx: &mut Context,
    mut area: Rect,
    run: &Runner,
    (goals, machine): (&[Goal], &Machine),
    speed: &mut f32,
    quiet: bool,
) {
    let ui = &mut *cx.ui;
    let compact = ui.is_compact();
    let mut speeds = area.cut_bottom(if compact { 44.0 } else { 46.0 });
    area.cut_bottom(10.0);
    let label = speeds.cut_left(if compact { 32.0 } else { 38.0 });
    let dim = ui.theme.text_dim;
    ui.paint.icon(Icon::FastForward, label, 22.0, dim);
    for (rect, value) in speeds.columns(3, 6.0).zip([1.0, 2.0, 4.0]) {
        let text = format!("{value}x");
        let button = Button::secondary(&text)
            .id(ui.id(("speed", value as u32)))
            .selected(*speed == value);
        if button.show(ui, rect).clicked {
            *speed = value;
        }
        cx.core.mark(format!("speed:{value}"), rect);
    }
    ui.section(area.cut_top(24.0), t("workshop.goals"));
    area.cut_top(8.0);
    if quiet {
        let note = area.cut_bottom(if compact { 58.0 } else { 70.0 });
        let style = TextStyle::new(13.0).color(ui.theme.warning);
        ui.label(note, t("workshop.still"), style.wrap().centered());
    }
    let style = TextStyle::new(if compact { 13.0 } else { 14.5 }).wrap();
    if goals.is_empty() {
        let style = style.color(ui.theme.text_dim).top();
        ui.label(area, t("goals.none"), style);
        return;
    }
    let goals: Vec<(String, GoalProgress)> = goals
        .iter()
        .zip(run.goals())
        .map(|(goal, progress)| {
            let mut text = words::goal(goal, machine);
            if let Goal::Collect { count, .. } = goal {
                text = format!("{text} ({}/{count})", progress.count.min(*count));
            }
            (text, *progress)
        })
        .collect();
    let width = area.w - 34.0;
    let heights: Vec<f32> = goals
        .iter()
        .map(|(text, _)| ui.measure(text, &style, width).y.max(26.0) + 10.0)
        .collect();
    let content = heights.iter().sum();
    ScrollArea::vertical("goals", content).show(ui, area, |ui, mut rest| {
        let list = ui.id("list");
        for (index, ((text, progress), height)) in goals.iter().zip(&heights).enumerate() {
            let mut row = rest.cut_top(*height);
            row.cut_bottom(10.0);
            let id = ui.id(("goal", index));
            let done = ui.spring(id, 0, f32::from(progress.met), Spring::BOUNCY);
            ui.stagger(list, 2 * index, vec2(24.0, 0.0), |ui| {
                let mark = row.cut_left(26.0);
                let center = vec2(mark.center().x, mark.center().y);
                let (faint, success) = (ui.theme.text_faint, ui.theme.success);
                ui.paint.ring(center, 11.0, 2.0, faint);
                if done > 0.01 {
                    ui.placed(Vec2::ZERO, center, done, |ui| {
                        ui.paint.circle(center, 12.0, success);
                        let check = Rect::from_center(center, Vec2::splat(24.0));
                        ui.paint.icon(Icon::Check, check, 17.0, Color::WHITE);
                    });
                }
                row.cut_left(8.0);
                let color = if progress.met { success } else { ui.theme.text };
                ui.label(row, text, style.color(color));
            });
        }
    });
}
