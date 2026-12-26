#include "sprite.hlsli"

cbuffer VertexUniforms : PF_UNIFORMS_VERTEX(0)
{
    float4x4 view_projection;
};

struct Input
{
    PF_LOCATION(0) float4 centre_kind : TEXCOORD0;
    PF_LOCATION(1) float4 axis_u_seed : TEXCOORD1;
    PF_LOCATION(2) float4 axis_v_extra : TEXCOORD2;
    PF_LOCATION(3) float4 color : TEXCOORD3;
};

SpriteVaryings main(Input input, uint id : SV_VertexID)
{
    // Two triangles: 0 1 2, 2 1 3.
    uint corner = id < 3 ? id : (id == 3 ? 2 : (id == 4 ? 1 : 3));
    float2 uv = float2(corner & 1u, corner >> 1u) * 2.0 - 1.0;
    float3 u = input.axis_u_seed.xyz;
    float3 v = input.axis_v_extra.xyz;
    float3 world = input.centre_kind.xyz + u * uv.x + v * uv.y;

    SpriteVaryings output;
    output.clip = mul(view_projection, float4(world, 1.0));
    output.position = float4(world, output.clip.w);
    output.uv = uv;
    output.color = input.color;
    output.shape = float4(input.centre_kind.w, input.axis_u_seed.w, input.axis_v_extra.w, length(v));
    output.normal = normalize(cross(u, v));
    return output;
}
