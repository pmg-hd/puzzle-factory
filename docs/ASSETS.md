# Assets

How the files in `assets/textures`, `assets/env` and `assets/fonts` are made.
The generated files are committed, so nothing here is needed to build or run the
game. The origin and licence of everything is listed in
[THIRD_PARTY.md](THIRD_PARTY.md).

All tools live in the `xtask` crate: `cargo xtask help` lists the commands. The
processing is deterministic, so running it again on the same sources with the
same toolchain gives the same files.

## Textures

Every material of `pf_scene::TextureId` has two seamless 1024x1024 files:

| File | Content |
| --- | --- |
| `<name>_albedo.jpg` | sRGB base colour |
| `<name>_surface.png` | Linear: tangent space normal xy in R and G (OpenGL convention, +y up), roughness in B, ambient occlusion in A |

Neutral materials (`smooth`, `plaster`, `metal_brushed`, `leather`, `felt`,
`rubber`, `rope`, `enamel`) are close to white because the models tint them.
The whole directory should stay below 45 MiB; it is about 33 MiB now.

### Sources

| Textures | Source |
| --- | --- |
| `wood_light` | ambientCG Wood095 |
| `wood_dark` | ambientCG Wood094 |
| `wood_planks` | ambientCG Wood092, cut into boards with bevels, joints and nails |
| `brick_red` | ambientCG Bricks097 |
| `brick_painted` | ambientCG Bricks104 with the brush strokes of Plaster002 and procedural wear |
| `concrete` | ambientCG Concrete012 |
| `plaster` | ambientCG Plaster001 |
| `metal_worn` | ambientCG Metal055A and Metal063 with procedural rust |
| `smooth`, `metal_brushed`, `metal_plate`, `leather`, `felt`, `rubber`, `rope`, `enamel`, `wicker` | Procedural, `xtask/src/textures/procedural.rs` |

Put the 2K JPG maps of the scans in one flat directory under their original
names, for example `Wood095_2K-JPG_Color.jpg`. Each set needs `Color`,
`NormalGL` and `Roughness`, and either `AmbientOcclusion` or `Displacement`.
They can be downloaded from <https://ambientcg.com>, or from two GitHub
repositories that mirror them:

```sh
mkdir -p raw && cd raw
git clone --filter=blob:none --no-checkout https://github.com/petroulacl/fps-asset-kit kit
git clone --filter=blob:none --no-checkout https://github.com/petroulacl/fps-buildings-env-kit env-kit

for map in Color NormalGL Roughness AmbientOcclusion Displacement; do
    for set in Bricks097 Bricks104 Metal055A Metal063 Plaster001 Plaster002 Wood092 Wood094 Wood095; do
        file=${set}_2K-JPG_$map.jpg
        # Some sets have no ambient occlusion.
        git -C kit show "HEAD:textures/$set/$file" > "$file" || rm "$file"
    done
    file=Concrete012_2K-JPG_$map.jpg
    git -C env-kit show "HEAD:environment/ground-textures/ambientcg/Concrete012_2K-JPG/$file" \
        > "$file" || rm "$file"
done
```

Then, from the root of the project:

```sh
cargo xtask textures raw
cargo xtask textures raw --only rope,felt --preview target/previews
```

The second form rebuilds only some textures. `--preview` writes 2x2 repeats,
which make seams and distracting repetitions easy to see. A recipe works on
2048x2048 maps that are halved at the end; to add a texture, extend `TextureId`,
write a recipe in `scanned.rs` or `procedural.rs` and select it in
`xtask/src/textures/mod.rs`.

## Environment

`assets/env/environment.bin` holds the image based lighting: a radiance cubemap
prefiltered for growing roughness and the irradiance as spherical harmonics. The
format is documented in
[ENVIRONMENT.md](../crates/pf-render/ENVIRONMENT.md).

The source is Poly Haven's "Workshop" panorama at 1024x512, taken from the
repository of the `@pmndrs/assets` package:

```sh
curl -LO https://raw.githubusercontent.com/pmndrs/assets/d8709a9b11247dc51b72bb32fade56048807d868/src/hdri/workshop.hdr
cargo xtask environment workshop.hdr --rotate 168 --floor-chroma 1.35,0.95,0.6 \
    --max-saturation 0.6 --preview target/environment.png
```

- `--rotate` turns the large windows to the upper left behind the viewer, where
  the key light comes from.
- `--floor-chroma` recolours the bright green floor of the hall as warm wood,
  keeping its brightness, and `--max-saturation` tames vivid objects. Both would
  otherwise tint the shadows and the blurry reflections.
- Texels brighter than 60 times the average are clamped and the average
  luminance is scaled to 1.

Any other equirectangular `.hdr` or `.exr` file works too.

## Fonts

| File | Font |
| --- | --- |
| `ui_regular.ttf` | Barlow Medium with tabular digits |
| `ui_bold.ttf` | Barlow Bold with tabular digits |
| `display.ttf` | Alfa Slab One Regular, unmodified |

The originals come from `ofl/barlow` and `ofl/alfaslabone` in
<https://github.com/google/fonts>. The text renderer has no OpenType features, so
the character map of the two Barlow files points the digits to the equally wide
glyphs that the font provides. Counters and timers then do not jitter. This needs
Python with `fonttools`:

```python
from fontTools.ttLib import TTFont

NAMES = "zero one two three four five six seven eight nine".split()
for source, target in [
    ("Barlow-Medium.ttf", "assets/fonts/ui_regular.ttf"),
    ("Barlow-Bold.ttf", "assets/fonts/ui_bold.ttf"),
]:
    font = TTFont(source)
    for table in font["cmap"].tables:
        for digit, name in enumerate(NAMES):
            if ord("0") + digit in table.cmap:
                table.cmap[ord("0") + digit] = name + ".tf"
    font.save(target)
```

## Shaders

`cargo xtask shaders` compiles the HLSL sources of `pf-render` to
`assets/shaders`. It needs `dxc`, the DirectX shader compiler.

## Packages

| Command | Result |
| --- | --- |
| `cargo xtask dist-windows` | `dist/puzzle-factory-<version>-windows-x86_64/` and a `.zip` of it |
| `cargo xtask dist-linux` | `dist/puzzle-factory-<version>-linux-<arch>/` and a `.tar.gz` of it |
| `cargo xtask android-assets` | Game data in `android/app/src/main/assets`, without the Direct3D shaders |

Packages contain the executable, `assets/`, `levels/`, the licence and the
third-party notices. `dist-windows` also works on Linux; cross compiling needs
`rustup target add x86_64-pc-windows-gnu`, CMake and MinGW-w64. `--no-build`
packages an executable that has been built before.
