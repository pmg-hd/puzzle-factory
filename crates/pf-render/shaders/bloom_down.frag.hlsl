// 13-tap downsample (Jimenez, 2014). The first pass also applies the soft
// threshold and weighs samples by brightness to suppress fireflies.

#include "common.hlsli"

cbuffer BloomUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 bloom; // 1 / source size, exposure of the first pass or 0, threshold
    float4 area;  // used part of the source and the centre of its last texel, in uv
};

PF_TEXTURE(Texture2D<real4>, source_map, 0);

real3 fetch(float2 at)
{
    return source_map.SampleLevel(source_map_sampler, min(at, area.zw), 0).rgb;
}

real3 prefilter(real3 c)
{
    c *= real(bloom.z);
    real threshold = real(bloom.w);
    real brightness = max(c.x, max(c.y, c.z));
    real knee = threshold * real(0.6);
    real soft = clamp(brightness - threshold + knee, real(0.0), real(2.0) * knee);
    soft = soft * soft / (real(4.0) * knee + real(1e-4));
    return c * (max(soft, brightness - threshold) / max(brightness, real(1e-4)));
}

float4 main(float4 pixel : SV_Position, PF_LOCATION(0) float2 uv : TEXCOORD0) : SV_Target0
{
    float2 centre = uv * area.xy;
    float2 t = bloom.xy * area.xy;
    real3 a = fetch(centre + t * float2(-2, -2));
    real3 b = fetch(centre + t * float2(0, -2));
    real3 c = fetch(centre + t * float2(2, -2));
    real3 d = fetch(centre + t * float2(-2, 0));
    real3 e = fetch(centre);
    real3 f = fetch(centre + t * float2(2, 0));
    real3 g = fetch(centre + t * float2(-2, 2));
    real3 h = fetch(centre + t * float2(0, 2));
    real3 i = fetch(centre + t * float2(2, 2));
    real3 j = fetch(centre + t * float2(-1, -1));
    real3 k = fetch(centre + t * float2(1, -1));
    real3 l = fetch(centre + t * float2(-1, 1));
    real3 m = fetch(centre + t * float2(1, 1));

    if (bloom.z > 0.0)
    {
        real3 boxes[5] = {
            prefilter((j + k + l + m) * real(0.25)), prefilter((a + b + d + e) * real(0.25)),
            prefilter((b + c + e + f) * real(0.25)), prefilter((d + e + g + h) * real(0.25)),
            prefilter((e + f + h + i) * real(0.25)),
        };
        real3 sum = 0.0;
        real total = 0.0;
        for (int n = 0; n < 5; ++n)
        {
            real w = real(n == 0 ? 0.5 : 0.125) / (real(1.0) + luminance(boxes[n]));
            sum += boxes[n] * w;
            total += w;
        }
        return float4(sum / total, 1.0);
    }
    real3 color = (j + k + l + m) * real(0.125) + (a + c + g + i) * real(0.03125)
        + (b + d + f + h) * real(0.0625) + e * real(0.125);
    return float4(color, 1.0);
}
