# `assets/env/environment.bin`

Prefiltered image based lighting, computed offline and uploaded as is. All
values are little endian and tightly packed.

| Offset | Type | Value |
| --- | --- | --- |
| 0 | `[u8; 4]` | Magic `PFEV` |
| 4 | `u32` | Version, `1` |
| 8 | `u32` | `face_size`: side of mip 0 in texels, a power of two from 16 to 512. **Use 256.** |
| 12 | `u32` | `mip_count`, at least 2 and at most `log2(face_size) + 1`. **Use 7** (256 down to 4). |
| 16 | `[[f32; 3]; 9]` | Spherical harmonics irradiance, linear RGB (108 bytes) |
| 124 | `[f16; 4]` texels | Radiance cubemap: mip 0 first; inside a mip the faces `+X, -X, +Y, -Y, +Z, -Z`; inside a face rows from top to bottom, RGBA with A = 1 |

File size: `124 + 8 * 6 * sum((face_size >> mip)^2 for mip in 0..mip_count)`.
With the recommended sizes that is 4 194 172 bytes. A file of any other length
is rejected and the renderer falls back to a procedural environment.

## Directions

World space is right-handed, `+y` is up and `+z` points at the viewer, so the
hemisphere *behind the viewer* (`+z`) is what the machine parts reflect most.
For texel `(x, y)` of a face with `u = 2 * (x + 0.5) / size - 1` and
`v = 2 * (y + 0.5) / size - 1` (`v` grows downwards), the unnormalised
direction is the usual Vulkan and Direct3D convention:

| Face | Direction |
| --- | --- |
| `+X` | `( 1, -v, -u)` |
| `-X` | `(-1, -v,  u)` |
| `+Y` | `( u,  1,  v)` |
| `-Y` | `( u, -1, -v)` |
| `+Z` | `( u, -v,  1)` |
| `-Z` | `(-u, -v, -1)` |

A equirectangular source image is looked up with
`s = 0.5 + atan2(d.x, -d.z) / (2 * pi)` and `t = acos(d.y) / pi`, so the centre
of the image is `-z` (the wall behind the machine). Any horizontal offset is
fine as long as the brightest windows or lamps end up around the upper left on
the `+z` side, roughly towards `(-0.45, 0.75, 0.6)`, which is where the default
sun comes from.

## Prefiltering

Mip `m` holds the environment convolved with the GGX distribution for the
perceptual roughness `r = m / (mip_count - 1)` with `alpha = r * r` (mip 0 is
the unfiltered map), using the common `N = V = R` simplification:

```text
for each Hammersley sample xi:
    H = importance_sample_ggx(xi, alpha) around N
    L = 2 * dot(N, H) * H - N
    if dot(N, L) > 0:
        sum    += radiance(L, lod) * dot(N, L)
        weight += dot(N, L)
result = sum / weight
```

Sample mip-mapped source radiance with
`lod = 0.5 * log2(omega_sample / omega_texel)` to avoid fireflies. 256 samples
per texel or more are enough that way.

## Spherical harmonics

The nine coefficients, in the order
`L00, L1-1, L10, L11, L2-2, L2-1, L20, L21, L22`, are those of the *cosine
convolved radiance divided by pi*: evaluating them for a normal gives the value
that a white Lambertian surface reflects. For a constant environment of radiance
1 the evaluation is 1 for every normal.

```text
c[i] = band[i] * integral over the sphere of radiance(d) * Y[i](d)
band = 1 for L00, 2/3 for L1*, 1/4 for L2*

Y = 0.282095, 0.488603 y, 0.488603 z, 0.488603 x,
    1.092548 x y, 1.092548 y z, 0.315392 (3 z^2 - 1), 1.092548 x z,
    0.546274 (x^2 - y^2)

E(n) = sum(c[i] * Y[i](n))
```

## Scale

Absolute scale does not matter: the renderer normalises the average of `E` over
the sphere to a fixed luminance on load. Keep values finite, not negative and
below 65504 so they fit a half float. Clamp the source around 60 times its
average luminance; the sun itself is a separate light in the scene, so it must
not be baked in at full strength.
