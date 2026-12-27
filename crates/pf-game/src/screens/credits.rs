//! Who and what the game is made of.

use super::ending::Ending;
use super::{header, notices, scrim};
use crate::game::{Context, Go, Screen};
use crate::i18n::{self, t, tf};
use pf_ui::{Button, Icon, Rect, ScrollArea, TextStyle, Ui};

#[derive(Default)]
pub struct Credits {
    /// Whether the ending is where the way back leads.
    after_ending: bool,
}

impl Credits {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn after_ending() -> Self {
        Self { after_ending: true }
    }
}

/// Translation key of the heading, and `(what, who and under which terms)`.
/// Names and licences read the same in every language; anything else is a key.
type Section = (&'static str, &'static [(&'static str, &'static str)]);

const SECTIONS: &[Section] = &[
    (
        "credits.game",
        &[("Pablo Medina", "Copyright 2026 Pablo Medina. MIT License.")],
    ),
    (
        "credits.music",
        &[(
            "tono",
            "Synthesiser by Marmik Shah. Copyright 2026 Marmik Shah. MIT License. \
             github.com/marmikshah/tono",
        )],
    ),
    (
        "credits.sounds",
        &[
            (
                "Impact Sounds, Interface Sounds",
                "Kenney, www.kenney.nl. CC0 1.0.",
            ),
            (
                "Oculus Audio Pack 01",
                "\"Oculus Audio Pack 01\" by Oculus VR, LLC \
                 (https://developers.meta.com/vr/downloads/package/oculus-audio-pack-1/), \
                 licensed under CC BY 4.0. Files renamed to the UCS naming convention; OGG \
                 previews transcoded from the original WAVs. Modified for Puzzle Factory. \
                 https://creativecommons.org/licenses/by/4.0/",
            ),
        ],
    ),
    (
        "credits.graphics",
        &[
            (
                "ambientCG",
                "Photographed materials by Lennart Demes, ambientcg.com. CC0 1.0.",
            ),
            ("Meshy", "credits.meshy"),
            (
                "Poly Haven",
                "Panorama \"Workshop\", polyhaven.com. CC0 1.0. Obtained from pmndrs/assets.",
            ),
        ],
    ),
    (
        "credits.fonts",
        &[
            (
                "Barlow",
                "Copyright 2017 The Barlow Project Authors. SIL Open Font License 1.1. \
                 Digits modified.",
            ),
            (
                "Alfa Slab One",
                "Copyright 2016 The Alfa Slab One Project Authors. SIL Open Font License 1.1.",
            ),
        ],
    ),
    (
        "credits.software",
        &[
            (
                "SDL 3",
                "Copyright 1997-2026 Sam Lantinga and contributors. zlib License. libsdl.org",
            ),
            (
                "Rapier",
                "2D physics by Dimforge. Apache License 2.0. rapier.rs",
            ),
            (
                "Rust",
                "The Rust Project Developers, and the authors of sdl3-rs, glam, serde, lewton, \
                 swash, image and the libraries they build on. MIT, Apache License 2.0 and \
                 similar terms.",
            ),
        ],
    ),
];

struct Styles {
    heading: TextStyle,
    name: TextStyle,
    text: TextStyle,
}

const GAP: f32 = 10.0;

fn words(text: &'static str) -> &'static str {
    if i18n::has(text) { t(text) } else { text }
}

fn entry_height(
    ui: &mut Ui,
    styles: &Styles,
    name: &str,
    text: &'static str,
    columns: (f32, f32),
) -> f32 {
    let name = ui.measure(name, &styles.name, columns.0).y;
    let text = ui.measure(words(text), &styles.text, columns.1).y;
    name.max(text) + GAP
}

impl Screen for Credits {
    fn show(&mut self, cx: &mut Context) -> Go {
        scrim(cx.ui, 0.84);
        let (back, area) = header(cx, t("credits.title"));
        let ui = &mut *cx.ui;
        let compact = ui.is_compact();
        let body = if compact { 13.0 } else { 15.0 };
        let styles = Styles {
            heading: TextStyle::new(body + 1.0).bold().color(ui.theme.accent),
            name: TextStyle::new(body + 1.0).bold().wrap().top(),
            text: TextStyle::new(body).color(ui.theme.text_dim).wrap().top(),
        };
        let version = tf("title.version", &[("version", env!("CARGO_PKG_VERSION"))]);
        let (height, gap) = if compact { (44.0, 8.0) } else { (52.0, 18.0) };
        let mut row = Rect {
            y: area.y - gap - height,
            h: height,
            ..area
        };
        let button = Button::secondary(t("notices.title")).icon(Icon::List);
        let place = row.cut_right(button.width(ui, height));
        let licences = button.show(ui, place).clicked;
        cx.core.mark("notices", place);
        row.cut_right(if compact { 8.0 } else { 12.0 });
        let earned = cx.core.campaign.is_ending_earned(&cx.core.progress);
        let mut watch = false;
        if earned && !self.after_ending {
            let button = Button::secondary(t("levels.ending")).icon(Icon::Trophy);
            let place = row.cut_right(button.width(ui, height));
            watch = button.show(ui, place).clicked;
            cx.core.mark("ending", place);
            row.cut_right(12.0);
        }
        let dim = TextStyle::new(14.0).color(ui.theme.text_faint).right();
        ui.label(row, &version, dim);
        let width = area.w.min(860.0);
        let area = Rect {
            x: area.x + (area.w - width) * 0.5,
            w: width,
            ..area
        };
        ui.panel(area);
        let area = area.inset(if compact { 14.0 } else { 24.0 });
        let left = (area.w * 0.3).min(230.0);
        let columns = (left, area.w - left - 34.0);
        let heading = body * 2.4;
        let mut content = t("credits.thanks").len().min(1) as f32 * 60.0;
        for (_, entries) in SECTIONS {
            content += heading + 14.0;
            for (name, text) in *entries {
                content += entry_height(ui, &styles, name, text, columns);
            }
        }
        ScrollArea::vertical("credits", content).show(ui, area, |ui, mut rest| {
            for (title, entries) in SECTIONS {
                ui.label(rest.cut_top(heading), t(title), styles.heading);
                for (name, text) in *entries {
                    let height = entry_height(ui, &styles, name, text, columns);
                    let mut row = rest.cut_top(height);
                    ui.label(row.cut_left(columns.0), name, styles.name);
                    row.cut_left(14.0);
                    row.w = columns.1;
                    ui.label(row, words(text), styles.text);
                }
                let line = rest.cut_top(14.0);
                ui.separator(Rect {
                    y: line.y + 4.0,
                    h: 2.0,
                    w: columns.0 + columns.1 + 14.0,
                    ..line
                });
            }
            let thanks = styles.name.centered();
            ui.label(rest.cut_top(60.0), t("credits.thanks"), thanks);
        });
        if watch {
            return Go::Open(Box::new(Ending::new(cx.core)));
        }
        match (back, licences) {
            (true, _) => Go::Back,
            (_, true) => Go::Open(Box::<notices::Notices>::default()),
            _ => Go::Stay,
        }
    }
}
