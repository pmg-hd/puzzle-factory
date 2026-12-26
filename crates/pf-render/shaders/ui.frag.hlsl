// Premultiplied output, blended in sRGB space.

#include "common.hlsli"

PF_TEXTURE(Texture2D<float4>, font_atlas, 0);
PF_TEXTURE(Texture2D<float4>, icon_atlas, 1);
PF_TEXTURE(Texture2D<float4>, picture_atlas, 2);

struct Input
{
    float4 clip : SV_Position;
    PF_LOCATION(0) float2 uv : TEXCOORD0;
    PF_LOCATION(1) float2 local : TEXCOORD1;
    PF_LOCATION(2) nointerpolation float4 color : TEXCOORD2;
    PF_LOCATION(3) nointerpolation float4 color2 : TEXCOORD3;
    PF_LOCATION(4) nointerpolation float4 border_color : TEXCOORD4;
    PF_LOCATION(5) nointerpolation float4 shape : TEXCOORD5;
    PF_LOCATION(6) nointerpolation float2 half_size : TEXCOORD6;
};

float rounded_box(float2 p, float2 half_size, float radius)
{
    float2 q = abs(p) - half_size + radius;
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - radius;
}

float4 main(Input input) : SV_Target0
{
    // Sampled up front because derivatives are undefined inside branches.
    float coverage = font_atlas.Sample(font_atlas_sampler, input.uv).r;
    float4 icon = icon_atlas.Sample(icon_atlas_sampler, input.uv);

    float3 picture = picture_atlas.Sample(picture_atlas_sampler, input.uv).rgb;

    float t = saturate(input.local.y / max(input.half_size.y * 2.0, 1e-3) + 0.5);
    float4 color = lerp(input.color, input.color2, t);

    if (input.shape.w > 2.5)
    {
        float corner = min(input.shape.x, min(input.half_size.x, input.half_size.y));
        float inside = saturate(0.5 - rounded_box(input.local, input.half_size, corner));
        return float4(picture * color.rgb, 1.0) * (color.a * inside);
    }
    if (input.shape.w > 1.5)
        return float4(icon.rgb * color.rgb, icon.a) * color.a;
    if (input.shape.w > 0.5)
        return float4(color.rgb, 1.0) * (color.a * coverage);

    float softness = input.shape.z;
    float limit = min(input.half_size.x, input.half_size.y);
    // A blurred corner is never sharper than the blur itself.
    float radius = min(max(input.shape.x, softness), limit);
    float distance = rounded_box(input.local, input.half_size, radius);
    float alpha;
    if (softness > 0.5)
    {
        float edge = saturate(-distance / min(softness, limit));
        alpha = edge * edge * (3.0 - 2.0 * edge);
    }
    else
    {
        alpha = saturate(0.5 - distance);
    }

    float border = input.shape.y;
    if (border > 0.0)
    {
        float inside = saturate(0.5 - (distance + border));
        float4 edge_color = input.border_color;
        // Mix premultiplied so that a transparent fill does not darken the border.
        float4 fill = float4(color.rgb * color.a, color.a);
        float4 line_color = float4(edge_color.rgb * edge_color.a, edge_color.a);
        float4 over = line_color + fill * (1.0 - line_color.a);
        return lerp(over, fill, inside) * alpha;
    }
    return float4(color.rgb, 1.0) * (color.a * alpha);
}
