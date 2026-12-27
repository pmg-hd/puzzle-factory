//! Start-up, main loop and shutdown.

use crate::assets::GameAssets;
use crate::game::Game;
use crate::graphics::{self, Automatic, FrameTime, Level, Measured};
use crate::i18n::{self, t};
use crate::input::{Frame, InputState};
use crate::journal;
use crate::options;
pub use crate::options::Options;
use crate::pace::{self, Display, Motion, Pace, Rhythm};
use crate::performance::{self, Sample};
use crate::pictures;
use crate::save::{Detail, Settings, Store};
use crate::script::{Action, Place, Script};
use crate::sound::Output;
use crate::window::{ANDROID, Window, wants_fullscreen};
use anyhow::{Context as _, Result, anyhow};
use glam::vec2;
use pf_audio::AudioHandle;
use pf_models::Models;
use pf_render::{Gpu, Renderer, Splash};
use pf_scene::{Camera, Color, Scene};
use pf_ui::{ClipboardRequest, Fonts, Input, Insets, ProgressBar, Rect, TextStyle, Ui};
use sdl3::event::{Event, WindowEvent};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

const TITLE: &str = "Puzzle Factory";
/// The game keeps up with this frame time; slower ones slow it down.
const LONGEST_FRAME: f32 = 0.1;
/// Failed frames in a row after which the graphics driver is given up.
const HOPELESS: u32 = 400;
/// Seconds after which a phone that nobody touches may turn off its screen,
/// unless a machine runs.
const FORGOTTEN: f32 = 240.0;

static AWAY: AtomicBool = AtomicBool::new(false);
static TIMES_AWAY: AtomicU32 = AtomicU32::new(0);
/// For the watcher, which works while the main loop is held up.
static AUDIO: Mutex<Option<AudioHandle>> = Mutex::new(None);

/// SDL tells this only to watchers, never through the event queue. The next
/// poll after it blocks until the player returns.
fn watch_for_leaving(event: Event) {
    if is_of_player(&event) {
        pace::call();
    }
    match event {
        Event::AppWillEnterBackground { .. } => {
            AWAY.store(true, Relaxed);
            TIMES_AWAY.fetch_add(1, Relaxed);
        }
        Event::AppDidEnterForeground { .. } => AWAY.store(false, Relaxed),
        Event::AppLowMemory { .. } => {
            log::info!("the system is short of memory");
            let audio = AUDIO.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(audio) = &*audio {
                audio.free_memory();
            }
        }
        _ => {}
    }
}

