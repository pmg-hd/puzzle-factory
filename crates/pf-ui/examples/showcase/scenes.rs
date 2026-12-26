//! Mock-ups of typical game screens.

use glam::{Vec2, vec2};
use pf_scene::Color;
use pf_ui::*;

pub type Scene = fn(&mut Ui, &mut State);

pub struct State {
    pub step: usize,
    tab: usize,
    category: usize,
    music: f32,
    effects: f32,
    speed: f32,
    length: f32,
    shadows: bool,
    vsync: bool,
    name: String,
    notes: String,
    search: String,
    long: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            step: 0,
            tab: 1,
            category: 2,
            music: 0.7,
            effects: 0.45,
            speed: 1.0,
            length: 3.5,
            shadows: true,
            vsync: false,
            name: "Máquina de café".into(),
            notes: "Guide the bowling ball into the basket. The motor needs power, and the \
                    seesaw starts tilted to the left.\n\nHint: a windmill also turns shafts."
                .into(),
            search: String::new(),
            long: "A very long level title that cannot possibly fit into this small field".into(),
        }
    }
}

/// Scripted input, to show hover, press and focus states.
pub fn script(name: &str, step: usize, input: &mut Input) {
    let at = |x: f32, y: f32| Some(vec2(x, y) * input.scale);
    match name {
        "widgets_720p" | "widgets_4k" => input.pointer = at(128.0, 180.0),
        "menu_1080p" => input.pointer = at(840.0, 370.0),
        "editor_720p" => input.pointer = at(1240.0, 392.0),
        // Drag a part out of the palette, then rest on the canvas.
        "drag_phone" => {
            let t = ((step as f32 - 40.0) / 20.0).clamp(0.0, 1.0);
            input.pointer = (step >= 30).then(|| vec2(2080.0, 750.0).lerp(vec2(1200.0, 480.0), t));
            input.pressed = step == 30;
            input.down = step >= 30;
        }
        "text_720p" => {
            input.pointer = at(if step < 12 { 120.0 } else { 262.0 }, 131.0);
            input.pressed = step == 10;
            input.down = (10..20).contains(&step);
            input.released = step == 20;
        }
        _ => {}
    }
}

fn pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}

