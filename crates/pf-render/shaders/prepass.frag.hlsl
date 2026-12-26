// Linear depth and packed normal for ambient occlusion and soft particles.

#include "mesh.hlsli"

cbuffer PrepassUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    // World to view rotation, rows.
    float4 view_right;
    float4 view_up;
    float4 view_back;
};

float2 main(MeshVaryings input, bool front : SV_IsFrontFace) : SV_Target0
{
    float3 world = normalize(input.normal) * (front ? 1.0 : -1.0);
    float3 n = float3(dot(view_right.xyz, world), dot(view_up.xyz, world), dot(view_back.xyz, world));
    // Octahedral mapping, 12 bits per component, exact in a 32-bit float.
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 folded = (1.0 - abs(n.yx)) * float2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    float2 e = n.z >= 0.0 ? n.xy : folded;
    float2 q = floor(saturate(e * 0.5 + 0.5) * 4095.0 + 0.5);
    return float2(input.position.w, q.x * 4096.0 + q.y);
}
