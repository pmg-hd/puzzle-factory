// Instanced mesh with full surface attributes.

#include "mesh.hlsli"

cbuffer VertexUniforms : PF_UNIFORMS_VERTEX(0)
{
    float4x4 view_projection;
};

struct Input
{
    PF_LOCATION(0) float3 position : TEXCOORD0;
    PF_LOCATION(1) float3 normal : TEXCOORD1;
    PF_LOCATION(2) float4 tangent : TEXCOORD2;
    PF_LOCATION(3) float2 uv : TEXCOORD3;
    PF_LOCATION(4) float4 color : TEXCOORD4;
    // Per instance: rows of the affine transform, tint and glow, extras.
    PF_LOCATION(5) float4 row0 : TEXCOORD5;
    PF_LOCATION(6) float4 row1 : TEXCOORD6;
    PF_LOCATION(7) float4 row2 : TEXCOORD7;
    PF_LOCATION(8) float4 tint_glow : TEXCOORD8;
    PF_LOCATION(9) float4 extra : TEXCOORD9; // overlay, sign of the determinant
};

MeshVaryings main(Input input)
{
    float4 local = float4(input.position, 1.0);
    // Ghosts are drawn twice with an equal depth test, so the position must
    // come out bit-identical every time.
    precise float3 world = float3(dot(input.row0, local), dot(input.row1, local), dot(input.row2, local));
    precise float4 clip = mul(view_projection, float4(world, 1.0));

    // The cofactor matrix keeps normals perpendicular under any scaling.
    float3 a = input.row0.xyz;
    float3 b = input.row1.xyz;
    float3 c = input.row2.xyz;
    float3 n = input.normal;
    float3 normal = float3(dot(cross(b, c), n), dot(cross(c, a), n), dot(cross(a, b), n)) * input.extra.y;
    float3 t = input.tangent.xyz;

    MeshVaryings output;
    output.clip = clip;
    output.position = float4(world, clip.w);
    output.normal = normalize(normal);
    output.tangent = float4(dot(a, t), dot(b, t), dot(c, t), input.tangent.w * input.extra.y);
    output.uv = input.uv;
    output.color = input.color;
    output.tint_glow = input.tint_glow;
    output.overlay = input.extra.x;
    return output;
}
