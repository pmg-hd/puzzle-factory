// 3x3 tent upsample, blended additively over the next larger level.

#include "common.hlsli"

cbuffer BloomUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 bloom; // 1 / source size, weight
};

PF_TEXTURE(Texture2D<float4>, source_map, 0);

float4 main(float4 pixel : SV_Position, PF_LOCATION(0) float2 uv : TEXCOORD0) : SV_Target0
{
    float3 sum = 0.0;
    for (int y = -1; y <= 1; ++y)
    {
        for (int x = -1; x <= 1; ++x)
        {
            float w = float((2 - abs(x)) * (2 - abs(y)));
            sum += source_map.SampleLevel(source_map_sampler, uv + float2(x, y) * bloom.xy, 0).rgb * w;
        }
    }
    return float4(sum * (bloom.z / 16.0), 1.0);
}
