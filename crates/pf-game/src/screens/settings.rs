//! Settings, on top of whatever is open.

use super::dialog_size;
use crate::game::{Context, Go, Screen};
use crate::graphics;
use crate::i18n::{self, Lang, t, tf};
use crate::pace::FrameRate;
use crate::save::Detail;
use crate::window::ANDROID;
use glam::vec2;
use pf_ui::{Button, Icon, Modal, Rect, ScrollArea, Slider, Tabs, TextStyle, Toggle, Ui};

#[derive(Default)]
pub struct SettingsScreen {
    tab: usize,
    /// The size of the interface while its slider is being dragged; changing
    /// it right away would move the slider away from the pointer.
    ui_scale: Option<f32>,
}

impl SettingsScreen {
    pub fn new() -> Self {
        Self::default()
    }
}

const RATES: [FrameRate; 4] = [
    FrameRate::Automatic,
    FrameRate::Thirty,
    FrameRate::Sixty,
    FrameRate::Maximum,
];

const ROW: f32 = 46.0;
/// Height of the explanation below the quality.
const NOTE: f32 = 36.0;

fn percent(value: f32) -> String {
    format!("{:.0} %", value * 100.0)
}

/// A label with one of several choices next to it.
fn choice(ui: &mut Ui, rect: Rect, key: &str, names: &[&str], selected: usize) -> Option<usize> {
    let mut rect = rect.inset_xy(0.0, 4.0);
    let label = rect.cut_left(rect.w * 0.36);
    ui.label(label, t(key), TextStyle::new(16.0));
    let mut now = selected;
    Tabs::new(key, &mut now, names).show(ui, rect);
    (now != selected).then_some(now)
}

