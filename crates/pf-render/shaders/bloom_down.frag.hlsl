// 13-tap downsample (Jimenez, 2014). The first pass also applies the soft
// threshold and weighs samples by brightness to suppress fireflies.

#include "common.hlsli"

cbuffer BloomUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 bloom; // 1 / source size, exposure of the first pass or 0, threshold
};

PF_TEXTURE(Texture2D<float4>, source_map, 0);

float3 fetch(float2 uv)
{
    return source_map.SampleLevel(source_map_sampler, uv, 0).rgb;
}

float3 prefilter(float3 c)
{
    c *= bloom.z;
    float brightness = max3(c);
    float knee = bloom.w * 0.6;
    float soft = clamp(brightness - bloom.w + knee, 0.0, 2.0 * knee);
    soft = soft * soft / (4.0 * knee + 1e-4);
    return c * max(soft, brightness - bloom.w) / max(brightness, 1e-4);
}

float4 main(float4 pixel : SV_Position, PF_LOCATION(0) float2 uv : TEXCOORD0) : SV_Target0
{
    float2 t = bloom.xy;
    float3 a = fetch(uv + t * float2(-2, -2));
    float3 b = fetch(uv + t * float2(0, -2));
    float3 c = fetch(uv + t * float2(2, -2));
    float3 d = fetch(uv + t * float2(-2, 0));
    float3 e = fetch(uv);
    float3 f = fetch(uv + t * float2(2, 0));
    float3 g = fetch(uv + t * float2(-2, 2));
    float3 h = fetch(uv + t * float2(0, 2));
    float3 i = fetch(uv + t * float2(2, 2));
    float3 j = fetch(uv + t * float2(-1, -1));
    float3 k = fetch(uv + t * float2(1, -1));
    float3 l = fetch(uv + t * float2(-1, 1));
    float3 m = fetch(uv + t * float2(1, 1));

    if (bloom.z > 0.0)
    {
        float3 boxes[5] = {
            prefilter((j + k + l + m) * 0.25), prefilter((a + b + d + e) * 0.25),
            prefilter((b + c + e + f) * 0.25), prefilter((d + e + g + h) * 0.25),
            prefilter((e + f + h + i) * 0.25),
        };
        float3 sum = 0.0;
        float total = 0.0;
        for (int n = 0; n < 5; ++n)
        {
            float w = (n == 0 ? 0.5 : 0.125) / (1.0 + luminance(boxes[n]));
            sum += boxes[n] * w;
            total += w;
        }
        return float4(sum / total, 1.0);
    }
    float3 color = (j + k + l + m) * 0.125 + (a + c + g + i) * 0.03125
        + (b + d + f + h) * 0.0625 + e * 0.125;
    return float4(color, 1.0);
}
