# Audio

`pf-audio` turns game events into sound. It knows nothing about SDL or the
simulation: the game's audio callback pulls interleaved stereo from
`AudioEngine`, and any thread sends requests through a cloneable `AudioHandle`.

```text
 game thread ──AudioHandle──► inbox ──► AudioEngine::fill (audio callback)
                    │                    ├─ Mixer: one-shots and keyed loops
                    ▼                    ├─ MusicPlayer ─► resampler (32 kHz ► device)
              loader thread ──► inbox    └─ volumes ─► density ─► pause gate ─► limiter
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

A single effect is as loud as it is mixed. When many follow each other, as in the
last levels, effects step back by up to 5 dB and the music under them by up to
2.5 dB (`src/density.rs`). That takes half a second to begin and a few seconds to
end, and it depends on the effects as they are heard, so a slider that is down
ducks nothing.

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

A theme is up to six phase-locked stems and a drum kit. While the machine runs, a
stem is wanted when the drive of the moment reaches its threshold:

| Stem | From drive | Content |
| --- | --- | --- |
| bed | 0.00 | pads, plucks, soft bass |
| rhythm | 0.30 | comping or walking bass (`Marimba` and `Clockwork`) |
| lead | 0.35 | the melody |
| counter | 0.55 | guide-tone lines and arpeggios |
| extra | 0.75 | wood blocks, stabs, second voices |
| triumph | 0.95 | brass and glockenspiel |

The director (`src/music/director.rs`) derives the drive from the game:

* **Menu** plays up to the counter-lines.
* **Build** keeps the bed alone and lets the counter-lines or a distant melody
  come and go every eight bars, so that long sessions stay fresh and quiet.
* **Run** brings in the drum kit and the melody, then more with `intensity` (the
  activity of the simulation, which ebbs over a few beats) and `progress`.
* **Solved** waits for the next beat, plays a two-bar fanfare in the key of the
  theme and restarts the piece from the top with everything on. After 16 bars it
  settles down.

Goal chimes and placed notes land on the next half beat and are built from the
chord that sounds there.

### The change between building and running

One piece gains energy; nothing is switched on. What was heard while building
goes on, whatever else happens, and the rest joins one by one:

| After Start | What happens |
| --- | --- |
| next sixteenth, at most 0.3 s | a shaker, hat or ride, softly |
| 0.8 to 2.7 s | the kick grows in |
| 1.6 to 4 s | snare, rim, congas and the rest of the kit |
| from the second beat, over 1.6 s | the comping (`rhythm`) |
| from the third beat, over 1.3 s | the melody, a breath before the first note of a bar that begins a phrase or follows a rest |
| from the fourth beat, over 2 s | counter-lines and extras, if the drive asks for them |

* Two layers never enter on the same beat. All fades follow curves of equal power
  (`src/music/glide.rs`), and gains only ever move along slopes.
* The bed carries on under all of it. It makes room for the others by about 4 dB,
  over four seconds. If it fell further, the new layers would replace the music
  that was there instead of joining it.
* There is no crash and no accent at the entrance. Crashes wait for a goal or the
  celebration, fills until the complete kit has played two plain bars: a roll three
  seconds after Start would sound like a landing.
* If the counter-lines or the distant melody sounded, they stay for at least eight
  bars, even if the drive would not ask for them.
* The tone opens: while building, everything above 2.2 kHz is 6 dB softer.
* Stop is the mirror image, a little slower. The kit thins out from the body over
  the kick to the shaker within seven beats, the layers fade over 2.5 to 4 s. There
  is no final figure, and the piece goes on without a jump.
* Start and Stop in quick succession turn the slopes around from where they are.

### Loudness

Energy comes from rhythm, density and brightness, not from level. The director
(`Deck::wanted_balance`) holds stems and drums together at the loudness of the
phase:

| Phase | In the mix (LUFS) | Default volumes |
| --- | --- | --- |
| Build | -19.6 | -21.4 |
| Run | -18.8 to -18.5 | -20.6 |
| Celebration, then settled | -16.4, -18.3 | -18.4, -20.2 |
| Menu | as the score is mixed | -17.7 |

There is no compressor, which would pump with the kick. When a theme is rendered,
the K-weighted power (ITU-R BS.1770, `src/music/loudness.rs`) of every stem around
every beat and of a stroke of each drum is measured. From these numbers and the
gains of the moment the loudness is known in advance, to within 1 LU for the kit,
and one slow gain for stems and drums makes up for the difference. That is also why
a layer that comes in makes room for itself.

The fanfare is set to a fixed loudest moment, about 2 LU above those of a run.

`tests/transition.rs` holds the limits, measured through the real director at
several start moments in all themes: on average a run is 0.5 to 1 LU louder than
the same bars of the building phase, the short-term loudness from building through
running to building stays within 2.4 LU (2 is the aim), entries are apart, no gain
steps, and the bed never falls by more than 6.5 dB.
Plucked notes make the momentary loudness swing by several LU even if nothing
starts, so its rise around Start is compared with that of the same piece left
alone, and may exceed it by 1.2 LU.

LUFS says little about how full the music is. A model of the ear (ISO 532-1) puts a
run 2 to 4 phon above the building phase although it is less than 1 LU louder,
because the drums fill the gaps between the notes. Raise `RUN_LUFS` with care.

### Drums

Drums are no stems. The pieces of a kit are rendered once, in up to three takes
each, and `src/music/drummer.rs` strikes them live on exact frames of the clock of
the stems. That takes about 2 MB instead of the 2 to 7 MB of loops as long as
the tune, never repeats a bar exactly, and lets the drums react within a beat:

* One number, the *presence*, says how much of the kit is there. It rises within
  eight beats after Start and falls within seven after Stop. What rustles comes
  first and goes last, then the pulse, then all that hits; strokes on the way are
  softer and duller. Until the kit is complete it plays the plain groove without
  fills. Themes without a shaker of their own have a soft `lead_in` bar that
  swells below the change, so that something answers the button at once.
* The *heat*, which is the drive of the director, opens lanes: 0.3 is the light
  beat of the menu, 0.4 the plain groove of a machine that runs, and from about
  0.5 to 0.8 hats, ghost notes, toms and claps join. More comes in at a half bar,
  less at a bar.
* A small fill closes the fourth bar of every eight and a big one the eighth;
  several take turns. Middle parts of a tune have lanes of their own.
* A goal ducks the kit under its chime and is cheered with a crash on the next
  half bar. The fanfare has its own drums and cuts the kit.

| Theme | Kit and groove |
| --- | --- |
| `Menu` | brushes stirring and tapping, warm kick, shaker |
| `Marimba` | swing with a bouncing kick, loose snare, ride; toms in the middle part |
| `Bossa` | surdo-like kick, clave on the rim, shaker, congas that answer |
| `Clockwork` | tin soldier's march: snare ruffs, metallic hats, anvil, low toms |

The grooves are written next to the scores in the grid notation of the project,
one string a bar with eight or sixteen steps: `X x o -` are accents from strong to
barely touched, `.` rests. Low drums are saturated: a phone plays
nothing below about 300 Hz, and the harmonics are what it can play of them.

### Rendering

Rendering plays every distinct note once and places copies, which makes a theme
cheap: 1.0 to 1.9 s on two threads of a desktop CPU, 1.8 to 2.7 s of CPU time,
and 29 to 34 MB. Tails that ring past the end are folded back onto the start, so
loops are seamless by construction. Two themes stay in memory. Everything but the
drums and the triumph layer adds up to -18.5 dBFS RMS.

Unit tests check every melody note against its chord: accented and held notes
must be chord tones or good tensions, anything else must be a short passing
note that moves on by step.

## Checking the result

```sh
cargo run --release -p pf-audio --example render_demo -- OUTPUT_DIR
```

writes one WAV per theme moving through all phases, one of a short attempt from
Start to Stop, one with all sound effects, and text files that say what happens
when.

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
cannon, the rocket and everything about the electromagnet, the lift, the kitchen
timer, the robot cat and the mirror are synthesised with tono when the game starts
(`src/sfx/synth.rs`, `src/sfx/gadgets.rs`) and share the licence of this project.
