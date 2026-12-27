// Exposure, bloom, filmic tone mapping, outlines, vignette and dithering.
// The target stores sRGB-encoded values in a plain UNORM format so that the
// interface drawn next blends exactly like in design tools.

#include "common.hlsli"

cbuffer PostUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 background; // linear colour behind the scene, w: exposure
    float4 grading;    // bloom strength, vignette, aspect ratio, 1 to keep transparency
    float4 outline;    // 1 / target size scaled by the outline radius, 1 if there is a mask
    // Used parts of the textures and the centres of their last texels, in uv.
    float4 scene_area; // of the scene and the mask
    float4 bloom_area;
};

PF_TEXTURE(Texture2D<real4>, scene_map, 0);
PF_TEXTURE(Texture2D<real4>, bloom_map, 1);
PF_TEXTURE(Texture2D<real4>, mask_map, 2);

real2 mask(float2 at)
{
    return mask_map.SampleLevel(mask_map_sampler, min(at, scene_area.zw), 0).rg;
}

// ACES filmic curve fitted by Stephen Hill, which desaturates bright colours
// the way film does.
real3 tone_map(real3 color)
{
    static const real3x3 INPUT = {
        { 0.59719, 0.35458, 0.04823 },
        { 0.07600, 0.90834, 0.01566 },
        { 0.02840, 0.13383, 0.83777 },
    };
    static const real3x3 OUTPUT = {
        { 1.60475, -0.53108, -0.07367 },
        { -0.10208, 1.10813, -0.00605 },
        { -0.00327, -0.07276, 1.07602 },
    };
    color = mul(INPUT, color);
    // Everything above is white, and its square would leave the range.
    color = min(color, real(200.0));
    color = (color * (color + real(0.0245786)) - real(0.000090537))
        / (color * (real(0.983729) * color + real(0.4329510)) + real(0.238081));
    return saturate(mul(OUTPUT, color));
}

float4 main(float4 pixel : SV_Position, PF_LOCATION(0) float2 uv : TEXCOORD0) : SV_Target0
{
    real4 scene = scene_map.SampleLevel(scene_map_sampler, min(uv * scene_area.xy, scene_area.zw), 0);

    if (grading.w > 0.5)
    {
        // Icons: tone map the straight colour and keep the coverage.
        real alpha = saturate(scene.a);
        real3 straight = scene.rgb / max(alpha, real(1e-3)) * real(background.w);
        return float4(srgb_encode(tone_map(straight)) * alpha, alpha);
    }

    real3 color = (scene.rgb + real3(background.rgb) * (real(1.0) - saturate(scene.a))) * real(background.w);
    color += bloom_map.SampleLevel(bloom_map_sampler, min(uv * bloom_area.xy, bloom_area.zw), 0).rgb * real(grading.x);

    float2 centred = (uv - 0.5) * float2(grading.z, 1.0) / length(float2(grading.z, 1.0)) * 2.0;
    float falloff = dot(centred, centred);
    color *= real(1.0 - grading.y * smoothstep(0.15, 1.1, falloff));

    real3 encoded = srgb_encode(tone_map(color));

    if (outline.z > 0.5)
    {
        float2 centre = uv * scene_area.xy;
        float2 radius = outline.xy * scene_area.xy;
        real2 inside = mask(centre);
        real2 grown = 0.0;
        real2 halo = 0.0;
        for (int i = 0; i < 16; ++i)
        {
            float2 direction;
            sincos(float(i) * PI / 8.0, direction.y, direction.x);
            grown = max(grown, mask(centre + direction * radius));
            halo += mask(centre + direction * radius * 2.4);
        }
        real2 edge = saturate(grown - inside);
        halo = saturate(halo / real(16.0)) * (real(1.0) - inside);
        encoded = lerp(encoded, real3(1.0, 0.93, 0.75), saturate(edge.g * real(0.55) + halo.g * real(0.15)));
        encoded = lerp(encoded, real3(1.0, 0.72, 0.16), saturate(edge.r + halo.r * real(0.45)));
    }

    // Triangular noise of one step hides banding in smooth gradients.
    float n0 = gradient_noise(pixel.xy);
    float n1 = gradient_noise(pixel.yx + 47.0);
    encoded += real((n0 + n1 - 1.0) / 255.0);
    return float4(encoded, 1.0);
}
