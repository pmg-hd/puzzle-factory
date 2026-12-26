//! Start-up, main loop and shutdown.

use crate::assets::GameAssets;
use crate::game::Game;
use crate::graphics::{self, Automatic, FrameTime, Level, Measured};
use crate::i18n::{self, t};
use crate::input::{Frame, InputState};
use crate::journal;
use crate::options;
pub use crate::options::Options;
use crate::pictures;
use crate::save::{Detail, Settings, Store};
use crate::script::{Action, Place, Script};
use crate::sound::Output;
use crate::window::{ANDROID, Pace, Window, frame_limit, wants_fullscreen};
use anyhow::{Context as _, Result, anyhow};
use glam::vec2;
use pf_models::Models;
use pf_render::{Gpu, Renderer, Splash};
use pf_scene::Color;
use pf_ui::{ClipboardRequest, Fonts, Input, Insets, ProgressBar, Rect, TextStyle, Ui};
use sdl3::event::{Event, WindowEvent};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

const TITLE: &str = "Puzzle Factory";
/// The game keeps up with this frame time; slower ones slow it down.
const LONGEST_FRAME: f32 = 0.1;
/// Failed frames in a row after which the graphics driver is given up.
const HOPELESS: u32 = 400;

static AWAY: AtomicBool = AtomicBool::new(false);
static TIMES_AWAY: AtomicU32 = AtomicU32::new(0);

/// SDL tells this only to watchers, never through the event queue. The next
/// poll after it blocks until the player returns.
fn watch_for_leaving(event: Event) {
    match event {
        Event::AppWillEnterBackground { .. } => {
            AWAY.store(true, Relaxed);
            TIMES_AWAY.fetch_add(1, Relaxed);
        }
        Event::AppDidEnterForeground { .. } => AWAY.store(false, Relaxed),
        _ => {}
    }
}

/// Reports an error that ends the game.
pub fn fatal(message: &str) {
    log::error!("fatal: {message}");
    // Nobody is there to close the message of an automated run.
    if options::is_unattended(std::env::args_os()) {
        return;
    }
    let flag = sdl3::messagebox::MessageBoxFlag::ERROR;
    let _ = sdl3::messagebox::show_simple_message_box(flag, TITLE, message, None);
}

pub fn run(options: Options) -> Result<(), String> {
    journal::open(options.shot.is_none() && !ANDROID);
    let result = if options.shot.is_some() {
        headless(&options)
    } else {
        windowed(&options)
    };
    result.map_err(|e| format!("{e:#}"))
}

/// Settings of the player, with what the command line says on top.
fn settings(options: &Options, store: &Store) -> Settings {
    let mut settings = store.settings();
    let players = settings.clone();
    if let Some(quality) = options.quality {
        settings.quality = quality.into();
    }
    // A size asks for a window.
    if let Some(on) = options.fullscreen.or(options.size.map(|_| false)) {
        settings.fullscreen = on;
    }
    if options.lang.is_some() {
        settings.language = options.lang;
    }
    if settings != players {
        store.use_settings(&settings);
    }
    let shot = options.shot.is_some();
    let detected = || if shot { i18n::Lang::En } else { i18n::detect() };
    i18n::set(settings.language.unwrap_or_else(detected));
    settings
}

fn read_script(options: &Options) -> Result<Script> {
    let Some(path) = &options.script else {
        return Ok(Script::default());
    };
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    Script::parse(&text).map_err(|e| anyhow!(e))
}

/// Performs one frame of a script. Returns the pictures to take after it.
pub(crate) fn play_script(
    script: &mut Script,
    game: &Game,
    input: &mut InputState,
    touch: bool,
) -> Result<Vec<std::path::PathBuf>> {
    let scale = game.ui.scale();
    let actions = script
        .frame(|place| {
            let logical = match place {
                Place::Pixels(p) => return Some(*p),
                Place::World(p) => game.locate_world(*p),
                Place::Control(name) => game.locate(name),
            };
            logical.map(|p| p * scale)
        })
        .map_err(|e| anyhow!(e))?;
    let mut shots = Vec::new();
    for action in actions {
        match &action {
            Action::Shot(path) => shots.push(path.clone()),
            action => input.act(action, touch),
        }
    }
    Ok(shots)
}

