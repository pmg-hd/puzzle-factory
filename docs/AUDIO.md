# Audio

`pf-audio` turns game events into sound. It knows nothing about SDL or the
simulation: the game's audio callback pulls interleaved stereo from
`AudioEngine`, and any thread sends requests through a cloneable `AudioHandle`.

```text
 game thread ──AudioHandle──► inbox ──► AudioEngine::fill (audio callback)
                    │                    ├─ Mixer: one-shots and keyed loops
                    ▼                    ├─ MusicPlayer ─► resampler (32 kHz ► device)
              loader thread ──► inbox    └─ volumes ─► pause gate ─► limiter
              decodes, renders themes
```

## Using it

```rust
let (mut engine, audio) = AudioEngine::new(48_000, &assets)?;

// In the audio callback:
engine.fill(&mut interleaved_stereo);

// Anywhere in the game:
audio.play(Sfx::Bell, Play::gain(0.8).panned(-0.3));
audio.play_impact(Sfx::impact(Material::Rubber, Material::Wood, mass, speed), pan);
audio.set_loop(part_id, Sfx::Fan, Play::gain(0.5)); // every frame is fine
audio.stop_loop(part_id);
audio.set_music(MusicState { theme, phase, intensity, progress });
audio.stinger(Stinger::GoalMet);
```

* `AudioEngine::new` reads the files and returns at once. Sounds are ready after
  a fraction of a second and a theme after a second or two; until then they are
  simply not heard. `AudioHandle::preload` renders themes in advance as long as
  there is room for them, and `AudioHandle::expect` the one that comes after the menu.
* `fill` neither allocates nor waits: the inbox is only tried, never awaited,
  and finished themes are sent back to be freed by the loader. A test counts
  allocator calls to keep it that way.
* Requests are bounded, so nothing piles up while the device is stopped. Loops,
  volumes and the music state are values, not events: the last one wins.
* `set_paused(true)` fades out and freezes everything, for an app that goes to
  the background.
* If no music can be heard, `Stinger::GoalMet` and `Stinger::Solved` fall back
  to plain sound effects.

## Mixer

Forty voices play mono takes with cubic interpolation. Takes rotate at random
without immediate repeats, with a little detune and level variation. When voices
run out, the one with the least left to say is cut and its last sample decays
within a few milliseconds, which hides the cut. An effect may start three times
within 30 ms and sound six times at once; a collapsing pile of parts would
otherwise become a wall of clicks.

Loops are identified by a key. Gain, pan and pitch glide to the requested
values, a new loop fades in at a position derived from its key, and a stopped one
fades out. The loader blends the end of every loop into its start, so the files
themselves need no exact cut and lossy compression cannot open a seam.

`Sfx::impact` chooses the sound of a collision. Each pair of surfaces plays the
sound of the livelier one with the other underneath; rubber and soft surfaces
damp their partner. Mass selects a light, medium or heavy recording and shifts
the pitch, speed sets the loudness.

The limiter looks 4 ms ahead and keeps the output below 0.95.

## Music

