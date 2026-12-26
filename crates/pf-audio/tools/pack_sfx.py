#!/usr/bin/env python3
"""Builds assets/sfx from the original recordings.

    pack_sfx.py KENNEY_IMPACT_DIR KENNEY_INTERFACE_DIR OCULUS_OGG_DIR OUTPUT_DIR

Needs numpy, scipy and an ffmpeg with libvorbis. Every take is trimmed, layered
where noted, levelled to the same perceived loudness and stored as mono Vorbis.
The recipe table below is also the provenance record: with `--list` in place of
the output directory the script prints the source table used in docs/AUDIO.md.
"""

import subprocess
import sys
from pathlib import Path

import numpy as np
from scipy import signal

RATE = 48000
OUT_RATE = 44100
LOUDNESS = -15.0  # dBFS of the loudest 40 ms, K-weighted
CEILING = 0.89
LOOP_LOUDNESS = -21.0

K, U, O = "kenney-impact", "kenney-interface", "oculus"


def layer(src, name, gain=0.0, pitch=1.0, at=0.0, lo=None, hi=None, cut=None):
    """One recording inside a take. `cut` is a (start, length) window in s."""
    return dict(src=src, name=name, gain=gain, pitch=pitch, at=at, lo=lo, hi=hi, cut=cut)


def takes(src, stem, count=5, body=None, **kw):
    """`count` numbered Kenney takes, each optionally with a second layer."""
    out = []
    for i in range(count):
        layers = [layer(src, f"{stem}_{i:03}", **kw)]
        if body:
            extra, options = body
            layers.append(layer(src, f"{extra}_{i:03}", **options))
        out.append(layers)
    return out


def one(src, name, **kw):
    return [layer(src, name, **kw)]