/// Runs without a window and saves pictures. Needs no display.
fn headless(options: &Options) -> Result<()> {
    let start = Instant::now();
    // Nothing of the player is touched unless a folder is named.
    let store = Store::new(options.data.clone()).claim();
    let settings = settings(options, &store);
    if std::env::var_os("SDL_VIDEODRIVER").is_none()
        && std::env::var_os("SDL_VIDEO_DRIVER").is_none()
    {
        sdl3::hint::set("SDL_VIDEO_DRIVER", "offscreen");
    }
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let models = Models::load(&GameAssets);
    // The same on every machine: nothing is measured.
    let graphics = graphics::render(&settings, Level::usual());
    let mut renderer = Renderer::headless(&video, &GameAssets, models.meshes(), graphics)?;
    pictures::render_icons(&mut renderer, &models)?;
    let size = options.size.unwrap_or((1280, 720));
    let mut input = InputState::new(size, 1.0);
    let screen = vec2(size.0 as f32, size.1 as f32);
    input.ui().scale = options
        .scale
        .unwrap_or_else(|| pf_ui::ui_scale(screen, 1.0) * settings.ui_scale);
    input.ui().is_touch = options.touch;
    input.ui().safe_area = options.insets.unwrap_or_default();
    let ui = Ui::new(Fonts::load(&GameAssets)?);
    let mut game = Game::new(ui, models, settings, store);
    game.open(options).map_err(|e| anyhow!(e))?;
    log::info!("loaded in {} ms", start.elapsed().as_millis());

    if let Some(file) = &options.file {
        game.receive(file);
    }

    let mut script = read_script(options)?;
    let mut clipboard = String::new();
    let shoot = |game: &mut Game, renderer: &mut Renderer, path: &Path| -> Result<()> {
        let scene = game.scene(size.0 as f32 / size.1 as f32);
        let image = renderer.capture(&scene, game.ui.output(), size.0, size.1)?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        image
            .save(path)
            .with_context(|| path.display().to_string())?;
        log::info!("saved {}", path.display());
        Ok(())
    };
    let wanted = options.frames.unwrap_or(60);
    let mut frames = 0;
    loop {
        let shots = play_script(&mut script, &game, &mut input, options.touch)?;
        let frame = input.take(1.0 / 60.0);
        let going_on = game.update(&frame);
        for request in game.ui.drain_clipboard() {
            match request {
                ClipboardRequest::Copy(text) => clipboard = text,
                ClipboardRequest::Paste => input.ui().paste = Some(clipboard.clone()),
            }
        }
        // Uploads new glyphs; there is no window to show the scene in.
        let scene = game.scene(1.0);
        renderer.render(&scene, game.ui.output())?;
        game.render_pictures(&mut renderer)?;
        for path in shots {
            shoot(&mut game, &mut renderer, &path)?;
        }
        frames += 1;
        // Fades and thumbnails would make pictures differ from run to run.
        let waiting = !game.is_settled() && frames < wanted + 200;
        if !going_on || (frames >= wanted && script.finished() && !waiting) {
            break;
        }
    }
    if let Some(path) = &options.shot {
        shoot(&mut game, &mut renderer, path)?;
    }
    Ok(())
}

/// Shows progress while the game loads, so that the window never seems dead.
struct Loading {
    ui: Ui,
    scale: f32,
    drawn: Option<Instant>,
}

