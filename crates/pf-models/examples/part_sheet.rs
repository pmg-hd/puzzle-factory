//! Renders contact sheets of the models with the real renderer, no window
//! needed.
//!
//! ```text
//! SDL_VIDEODRIVER=offscreen cargo run --release -p pf-models --example part_sheet -- [OPTION VALUE]...
//!
//! --out DIR          where the images go                    (target/part_sheet)
//! --only LIST        comma separated part ids or categories (all parts)
//! --cell PIXELS      size of one cell of the sheet          (256)
//! --yaw DEGREES      orbits the camera                      (0)
//! --flip 1           mirrors the parts
//! --angle DEGREES    turns the parts
//! --icon 1           from where the icons of the parts are seen
//! --quality NAME     low, medium or high                    (high)
//! --length METRES    length of resizable parts              (catalogue length)
//! --pose N --power N --spin N --burning 1  animation state  (at rest, 0.3 spin)
//! --theme NAME       draws a test machine in that room (or `all`) instead of parts
//! --parade NAME      lines up every part in that room, at the scale of the game
//! --size WxH         image size for `--theme`               (1280x720)
//! --view X,Y,HEIGHT  camera for `--theme`                   (whole room)
//! --time SECONDS     animation clock
//! --running 1        as in a machine that runs
//! ```

use anyhow::{Context, Result, bail};
use glam::{Mat4, Vec2, Vec3, vec2};
use pf_core::level::{Room, Theme};
use pf_core::{LinkKind, LinkView, PartId, PartKind, PartView, shape};
use pf_models::{Emit, Models, apply_theme_lighting};
use pf_render::{Quality, Renderer, Settings};
use pf_scene::assets::DirAssets;
use pf_scene::{Camera, Scene, UiFrame};
use std::collections::HashMap;
use std::path::PathBuf;

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets");

struct Options(HashMap<String, String>);

