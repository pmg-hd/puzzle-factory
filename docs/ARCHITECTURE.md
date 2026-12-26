# Architecture

Puzzle Factory is a Cargo workspace. Simulation, visuals and audio are separate
crates that only share plain data, so each can be tested without a window, a
GPU or a sound card.

| Crate | Responsibility | Depends on |
| --- | --- | --- |
| `pf-core` | Part catalogue, level format, placement rules, deterministic simulation | rapier2d |
| `pf-scene` | Plain-data contract: meshes, materials, scene, UI quads, asset access | glam |
| `pf-models` | Procedural 3D models and animation of every part, the room, ropes and belts | `pf-core`, `pf-scene` |
| `pf-render` | Physically based renderer on the SDL3 GPU API (Vulkan and Direct3D 12) | `pf-scene`, sdl3 |
| `pf-audio` | Sample mixer and dynamic soundtrack built on [tono](https://github.com/marmikshah/tono) | `pf-scene`, tono-core |
| `pf-ui` | Immediate-mode, mouse- and touch-friendly widgets | `pf-scene` |
| `pf-game` | Windowing, input, screens, level editor, saves; desktop binary and Android library | everything |
| `xtask` | Shader compilation, asset processing, packaging | – |

## Frame flow

```text
 input ──► pf-game ──► pf-core::Sim::step (120 Hz, fixed) ──► SimEvent ──► pf-audio
              │                     │                              └────► particles
              │                     └─► PartView / LinkView ──► pf-models ──► Scene
              └─► pf-ui ──► UiFrame ───────────────────────────────────────────┐
                                                     Scene + UiFrame ──► pf-render ──► SDL_GPU
```

## Conventions

* World units are metres, right-handed, `x` right, `y` up, `z` towards the
  viewer. The machine plane is `z = 0`, the wall is at `z = -1`.
* A part's local frame is centred on its bounding box and faces `+x`. `flip`
  mirrors horizontally first, then `angle` rotates counter-clockwise.
* The simulation advances in fixed steps of 1/120 s and is deterministic: the
  same level and machine always produce the same result on every platform.
* Colours in 3D are linear; colours in the UI are sRGB.
* Shaders are written in HLSL and compiled ahead of time to SPIR-V and DXIL
  with `cargo xtask shaders`; the results are checked in under
  `assets/shaders`, so building the game needs no shader compiler.

## Languages

Code only holds text keys. The words live in `assets/i18n/en.json` and
`assets/i18n/es.json`, and a test checks that every language has the same keys
and placeholders. Levels carry their own words: the author's text plus optional
`translations` by language code.
