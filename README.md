# Puzzle Factory

Build absurd machines out of everyday junk, press Start and watch what happens. Puzzle Factory is a physics puzzle game in the
tradition of the classic contraption puzzles: bowling balls, seesaws, robo-hamsters, candles, cannons and a lot of rope, in realistic 3D.

![The title screen](docs/images/title.jpg)

- 37 levels in four chapters, each with up to three stars.
- 49 kinds of parts, plus ropes, drive belts and wires: things roll, burn, bounce, shine, blow and explode, always the same way.
- A level editor with everything that the levels of the game were made with. Levels can be sent as text in any chat.
- Music that follows what the machine does.
- Mouse, touch and keyboard. English and Spanish.

## Download
The [nightly build](https://github.com/pmg-hd/puzzle-factory/releases/tag/nightly) always has the latest version:

| System | File | Needs |
|---|---|---|
| Windows | [puzzle-factory.exe](https://github.com/pmg-hd/puzzle-factory/releases/download/nightly/puzzle-factory.exe) | 64-bit Windows 10 or newer with Direct3D 12 or Vulkan |
| Android | [puzzle-factory.apk](https://github.com/pmg-hd/puzzle-factory/releases/download/nightly/puzzle-factory.apk) | Android 8 or newer, 64-bit ARM, Vulkan |

There is nothing to install on Windows; the program may warn once because it is not signed. On Android, allow your browser to install
apps. On Linux, [build it](docs/BUILDING.md).

## How to play
Every level shows a machine that is not finished and says what it has to do, such as getting a ball into the basket. Drag parts from the
bin into the room, connect them, and press **Start**. If it does not work, stop, change something and try again. Your machine is kept, also when you leave the level.

![A level while the machine runs](docs/images/level.jpg)

- **Goals**: every goal has a round picture next to the objective at the top, which gets a check mark once it is met. Some levels have more
  than one. Click or tap the objective to have it explained again.
- **Ropes, belts and wires**: choose one in the bin, then point at both ends. A rope may run over pulleys on its way.
- **Stars**: one for solving the level, one for using no more parts than the reference solution, one for doing it without the hint.
  In the list of levels each star has its own sign, so you can see which one is missing. Solve every level to see the ending.
- Stuck? Go on with the next level: two of them may stay unsolved behind you.

## Controls
| Action | Mouse | Touch |
|---|---|---|
| Add a part | Drag it from the bin, or click it and then the room | Drag it from the bin, or tap it and then the room |
| Select / move | Click / drag | Tap / drag |
| Turn | Wheel over the selected or held part, or its buttons | Buttons at the part |
| Make a plank, pipe or wall longer | Drag its ends | Drag its ends |
| Connect | Click both ends, or drag from one to the other | Tap both ends, or drag from one to the other |
| Move the view | Right or middle button, or drag an empty spot | Two fingers, or drag an empty spot |
| Zoom | Wheel | Pinch |

| Key | Action |
|---|---|
| Space | Start or stop the machine |
| R, Shift+R | Turn right or left |
| F | Flip |
| Arrows, with Shift | Move by one step, by four |
| + / - | Longer or shorter |
| Del or Backspace | Remove |
| Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z | Undo, redo |
| Enter | Next level, once it is solved |
| Esc | Let go, stop or go back |
| Alt+Enter, F11 | Full screen or window |

On Android, the back button does the same as Esc.

## Level editor
![The level editor](docs/images/editor.jpg)

Open **Level editor** in the menu and follow the four modes:

1. **Build** the complete machine, solution included.
2. **Puzzle**: tap the parts that are left to the player. They move to the parts bin; add a few others to make it harder.
3. **Goals**: say what has to happen, and tap the parts that it is about.
4. **Level**: size, look and gravity of the room, title, objective and hint, also in other languages.

The shield checks that your solution works and that the level does not solve itself. Test it as a player at any time.

| Key | Action in the editor |
|---|---|
| 1 to 4 | Mode |
| Shift+click, drag an empty spot | Select several parts; on touch screens there is a button |
| Shift while dragging | Stay on the grid, even if that leaves a narrow gap |
| Ctrl+A | Select everything |
| Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D | Copy, cut, paste, duplicate |
| P | Leave the selected part to the player, or not |
| Ctrl+S | Save |

### Sharing levels
**Copy as text** in the menu of the editor, or under *My levels*, puts the level on the clipboard as a short text. Send it any way you
like. The other player copies the whole message and chooses **Paste level** under *My levels*.

On a PC, levels are also plain files: *My levels* opens their folder, and a level file dropped on the window opens in the game. The
format is described in [docs/LEVEL_FORMAT.md](docs/LEVEL_FORMAT.md).

![Choosing a level](docs/images/levels.jpg)

## Build
| Target | Command | Needs |
|---|---|---|
| Linux | `cargo run --release` | Rust 1.89, CMake, a C compiler, development files for X11, Wayland and sound |
| Windows from Linux | `tools/build_windows.sh` | mingw-w64 |
| Android | `tools/build_android.sh` | Android SDK 36, NDK r28+, JDK 17+, cargo-ndk |

[docs/BUILDING.md](docs/BUILDING.md) has the details. GitHub Actions runs all three for every push to `main`, tests the results on Windows
and on an emulated phone, and publishes the nightly build. SDL3 is compiled from source by Cargo, and every asset is embedded, so the
result is a single executable or APK.

## Project
The game is written in Rust on the SDL3 GPU API. Nearly all models are generated by code, and the music is composed
in code too and performed by a synthesiser while you play.

| Path | Content |
|---|---|
| `crates/pf-core` | Parts, level format and the deterministic simulation |
| `crates/pf-scene`, `pf-models`, `pf-render` | 3D scene, models of the parts and the room, renderer |
| `crates/pf-audio` | Sound effects and the dynamic soundtrack |
| `crates/pf-ui` | Widgets, text and icons |
| `crates/pf-game` | The game: screens, level editor, saves, start-up |
| `levels`, `assets` | Levels, textures, sounds, fonts, shaders and translations |
| `android`, `windows`, `tools` | Platform projects and the scripts that build and test them |
| `xtask` | Developer commands: `cargo xtask help` |

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it works, and how to run it without a screen.
- [docs/LEVEL_FORMAT.md](docs/LEVEL_FORMAT.md) and [docs/LEVEL_DESIGN.md](docs/LEVEL_DESIGN.md): level files and how to make good ones.
- [docs/ASSETS.md](docs/ASSETS.md) and [docs/AUDIO.md](docs/AUDIO.md): where textures, light, sounds and music come from.
- [docs/RELEASING.md](docs/RELEASING.md): nightly builds, releases and signing.

## Author and licence
Created by **Pablo Medina**. Code, levels, models and music are under the [MIT licence](LICENSE).

Textures, sounds, fonts and libraries by others keep their own licences, listed in [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md); all of them
allow redistribution. Thanks to ambientCG, Poly Haven, Kenney, the authors of Barlow and Alfa Slab One, and to SDL, Rapier and tono.
"Oculus Audio Pack 01" by Oculus VR, LLC is licensed under [CC BY 4.0](docs/licenses/audio/CC-BY-4.0.txt) and was modified.
