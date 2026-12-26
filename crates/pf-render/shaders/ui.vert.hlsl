// Interface quads. One instance per quad, corners generated from the index.

#include "common.hlsli"

cbuffer UiUniforms : PF_UNIFORMS_VERTEX(0)
{
    float4 ui_target; // 2 / width, 2 / height
};

struct Input
{
    PF_LOCATION(0) float4 rect : TEXCOORD0;
    PF_LOCATION(1) float4 uv : TEXCOORD1;
    PF_LOCATION(2) float4 color : TEXCOORD2;
    PF_LOCATION(3) float4 color2 : TEXCOORD3;
    PF_LOCATION(4) float4 border_color : TEXCOORD4;
    PF_LOCATION(5) float4 shape : TEXCOORD5; // radius, border, softness, rotation
    PF_LOCATION(6) uint texture_kind : TEXCOORD6;
};

struct Output
{
    float4 clip : SV_Position;
    PF_LOCATION(0) float2 uv : TEXCOORD0;
    PF_LOCATION(1) float2 local : TEXCOORD1; // pixels from the centre
    PF_LOCATION(2) nointerpolation float4 color : TEXCOORD2;
    PF_LOCATION(3) nointerpolation float4 color2 : TEXCOORD3;
    PF_LOCATION(4) nointerpolation float4 border_color : TEXCOORD4;
    PF_LOCATION(5) nointerpolation float4 shape : TEXCOORD5;    // radius, border, softness, kind
    PF_LOCATION(6) nointerpolation float2 half_size : TEXCOORD6;
};

Output main(Input input, uint id : SV_VertexID)
{
    uint corner = id < 3 ? id : (id == 3 ? 2 : (id == 4 ? 1 : 3));
    float2 unit = float2(corner & 1u, corner >> 1u);
    float2 half_size = input.rect.zw * 0.5;
    float2 centre = input.rect.xy + half_size;
    // Room for the antialiased edge. Textured quads are exact so that text
    // stays aligned with the pixels.
    float margin = input.texture_kind == 0u ? 1.0 : 0.0;
    float2 local = (unit * 2.0 - 1.0) * (half_size + margin);

    float s, c;
    sincos(input.shape.w, s, c);
    float2 position = centre + float2(local.x * c - local.y * s, local.x * s + local.y * c);

    Output output;
    output.clip = float4(position.x * ui_target.x - 1.0, 1.0 - position.y * ui_target.y, 0.0, 1.0);
    output.uv = lerp(input.uv.xy, input.uv.zw, unit);
    output.local = local;
    output.color = input.color;
    output.color2 = input.color2;
    output.border_color = input.border_color;
    output.shape = float4(input.shape.xyz, float(input.texture_kind));
    output.half_size = half_size;
    return output;
}