impl Loading {
    fn draw(&mut self, splash: &mut Splash, size: (u32, u32), safe_area: Insets) {
        // The screen does not need more, and each picture costs a little.
        const EVERY: Duration = Duration::from_millis(30);
        if self.drawn.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        self.drawn = Some(Instant::now());
        self.ui.begin(&Input {
            screen: vec2(size.0 as f32, size.1 as f32),
            scale: self.scale,
            safe_area,
            ..Input::default()
        });
        let ui = &mut self.ui;
        let screen = ui.screen();
        let (top, bottom) = (Color::hex(0x2a221c), Color::hex(0x0f0c0a));
        ui.paint.gradient(screen, 0.0, top, bottom);
        let middle = screen.center();
        let style = TextStyle::new(46.0)
            .display()
            .centered()
            .gradient(ui.theme.accent_light, ui.theme.accent);
        let title = Rect::from_center(middle - vec2(0.0, 34.0), vec2(screen.w, 60.0));
        ui.label(title, TITLE, style);
        let bar = Rect::from_center(middle + vec2(0.0, 30.0), vec2(280.0, 10.0));
        ProgressBar::new(splash.progress).show(ui, bar);
        let below = bar.translate(vec2(0.0, 26.0)).expand(10.0);
        let dim = TextStyle::new(14.0).color(ui.theme.text_dim).centered();
        ui.label(below, t("loading.text"), dim);
        self.ui.end();
        if let Err(error) = splash.draw(self.ui.output()) {
            log::warn!("splash: {error:#}");
        }
    }
}

fn safe_area(window: &sdl3::video::Window) -> Insets {
    let (width, height) = window.size();
    let density = window.pixel_density().max(0.1);
    let Ok(safe) = window.safe_area() else {
        return Insets::default();
    };
    let side = |points: i32| points.max(0) as f32 * density;
    Insets {
        left: side(safe.x()),
        top: side(safe.y()),
        right: side(width as i32 - safe.x() - safe.width() as i32),
        bottom: side(height as i32 - safe.y() - safe.height() as i32),
    }
}