pub fn widgets(ui: &mut Ui, s: &mut State) {
    let area = ui.safe().inset(20.0);
    let cols: Vec<Rect> = area.columns(3, 16.0).collect();

    let body = ui.titled_panel(cols[0], "Buttons");
    let mut col = body.column(12.0);
    ui.section(col.next(18.0), "Kinds");
    let mut row = col.next(48.0).columns(2, 12.0);
    Button::primary("Hover")
        .icon(Icon::Play)
        .show(ui, row.next().unwrap());
    Button::secondary("Secondary").show(ui, row.next().unwrap());
    let mut row = col.next(48.0).columns(2, 12.0);
    Button::danger("Delete")
        .icon(Icon::Trash)
        .show(ui, row.next().unwrap());
    Button::ghost("Ghost")
        .icon(Icon::Back)
        .show(ui, row.next().unwrap());
    let mut row = col.next(48.0).columns(2, 12.0);
    Button::primary("Disabled")
        .enabled(false)
        .show(ui, row.next().unwrap());
    Button::secondary("Selected")
        .selected(true)
        .show(ui, row.next().unwrap());
    ui.section(col.next(18.0), "Icon buttons");
    let mut row = col.next(48.0).row(10.0);
    for (icon, name) in [
        (Icon::RotateLeft, "Rotate left"),
        (Icon::RotateRight, "Rotate right"),
        (Icon::FlipHorizontal, "Flip"),
        (Icon::Copy, "Duplicate"),
    ] {
        IconButton::new(icon, name).show(ui, row.next(48.0));
    }
    IconButton::new(Icon::Trash, "Delete part")
        .kind(ButtonKind::Danger)
        .show(ui, row.next(48.0));
    IconButton::new(Icon::Grid, "Snap")
        .selected(true)
        .show(ui, row.next(48.0));
    let mut row = col.next(56.0).row(10.0);
    IconButton::new(Icon::Reset, "Reset")
        .round()
        .show(ui, row.next(56.0));
    IconButton::new(Icon::Play, "Run")
        .round()
        .kind(ButtonKind::Primary)
        .show(ui, row.next(56.0));
    IconButton::new(Icon::FastForward, "Faster")
        .round()
        .show(ui, row.next(56.0));
    IconButton::new(Icon::Undo, "Undo")
        .kind(ButtonKind::Ghost)
        .show(ui, row.next(48.0));
    IconButton::new(Icon::Redo, "Redo")
        .kind(ButtonKind::Ghost)
        .enabled(false)
        .show(ui, row.next(48.0));
    ui.section(col.next(18.0), "Key hints");
    let mut row = col.next(28.0);
    for (key, action) in [("R", "Rotate"), ("F", "Flip"), ("Space", "Run")] {
        let used = KeyHint::new(key, action).show(ui, row);
        row.cut_left(used.w + 18.0);
    }
    let bottom = col.rest();
    ui.label(
        bottom,
        "Wrapped body text keeps a comfortable line height. Kerning: AVATAR, To, Yes, Wa. \
         Accents: áéíóú ñ ü ß ç «Å» — 1 × 2 … €",
        TextStyle::new(15.0).wrap().top().color(ui.theme.text_dim),
    );

    let body = ui.titled_panel(cols[1], "Values");
    let mut col = body.column(10.0);
    Tabs::new("tabs", &mut s.tab, &["Level", "Goals", "World"])
        .icons(&[Icon::Edit, Icon::Flag, Icon::Layers])
        .show(ui, col.next(46.0));
    let text = pct(s.music);
    Slider::new("music", &mut s.music, 0.0..=1.0)
        .label("Music")
        .icon(Icon::Music)
        .value_text(text)
        .show(ui, col.next(44.0));
    let text = pct(s.effects);
    Slider::new("effects", &mut s.effects, 0.0..=1.0)
        .label("Effects")
        .icon(Icon::Volume)
        .value_text(text)
        .show(ui, col.next(44.0));
    let text = format!("{}×", s.speed);
    Slider::new("speed", &mut s.speed, 0.0..=4.0)
        .step(0.5)
        .ticks(9)
        .label("Speed")
        .icon(Icon::Clock)
        .value_text(text)
        .show(ui, col.next(50.0));
    Toggle::new("shadows", &mut s.shadows)
        .label("Soft shadows")
        .show(ui, col.next(44.0));
    Toggle::new("vsync", &mut s.vsync)
        .label("Vertical sync")
        .show(ui, col.next(44.0));
    let text = format!("{:.1} m", s.length);
    Stepper::new("length", &mut s.length, 1.0..=6.0)
        .step(0.5)
        .label("Length")
        .value_text(text)
        .show(ui, col.next(46.0));
    TextField::new("name", &mut s.name)
        .icon(Icon::Edit)
        .clearable()
        .show(ui, col.next(46.0));
    TextField::new("search", &mut s.search)
        .placeholder("Search levels")
        .icon(Icon::Search)
        .show(ui, col.next(46.0));
    ProgressBar::new(0.64).show(ui, col.next(16.0));
    let mut row = col.next(60.0).row(14.0);
    Spinner.show(ui, row.next(40.0));
    StarRating::new(2, 3).show(ui, row.next(150.0));
    let cell = row.next(100.0);
    ui.count_badge(cell.place(Anchor::Left, Vec2::splat(24.0)).center(), 7);
    ui.count_badge(cell.center(), 0);
    let center = cell.place(Anchor::Right, Vec2::splat(24.0)).center();
    let (fill, ink) = (ui.theme.info, Color::hex(0x0b1d29));
    ui.badge(center, "New", fill, ink);

    let body = ui.titled_panel(cols[2], "Parts");
    let grid = body.grid_auto(104.0, 1.14, 10.0);
    let names = [
        "Bowling Ball",
        "Wooden Plank",
        "Steel Beam",
        "Balloon",
        "Robo-Hamster Wheel",
        "Seesaw",
        "Electric Motor",
        "Magnifying Glass",
        "Counterweight",
        "Trampoline",
        "Dynamite",
        "Pulley",
        "Bucket",
        "Rocket",
        "Cannon",
    ];
    let content = grid.height(names.len()) + 8.0;
    let fade = ui.theme.panel_bottom;
    ScrollArea::vertical("parts", content)
        .fade(fade)
        .show(ui, body.expand(4.0), |ui, r| {
            let grid = r
                .inset(4.0)
                .inset_ltrb(0.0, 0.0, 6.0, 0.0)
                .grid_auto(100.0, 1.14, 10.0);
            for (i, name) in names.iter().enumerate() {
                PartCard::new(name, i as u32, i as u64)
                    .count(if i == 4 { 0 } else { (i as u32 * 7) % 5 + 1 })
                    .selected(i == 1)
                    .locked(i == 8)
                    .show(ui, grid.cell(i));
            }
        });
}