All pieces are original and written for this game. The scores live in
`src/music/themes` as chords, a melody and arrangement code, and are
performed by [tono](https://github.com/marmikshah/tono):

| Theme | Piece | Key, tempo, form |
| --- | --- | --- |
| `Menu` | Open Workshop | F major, 96 bpm, 24 bars A A' B |
| `Marimba` | Marimba Mischief | C major, 132 bpm swing, 32 bars A A' B A' |
| `Bossa` | Blueprint Bossa | G major, 128 bpm, 32 bars A B C C' |
| `Clockwork` | Escapement | A minor, 116 bpm, 24 bars A A' B |

A theme is six phase-locked stems. tono's `AdaptiveMusic` fades each of them in
when the drive of the moment reaches its threshold:

| Stem | From drive | Content |
| --- | --- | --- |
| bed | 0.00 | pads, plucks, soft bass |
| rhythm | 0.30 | drums, comping or walking bass |
| lead | 0.35 | the melody |
| counter | 0.55 | guide-tone lines and arpeggios |
| extra | 0.75 | percussion, stabs, second voices |
| triumph | 0.95 | brass and glockenspiel |

The director (`src/music/director.rs`) derives the drive from the game:

* **Menu** plays up to the counter-lines.
* **Build** keeps the bed alone and lets the counter-lines or a distant melody
  come and go every eight bars, so that long sessions stay fresh and quiet.
* **Run** adds drums and melody at once, then more with `intensity` (the
  activity of the simulation, which ebbs over a few beats) and `progress`.
* **Solved** waits for the next beat, plays a two-bar fanfare in the key of the
  theme and restarts the piece from the top with everything on. After 16 bars it
  settles down.

Layers enter on beats and leave on bars. Goal chimes and placed notes land on the
next half beat and are built from the chord that sounds there.

Rendering plays every distinct note once and places copies, which makes a theme
cheap: 1.0 to 1.9 s on two threads of a desktop CPU, 1.8 to 2.7 s of CPU time,
and 45 to 57 MB. Tails that ring past the end are folded back onto the start, so
loops are seamless by construction. Two themes stay in memory. Everything but
the triumph layer adds up to -18 dBFS RMS.

Unit tests check every melody note against its chord: accented and held notes
must be chord tones or good tensions, anything else must be a short passing
note that moves on by step.

## Checking the result

```sh
cargo run --release -p pf-audio --example render_demo -- OUTPUT_DIR
```

writes one WAV per theme moving through all phases, one with all sound effects,
and text files that say what happens when.

## Sound effects

The files in `assets/sfx` are built from the original recordings by
`crates/pf-audio/tools/pack_sfx.py`, which trims, layers, pitches and levels
them. Its recipes are the source of the following table (`--list` prints it).
The recordings are by

* **Kenney** ([kenney.nl](https://www.kenney.nl)): *Impact Sounds* 1.0 and
  *Interface Sounds* 1.0, [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
* **Oculus VR, LLC**: *Oculus Audio Pack 01*,
  [CC BY 4.0](licenses/audio/CC-BY-4.0.txt), obtained from
  [facebookincubator/Meta-open-sound](https://github.com/facebookincubator/Meta-open-sound).

| Files | Recordings | Licence |
| --- | --- | --- |
| `wood_light_*.ogg` | Kenney Impact Sounds: `impactWood_light_{000,001,002,003,004}` | CC0 1.0 |
| `wood_medium_*.ogg` | Kenney Impact Sounds: `impactPlank_medium_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactWood_medium_{000,001,002,003,004}` | CC0 1.0 |
| `wood_heavy_*.ogg` | Kenney Impact Sounds: `impactPlank_medium_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactWood_heavy_{000,001,002,003,004}` | CC0 1.0 |
| `metal_light_*.ogg` | Kenney Impact Sounds: `impactMetal_light_{000,001,002,003,004}` | CC0 1.0 |
| `metal_medium_*.ogg` | Kenney Impact Sounds: `impactMetal_medium_{000,001,002,003,004}` | CC0 1.0 |
| `metal_heavy_*.ogg` | Kenney Impact Sounds: `impactMetal_heavy_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactPlate_medium_{000,001,002,003,004}` | CC0 1.0 |
| `stone_light_*.ogg` | Kenney Impact Sounds: `impactGeneric_light_{000,001,002,003,004}` | CC0 1.0 |
| `stone_medium_*.ogg` | Kenney Impact Sounds: `footstep_concrete_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactGeneric_light_{000,001,002,003,004}` | CC0 1.0 |
| `stone_heavy_*.ogg` | Kenney Impact Sounds: `impactGeneric_light_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactMining_{000,001,002,003,004}` | CC0 1.0 |
| `glass_light_*.ogg` | Kenney Impact Sounds: `impactGlass_light_{000,001,002,003,004}` | CC0 1.0 |
| `glass_medium_*.ogg` | Kenney Impact Sounds: `impactGlass_medium_{000,001,002,003,004}` | CC0 1.0 |
| `glass_heavy_*.ogg` | Kenney Impact Sounds: `impactGlass_heavy_{000,001,002,003,004}` | CC0 1.0 |
| `soft_light_*.ogg` | Kenney Impact Sounds: `footstep_carpet_{000,001,002,003,004}` | CC0 1.0 |
| `soft_medium_*.ogg` | Kenney Impact Sounds: `footstep_carpet_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactSoft_medium_{000,001,002,003,004}` | CC0 1.0 |
| `soft_heavy_*.ogg` | Kenney Impact Sounds: `impactPunch_medium_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactSoft_heavy_{000,001,002,003,004}` | CC0 1.0 |
| `plastic_light_*.ogg` | Oculus Audio Pack 01: `PLASImpt_PlasticCupDrop_OS_01`<br>Oculus Audio Pack 01: `PLASImpt_PlasticObjDrop_OS_01` | CC BY 4.0 |
| `plastic_medium_*.ogg` | Oculus Audio Pack 01: `PLASImpt_PlasticBottleDrop_OS_01`<br>Oculus Audio Pack 01: `PLASImpt_PlasticObjDrop_OS_01` | CC BY 4.0 |
| `plastic_heavy_*.ogg` | Kenney Impact Sounds: `impactPunch_medium_{000,002,003}`<br>Oculus Audio Pack 01: `PLASImpt_PlasticBottleDrop_OS_01`<br>Oculus Audio Pack 01: `PLASImpt_PlasticObjDrop_OS_01` | CC BY 4.0, CC0 1.0 |
| `trampoline_*.ogg` | Oculus Audio Pack 01: `TOONBoing_BounceCartoony_OS_{01,02,04}` | CC BY 4.0 |
| `rope_cut_*.ogg` | Kenney Impact Sounds: `impactWood_light_{001,003}`<br>Oculus Audio Pack 01: `PAPRRip_PaperTear_OS_01` | CC BY 4.0, CC0 1.0 |
| `shatter_wood_*.ogg` | Kenney Impact Sounds: `impactPlank_medium_{000,001,003,004}`<br>Kenney Impact Sounds: `impactWood_light_{000,002,004}`<br>Oculus Audio Pack 01: `PAPRRip_PaperTear_OS_01`<br>Oculus Audio Pack 01: `WOODImpt_LargeWoodDrop_OS_01` | CC BY 4.0, CC0 1.0 |
| `shatter_brick_*.ogg` | Kenney Impact Sounds: `footstep_snow_{001,003}`<br>Kenney Impact Sounds: `impactGeneric_light_{000,001,002,003,004}`<br>Kenney Impact Sounds: `impactMining_{001,003}` | CC0 1.0 |
| `shatter_glass_*.ogg` | Oculus Audio Pack 01: `GLASBrk_GlassBottleBreak_OS_01`<br>Oculus Audio Pack 01: `GLASBrk_WindowPaneSmallBreak_OS_01` | CC BY 4.0 |
| `switch_on_*.ogg` | Oculus Audio Pack 01: `MECHSwtch_SwitchSmallOn_OS_{01,02}` | CC BY 4.0 |
| `switch_off_*.ogg` | Oculus Audio Pack 01: `MECHSwtch_SwitchSmallOff_OS_{01,02}` | CC BY 4.0 |
| `button_down_*.ogg` | Oculus Audio Pack 01: `UIClick_WoodConfirm_OS_01` | CC BY 4.0 |
| `button_up_1.ogg` | Oculus Audio Pack 01: `UIClick_WoodBack_OS_01` | CC BY 4.0 |
| `lamp_click_*.ogg` | Kenney Interface Sounds: `click_001`<br>Oculus Audio Pack 01: `MECHSwtch_SwitchSmallOn_OS_01` | CC BY 4.0, CC0 1.0 |
| `bell_*.ogg` | Kenney Impact Sounds: `impactBell_heavy_{000,001,002}`<br>Kenney Impact Sounds: `impactMetal_light_{000,001,002}` | CC0 1.0 |
| `glove_punch_*.ogg` | Kenney Impact Sounds: `impactPunch_medium_{001,002,003}`<br>Oculus Audio Pack 01: `FGHTImpt_PunchHarder_OS_{01,02,04}`<br>Oculus Audio Pack 01: `WHSH_WhooshMedium_OS_{01,02,03}` | CC BY 4.0, CC0 1.0 |
| `scissors_*.ogg` | Oculus Audio Pack 01: `WEAPSwrd_SwordScrape_OS_{01,02}`<br>Oculus Audio Pack 01: `WEAPSwrd_Sword_OS_01` | CC BY 4.0 |
| `gear_jam_1.ogg` | Kenney Impact Sounds: `impactMetal_medium_002`<br>Oculus Audio Pack 01: `MECHLvr_LeverPull_OS_03` | CC BY 4.0, CC0 1.0 |
| `ui_hover_1.ogg` | Kenney Interface Sounds: `tick_001` | CC0 1.0 |
| `ui_click_1.ogg` | Oculus Audio Pack 01: `UIClick_WoodConfirm_OS_01` | CC BY 4.0 |
| `ui_back_1.ogg` | Oculus Audio Pack 01: `UIClick_WoodBack_OS_01` | CC BY 4.0 |
| `ui_pick_1.ogg` | Kenney Impact Sounds: `impactWood_light_001`<br>Kenney Interface Sounds: `click_002` | CC0 1.0 |
| `ui_place_1.ogg` | Kenney Impact Sounds: `impactPlank_medium_002`<br>Kenney Interface Sounds: `click_002` | CC0 1.0 |
| `ui_rotate_1.ogg` | Oculus Audio Pack 01: `MECHSwtch_SwitchSmallOff_OS_02` | CC BY 4.0 |
| `ui_invalid_1.ogg` | Oculus Audio Pack 01: `UIAlert_WoodError_OS_01` | CC BY 4.0 |
| `ui_tab_1.ogg` | Oculus Audio Pack 01: `UIClick_WoodOpen_OS_01` | CC BY 4.0 |
| `machine_start_1.ogg` | Kenney Impact Sounds: `impactWood_medium_002`<br>Oculus Audio Pack 01: `MECHLvr_LeverPull_OS_05`<br>Oculus Audio Pack 01: `MECHSwtch_SwitchSmallOn_OS_01` | CC BY 4.0, CC0 1.0 |
| `machine_stop_1.ogg` | Oculus Audio Pack 01: `MECHLvr_LeverPull_OS_06` | CC BY 4.0 |
| `goal_met_1.ogg` | Kenney Interface Sounds: `confirmation_001` | CC0 1.0 |
| `solved_1.ogg` | Kenney Interface Sounds: `confirmation_001` | CC0 1.0 |
| `loop_fan.ogg` | Oculus Audio Pack 01: `MACHFan_Fan_LOOP_01` | CC BY 4.0 |
| `loop_motor.ogg` | Oculus Audio Pack 01: `MACHMisc_MachineHum_LOOP_02`<br>Oculus Audio Pack 01: `TOOLPowr_PowerTool_OS_03` | CC BY 4.0 |
| `loop_conveyor.ogg` | Oculus Audio Pack 01: `MACHMisc_MachineGeneric_LOOP_01` | CC BY 4.0 |
| `loop_hamster_wheel.ogg` | Kenney Impact Sounds: `footstep_carpet_{001,003}`<br>Kenney Impact Sounds: `impactWood_light_002`<br>Oculus Audio Pack 01: `MACHMisc_MachineGeneric_LOOP_01`<br>Oculus Audio Pack 01: `WOODFric_CreaksCreepy_OS_02` | CC BY 4.0, CC0 1.0 |
| `loop_gears.ogg` | Kenney Impact Sounds: `impactWood_light_003`<br>Oculus Audio Pack 01: `CLOCKTick_ClockCreepy_OS_01`<br>Oculus Audio Pack 01: `MACHMisc_MachineHum_LOOP_01` | CC BY 4.0, CC0 1.0 |
| `loop_mouse.ogg` | Kenney Impact Sounds: `impactGeneric_light_{000,003}`<br>Kenney Impact Sounds: `impactWood_light_{001,004}` | CC0 1.0 |

Rubber impacts, the balloon, the tightening rope, the fuse, the explosion, the
cannon and the rocket are synthesised with tono when the game starts
(`src/sfx/synth.rs`) and share the licence of this project.