# Small speakers cannot play the lowest octaves, so every heavy hit gets a
# second layer that carries it in the midrange.
ONE_SHOTS = {
    "wood_light": takes(K, "impactWood_light"),
    "wood_medium": takes(K, "impactWood_medium", body=("impactPlank_medium", dict(gain=-5))),
    "wood_heavy": takes(K, "impactWood_heavy", body=("impactPlank_medium", dict(gain=-2, pitch=0.82))),
    "metal_light": takes(K, "impactMetal_light"),
    "metal_medium": takes(K, "impactMetal_medium"),
    "metal_heavy": takes(K, "impactMetal_heavy", body=("impactPlate_medium", dict(gain=-4, pitch=0.9))),
    "stone_light": takes(K, "impactGeneric_light", pitch=1.25),
    "stone_medium": takes(K, "footstep_concrete", body=("impactGeneric_light", dict(gain=-3, pitch=0.85))),
    "stone_heavy": takes(K, "impactMining", hi=6500, body=("impactGeneric_light", dict(gain=0, pitch=0.6))),
    "glass_light": takes(K, "impactGlass_light"),
    "glass_medium": takes(K, "impactGlass_medium"),
    "glass_heavy": takes(K, "impactGlass_heavy"),
    "soft_light": takes(K, "footstep_carpet"),
    "soft_medium": takes(K, "impactSoft_medium", body=("footstep_carpet", dict(gain=-4, pitch=0.85))),
    "soft_heavy": takes(K, "impactSoft_heavy", body=("impactPunch_medium", dict(gain=-3, pitch=0.8))),
    "plastic_light": [
        one(O, "PLASImpt_PlasticObjDrop_OS_01", pitch=1.2, cut=(0, 0.2)),
        one(O, "PLASImpt_PlasticObjDrop_OS_01", pitch=1.35, cut=(0, 0.2)),
        one(O, "PLASImpt_PlasticCupDrop_OS_01", cut=(0, 0.16)),
    ],
    "plastic_medium": [
        one(O, "PLASImpt_PlasticBottleDrop_OS_01", cut=(0, 0.22)),
        one(O, "PLASImpt_PlasticBottleDrop_OS_01", pitch=1.12, cut=(0, 0.22)),
        one(O, "PLASImpt_PlasticObjDrop_OS_01", pitch=0.9, cut=(0, 0.25)),
    ],
    "plastic_heavy": [
        one(O, "PLASImpt_PlasticBottleDrop_OS_01", pitch=0.72, cut=(0, 0.3))
        + one(K, "impactPunch_medium_000", gain=-4, pitch=1.2),
        one(O, "PLASImpt_PlasticBottleDrop_OS_01", pitch=0.65, cut=(0, 0.3))
        + one(K, "impactPunch_medium_002", gain=-4, pitch=1.2),
        one(O, "PLASImpt_PlasticObjDrop_OS_01", pitch=0.6, cut=(0, 0.3))
        + one(K, "impactPunch_medium_003", gain=-4, pitch=1.2),
    ],
    "trampoline": [one(O, f"TOONBoing_BounceCartoony_OS_{i:02}", pitch=p) for i, p in ((1, 0.8), (2, 0.8), (4, 0.9))],
    "rope_cut": [
        one(O, "PAPRRip_PaperTear_OS_01", cut=(0.02, 0.16), pitch=0.8, hi=7000)
        + one(K, "impactWood_light_001", at=0.07, gain=-6, pitch=1.3),
        one(O, "PAPRRip_PaperTear_OS_01", cut=(0.25, 0.16), pitch=0.75, hi=7000)
        + one(K, "impactWood_light_003", at=0.07, gain=-6, pitch=1.3),
    ],
    "shatter_wood": [
        one(O, "WOODImpt_LargeWoodDrop_OS_01")
        + one(K, "impactPlank_medium_001", gain=-3, pitch=0.8)
        + one(K, "impactPlank_medium_003", gain=-7, at=0.09, pitch=1.1)
        + one(K, "impactWood_light_002", gain=-9, at=0.17)
        + one(K, "impactWood_light_004", gain=-11, at=0.29, pitch=1.2)
        + one(O, "PAPRRip_PaperTear_OS_01", gain=-10, pitch=0.6, hi=5000, cut=(0, 0.35)),
        one(O, "WOODImpt_LargeWoodDrop_OS_01", pitch=0.9)
        + one(K, "impactPlank_medium_000", gain=-3, pitch=0.7)
        + one(K, "impactPlank_medium_004", gain=-6, at=0.12)
        + one(K, "impactWood_light_000", gain=-9, at=0.22, pitch=1.1)
        + one(O, "PAPRRip_PaperTear_OS_01", gain=-10, pitch=0.55, hi=5000, cut=(0.1, 0.35)),
    ],
    "shatter_brick": [
        one(K, "impactMining_001", hi=6500)
        + one(K, "impactGeneric_light_000", gain=-2, pitch=0.55)
        + one(K, "impactGeneric_light_002", gain=-6, at=0.08, pitch=0.9)
        + one(K, "impactGeneric_light_003", gain=-9, at=0.18, pitch=1.2)
        + one(K, "impactGeneric_light_004", gain=-12, at=0.31, pitch=1.4)
        + one(K, "footstep_snow_001", gain=-6, at=0.02, pitch=0.9),
        one(K, "impactMining_003", hi=6500)
        + one(K, "impactGeneric_light_001", gain=-2, pitch=0.6)
        + one(K, "impactGeneric_light_004", gain=-7, at=0.11)
        + one(K, "impactGeneric_light_000", gain=-10, at=0.24, pitch=1.3)
        + one(K, "footstep_snow_003", gain=-6, at=0.02, pitch=0.8),
    ],
    "shatter_glass": [
        one(O, "GLASBrk_GlassBottleBreak_OS_01", hi=11000),
        one(O, "GLASBrk_WindowPaneSmallBreak_OS_01", hi=10000),
    ],
    "switch_on": [one(O, f"MECHSwtch_SwitchSmallOn_OS_{i:02}", hi=9000) for i in (1, 2)],
    "switch_off": [one(O, f"MECHSwtch_SwitchSmallOff_OS_{i:02}", hi=9000) for i in (1, 2)],
    "button_down": [one(O, "UIClick_WoodConfirm_OS_01"), one(O, "UIClick_WoodConfirm_OS_01", pitch=0.93)],
    "button_up": [one(O, "UIClick_WoodBack_OS_01", pitch=1.2)],
    "lamp_click": [one(O, "MECHSwtch_SwitchSmallOn_OS_01", pitch=1.35), one(U, "click_001", pitch=0.8)],
    "bell": [one(K, f"impactBell_heavy_{i:03}", pitch=1.5) + one(K, f"impactMetal_light_{i:03}", gain=-13) for i in range(3)],
    "glove_punch": [
        one(O, f"WHSH_WhooshMedium_OS_0{i}", gain=-4, cut=(0.02, 0.2))
        + one(O, f"FGHTImpt_PunchHarder_OS_0{j}", at=0.05)
        + one(K, f"impactPunch_medium_00{i}", gain=-2, at=0.05)
        for i, j in ((1, 1), (2, 2), (3, 4))
    ],
    "scissors": [
        one(O, "WEAPSwrd_SwordScrape_OS_01", gain=-5, cut=(0.12, 0.13), pitch=1.3)
        + one(O, "WEAPSwrd_Sword_OS_01", at=0.09, pitch=1.4),
        one(O, "WEAPSwrd_SwordScrape_OS_02", gain=-5, cut=(0.2, 0.13), pitch=1.3)
        + one(O, "WEAPSwrd_Sword_OS_01", at=0.09, pitch=1.55),
    ],
    "gear_jam": [
        one(O, "MECHLvr_LeverPull_OS_03", hi=8000) + one(K, "impactMetal_medium_002", gain=-5, pitch=0.8),
    ],
    "ui_hover": one(U, "tick_001", hi=5000, pitch=0.7),
    "ui_click": one(O, "UIClick_WoodConfirm_OS_01", pitch=1.12, cut=(0, 0.2)),
    "ui_back": one(O, "UIClick_WoodBack_OS_01"),
    "ui_pick": one(K, "impactWood_light_001", pitch=1.5) + one(U, "click_002", gain=-8, pitch=0.8),
    "ui_place": one(K, "impactPlank_medium_002", pitch=1.15) + one(U, "click_002", gain=-10, pitch=0.7),
    "ui_rotate": one(O, "MECHSwtch_SwitchSmallOff_OS_02", pitch=1.2, hi=8000),
    "ui_invalid": one(O, "UIAlert_WoodError_OS_01"),
    "ui_tab": one(O, "UIClick_WoodOpen_OS_01", hi=9000),
    "machine_start": one(O, "MECHLvr_LeverPull_OS_05", hi=9000)
    + one(K, "impactWood_medium_002", at=0.19, gain=-5)
    + one(O, "MECHSwtch_SwitchSmallOn_OS_01", at=0.18, gain=-7, pitch=0.8),
    "machine_stop": one(O, "MECHLvr_LeverPull_OS_06", hi=9000),
    "goal_met": one(U, "confirmation_001"),
    "solved": one(U, "confirmation_001") + one(U, "confirmation_001", at=0.16, pitch=1.26)
    + one(U, "confirmation_001", at=0.32, pitch=1.5) + one(U, "confirmation_001", at=0.48, pitch=2.0),
}


