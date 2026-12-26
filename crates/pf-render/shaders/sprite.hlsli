// Particles and light beams: camera-facing quads shaped by the fragment stage.

#ifndef PF_SPRITE_HLSLI
#define PF_SPRITE_HLSLI

#include "common.hlsli"

// Values of `kind`, see `sprites.rs`.
#define SPRITE_SMOKE 0
#define SPRITE_FIRE 1
#define SPRITE_SPARK 2
#define SPRITE_DEBRIS 3
#define SPRITE_GLOW 4
#define SPRITE_BEAM 5

// Width of a beam's quad relative to its cone, as in `sprites.rs`.
#define BEAM_MARGIN 1.8

struct SpriteVaryings
{
    float4 clip : SV_Position;
    PF_LOCATION(0) float4 position : TEXCOORD0; // world space, w: view depth
    PF_LOCATION(1) float2 uv : TEXCOORD1;       // -1..1
    PF_LOCATION(2) nointerpolation float4 color : TEXCOORD2;
    PF_LOCATION(3) nointerpolation float4 shape : TEXCOORD3; // kind, seed, extra, size
    PF_LOCATION(4) nointerpolation float3 normal : TEXCOORD4;
};

#endif