/// Pixels per point of the system: what it considers readable.
fn density(window: &sdl3::video::Window) -> f32 {
    let scale = window.display_scale();
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

fn windowed(options: &Options) -> Result<()> {
    let start = Instant::now();
    log::info!("{TITLE} {}", env!("CARGO_PKG_VERSION"));
    let store = Store::new(options.data.clone().or_else(journal::folder)).claim();
    let settings = settings(options, &store);
    // SDL overrides the orientation of the Android manifest: without this, a
    // resizable window follows the phone into portrait.
    sdl3::hint::set("SDL_ORIENTATIONS", "LandscapeLeft LandscapeRight");
    sdl3::hint::set("SDL_VIDEO_MINIMIZE_ON_FOCUS_LOSS", "0");
    // Fingers are handled as such and must not arrive twice.
    sdl3::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0");
    // The back button reaches the game instead of ending it.
    sdl3::hint::set("SDL_ANDROID_TRAP_BACK_BUTTON", "1");
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let mut window = Window::open(
        &video,
        TITLE,
        ANDROID || settings.fullscreen,
        settings.window,
        options.size,
    )
    .map_err(|e| anyhow!(e))?;
    // SDL forgets its watchers when the last user of the event system goes
    // away: this one stays.
    let event_system = sdl.event()?;
    let watch = event_system.add_event_watch(watch_for_leaving);
    let mut events = sdl.event_pump()?;

    let interface = |window: &Window, own: f32| {
        let (w, h) = window.sdl.size_in_pixels();
        let auto = pf_ui::ui_scale(vec2(w as f32, h as f32), density(&window.sdl));
        options.scale.unwrap_or(auto * own)
    };

    // Models first: the renderer needs them, and other cores are idle anyway.
    let building = std::thread::Builder::new()
        .name("models".into())
        .stack_size(8 << 20)
        .spawn(|| Models::load(&GameAssets))?;
    let mut loading = Loading {
        ui: Ui::new(Fonts::load(&GameAssets)?),
        scale: interface(&window, settings.ui_scale),
        drawn: None,
    };
    let mut quit = false;
    let mut focused = true;
    let mut pump = |events: &mut sdl3::EventPump| {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } => quit = true,
                Event::Window { win_event, .. } => match win_event {
                    WindowEvent::FocusLost => focused = false,
                    WindowEvent::FocusGained => focused = true,
                    _ => {}
                },
                _ => {}
            }
        }
        if quit && !ANDROID {
            // Nothing is left to save.
            std::process::exit(0);
        }
    };
    while !building.is_finished() {
        pump(&mut events);
        std::thread::sleep(Duration::from_millis(5));
    }
    let models = building
        .join()
        .map_err(|_| anyhow!("the models could not be built"))?;
    log::info!("models after {} ms", start.elapsed().as_millis());
    let mut renderer = Renderer::with_progress(
        &video,
        &window.sdl,
        &GameAssets,
        models.meshes(),
        &|gpu| {
            let automatic = Automatic::on(gpu, settings.measured.as_ref());
            graphics::render(&settings, automatic.level())
        },
        &mut |splash| {
            pump(&mut events);
            if !AWAY.load(Relaxed) {
                loading.draw(splash, window.sdl.size_in_pixels(), safe_area(&window.sdl));
            }
        },
    )?;
    log::info!(
        "{} renderer after {} ms",
        renderer.driver_name(),
        start.elapsed().as_millis()
    );
    pictures::render_icons(&mut renderer, &models)?;
    let automatic = Automatic::on(renderer.gpu(), settings.measured.as_ref());
    let mut game = Game::new(loading.ui, models, settings, store);
    game.core.automatic = automatic;
    // Stays open without a device, to hear of one that is connected later.
    let audio = sdl
        .audio()
        .inspect_err(|error| log::warn!("no sound: {error}"))
        .ok();
    let mut output = audio.as_ref().and_then(|a| open_sound(a, &mut game));
    game.open(options).map_err(|e| anyhow!(e))?;
    if let Some(file) = &options.file {
        game.receive(file);
    }
    let mut script = read_script(options)?;
    let mut input = InputState::new(window.sdl.size_in_pixels(), window.sdl.pixel_density());
    input.ui().is_touch = options.touch || ANDROID;
    log::info!("loaded in {} ms", start.elapsed().as_millis());
    log::info!(
        "{} x {} pixels, interface at {:.2}",
        window.sdl.size_in_pixels().0,
        window.sdl.size_in_pixels().1,
        interface(&window, game.core.settings.ui_scale)
    );

    let started = Instant::now();
    let mut last = Instant::now();
    let mut pace = Pace::default();
    let mut refresh = window.refresh_rate();
    let (mut frames, mut failures) = (0u32, 0u32);
    let mut applied = game.core.settings.clone();
    let mut graphics = graphics::render(&applied, game.core.automatic.level());
    let mut active = true;
    // Frame after which the picture is certainly back on the screen.
    let mut returned = None;
    let mut times_away = TIMES_AWAY.load(Relaxed);
    let mut typing = false;
    // Whether the window was closed although not everything could be saved.
    let mut warned = false;
    // Whether the last frame did not reach the graphics card, and with it the
    // letters that were new. The ones of the loading screen may be missing.
    let mut undrawn = true;
    // Seconds that the last frame took before it was drawn.
    let mut busy = 0.0;
    'main: loop {
        // Waiting comes first, so that the frame shows the latest input.
        pace.wait(frame_limit(applied.vsync, refresh, focused || ANDROID));
        for event in events.poll_iter() {
            match &event {
                // Android also ends a game that waits in the background; that
                // one was saved on leaving.
                Event::Quit { .. } => {
                    if ANDROID || game.save_for_closing() || warned {
                        break 'main;
                    }
                    warned = true;
                }
                Event::AudioDeviceAdded {
                    iscapture: false, ..
                } if output.is_none() => {
                    output = audio.as_ref().and_then(|a| open_sound(a, &mut game));
                }
                Event::KeyDown {
                    keycode,
                    keymod,
                    repeat,
                    ..
                } if !ANDROID && wants_fullscreen(*keycode, *keymod) => {
                    if !repeat {
                        let on = &mut game.core.settings.fullscreen;
                        *on = !*on;
                    }
                    continue;
                }
                Event::Window { win_event, .. } => match win_event {
                    WindowEvent::PixelSizeChanged(w, h) => input.resize(
                        ((*w).max(1) as u32, (*h).max(1) as u32),
                        window.sdl.pixel_density(),
                    ),
                    WindowEvent::FocusLost => {
                        focused = false;
                        input.release_all();
                    }
                    WindowEvent::FocusGained => focused = true,
                    WindowEvent::DisplayChanged(_)
                    | WindowEvent::Restored
                    | WindowEvent::EnterFullscreen
                    | WindowEvent::LeaveFullscreen => window.check_soon(),
                    _ => {}
                },
                Event::Display { .. } => window.check_soon(),
                Event::DropFile { filename, .. } => game.receive(Path::new(filename)),
                _ => {}
            }
            input.event(&event);
        }
        if times_away != TIMES_AWAY.load(Relaxed) {
            // From here on Android may end the process without telling:
            // whatever matters is saved now.
            times_away = TIMES_AWAY.load(Relaxed);
            active = false;
            game.save();
            input.release_all();
            if let Some(output) = &output {
                output.suspend(true);
            }
            log::info!("left after {frames} frames");
        }
        if !active {
            if AWAY.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            active = true;
            if let Some(output) = &output {
                output.suspend(false);
            }
            last = Instant::now();
            returned = Some(frames + 3);
        }
        if !ANDROID {
            window.track();
        }
        if window.check_due() {
            if !ANDROID && let Some(on) = window.settle() {
                game.core.settings.fullscreen = on;
                applied.fullscreen = on;
            }
            refresh = window.refresh_rate();
            input.resize(window.sdl.size_in_pixels(), window.sdl.pixel_density());
        }

        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        let time = FrameTime {
            whole: dt,
            other: busy,
            refresh,
        };
        // Behind other windows the pace is slow on purpose.
        let counts = !undrawn && (focused || ANDROID);
        judge(&mut game, renderer.gpu(), time, counts);
        let shots = play_script(&mut script, &game, &mut input, options.touch)?;
        input.ui().scale = interface(&window, game.core.settings.ui_scale);
        input.ui().safe_area = options.insets.unwrap_or_else(|| safe_area(&window.sdl));
        let frame: Frame = input.take(dt.min(LONGEST_FRAME));
        let visible = ANDROID || !window.sdl.is_minimized();
        if visible && std::mem::take(&mut undrawn) {
            game.ui.paint.fonts.invalidate_texture();
        }
        if !game.update(&frame) {
            break;
        }
        serve(&video, &window, &mut game, &mut input, &frame, &mut typing);
        apply(&mut applied, &game.core.settings, &mut window);
        let wanted = graphics::render(&applied, game.core.automatic.level());
        if wanted != graphics {
            graphics = wanted;
            if let Err(error) = renderer.set_settings(wanted, &GameAssets) {
                log::warn!("graphics settings: {error:#}");
            }
            game.core.automatic.pause();
        }
        busy = last.elapsed().as_secs_f32();

        if !visible {
            undrawn = true;
            std::thread::sleep(Duration::from_millis(30));
        } else if !AWAY.load(Relaxed) {
            let (w, h) = window.sdl.size_in_pixels();
            let scene = game.scene(w.max(1) as f32 / h.max(1) as f32);
            match renderer.render(&scene, game.ui.output()) {
                Ok(()) => failures = 0,
                Err(error) => {
                    undrawn = true;
                    failures += 1;
                    if failures.is_power_of_two() {
                        log::warn!("frame {frames} failed: {error:#}");
                    }
                    if failures > HOPELESS {
                        game.save();
                        return Err(error.context("the graphics driver stopped working"));
                    }
                    std::thread::sleep(Duration::from_millis(15));
                }
            }
            if let Err(error) = game.render_pictures(&mut renderer) {
                log::warn!("picture: {error:#}");
            }
            for path in shots {
                let image = renderer.capture(&scene, game.ui.output(), w, h)?;
                image
                    .save(&path)
                    .with_context(|| path.display().to_string())?;
            }
        } else {
            undrawn = true;
        }
        frames += 1;
        if (frames <= 100 && frames % 20 == 0) || frames % 20_000 == 0 {
            let time = started.elapsed().as_secs_f32();
            log::info!("{frames} frames in {time:.1} s");
        }
        if returned == Some(frames) {
            log::info!("back after {frames} frames");
        }
        let done = options
            .frames
            .map_or(options.script.is_some() && script.finished(), |limit| {
                frames >= limit && script.finished()
            });
        if done {
            break;
        }
    }
    log::info!("ended after {frames} frames");
    // A size on the command line is not where the player puts the window.
    if !ANDROID && options.size.is_none() {
        game.core.settings.window = Some(window.placement());
    }
    if active {
        game.save();
    }
    if ANDROID {
        // MainActivity ends the process next. Taking everything apart first
        // only costs time and gives the driver a chance to crash.
        if let Some(output) = &output {
            output.suspend(true);
        }
        std::mem::forget((
            events,
            watch,
            event_system,
            output,
            audio,
            game,
            renderer,
            window,
            video,
            sdl,
        ));
    }
    Ok(())
}