def pulses(times, choices, seconds, wrap):
    """Hits at `times`, repeated with period `wrap` until `seconds`."""
    out = []
    for i, t in enumerate(times):
        src, name, options = choices[i % len(choices)]
        options = dict(options)
        extra = options.pop("gain", 0.0)
        while t < seconds:
            out.append(layer(src, name, at=t, gain=extra, **options))
            t += wrap
    return out


# The game blends the last 0.25 s of a loop into its start, so rhythmic loops
# last a whole number of periods plus that blend.
BLEND = 0.25
LOOPS = {
    "fan": (4.0, one(O, "MACHFan_Fan_LOOP_01", cut=(1, 4.0), lo=90)),
    "motor": (2.7, one(O, "TOOLPowr_PowerTool_OS_03", cut=(0.5, 2.7), pitch=0.6, hi=4500, lo=70)
              + one(O, "MACHMisc_MachineHum_LOOP_02", cut=(2, 2.7), gain=2, hi=3000, lo=70)),
    "conveyor": (6.0, one(O, "MACHMisc_MachineGeneric_LOOP_01", cut=(4, 6.0), lo=100)),
    "hamster_wheel": (
        2.0 + BLEND,
        pulses([0.0, 0.12, 0.25, 0.36, 0.5, 0.63, 0.74, 0.87],
               [(K, "footstep_carpet_001", dict(pitch=1.7)), (K, "footstep_carpet_003", dict(pitch=1.9, gain=-3)),
                (K, "impactWood_light_002", dict(pitch=1.4, gain=-9))], 2.0 + BLEND, 1.0)
        + pulses([0.05, 0.55], [(O, "WOODFric_CreaksCreepy_OS_02", dict(cut=(2.2, 0.16), pitch=2.0, gain=-13)),
                                (O, "WOODFric_CreaksCreepy_OS_02", dict(cut=(1.0, 0.13), pitch=2.0, gain=-15))],
                 2.0 + BLEND, 1.0)
        + one(O, "MACHMisc_MachineGeneric_LOOP_01", cut=(12, 2.0 + BLEND), gain=-9, lo=250, hi=3000),
    ),
    "gears": (
        2.0 + BLEND,
        pulses([i / 8 for i in range(8)],
               [(O, "CLOCKTick_ClockCreepy_OS_01", dict(cut=(0.0, 0.11), pitch=1.3)),
                (O, "CLOCKTick_ClockCreepy_OS_01", dict(cut=(0.54, 0.11), pitch=1.25, gain=-3)),
                (K, "impactWood_light_003", dict(pitch=1.8, gain=-8))], 2.0 + BLEND, 1.0)
        + one(O, "MACHMisc_MachineHum_LOOP_01", cut=(4, 2.0 + BLEND), gain=-8, lo=150, hi=2500),
    ),
    "mouse": (
        1.5 + BLEND,
        pulses([0.0, 0.07, 0.15, 0.21, 0.29, 0.36, 0.44],
               [(K, "impactGeneric_light_000", dict(pitch=2.2)), (K, "impactWood_light_001", dict(pitch=2.4, gain=-3)),
                (K, "impactGeneric_light_003", dict(pitch=2.5, gain=-2)), (K, "impactWood_light_004", dict(pitch=2.2, gain=-4))],
               1.5 + BLEND, 0.5),
    ),
}