pub fn icons(ui: &mut Ui, _: &mut State) {
    let area = ui.safe().inset(20.0);
    let body = ui.titled_panel(area, "Icons");
    let grid = body.grid(14, 114.0, 6.0);
    for (i, &icon) in Icon::ALL.iter().enumerate() {
        let mut cell = grid.cell(i);
        let label = cell.cut_bottom(20.0);
        ui.well(cell, 8.0);
        let color = ui.theme.text;
        ui.paint.icon(icon, cell, 44.0, color);
        let small = cell.place(Anchor::BottomRight, Vec2::splat(22.0));
        let accent = ui.theme.accent;
        ui.paint.icon(icon, small, 16.0, accent);
        ui.label(label, icon.name(), TextStyle::new(11.5).centered().fit(0.8));
    }
}

pub fn menu(ui: &mut Ui, _: &mut State) {
    let screen = ui.safe();
    let mut left = screen.inset(56.0);
    let mut column = left.cut_left(400.0);
    let title = column.cut_top(150.0);
    let (light, dark) = (ui.theme.accent_light, ui.theme.accent_dark);
    let style = TextStyle::new(64.0)
        .display()
        .wrap()
        .shadow(Color::BLACK.alpha(0.6))
        .top();
    ui.label(
        title,
        "Puzzle\nFactory",
        style.gradient(light.mix(Color::WHITE, 0.4), dark),
    );
    column.cut_top(30.0);
    let mut col = column.column(14.0);
    Button::primary("Play")
        .icon(Icon::Play)
        .show(ui, col.next(64.0).inset_ltrb(0.0, 0.0, 80.0, 0.0));
    for (icon, name) in [
        (Icon::Wrench, "Workshop"),
        (Icon::OpenFolder, "My levels"),
        (Icon::Settings, "Settings"),
        (Icon::Exit, "Quit"),
    ] {
        Button::secondary(name)
            .icon(icon)
            .show(ui, col.next(56.0).inset_ltrb(0.0, 0.0, 80.0, 0.0));
    }

    let panel = left.cut_right(560.0);
    let body = ui.titled_panel(panel, "Campaign");
    let content = body.grid(3, 150.0, 14.0).height(12) + 12.0;
    let fade = ui.theme.panel_bottom;
    ScrollArea::vertical("levels", content)
        .fade(fade)
        .show(ui, body.expand(6.0), |ui, r| {
            level_tiles(ui, r.inset_ltrb(6.0, 6.0, 14.0, 6.0).grid(3, 150.0, 14.0));
        });
}

