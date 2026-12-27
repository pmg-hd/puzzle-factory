// Position-only variant for the shadow map.

#include "common.hlsli"

cbuffer VertexUniforms : PF_UNIFORMS_VERTEX(0)
{
    float4x4 view_projection;
};

struct Input
{
    PF_LOCATION(0) float4 position : TEXCOORD0; // packed, see mesh.vert.hlsl
    PF_LOCATION(1) float4 row0 : TEXCOORD1;
    PF_LOCATION(2) float4 row1 : TEXCOORD2;
    PF_LOCATION(3) float4 row2 : TEXCOORD3;
};

float4 main(Input input) : SV_Position
{
    float4 local = float4(input.position.xyz, 1.0);
    float3 world = float3(dot(input.row0, local), dot(input.row1, local), dot(input.row2, local));
    return mul(view_projection, float4(world, 1.0));
}
