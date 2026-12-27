// Ground truth ambient occlusion (Jimenez et al., 2016): integrates the
// visible arc between two horizons in a few screen space slices.

#include "common.hlsli"

cbuffer OcclusionUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 projection; // tan(fov / 2) in x and y, far plane, radius in metres
    float4 target;     // 1 / size, slices, steps
    float4 area;       // used part of the textures and the centre of its last texel, in uv
};

PF_TEXTURE(Texture2D<float4>, scene_depth, 0);

float2 fetch(float2 uv)
{
    return scene_depth.SampleLevel(scene_depth_sampler, min(uv * area.xy, area.zw), 0).xy;
}

float3 view_position(float2 uv, float depth)
{
    float2 ndc = float2(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    return float3(ndc * projection.xy * depth, -depth);
}

float3 unpack_normal(float packed)
{
    float2 q = float2(floor(packed / 4096.0), 0.0);
    q.y = packed - q.x * 4096.0;
    float2 e = q / 4095.0 * 2.0 - 1.0;
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.xy += float2(n.x >= 0.0 ? -t : t, n.y >= 0.0 ? -t : t);
    return normalize(n);
}

float4 main(float4 pixel : SV_Position, PF_LOCATION(0) float2 uv : TEXCOORD0) : SV_Target0
{
    float2 centre = fetch(uv);
    float depth = centre.x;
    // Zero marks pixels without any solid surface.
    if (depth <= 0.0)
        return 1.0;
    float2 packed = pack_depth(depth / projection.z);

    float3 p = view_position(uv, depth);
    // Towards the viewer by a hair to hide the depth quantisation.
    p *= 0.9985;
    float3 v = normalize(-p);
    float3 n = unpack_normal(centre.y);

    float radius = projection.w;
    float2 radius_uv = radius / (2.0 * depth * projection.xy);
    // Never step wider than a sixth of the screen.
    radius_uv *= min(1.0, 0.17 / radius_uv.y);
    // Occluders thinner than the sampling distance fade out near this range.
    float falloff_start = 0.35 * radius;

    int slices = int(target.z);
    int steps = int(target.w);
    float noise_angle = gradient_noise(pixel.xy);
    float noise_step = frac(noise_angle * 7.0 + 0.61803 * fmod(pixel.x + 2.0 * pixel.y, 5.0));

    float visibility = 0.0;
    for (int s = 0; s < slices; ++s)
    {
        float phi = (float(s) + noise_angle) * PI / float(slices);
        float2 omega;
        sincos(phi, omega.y, omega.x);
        float3 direction = float3(omega, 0.0);
        float3 ortho = direction - v * dot(direction, v);
        float3 axis = normalize(cross(ortho, v));
        float3 projected = n - axis * dot(n, axis);
        float projected_length = max(length(projected), 1e-4);
        float side = dot(ortho, projected) >= 0.0 ? 1.0 : -1.0;
        float cos_n = saturate(dot(projected, v) / projected_length);
        float angle_n = side * acos(cos_n);

        // Cosine of the horizon on both sides, starting at the tangent plane.
        float2 floor_cos = float2(cos(angle_n + 0.5 * PI), cos(angle_n - 0.5 * PI));
        float2 horizon = floor_cos;
        for (int i = 0; i < steps; ++i)
        {
            float t = (float(i) + noise_step) / float(steps);
            t = t * t + 0.004;
            float2 offset = float2(omega.x, -omega.y) * radius_uv * t;
            offset += sign(offset) * target.xy;
            for (int k = 0; k < 2; ++k)
            {
                float2 at = uv + (k == 0 ? offset : -offset);
                float d = fetch(at).x;
                float3 delta = view_position(at, d) - p;
                float distance = length(delta);
                float weight = saturate((radius - distance) / (radius - falloff_start));
                float cosine = lerp(floor_cos[k], dot(delta / max(distance, 1e-5), v), weight);
                horizon[k] = max(horizon[k], cosine);
            }
        }
        float h0 = -acos(clamp(horizon.y, -1.0, 1.0));
        float h1 = acos(clamp(horizon.x, -1.0, 1.0));
        float sin_n = sin(angle_n);
        float arc0 = (cos_n + 2.0 * h0 * sin_n - cos(2.0 * h0 - angle_n)) * 0.25;
        float arc1 = (cos_n + 2.0 * h1 * sin_n - cos(2.0 * h1 - angle_n)) * 0.25;
        visibility += projected_length * (arc0 + arc1);
    }
    visibility = saturate(visibility / float(slices));
    return float4(visibility, packed, 1.0);
}