fn level_tiles(ui: &mut Ui, grid: Grid) {
    for i in 0..12 {
        let locked = i > 7;
        let (response, face) = ui.tile(("level", i), grid.cell(i), i == 3, !locked);
        let mut r = face.inset(10.0);
        let stars = r.cut_bottom(28.0);
        let color = if locked {
            ui.theme.text_faint
        } else {
            ui.theme.text
        };
        let number = (i + 1).to_string();
        if locked {
            ui.paint.icon(Icon::Lock, r, 34.0, color);
        } else {
            ui.label(
                r,
                &number,
                TextStyle::new(44.0).display().centered().color(color),
            );
        }
        StarRating::new(if locked { 0 } else { 3 - (i as u32 % 3) }, 3).show(ui, stars);
        ui.tooltip(
            &response,
            if locked {
                "Finish level 8 first"
            } else {
                "Best time 0:12.4"
            },
        );
    }
}

pub fn editor(ui: &mut Ui, s: &mut State) {
    let compact = ui.is_compact();
    let margin = if compact { 8.0 } else { 14.0 };
    let mut area = ui.safe().inset(margin);

    // Palette at the right.
    let mut side = area.cut_right(if compact { 190.0 } else { 252.0 });
    let run = side.cut_bottom(64.0);
    side.cut_bottom(margin);
    ui.panel(side);
    let mut inner = side.inset(10.0);
    let rail = inner.cut_left(46.0);
    inner.cut_left(8.0);
    Tabs::new(
        "category",
        &mut s.category,
        &[
            "Balls",
            "Structure",
            "Motion",
            "Power",
            "Fire",
            "Ropes",
            "Gadgets",
        ],
    )
    .icons(&[
        Icon::Target,
        Icon::Layers,
        Icon::Settings,
        Icon::Wire,
        Icon::Hint,
        Icon::Rope,
        Icon::Wrench,
    ])
    .icons_only()
    .vertical()
    .show(ui, rail);
    let columns = if compact {
        1
    } else {
        1 + usize::from(inner.w > 170.0)
    };
    let cell_h = if compact {
        92.0
    } else {
        inner.w / columns as f32 * 1.05
    };
    let names = [
        "Seesaw",
        "Conveyor Belt",
        "Small Gear",
        "Large Gear",
        "Electric Motor",
        "Robo-Hamster Wheel",
        "Windmill",
        "Generator",
    ];
    let pad = 4.0;
    let content = Rect::new(0.0, 0.0, inner.w, 0.0)
        .grid(columns, cell_h, 10.0)
        .height(names.len())
        + 2.0 * pad;
    let fade = ui.theme.panel_bottom;
    ScrollArea::vertical("palette", content)
        .fade(fade)
        .show(ui, inner, |ui, r| {
            let grid = r
                .inset(pad)
                .inset_ltrb(0.0, 0.0, 6.0, 0.0)
                .grid(columns, cell_h, 10.0);
            for (i, name) in names.iter().enumerate() {
                PartCard::new(name, 13 + i as u32, i as u64)
                    .count((i as u32 * 3) % 4 + 1)
                    .selected(i == 1)
                    .show(ui, grid.cell(i));
            }
        });
    Button::primary("Run machine")
        .icon(Icon::Play)
        .show(ui, run);

    // Goal at the top.
    let mut top = area.cut_top(56.0);
    ui.panel(top);
    ui.toasts_below(top.bottom());
    let mut r = top.cut_left(56.0);
    IconButton::new(Icon::Menu, "Menu")
        .kind(ButtonKind::Ghost)
        .show(ui, r.cut_left(56.0).inset(6.0));
    let mut tools = top.cut_right(156.0).inset_xy(6.0, 6.0).row(4.0);
    IconButton::new(Icon::Undo, "Undo")
        .kind(ButtonKind::Ghost)
        .show(ui, tools.next(44.0));
    IconButton::new(Icon::Redo, "Redo")
        .kind(ButtonKind::Ghost)
        .enabled(false)
        .show(ui, tools.next(44.0));
    IconButton::new(Icon::Hint, "Hint")
        .kind(ButtonKind::Ghost)
        .show(ui, tools.next(44.0));
    let accent = ui.theme.accent;
    let flag = top.cut_left(26.0);
    ui.paint.icon(Icon::Flag, flag, 20.0, accent);
    top.cut_left(6.0);
    let title = Rect {
        h: 26.0,
        y: top.y + 6.0,
        ..top
    };
    let goal = Rect {
        h: 20.0,
        y: top.y + 29.0,
        ..top
    };
    ui.label(
        title,
        "12. Morning Coffee",
        TextStyle::new(17.0).bold().fit(0.8),
    );
    let dim = ui.theme.text_dim;
    ui.label(
        goal,
        "Drop the bowling ball into the basket",
        TextStyle::new(14.0).color(dim).fit(0.8),
    );

    // Tools for the selected part.
    let bar = area.place(Anchor::Bottom, vec2(5.0 * 52.0 + 126.0 + 24.0, 62.0));
    ui.panel(bar);
    let mut row = bar.inset(8.0).row(6.0);
    for (icon, name) in [
        (Icon::RotateLeft, "Rotate left"),
        (Icon::RotateRight, "Rotate right"),
        (Icon::FlipHorizontal, "Flip"),
        (Icon::Copy, "Duplicate"),
    ] {
        IconButton::new(icon, name).show(ui, row.next(46.0));
    }
    let text = format!("{:.1} m", s.length);
    Stepper::new("length", &mut s.length, 1.0..=6.0)
        .step(0.5)
        .value_text(text)
        .show(ui, row.next(140.0));
    IconButton::new(Icon::Trash, "Delete")
        .kind(ButtonKind::Danger)
        .show(ui, row.next(46.0));

    if s.step == 60 && !ui.is_modal_open() && ui.drag_out().is_none() {
        ui.toast(ToastKind::Success, "Level saved");
        ui.toast(ToastKind::Warning, "The motor has no power");
    }
}