def load(roots, item):
    path = Path(roots[item["src"]]) / f"{item['name']}.ogg"
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(path), "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"],
        check=True, capture_output=True).stdout
    x = np.frombuffer(raw, "<f4").astype(np.float64)
    if item["cut"]:
        start, length = (int(v * RATE) for v in item["cut"])
        # The window is given in finished time, before the change of pitch.
        x = x[start:start + int(length * item["pitch"]) + 1].copy()
        fade = min(len(x) // 4, int(0.012 * RATE))
        x[-fade:] *= np.linspace(1, 0, fade)
        x[:96] *= np.linspace(0, 1, 96)
    if item["pitch"] != 1.0:
        x = signal.resample_poly(x, 1000, round(1000 * item["pitch"]))
    for cutoff, kind in ((item["lo"], "high"), (item["hi"], "low")):
        if cutoff:
            x = signal.sosfilt(signal.butter(2, cutoff, kind, fs=RATE, output="sos"), x)
    peak = np.abs(x).max()
    return x / peak * 10 ** (item["gain"] / 20)


def mix(roots, items):
    tracks = [(int(item["at"] * RATE), load(roots, item)) for item in items]
    out = np.zeros(max(at + len(x) for at, x in tracks))
    for at, x in tracks:
        out[at:at + len(x)] += x
    return out


def k_weighted(x):
    shelf = signal.lfilter([1.53512485958697, -2.69169618940638, 1.19839281085285],
                           [1.0, -1.69065929318241, 0.73248077421585], x)
    return signal.lfilter([1.0, -2.0, 1.0], [1.0, -1.99004745483398, 0.99007225036621], shelf)


def level(x, seconds):
    n = int(seconds * RATE)
    power = np.convolve(k_weighted(x) ** 2, np.ones(n) / n)
    return 10 * np.log10(power.max() + 1e-12)


def shape_one_shot(x):
    # Remove rumble that only eats headroom, then the silence on both ends.
    x = signal.sosfilt(signal.butter(2, 35, "high", fs=RATE, output="sos"), x)
    loud = np.nonzero(np.abs(x) > np.abs(x).max() * 0.02)[0][0]
    x = x[max(0, loud - 48):]
    n = int(0.01 * RATE)
    envelope = np.sqrt(np.convolve(x ** 2, np.ones(n) / n, "same"))
    end = np.nonzero(envelope > envelope.max() * 10 ** (-46 / 20))[0][-1]
    x = x[:end + n]
    attack, release = 32, min(len(x) // 3, int(0.03 * RATE))
    x[:attack] *= np.linspace(0, 1, attack)
    x[-release:] *= np.cos(np.linspace(0, np.pi / 2, release)) ** 2
    gain = 10 ** ((LOUDNESS - level(x, 0.04)) / 20)
    # Let very short transients exceed the ceiling a little and round them off.
    x = x * min(gain, 1.6 * CEILING / np.abs(x).max())
    return CEILING * np.tanh(x / CEILING) if np.abs(x).max() > CEILING else x


def shape_loop(x, seconds):
    x = x[:int(seconds * RATE)]
    gain = 10 ** ((LOOP_LOUDNESS - level(x, 0.4)) / 20)
    return x * min(gain, CEILING / np.abs(x).max())


def store(x, path):
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(RATE), "-ac", "1", "-i", "-", "-ar", str(OUT_RATE),
         "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:a", "+bitexact",
         "-c:a", "libvorbis", "-q:a", "4", str(path)],
        input=x.astype("<f4").tobytes(), check=True)