impl Screen for SettingsScreen {
    fn show(&mut self, cx: &mut Context) -> Go {
        let size = dialog_size(cx.ui, vec2(620.0, 540.0));
        let core = &mut *cx.core;
        let automatic = core.automatic.level();
        let before = core.settings.clone();
        let down = cx.frame.ui.down;
        let mut close = false;
        let mut marks = Vec::new();
        let response = Modal::new("settings", size)
            .title(t("settings.title"))
            .dismissable(true)
            .show(cx.ui, |ui, mut area| {
                let compact = ui.is_compact();
                let tabs = area.cut_top(if compact { 38.0 } else { 42.0 });
                let names = [
                    t("settings.general"),
                    t("settings.sound"),
                    t("settings.graphics"),
                ];
                Tabs::new("settings tabs", &mut self.tab, &names)
                    .icons(&[Icon::User, Icon::Volume, Icon::Eye])
                    .show(ui, tabs);
                for (index, rect) in tabs.columns(3, 0.0).enumerate() {
                    marks.push((["tab:general", "tab:sound", "tab:graphics"][index], rect));
                }
                let mut foot = area.cut_bottom(if compact { 44.0 } else { 52.0 });
                foot.cut_top(6.0);
                let done = foot.place(pf_ui::Anchor::Bottom, vec2(200.0, foot.h));
                marks.push(("done", done));
                close = Button::primary(t("common.done")).show(ui, done).clicked;
                area.cut_top(12.0);
                area.cut_bottom(8.0);
                let s = &mut core.settings;
                let rows = match self.tab {
                    0 => 3 + usize::from(!ANDROID),
                    1 => 3,
                    // The display sets the pace of a phone anyway.
                    _ => 4 + usize::from(!ANDROID),
                };
                let note = if self.tab == 2 { NOTE + 8.0 } else { 0.0 };
                let content = rows as f32 * (ROW + 8.0) + note;
                let key = ("settings", self.tab);
                ScrollArea::vertical(key, content).show(ui, area, |ui, content| {
                    let mut rows = content.inset_xy(4.0, 0.0).column(8.0);
                    match self.tab {
                        0 => {
                            let all = [Lang::En, Lang::Es];
                            let names = all.map(Lang::native_name);
                            let now = all.iter().position(|l| *l == i18n::current());
                            let row = rows.next(ROW);
                            let picked =
                                choice(ui, row, "settings.language", &names, now.unwrap_or(0));
                            if let Some(index) = picked {
                                s.language = Some(all[index]);
                                i18n::set(all[index]);
                            }
                            let mut size = self.ui_scale.unwrap_or(s.ui_scale);
                            let text = percent(size);
                            Slider::new("ui scale", &mut size, 0.8..=1.4)
                                .label(t("settings.ui_scale"))
                                .step(0.05)
                                .value_text(text)
                                .show(ui, rows.next(ROW));
                            self.ui_scale = Some(size);
                            if !down {
                                s.ui_scale = size;
                                self.ui_scale = None;
                            }
                            let row = rows.next(ROW);
                            marks.push(("reduce-motion", row));
                            Toggle::new("reduce motion", &mut s.reduce_motion)
                                .label(t("settings.reduce_motion"))
                                .show(ui, row);
                            if !ANDROID {
                                Toggle::new("fullscreen", &mut s.fullscreen)
                                    .label(t("settings.fullscreen"))
                                    .show(ui, rows.next(ROW));
                            }
                        }
                        1 => {
                            for (id, icon, value) in [
                                ("settings.master", Icon::Volume, &mut s.master),
                                ("settings.music", Icon::Music, &mut s.music),
                                ("settings.effects", Icon::Settings, &mut s.effects),
                            ] {
                                let text = percent(*value);
                                Slider::new(id, value, 0.0..=1.0)
                                    .label(t(id))
                                    .icon(icon)
                                    .step(0.05)
                                    .value_text(text)
                                    .show(ui, rows.next(ROW));
                            }
                        }
                        _ => {
                            let all =
                                [Detail::Automatic, Detail::Low, Detail::Medium, Detail::High];
                            let names = [
                                t("settings.quality_automatic"),
                                t("settings.quality_low"),
                                t("settings.quality_medium"),
                                t("settings.quality_high"),
                            ];
                            let now = all.iter().position(|q| *q == s.quality);
                            let row = rows.next(ROW);
                            if let Some(index) =
                                choice(ui, row, "settings.quality", &names, now.unwrap_or(0))
                            {
                                s.quality = all[index];
                            }
                            let note = match (s.quality, automatic) {
                                (Detail::Automatic, level) => {
                                    let name = graphics::name(s, level);
                                    tf("settings.quality_now", &[("quality", t(name))])
                                }
                                _ => t("settings.quality_fixed").to_owned(),
                            };
                            let mut row = rows.next(NOTE);
                            row.cut_left(row.w * 0.36);
                            let dim = TextStyle::new(13.0).color(ui.theme.text_dim);
                            ui.label(row, &note, dim.wrap().top());
                            let text = percent(s.render_scale);
                            Slider::new("render scale", &mut s.render_scale, 0.5..=1.0)
                                .label(t("settings.render_scale"))
                                .step(0.05)
                                .value_text(text)
                                .show(ui, rows.next(ROW));
                            let names = [
                                t("settings.frame_rate_automatic"),
                                "30",
                                "60",
                                t("settings.frame_rate_maximum"),
                            ];
                            let now = RATES.iter().position(|r| *r == s.frame_rate);
                            // On a PC automatic is the maximum.
                            let count = if ANDROID {
                                RATES.len()
                            } else {
                                RATES.len() - 1
                            };
                            let now = now.filter(|n| *n < count).unwrap_or(0);
                            let row = rows.next(ROW);
                            if let Some(index) =
                                choice(ui, row, "settings.frame_rate", &names[..count], now)
                            {
                                s.frame_rate = RATES[index];
                            }
                            if !ANDROID {
                                Toggle::new("vsync", &mut s.vsync)
                                    .label(t("settings.vsync"))
                                    .show(ui, rows.next(ROW));
                            }
                            let row = rows.next(ROW);
                            marks.push(("performance", row));
                            Toggle::new("performance", &mut s.show_performance)
                                .label(t("settings.performance"))
                                .show(ui, row);
                        }
                    }
                });
            });
        let settings = &cx.core.settings;
        if settings.volumes() != before.volumes() {
            cx.core.sound.set_volumes(settings);
        }
        for (name, rect) in marks {
            cx.core.mark(name, rect);
        }
        if close || response.dismissed || cx.back_pressed() {
            cx.core.store.save_settings(&cx.core.settings);
            return Go::Back;
        }
        Go::Stay
    }
}