fn open_sound(audio: &sdl3::AudioSubsystem, game: &mut Game) -> Option<Output> {
    let output = Output::open(audio)
        .inspect_err(|error| log::warn!("no sound: {error:#}"))
        .ok()?;
    let core = &mut game.core;
    core.sound.connect(output.handle(), &core.settings);
    Some(output)
}

/// Clipboard and on-screen keyboard for the text fields.
fn serve(
    video: &sdl3::VideoSubsystem,
    window: &Window,
    game: &mut Game,
    input: &mut InputState,
    frame: &Frame,
    typing: &mut bool,
) {
    let requests: Vec<ClipboardRequest> = game.ui.drain_clipboard().collect();
    for request in requests {
        match request {
            ClipboardRequest::Copy(text) => {
                if let Err(error) = video.clipboard().set_clipboard_text(&text) {
                    log::warn!("clipboard: {error}");
                }
            }
            ClipboardRequest::Paste => {
                // An empty clipboard is an answer as well.
                input.ui().paste = Some(video.clipboard().clipboard_text().unwrap_or_default());
            }
        }
    }
    let field = game.ui.text_input().map(|request| request.rect);
    let text_input = video.text_input();
    match field {
        Some(rect) => {
            let scale = game.ui.scale() / window.sdl.pixel_density().max(0.1);
            let area = sdl3::rect::Rect::new(
                (rect.x * scale) as i32,
                (rect.y * scale) as i32,
                (rect.w * scale).max(1.0) as u32,
                (rect.h * scale).max(1.0) as u32,
            );
            text_input.set_rect(&window.sdl, area, 0);
            // The back button of Android hides the keyboard without telling.
            // Another tap on the field brings it back.
            let tapped = frame.ui.released && frame.ui.pointer.is_some_and(|p| rect.contains(p));
            if !*typing || tapped {
                text_input.start(&window.sdl);
                *typing = true;
            }
        }
        None if *typing => {
            text_input.stop(&window.sdl);
            *typing = false;
        }
        None => {}
    }
}

/// Lowers the quality of the graphics if it is left to the game and the last
/// frame was one too many that took too long.
fn judge(game: &mut Game, gpu: &Gpu, time: FrameTime, counts: bool) {
    let in_play = game.is_in_play();
    let core = &mut game.core;
    if core.settings.quality != Detail::Automatic || !counts || !in_play {
        core.automatic.pause();
        return;
    }
    let before = core.automatic.level();
    let Some(level) = core.automatic.judge(time) else {
        return;
    };
    let time = 1000.0 * time.whole;
    log::info!("{time:.0} ms a frame: the quality goes from {before:?} to {level:?}");
    core.settings.measured = Some(Measured {
        device: gpu.name.clone(),
        level,
    });
    core.store.save_settings(&core.settings);
}

/// Carries changed settings to the window.
fn apply(applied: &mut Settings, wanted: &Settings, window: &mut Window) {
    if applied.fullscreen != wanted.fullscreen {
        window.set_fullscreen(wanted.fullscreen);
    }
    applied.clone_from(wanted);
}
