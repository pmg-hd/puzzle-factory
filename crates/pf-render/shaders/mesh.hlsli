// Vertex to fragment interface of the mesh shaders.

#ifndef PF_MESH_HLSLI
#define PF_MESH_HLSLI

#include "common.hlsli"

struct MeshVaryings
{
    float4 clip : SV_Position;
    PF_LOCATION(0) float4 position : TEXCOORD0;  // world space, w: view depth
    PF_LOCATION(1) float3 normal : TEXCOORD1;
    PF_LOCATION(2) float4 tangent : TEXCOORD2;   // w: bitangent sign
    PF_LOCATION(3) float2 uv : TEXCOORD3;
    PF_LOCATION(4) float4 color : TEXCOORD4;     // vertex tint, a: baked occlusion
    PF_LOCATION(5) float4 tint_glow : TEXCOORD5; // instance tint, a: glow
    PF_LOCATION(6) nointerpolation float overlay : TEXCOORD6;
};

#endif