/// Whether the player may be waiting for an answer to this event.
fn is_of_player(event: &Event) -> bool {
    !matches!(
        event,
        Event::AudioDeviceAdded { .. }
            | Event::AudioDeviceRemoved { .. }
            | Event::ClipboardUpdate { .. }
            | Event::Unknown { .. }
    )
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

/// Where a screen writes its 3D view.
fn empty_scene() -> Scene {
    Scene::new(Camera::facing(glam::Vec2::ZERO, 10.0, 0.5))
}

/// Whether two scenes give the same picture. Sprites and beams move by
/// themselves.
fn looks_the_same(a: &Scene, b: &Scene) -> bool {
    let is_animated = |s: &Scene| !s.particles.is_empty() || !s.beams.is_empty();
    let view = |s: &Scene| (s.camera, s.sun, s.environment);
    let shadows = |s: &Scene| (s.shadow_center, s.shadow_extent);
    !is_animated(a)
        && !is_animated(b)
        && view(a) == view(b)
        && shadows(a) == shadows(b)
        && a.lights == b.lights
        && a.instances == b.instances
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
    let mut scene = empty_scene();
    let mut shoot = |game: &mut Game, renderer: &mut Renderer, path: &Path| -> Result<()> {
        game.scene(size.0 as f32 / size.1 as f32, &mut scene);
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
    let nothing = empty_scene();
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
        renderer.render(&nothing, game.ui.output())?;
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
    let store = Store::new(match (&options.data, options.progress) {
        (Some(folder), _) => Some(folder.clone()),
        // What is only pretended must not end up among what was achieved.
        (None, Some(_)) => None,
        (None, None) => journal::folder(),
    })
    .claim();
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
    let mut models = building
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
    // The renderer has its own copy.
    drop(models.take_meshes());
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
    let mut rhythm = Rhythm::new(ANDROID);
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
    let mut busy_thread = performance::thread_time();
    // What is on the screen, and what comes next.
    let (mut shown, mut scene) = (empty_scene(), empty_scene());
    // Whether the window had no room for the last frame.
    let mut missed = false;
    // Whether the last frame was left out because it showed nothing new.
    let mut skipped = false;
    // Whether the screen may turn itself off.
    let mut forgotten = false;
    let mut phone = PhoneLink::default();
    'main: loop {
        // Waiting comes first, so that the frame shows the latest input.
        let state = pace::phone();
        let goal = pace::goal(applied.frame_rate, ANDROID, state);
        // Behind another window nobody sees more.
        let goal = if focused || ANDROID { goal } else { 30.0 };
        let wanted = goal.min(rhythm.most());
        let is_easy = wanted < goal;
        let display = Display {
            refresh: if state.refresh > 0.0 {
                state.refresh
            } else {
                refresh
            },
            // Without vsync a phone would only get hot.
            vsync: applied.vsync || ANDROID,
        };
        let mut plan = pace::plan(wanted, display);
        if skipped {
            // The display does not hold back a frame that it never gets.
            plan.step = plan.step.max(1.0 / 120.0);
        }
        phone.follow(goal, plan);
        if pace.wait(plan, is_easy) && ANDROID {
            // The event may arrive only after this frame.
            rhythm.touch();
        }
        // Something may have been drawn over the window.
        let mut exposed = std::mem::take(&mut missed);
        for event in events.poll_iter() {
            if is_of_player(&event) {
                rhythm.touch();
            }
            exposed |= matches!(event, Event::Window { .. } | Event::Display { .. });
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
            rhythm.touch();
            undrawn = true;
            // Android forgets it with the window.
            phone = PhoneLink::default();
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
            expected: pace::expected(plan, display.refresh),
            is_easy,
        };
        if undrawn || !focused && !ANDROID {
            // Behind other windows the pace is slow on purpose.
            game.core.automatic.pause();
        } else if !skipped {
            judge(&mut game, renderer.gpu(), time);
        }
        let used = performance::thread_time();
        let sample = Sample {
            whole: dt,
            busy: match (used, busy_thread) {
                (Some(now), Some(before)) => (now - before) as f32,
                _ => busy,
            },
            is_easy: is_easy || skipped,
        };
        busy_thread = used;
        let place = game.place();
        let report = game
            .meter
            .frame(sample, place, applied.show_performance, || {
                let level = game.core.automatic.level();
                let scale = game.core.automatic.scale();
                let (w, h) = window.sdl.size_in_pixels();
                let (w, h) = graphics.scaled(w, h);
                performance::Graphics {
                    device: renderer.gpu().name.clone(),
                    driver: renderer.driver_name(),
                    quality: graphics::name(&applied, level),
                    size: ((w as f32 * scale) as u32, (h as f32 * scale) as u32),
                    scale,
                    refresh: display.refresh,
                    heat: state.heat,
                }
            });
        if let Some(report) = report {
            log::info!("{report}");
        }
        let shots = play_script(&mut script, &game, &mut input, options.touch)?;
        input.ui().scale = interface(&window, game.core.settings.ui_scale);
        input.ui().safe_area = options.insets.unwrap_or_else(|| safe_area(&window.sdl));
        let frame: Frame = input.take(dt.min(LONGEST_FRAME));
        if frame.is_used() {
            rhythm.touch();
        }
        let visible = ANDROID || !window.sdl.is_minimized();
        let anew = visible && std::mem::take(&mut undrawn);
        if anew {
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
        renderer.set_dynamic_scale(game.core.automatic.scale());
        let (w, h) = window.sdl.size_in_pixels();
        std::mem::swap(&mut shown, &mut scene);
        game.scene(w.max(1) as f32 / h.max(1) as f32, &mut scene);
        busy = last.elapsed().as_secs_f32();

        // A window that was covered or resized may have lost its picture.
        let moved = anew || exposed || game.ui.has_changed() || !looks_the_same(&shown, &scene);
        let motion = match moved {
            _ if !game.is_settled() => Motion::Lively,
            true if game.is_lively() => Motion::Lively,
            true if game.is_at_work() => Motion::Ambient,
            true => Motion::Flicker,
            false => Motion::Still,
        };
        rhythm.frame(dt, motion);
        let forget = ANDROID && rhythm.untouched() > FORGOTTEN && motion != Motion::Lively;
        if forgotten != forget {
            forgotten = forget;
            let done = if forgotten {
                video.enable_screen_saver()
            } else {
                video.disable_screen_saver()
            };
            if let Err(error) = done {
                log::warn!("screen saver: {error}");
            }
        }
        // The screen keeps what it has. A picture that has just come to rest is
        // drawn a few more times, until every buffer has it.
        skipped = !moved && rhythm.is_resting() && shots.is_empty();

        if !visible {
            undrawn = true;
            std::thread::sleep(Duration::from_millis(30));
        } else if skipped {
            // Nothing to do.
        } else if !AWAY.load(Relaxed) {
            match renderer.render(&scene, game.ui.output()) {
                Ok(shown) => (failures, missed) = (0, !shown),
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
        if frames == 1 {
            log::info!("first frame after {} ms", start.elapsed().as_millis());
        }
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
    *AUDIO.lock().unwrap_or_else(|e| e.into_inner()) = Some(output.handle());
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

/// Lowers the resolution or the quality of the graphics if that is left to the
/// game and the last frame was one too many that took too long.
fn judge(game: &mut Game, gpu: &Gpu, time: FrameTime) {
    let in_play = game.is_in_play();
    let core = &mut game.core;
    if core.settings.quality != Detail::Automatic {
        core.automatic.reset_scale();
        core.automatic.pause();
        return;
    }
    if !in_play {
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

/// What the game asks of the activity on Android; nothing elsewhere.
#[derive(Default)]
struct PhoneLink {
    /// Pictures per second that the display was asked for.
    asked: Option<i32>,
    listened: Option<Instant>,
}

/// Commands for `MainActivity.onUnhandledMessage`.
#[cfg(target_os = "android")]
mod command {
    /// The number is the wanted refresh rate, 0 for the best.
    pub const DISPLAY_RATE: u32 = 0x8000;
    pub const BEAT: u32 = 0x8001;
}

impl PhoneLink {
    /// Has the display run no faster than the game, which saves more than
    /// anything else, or else asks when it takes over pictures.
    fn follow(&mut self, goal: f32, plan: pace::Plan) {
        if !ANDROID {
            return;
        }
        let rate = if goal.is_finite() { 60 } else { 0 };
        if self.asked != Some(rate) {
            self.asked = Some(rate);
            #[cfg(target_os = "android")]
            send(command::DISPLAY_RATE, rate);
        }
        let waited = self
            .listened
            .is_none_or(|at| at.elapsed() > Duration::from_millis(500));
        if plan.in_step && waited && pace::wants_beat() {
            self.listened = Some(Instant::now());
            #[cfg(target_os = "android")]
            send(command::BEAT, 0);
        }
    }
}

#[cfg(target_os = "android")]
fn send(command: u32, number: i32) {
    // SAFETY: only posts a message to the thread of the activity.
    unsafe { sdl3::sys::system::SDL_SendAndroidMessage(command, number) };
}

/// Carries changed settings to the window.
fn apply(applied: &mut Settings, wanted: &Settings, window: &mut Window) {
    if applied.fullscreen != wanted.fullscreen {
        window.set_fullscreen(wanted.fullscreen);
    }
    applied.clone_from(wanted);
}

#[cfg(test)]
mod tests {
    use super::*;
    use pf_scene::{Instance, MeshId, Particle, ParticleKind};

    #[test]
    fn only_a_scene_without_movement_looks_the_same() {
        let mut a = empty_scene();
        a.instances
            .push(Instance::new(MeshId(1), glam::Mat4::IDENTITY));
        assert!(looks_the_same(&a, &a.clone()));
        let changes: [fn(&mut Scene); 4] = [
            |s| s.instances[0].glow = 0.1,
            |s| s.camera.eye.x += 0.01,
            |s| s.environment.exposure = 0.5,
            |s| s.instances.clear(),
        ];
        for change in changes {
            let mut b = a.clone();
            change(&mut b);
            assert!(!looks_the_same(&a, &b));
        }
        // Flames move by themselves.
        a.particles.push(Particle {
            kind: ParticleKind::Fire,
            position: glam::Vec3::ZERO,
            velocity: glam::Vec3::ZERO,
            size: 1.0,
            rotation: 0.0,
            color: glam::Vec4::ONE,
            seed: 0.0,
        });
        assert!(!looks_the_same(&a, &a.clone()));
    }

    #[test]
    fn a_machine_that_is_being_built_needs_no_new_pictures() {
        let models = Models::build();
        let campaign = crate::campaign::Campaign::load();
        let mut sound = crate::sound::Sound::default();
        for name in [
            "going_up",
            "let_go",
            "egg_timer",
            "cat_and_mouse",
            "smoke_and_mirrors",
        ] {
            let entry = campaign.entries.iter().find(|e| e.id == name).unwrap();
            let machine = entry.level.solved_machine();
            let mut stage = crate::stage::Stage::new(entry.level.room.clone(), machine);
            let mut later = |seconds: u32| {
                for _ in 0..seconds * 60 {
                    stage.update(1.0 / 60.0, &mut sound, 0.0);
                }
                let mut scene = empty_scene();
                stage.scene(&models, &mut scene);
                scene
            };
            // By then the lanterns have come to rest.
            let first = later(12);
            assert!(looks_the_same(&first, &later(3)), "{name}");
        }
    }
}