/// A part on its way from the palette to the world, as the game would draw it.
pub fn dragging(ui: &mut Ui, s: &mut State) {
    editor(ui, s);
    if let Some(drag) = ui.drag_out().copied() {
        ui.popup(|ui| {
            let ghost = Rect::from_center(drag.pos - vec2(0.0, 40.0), Vec2::splat(110.0));
            ui.paint
                .thumbnail(ghost, 13 + drag.payload as u32, Color::WHITE);
        });
    }
}

pub fn settings(ui: &mut Ui, s: &mut State) {
    editor(ui, s);
    Modal::new("settings", vec2(560.0, 520.0))
        .title("Settings")
        .show(ui, |ui, mut body| {
            let buttons = body.cut_bottom(50.0);
            body.cut_bottom(14.0);
            Tabs::new("page", &mut s.tab, &["Audio", "Graphics", "Controls"])
                .show(ui, body.cut_top(44.0));
            body.cut_top(10.0);
            let fade = ui.theme.panel_bottom;
            ScrollArea::vertical("rows", 400.0)
                .fade(fade)
                .show(ui, body, |ui, r| {
                    let mut col = r.inset_ltrb(4.0, 0.0, 14.0, 0.0).column(6.0);
                    ui.section(col.next(26.0), "Volume");
                    let text = pct(s.music);
                    Slider::new("music", &mut s.music, 0.0..=1.0)
                        .label("Music")
                        .value_text(text)
                        .show(ui, col.next(46.0));
                    let text = pct(s.effects);
                    Slider::new("effects", &mut s.effects, 0.0..=1.0)
                        .label("Effects")
                        .value_text(text)
                        .show(ui, col.next(46.0));
                    ui.section(col.next(26.0), "Quality");
                    Toggle::new("shadows", &mut s.shadows)
                        .label("Soft shadows")
                        .show(ui, col.next(46.0));
                    Toggle::new("vsync", &mut s.vsync)
                        .label("Vertical sync")
                        .show(ui, col.next(46.0));
                    let mut zero = 1.0;
                    Stepper::new("quality", &mut zero, 0.0..=2.0)
                        .icons(Icon::ArrowLeft, Icon::ArrowRight)
                        .value_text("Medium")
                        .label("Texture quality")
                        .show(ui, col.next(46.0));
                });
            let mut row = buttons.columns(2, 12.0);
            Button::secondary("Restore defaults").show(ui, row.next().unwrap());
            Button::primary("Done")
                .icon(Icon::Check)
                .show(ui, row.next().unwrap());
        });
}