def print_sources(recipes):
    """Markdown table of the recordings in every file."""
    files = {name + ("_*" if len(t) > 1 else "_1"): t for name, t in recipes.items()}
    files |= {f"loop_{name}": [items] for name, (_, items) in LOOPS.items()}
    print("| Files | Recordings | Licence |\n| --- | --- | --- |")
    for name, value in files.items():
        used = {(i["src"], i["name"]) for take in value for i in take}
        # Numbered takes used as a complete set are listed once.
        groups = {}
        for src, item in sorted(used):
            stem, _, number = item.rpartition("_")
            groups.setdefault((src, stem), []).append(number)
        text = []
        for (src, stem), numbers in groups.items():
            label = {K: "Kenney Impact Sounds", U: "Kenney Interface Sounds", O: "Oculus Audio Pack 01"}[src]
            text.append(f"{label}: `{stem}_{{{','.join(numbers)}}}`" if len(numbers) > 1 else f"{label}: `{stem}_{numbers[0]}`")
        licences = sorted({"CC BY 4.0" if src == O else "CC0 1.0" for src, _ in used})
        print(f"| `{name}.ogg` | {'<br>'.join(text)} | {', '.join(licences)} |")


def main():
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    recipes = {name: [t] if isinstance(t[0], dict) else t for name, t in ONE_SHOTS.items()}
    if sys.argv[4] == "--list":
        print_sources(recipes)
        return
    roots = dict(zip((K, U, O), sys.argv[1:4]))
    out = Path(sys.argv[4])
    for name, value in recipes.items():
        for i, items in enumerate(value, 1):
            store(shape_one_shot(mix(roots, items)), out / f"{name}_{i}.ogg")
    for name, (seconds, items) in LOOPS.items():
        store(shape_loop(mix(roots, items), seconds), out / f"loop_{name}.ogg")


if __name__ == "__main__":
    main()
