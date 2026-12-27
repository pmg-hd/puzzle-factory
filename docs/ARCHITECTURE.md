# Architecture

Puzzle Factory is a Cargo workspace. Simulation, visuals and audio are separate
crates that only share plain data, so each can be tested without a window, a
GPU or a sound card.

| Crate | Responsibility | Depends on |
| --- | --- | --- |
| `pf-core` | Part catalogue, level format, placement rules, deterministic simulation | rapier2d |
| `pf-scene` | Plain-data contract: meshes, materials, scene, UI quads, asset access | glam |
| `pf-models` | Procedural 3D models and animation of every part, the room, ropes and belts; the decorations, the boxing glove and the hamster from files | `pf-core`, `pf-scene` |
| `pf-render` | Physically based renderer on the SDL3 GPU API (Vulkan and Direct3D 12) | `pf-scene`, sdl3 |
| `pf-audio` | Sample mixer and dynamic soundtrack built on [tono](https://github.com/marmikshah/tono), see [AUDIO.md](AUDIO.md) | `pf-scene`, tono-core |
| `pf-ui` | Immediate-mode, mouse- and touch-friendly widgets, text and icons | `pf-scene`, swash |
| `pf-game` | Window, input, board, screens, level editor, saves; desktop program and Android library | all of the above |
| `xtask` | Shader compilation, asset processing, packaging, licence lists | – |

## Frame flow

```text
 SDL events ──► InputState ──► Frame ──► Game::update ──► top Screen
                                                            │
        ┌───────────────────────────────┬───────────────────┤
        ▼                               ▼                   ▼
  Runner ──► Sim::step (120 Hz)     Board (editing)     pf-ui widgets
        │        │                      │                   │
        │        └► SimEvent ──► sound, effects             ▼
        ▼                               ▼                UiFrame
  PartView / LinkView ──► pf-models ──► Scene ──────────────┤
                                                            ▼
                                             pf-render ──► SDL_GPU
```

`pf-game/src/app.rs` holds the main loop: wait for the next frame, read the
events, update the game, render. `game.rs` knows which screens are open,
`screens/` has one file or folder for each of them, and `board/` is the
workbench that the workshop and the level editor share.

## Conventions

* World units are metres, right-handed, `x` right, `y` up, `z` towards the
  viewer. The machine plane is `z = 0`, the wall is at `z = -1`.
* A part's local frame is centred on its bounding box and faces `+x`. `flip`
  mirrors horizontally first, then `angle` rotates counter-clockwise.
* Colours in 3D are linear; colours in the UI are sRGB.
* Libraries never show words of their own. They return enums or take the text
  from the caller.

## Simulation

`Sim` advances in fixed steps of 1/120 s and is deterministic: the same level and
machine always produce the same result on every platform. It therefore uses
rapier's `enhanced-determinism` and never sees the frame time.

`Runner` in `pf-game` turns frame time into steps and draws a state blended
between the last two of them, so the picture is smooth at any refresh rate. It
runs at most 48 steps per frame: after a hiccup the machine loses time instead of
stuttering on. The buttons 1x, 2x and 4x only change how much time a frame is
worth, not the length of a step. The main loop also cuts frames at 0.1 s.

## Threads

| Thread | Work |
| --- | --- |
| Main | Window, input, simulation, interface and rendering |
| `models` | Generates all meshes at start, while the main thread keeps the window alive |
| Audio callback (SDL) | `AudioEngine::fill`; never allocates and never waits |
| Audio loader | Decodes the sound effects and renders the music, then hands both over |
| `trial` | Runs a level at full speed for the check in the editor; ends early when it is no longer needed |
| `tour` | Runs the machines of the ending once, to find the moment that is worth seeing |

Starting takes a few seconds for models, textures and pipelines.
`Renderer::with_progress` calls back in between, and the game uses that to answer
the window system and to draw the progress bar.

## Pace and performance

Phones decide how much the game may do, so it does little when little happens.

* **Pace** (`pace.rs`). The setting "Frame rate" gives the goal: the pace of the
  monitor on a PC, 60 on a phone also if its display can do more. `Rhythm` lowers
  that three seconds after the last touch: to 30 on phones while only a flame or
  the machine behind the menu moves, and to 30 and then 15 everywhere when nothing
  moves at all. After twelve seconds without a touch flames get 15 as well, but not
  the machine behind the menu, which would stutter. The wait for the next frame ends at
  the first touch. A running machine always gets full speed.
* **Lanterns** flicker in the room of a night level. `Stage` lets its clock run out
  between six and nine seconds after the last touch while a machine is being built:
  the flames stay as they are, the frames become the same and are not drawn. The
  next touch starts the clock again where it stopped, so nothing jumps.
* **Unchanged frames** are not drawn. The loop compares the new `Scene` and the
  quads of the interface with those of the frame before. Sprites and beams move in
  the shader, so a scene with any of them always counts as changed.
* **Quality** (`graphics.rs`). With "Automatic", `Resolution` lowers the size of the
  3D view in small steps when two seconds in a row have fewer frames than they should, and raises
  it again when there is room. An attempt that fails doubles the time until the next
  one. If fewer pixels do not help it goes back to the full size. Only when the
  smallest size is still too slow the quality goes down, for good.
* **On Android** `MainActivity` tells the refresh rate, the game mode and the thermal
  status. The game asks for a display mode of 60 Hz, and when the display is faster
  anyway it uses the beat of the `Choreographer` to keep its frames at the same
  distance to the refreshes. When the phone gets hot, "Automatic" means 30.
* **Memory**. The meshes are freed once the renderer has them. Music is kept packed
  without loss (`pf-audio/src/music/pack.rs`) and unpacked while it plays. When the
  system is short of memory, only the theme that plays stays.
* **Numbers** (`performance.rs`). "Show performance" in the settings shows frames per
  second, the processor time of the main thread and what draws the picture. The log
  gets a line about it every minute of play and on leaving a level. On a phone it is
  read with `adb logcat -s SDL/APP`.

`cargo run --release -p pf-game --example frame_cost` measures the time and the
allocations that a frame costs the main thread on several screens.

## Screens

`Game` keeps a stack of `Screen`s. Each frame only the top one runs its `show`,
which draws the interface, handles input and says where to go: `Stay`, `Back`,
`Open`, `Replace`, `Levels` (to the list of levels wherever that is, and from there
on to another screen) or `Quit`. A screen without a scene of its own, such as the
settings, lies over the nearest one below that has one. If the scene changes, the
game fades through black.

| Screen | What it is for |
| --- | --- |
| `title` | Menu over a running machine, `levels/title.json` |
| `levels` | Campaign by chapter, with pictures and stars |
| `workshop` | Playing a level; `zone` celebrates a chapter in it |
| `ending` | What comes after the last level of the campaign |
| `editor` | Making a level |
| `my_levels` | Levels that the player made or received |
| `import` | Asks what to do with a level that came from outside |
| `settings`, `credits` | Over whatever is open |

Everything shared is in `Core`: settings, save folder, progress, campaign, sound,
pictures and the parts copied in the editor.

The list of levels takes any number of them: `Shelf` in `levels.rs` chooses columns so
that few places stay empty and the cards are as large as possible, and scrolls when
they would get too small. It opens at the level to go on with
(`Campaign::next_place`). Each star has its own sign (`stars.rs`), so one can see which
of them is missing.

## The ending

Solving the last open level of a chapter shows `zone.rs` before the next level.
Solving the last open level of the campaign, whichever that is, leads to `ending.rs`,
and collecting the last missing star does the same once more (`completed` in
`workshop.rs`). It is a congratulation, a tour of machines, the numbers, the author,
and a card that asks where to go. Its parts are a function of the time since it began
(`Plan`), and a touch only moves that forward to the next part.

* `Progress::celebrated` keeps the names of the levels for which it was shown.
  `Campaign::is_ending_due` is true when all levels are solved and one of them is not
  among those, so it comes again when levels were added and solved, but not when they
  only changed places. A card in the list of levels offers it to whoever solved
  everything before there was an ending. Once earned, it can be watched from that list
  and from the credits.
* `tour.rs` chooses one level of every chapter, up to six, and fills up to five from
  the chapters with the most levels. A thread runs the machine that the player built
  until it meets the goals, or the reference solution if that build is gone or does not
  work, and hands over a `Runner` that stands shortly before that moment, together with
  the places where things move for the camera. A scene that is not ready is waited for
  before the shutter closes.
* `flourish.rs` has the award, the stamp and the shutter that both moments use.

## Board

`Board` holds the machine, the camera, the selection and the undo history. It
does picking, dragging, turning, stretching and the drawing of ropes, belts and
wires. It knows nothing about levels: the trait `Rules` tells it which parts may
be changed and how many are left in the bin. `LevelRules` protects the parts of
the level and counts the stock, and the editor allows everything.

While a mirror, an electromagnet or a robot cat is held or selected, the board shows
where it reaches (`board/aim.rs`). `pf-core::sim::aim` works that out with the code of
the running machine, once for every change of the machine.

Whether a part fits is decided by `pf-core::edit`, the same code that validates
level files. A `Stage` is a board that can be set in motion: it adds the
`Runner`, sound and particle effects.

## Level editor

A finished level keeps the machine, the reference solution and the parts bin
apart, so they could contradict each other. The editor works on a `Draft`
instead: one machine with everything in it, in which some parts are marked as
left to the player. Solution and bin follow from the marks.

The four modes are Build, Puzzle, Goals and Level (`mod.rs`, `puzzle.rs`,
`goals.rs`, `room.rs` with `texts.rs`). `check.rs` lists the problems reported by
`Level::validate` and then runs two trials in the background: the solution has to
reach all goals within 60 s, and the level must not solve itself. Undo covers the
whole draft. Work that is not saved is copied to `unsaved.json` every 8 seconds
and offered again after a crash.

## Saves

All files are JSON in the folder that SDL recommends:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\PuzzleFactory\puzzle-factory` |
| Linux | `~/.local/share/PuzzleFactory/puzzle-factory` |
| Android | The private storage of the app |

| File | Content |
| --- | --- |
| `settings.json` | Settings, place of the window, tips already read |
| `progress.json` | Stars by level, which levels were open once and stay it, and those for which the ending was shown |
| `machines/<level>.json` | What the player built in a level |
| `levels/<name>.json` | The player's own levels, in the [level format](LEVEL_FORMAT.md) |
| `unsaved.json` | Work in the editor that was not saved yet; a second game that runs at the same time uses `unsaved-2.json`. The `.lock` files next to them tell which ones are in use |
| `*.damaged` | A file that could not be read at all, kept before a new one took its place |
| `log.txt`, `log-previous.txt` | Logs of this and the previous start; on Android the log goes to logcat |

Files are written to a temporary file first and then renamed. Reading is
tolerant: a damaged field or level costs only itself. Progress and settings are
read again and merged before they are written, because another game may use the same
folder. What the command line says about settings is not saved. When something cannot
be written, the player is told, and closing the window has to be repeated. Android may end an app that
is in the background without telling it, so everything is saved when the game
leaves the screen.

Levels are shared as text (`share.rs`): the JSON, compressed with zlib and
written in URL-safe Base64 after the marker `PuzzleFactory1:`.

## Pictures

Interface textures are atlases that the game renders itself:

* The icon atlas has a portrait of every part and link, rendered once at start by
  `Renderer::render_icons`.
* The picture atlas has 40 cells of 384 x 216 for overviews of whole machines, as
  in the level selection. `Pictures` makes them when they are first needed, one per
  frame, and gives the cell that was not used for longest to the next one.
* Glyphs are rasterised by `pf-ui` when they are first used and uploaded in parts.

## Movement of the interface

`pf-ui/src/motion.rs` has all that widgets and screens need to come, go and answer:

* `Ui::animate` eases and `Ui::spring` swings a value of a widget to its target,
  `bump` answers a change, `appear`, `entrance` and `stagger` let things and lists
  come in. State is kept by `Id` and slot, follows the clock and not the number of
  frames, and starts anew when a widget was not shown in the frame before.
* `Ui::moved`, `zoomed`, `placed` and `turned` transform the finished quads of what is drawn
  inside. Text and icons keep the glyphs of their real size, so growing something
  never fills the atlas, and the pointer always finds widgets where they end up.
* Every movement ends. `Ui::is_moving` tells whether something is on its way, which
  asks for full speed (see Pace); after that the quads stay the same.
* `Motion` says how much moves. The setting "Reduce motion" turns everything into
  short fades, and `Motion::Off` shows at once how it ends, for pictures and tests.
* `Game` fades from screen to screen with `Ui::set_presence` where the scene stays,
  and through black where it changes.

`screens/intro.rs` announces a level: name, objective and one medal per goal over the
darkened room, with a light that flies to the place of each goal. How long it stays
depends on the text. Then everything flies to its place in the bar. It has nothing to
touch, so a press reaches whatever is below and only sends the announcement away
sooner. It comes when a level is opened, and when the objective in the bar is touched.

## Languages

Code only holds text keys. The words are in `assets/i18n/en.json` and
`assets/i18n/es.json`, and a test checks that every language has the same keys
and placeholders. The game follows the system language until the player chooses
one. Levels carry their own words: the author's text plus optional
`translations` by language code.

To add a language, translate a copy of `en.json` and add the language to `Lang`
in `crates/pf-game/src/i18n.rs`.

## Game data

`crates/pf-game/build.rs` embeds `assets/` and `levels/` in the program, so there
is a single executable or `libmain.so` and no loose files. On Android the
Direct3D shaders are left out. All access goes through `AssetSource`.

For development, the environment variable `PF_ASSETS` names a folder whose files
replace the embedded ones without a new build. It mirrors `assets/`, plus a folder
`levels/`.

Shaders are written in HLSL and compiled ahead of time to SPIR-V and DXIL with
`cargo xtask shaders`. The results are checked in under `assets/shaders`, so
building the game needs no shader compiler. How the other files are made is in
[ASSETS.md](ASSETS.md).

## Platforms

* Windows and Linux link SDL3 statically. The window remembers its place and copes
  with monitors that come and go (`window.rs`).
* On Android `MainActivity` extends SDL's activity, which loads `libSDL3.so` and
  `libmain.so` and calls `SDL_main` in `pf-game/src/lib.rs`. While the app is in the
  background the main loop waits and the sound is suspended.
* Interface sizes are logical pixels. `pf_ui::ui_scale` chooses the scale from the
  size and density of the screen, and the player can change it. Notches are
  respected through SDL's safe area.

## Running without a player

The command line of the game exists for screenshots and tests:

| Option | Effect |
| --- | --- |
| `--shot FILE.png` | Runs without a window, saves a picture at the end and quits |
| `--size WxH` | Size of the picture, or of the window |
| `--screen NAME` | `title`, `levels`, `play`, `editor`, `my-levels`, `settings`, `credits`, `notices` or `ending` |
| `--level N` or `--level FILE.json` | Level of the campaign, counted from 1, or any level file |
| `--progress NAME` | Pretends progress in the campaign: `solved` (all levels, a few stars missing), `full` (all stars), `last` (all but one level: that of `--level`, or the last one) or `zone` (the chapter of `--level` but that level). Nothing is saved, unless there is `--data` |
| `--solution` | Adds the reference solution |
| `--run` | Starts the machine at once |
| `--frames N` | Frames to run, 60 per second in a picture; then quits |
| `--script FILE` | Plays scripted input, see below |
| `--lang CODE`, `--quality low\|medium\|high` | Instead of the player's settings |
| `--motion` | Shows the movements of the interface and the announcement of a level also with `--shot`, `--script` or `--frames`, which otherwise show at once how they end |
| `--touch`, `--scale X`, `--insets L,T,R,B` | Look as on a phone: touch interface, interface scale, borders to leave free |
| `--windowed`, `--fullscreen` | Instead of the player's setting |
| `--data FOLDER` | Another save folder. With `--shot`, nothing is read or saved without it |
| `FILE.json` | Offers to open this level, like a file dropped on the window |

```sh
cargo run --release -- --shot level.png --level 5 --solution --run --frames 200
```

A picture needs a Vulkan driver but no display. Software Vulkan such as Mesa's
lavapipe is enough.

Without `--shot` a script plays in a window at the speed of the display. With it, each
frame is a sixtieth of a second, so a film of the announcement of a level needs
`--shot end.png --motion --script film.txt` and a script full of `shot` and `wait`.
The ending is the same film every time:

```sh
cargo run --release -- --shot end.png --motion --screen ending --progress full --frames 600
```

To see how a chapter ends, let `--level 10 --progress zone --solution --run --motion`
play a script with `wait 800` and `tap result:next`.

A script has one command per line: `tap`, `drag`, `move`, `down`, `up`, `key`,
`text`, `wheel`, `hold shift`, `release shift`, `paste`, `wait` and `shot`. A place
is a pair of pixels, a point of the machine in metres (`world:5,3`) or the name of a
control (`play`, `part:wood_plank`). `crates/pf-game/src/script.rs` explains them,
and `crates/pf-game/src/screens/editor/tests.rs` uses them to test the editor.

```text
wait 30
drag part:wood_plank world:5,3
key r
tap play
wait 120
shot running.png
```

Other environment variables: `PF_GPU_DEBUG=1` turns on the validation layers of the
graphics API.
