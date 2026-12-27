// Depth-aware separable blur of the ambient occlusion.

#include "common.hlsli"

cbuffer BlurUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 blur; // step in uv, strength of the depth weight
    float4 area; // used part of the source and the centre of its last texel, in uv
};

PF_TEXTURE(Texture2D<float4>, occlusion_map, 0);

float4 fetch(float2 uv)
{
    return occlusion_map.SampleLevel(occlusion_map_sampler, min(uv * area.xy, area.zw), 0);
}

float4 main(float4 pixel : SV_Position, PF_LOCATION(0) float2 uv : TEXCOORD0) : SV_Target0
{
    static const float WEIGHTS[4] = { 0.24, 0.2, 0.13, 0.06 };
    float4 centre = fetch(uv);
    float depth = unpack_depth(centre.gb);
    float sum = centre.r * WEIGHTS[0];
    float total = WEIGHTS[0];
    // The slope keeps tilted surfaces from being treated as edges.
    float slope_a = unpack_depth(fetch(uv + blur.xy).gb) - depth;
    float slope_b = depth - unpack_depth(fetch(uv - blur.xy).gb);
    float slope = abs(slope_a) < abs(slope_b) ? slope_a : slope_b;
    for (int i = -3; i <= 3; ++i)
    {
        if (i == 0)
            continue;
        float4 s = fetch(uv + blur.xy * float(i));
        float gap = abs(unpack_depth(s.gb) - depth - slope * float(i)) / depth;
        float w = WEIGHTS[abs(i)] * exp2(-gap * blur.z);
        sum += s.r * w;
        total += w;
    }
    return float4(sum / total, centre.gb, 1.0);
}