impl Options {
    fn parse() -> Result<Self> {
        let mut values = HashMap::new();
        let mut args = std::env::args().skip(1);
        while let Some(name) = args.next() {
            let name = name
                .strip_prefix("--")
                .with_context(|| format!("what is {name}?"))?;
            let value = args
                .next()
                .with_context(|| format!("--{name} needs a value"))?;
            values.insert(name.to_owned(), value);
        }
        Ok(Self(values))
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    fn number(&self, name: &str, default: f32) -> Result<f32> {
        self.text(name).map_or(Ok(default), |v| {
            v.parse().with_context(|| format!("bad --{name}"))
        })
    }
}

fn main() -> Result<()> {
    let options = Options::parse()?;
    let out = PathBuf::from(options.text("out").unwrap_or("target/part_sheet"));
    std::fs::create_dir_all(&out)?;

    let start = std::time::Instant::now();
    let models = Models::load(&DirAssets::new(ASSETS));
    let triangles: usize = models.meshes().iter().map(|m| m.indices.len() / 3).sum();
    println!(
        "{} meshes, {triangles} triangles in {:.0?}",
        models.meshes().len(),
        start.elapsed()
    );

    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let settings = Settings {
        quality: match options.text("quality") {
            None | Some("high") => Quality::High,
            Some("medium") => Quality::Medium,
            Some("low") => Quality::Low,
            Some(other) => bail!("there is no quality {other}"),
        },
        vsync: false,
        render_scale: 1.0,
    };
    let assets = DirAssets::new(ASSETS);
    let mut renderer = Renderer::headless(&video, &assets, models.meshes(), settings)?;

    let parade = options.text("parade");
    if let Some(name) = options.text("theme").or(parade) {
        let (w, h) = options
            .text("size")
            .unwrap_or("1280x720")
            .split_once('x')
            .context("bad --size")?;
        let size: (u32, u32) = (w.parse()?, h.parse()?);
        for theme in Theme::ALL {
            let id = format!("{theme:?}").to_lowercase();
            if name != "all" && name != id {
                continue;
            }
            let scene = machine(&models, theme, size, &options, parade.is_some())?;
            println!("{id}: {} instances", scene.instances.len());
            let path = out.join(format!("{id}.png"));
            renderer
                .capture(&scene, &UiFrame::default(), size.0, size.1)?
                .save(&path)?;
            println!("{}", path.display());
        }
        return Ok(());
    }

    let only: Vec<&str> = options
        .text("only")
        .map(|v| v.split(',').collect())
        .unwrap_or_default();
    let kinds: Vec<PartKind> = PartKind::all()
        .filter(|kind| {
            let def = kind.def();
            only.is_empty()
                || only
                    .iter()
                    .any(|&id| id == def.id || id == def.category.id())
        })
        .collect();
    if kinds.is_empty() {
        bail!("no such part");
    }
    let cell = options.number("cell", 256.0)? as u32;
    let columns = (kinds.len() as f32).sqrt().ceil() as u32;
    let rows = (kinds.len() as u32).div_ceil(columns);
    let mut sheet = image::RgbaImage::new(columns * cell, rows * cell);
    for (index, &kind) in kinds.iter().enumerate() {
        let scene = portrait(&models, kind, &options)?;
        let image = renderer.capture(&scene, &UiFrame::default(), cell, cell)?;
        let (x, y) = (index as u32 % columns * cell, index as u32 / columns * cell);
        image::imageops::replace(&mut sheet, &image, x.into(), y.into());
    }
    let path = out.join("parts.png");
    sheet.save(&path)?;
    println!("{}", path.display());
    Ok(())
}

/// One part in front of the workshop wall.
fn portrait(models: &Models, kind: PartKind, options: &Options) -> Result<Scene> {
    let length = options.number("length", 0.0)?;
    let size = kind.size_for(length);
    let extent = size.max_element() * 1.2 + 0.1;
    let mut camera = Camera::facing(Vec2::ZERO, extent, 0.45);
    let yaw = options.number("yaw", 0.0)?.to_radians();
    camera.eye = if options.text("icon") == Some("1") {
        let turn = Mat4::from_rotation_y(0.38) * Mat4::from_rotation_x(-0.24);
        turn.transform_point3(camera.eye)
    } else {
        Mat4::from_rotation_y(yaw).transform_point3(camera.eye)
    };
    let mut scene = Scene::new(camera);
    scene.shadow_extent = Vec2::splat(extent + 1.0);
    let time = options.number("time", 0.0)?;
    let mut out = Emit::new(&mut scene, time);
    out.running = options.text("running") == Some("1");
    // A room around the part, large enough that its frame stays out of view.
    let room = Room {
        width: 24.0,
        height: 12.0,
        ..Room::default()
    };
    let first = out.instances.len();
    models.emit_room(&room, &[], &mut out);
    for instance in &mut out.instances[first..] {
        instance.transform =
            Mat4::from_translation(Vec3::new(-13.0, -4.0, 0.0)) * instance.transform;
    }
    let mut view = part(kind, 0.0, 0.0);
    view.length = kind.extent_for(length);
    view.flip = options.text("flip") == Some("1");
    view.angle = options.number("angle", 0.0)?.to_radians();
    view.spin = options.number("spin", 0.3)?;
    view.power = options.number("power", 0.0)?;
    view.burning = options.text("burning") == Some("1");
    let rest = if kind == PartKind::Seesaw {
        shape::SEESAW_TILT
    } else {
        0.0
    };
    view.pose = options.number("pose", if view.flip { -rest } else { rest })?;
    models.emit_part(&view, &mut out);
    Ok(scene)
}

fn part(kind: PartKind, x: f32, y: f32) -> PartView {
    PartView {
        id: PartId(0),
        kind,
        pos: vec2(x, y),
        angle: 0.0,
        flip: false,
        length: kind.extent_for(0.0),
        spin: 0.0,
        power: 0.0,
        pose: 0.0,
        burning: false,
    }
}

/// Every part once, in rows.
fn parade(options: &Options) -> Result<Vec<PartView>> {
    let (power, turn) = (options.number("power", 0.0)?, options.number("spin", 0.3)?);
    let gap = 0.35;
    let mut kinds: Vec<PartKind> = PartKind::all().collect();
    kinds.sort_by(|a, b| b.def().size.y.total_cmp(&a.def().size.y));
    let mut parts = Vec::new();
    let mut top = Room::default().height - 0.2;
    while !kinds.is_empty() {
        // First-fit rows, tallest parts first.
        let (mut x, mut row) = (0.3, Vec::new());
        kinds.retain(|&kind| {
            let width = kind.def().size.x;
            let fits = x + width < Room::default().width - 0.2;
            if fits {
                row.push((kind, x + width * 0.5));
                x += width + gap;
            }
            !fits
        });
        let Some(&(first, _)) = row.first() else {
            bail!("a part is wider than the room");
        };
        let height = first.def().size.y;
        for (kind, x) in row {
            let mut view = part(kind, x, top - height + kind.def().size.y * 0.5);
            (view.power, view.spin) = (power, turn);
            view.burning = options.text("burning") == Some("1");
            view.pose = options.number("pose", 0.0)?;
            parts.push(view);
        }
        top -= height + 0.3;
    }
    Ok(parts)
}

/// A made-up machine that shows links and most structure parts in a room.
fn machine(
    models: &Models,
    theme: Theme,
    size: (u32, u32),
    options: &Options,
    all: bool,
) -> Result<Scene> {
    use PartKind::*;
    let room = Room {
        theme,
        ..Room::default()
    };
    let aspect = size.0 as f32 / size.1 as f32;
    let whole = (room.height + 1.0).max((room.width + 1.0) / aspect);
    let view = options
        .text("view")
        .map(|v| -> Result<Vec<f32>> { v.split(',').map(|n| Ok(n.parse()?)).collect() });
    let camera = match view.transpose()?.as_deref() {
        None => Camera::facing(vec2(room.width, room.height) * 0.5, whole, 0.45),
        Some(&[x, y, height]) => Camera::facing(vec2(x, y), height, 0.45),
        Some(_) => bail!("--view is X,Y,HEIGHT"),
    };
    let time = options.number("time", 0.0)?;
    let turn = options.number("spin", 0.0)?;
    let mut parts = vec![
        part(Motor, 2.0, 1.5),
        part(LargeGear, 6.0, 2.4),
        part(SmallGear, 7.35, 2.4),
        part(Conveyor, 11.0, 1.6),
        part(Outlet, 1.2, 3.4),
        part(Switch, 3.2, 3.2),
        part(Button, 8.8, 5.6),
        part(HamsterWheel, 17.5, 1.0),
        part(Generator, 15.0, 0.5),
        part(Windmill, 18.6, 6.5),
        part(Trampoline, 13.0, 0.25),
        part(Seesaw, 9.0, 7.0),
        part(WoodPlank, 3.0, 6.0),
        part(BrickWall, 5.0, 8.5),
        part(SteelBeam, 13.5, 4.6),
        part(Ramp, 17.0, 3.7),
        part(Pipe, 14.0, 9.0),
        part(PipeElbow, 15.8, 8.6),
        part(BowlingBall, 2.6, 6.55),
        part(Basketball, 7.4, 8.0),
        part(TennisBall, 10.7, 2.1),
        part(SteelBall, 13.6, 4.98),
        part(Balloon, 4.4, 5.0),
        part(Crate, 17.4, 4.6),
        part(Pulley, 2.0, 10.0),
        part(Bucket, 1.65, 8.4),
    ];
    if all {
        parts = parade(options)?;
    }
    for view in parts.iter_mut().filter(|_| !all) {
        match view.kind {
            LargeGear => view.spin = -turn,
            SmallGear => view.spin = 2.0 * turn,
            Seesaw => view.pose = 0.2,
            Balloon => view.angle = 0.05,
            WoodPlank => view.angle = -0.12,
            Motor | Conveyor | Windmill | HamsterWheel | Generator => {
                (view.spin, view.power) = (-turn, 1.0);
            }
            _ => {}
        }
    }
    let hang = |a: Vec2, b: Vec2, sag: f32| -> Vec<Vec2> {
        (0..=24)
            .map(|i| i as f32 / 24.0)
            .map(|t| a.lerp(b, t) - Vec2::Y * (sag * 4.0 * t * (1.0 - t)))
            .collect()
    };
    let link = |kind, points: Vec<Vec2>, state| LinkView {
        kind,
        points,
        radii: [0.18; 2],
        state,
    };
    let mut over_pulley = vec![vec2(1.65, 8.9), vec2(1.65, 9.9)];
    over_pulley.extend((0..=16).map(|i| {
        let a = std::f32::consts::PI * (1.0 - i as f32 / 16.0);
        vec2(2.0, 9.9) + Vec2::from_angle(a) * 0.35
    }));
    over_pulley.push(vec2(2.35, 7.6));
    let travel = -turn * shape::BELT_RADIUS;
    let links = [
        link(
            LinkKind::Belt,
            vec![vec2(2.35, 1.5), vec2(6.0, 2.4)],
            travel,
        ),
        link(
            LinkKind::Belt,
            vec![vec2(7.35, 2.4), vec2(11.0, 1.6)],
            travel,
        ),
        link(
            LinkKind::Belt,
            vec![vec2(15.35, 0.5), vec2(17.5, 1.1)],
            travel,
        ),
        link(
            LinkKind::Wire,
            hang(vec2(1.2, 3.4), vec2(3.2, 2.85), 0.35),
            1.0,
        ),
        link(
            LinkKind::Wire,
            hang(vec2(3.4, 2.85), vec2(1.5, 1.2), 0.3),
            1.0,
        ),
        link(
            LinkKind::Wire,
            hang(vec2(9.15, 5.48), vec2(14.5, 0.2), 0.6),
            0.0,
        ),
        link(LinkKind::Rope, over_pulley, 1.0),
        link(
            LinkKind::Rope,
            hang(vec2(4.42, 4.45), vec2(7.2, 6.7), 0.7),
            0.0,
        ),
    ];
    let mut scene = Scene::new(camera);
    apply_theme_lighting(theme, &mut scene);
    scene.shadow_center = vec2(room.width, room.height) * 0.5;
    scene.shadow_extent = vec2(room.width, room.height) + 2.0;
    let mut out = Emit::new(&mut scene, time);
    models.emit_room(&room, &[], &mut out);
    models.emit_parts(&parts, &mut out);
    for link in links.iter().filter(|_| !all) {
        models.emit_link(link, &mut out);
    }
    Ok(scene)
}