pub fn result(ui: &mut Ui, s: &mut State) {
    editor(ui, s);
    Modal::new("result", vec2(460.0, 400.0))
        .dismissable(false)
        .show(ui, |ui, mut body| {
            let accent = ui.theme.accent_light;
            let style = TextStyle::new(38.0)
                .display()
                .centered()
                .gradient(Color::hex(0xfff0cf), accent);
            ui.label(body.cut_top(50.0), "It works!", style);
            let dim = ui.theme.text_dim;
            ui.label(
                body.cut_top(26.0),
                "Morning Coffee",
                TextStyle::new(16.0).centered().color(dim),
            );
            StarRating::new(2, 3).show(ui, body.cut_top(110.0));
            let mut stats = body.cut_top(64.0).columns(3, 10.0);
            for (value, label) in [("7", "Parts used"), ("0:12.4", "Time"), ("+250", "Points")] {
                let cell = stats.next().unwrap();
                ui.well(cell, 8.0);
                let mut r = cell.inset_xy(4.0, 7.0);
                ui.label(
                    r.cut_top(28.0),
                    value,
                    TextStyle::new(21.0).bold().centered().tabular(),
                );
                ui.label(r, label, TextStyle::new(12.5).centered().color(dim));
            }
            let mut row = body.cut_bottom(52.0).row(10.0);
            IconButton::new(Icon::Home, "Levels").show(ui, row.next(52.0));
            IconButton::new(Icon::Reset, "Try again").show(ui, row.next(52.0));
            let rest = row.rest();
            Button::primary("Next level")
                .icon_right(Icon::ArrowRight)
                .show(ui, rest);
        });
}

pub fn text(ui: &mut Ui, s: &mut State) {
    let area = ui.safe().inset(20.0);
    let cols: Vec<Rect> = area.columns(2, 16.0).collect();
    let body = ui.titled_panel(cols[0], "Text input");
    let mut col = body.column(12.0);
    ui.section(col.next(18.0), "Selection with the mouse");
    TextField::new("name", &mut s.name)
        .icon(Icon::Edit)
        .clearable()
        .show(ui, col.next(48.0));
    ui.section(col.next(18.0), "Text longer than the field");
    TextField::new("long", &mut s.long).show(ui, col.next(48.0).inset_ltrb(0.0, 0.0, 200.0, 0.0));
    ui.section(col.next(18.0), "Multiple lines");
    TextArea::new("notes", &mut s.notes).show(ui, col.next(190.0));

    let body = ui.titled_panel(cols[1], "Typography");
    let mut col = body.column(8.0);
    let sample = "The quick brown fox jumps over 13 lazy dogs";
    for size in [12.0, 13.0, 14.0, 16.0, 18.0, 22.0] {
        ui.label(col.next(size * 1.6), sample, TextStyle::new(size));
    }
    for size in [14.0, 18.0, 24.0] {
        ui.label(col.next(size * 1.6), sample, TextStyle::new(size).bold());
    }
    for size in [22.0, 40.0, 60.0] {
        ui.label(
            col.next(size * 1.3),
            "Morning Coffee",
            TextStyle::new(size).display(),
        );
    }
    let c = col.next(70.0);
    let accent = ui.theme.accent;
    let mid = c.center();
    ui.paint
        .arc(vec2(c.x + 40.0, mid.y), 28.0, -2.3, 1.2, 5.0, accent);
    ui.paint.ring(vec2(c.x + 120.0, mid.y), 28.0, 3.0, accent);
    ui.paint.circle(vec2(c.x + 200.0, mid.y), 28.0, accent);
    let points = [
        vec2(260.0, 50.0),
        vec2(300.0, 10.0),
        vec2(340.0, 50.0),
        vec2(380.0, 10.0),
    ];
    ui.paint
        .polyline(&points.map(|p| p + c.min()), false, 4.0, accent);
}
