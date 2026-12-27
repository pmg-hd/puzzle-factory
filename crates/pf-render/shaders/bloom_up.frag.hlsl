// 3x3 tent upsample, blended additively over the next larger level.

#include "common.hlsli"

cbuffer BloomUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 bloom; // 1 / source size, weight
    float4 area;  // used part of the source and the centre of its last texel, in uv
};

PF_TEXTURE(Texture2D<real4>, source_map, 0);

float4 main(float4 pixel : SV_Position, PF_LOCATION(0) float2 uv : TEXCOORD0) : SV_Target0
{
    float2 centre = uv * area.xy;
    float2 texel = bloom.xy * area.xy;
    real3 sum = 0.0;
    for (int y = -1; y <= 1; ++y)
    {
        for (int x = -1; x <= 1; ++x)
        {
            real w = real((2 - abs(x)) * (2 - abs(y)));
            float2 at = min(centre + float2(x, y) * texel, area.zw);
            sum += source_map.SampleLevel(source_map_sampler, at, 0).rgb * w;
        }
    }
    return float4(sum * real(bloom.z / 16.0), 1.0);
}
