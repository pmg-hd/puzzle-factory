// Sun shadows. The including file defines PF_QUALITY and declares
// `shadow_map` (comparison sampler) and `shadow_depth` (plain sampler).

#ifndef PF_SHADOW_HLSLI
#define PF_SHADOW_HLSLI

// Tangent of the angular radius of the sun: a large window rather than a
// point, which gives contact-hardening penumbrae.
static const float SUN_SOFTNESS = 0.07;
// Widest penumbra radius in metres.
static const float MAX_PENUMBRA = 0.13;
// The shadow that a part throws on the wall far behind it is lighter than the
// one at its foot. Equally dark, it would look like a second object.
static const float FAR_SHADOW = 0.8;

#if PF_QUALITY >= 2
static const int BLOCKER_TAPS = 16;
static const int FILTER_TAPS = 32;
#define PF_TAPS
#else
static const int BLOCKER_TAPS = 8;
static const int FILTER_TAPS = 14;
#define PF_TAPS [unroll]
#endif

real sample_shadow(float2 uv, float depth)
{
    return real(shadow_map.SampleCmpLevelZero(shadow_map_sampler, uv, depth));
}

// `normal` is the unperturbed surface normal. Filter taps are compared with
// the tangent plane of the receiver instead of a single depth, which avoids
// self-shadowing on slopes without detaching shadows from their casters.
float sun_shadow(float3 position, float3 normal, float2 pixel)
{
    float4 p = mul(shadow_matrix, float4(position, 1.0));
    float2 edge = min(p.xy, 1.0 - p.xy);
    float border = saturate(min(edge.x, edge.y) * 25.0);
    if (border <= 0.0 || p.z >= 1.0)
        return 1.0;

    // Depth gradient of the receiver plane per unit of uv.
    float3 n = float3(dot(normal, normalize(shadow_matrix[0].xyz)),
                      dot(normal, normalize(shadow_matrix[1].xyz)),
                      dot(normal, normalize(shadow_matrix[2].xyz)));
    float metres_to_uv = shadow_size.w;
    // `n.z` is negative for lit surfaces because depth grows away from the light.
    float2 slope = clamp(n.xy / max(-n.z, 0.12), -6.0, 6.0) / shadow_size.z;
    float2 plane = slope / metres_to_uv;
    float texel = shadow_size.y;
    float bias = (0.0025 + texel * (0.6 + 0.8 * length(n.xy) / max(-n.z, 0.25))) / shadow_size.z;
    float receiver = p.z - bias;

#if PF_QUALITY == 0
    // 5x5 tent filter from nine bilinear comparisons.
    float t = shadow_size.x;
    float2 st = p.xy / t + 0.5;
    float2 base = floor(st);
    float2 f = st - base;
    base = (base - 0.5) * t;
    float3 wu = float3(4.0 - 3.0 * f.x, 7.0, 1.0 + 3.0 * f.x);
    float3 wv = float3(4.0 - 3.0 * f.y, 7.0, 1.0 + 3.0 * f.y);
    float3 ou = float3((3.0 - 2.0 * f.x) / wu.x - 2.0, (3.0 + f.x) / 7.0, f.x / wu.z + 2.0) * t;
    float3 ov = float3((3.0 - 2.0 * f.y) / wv.x - 2.0, (3.0 + f.y) / 7.0, f.y / wv.z + 2.0) * t;
    float lit = 0.0;
    for (int y = 0; y < 3; ++y)
    {
        for (int x = 0; x < 3; ++x)
        {
            float2 uv = base + float2(ou[x], ov[y]);
            lit += wu[x] * wv[y] * sample_shadow(uv, receiver + dot(uv - p.xy, plane));
        }
    }
    // Without the distance to the caster, everything gets a medium shade.
    lit = lerp(1.0, lit / 144.0, 0.3 + 0.7 * FAR_SHADOW);
#else
    float rotation = gradient_noise(pixel) * 2.0 * PI;
    float2 turn;
    sincos(rotation, turn.y, turn.x);
    float search = MAX_PENUMBRA * metres_to_uv;
    float blockers = 0.0;
    float blocker_depth = 0.0;
    // Unrolled, the compiler calculates all points in advance.
    PF_TAPS for (int i = 0; i < BLOCKER_TAPS; ++i)
    {
        float2 offset = turned(vogel_disc(i, BLOCKER_TAPS, 0.0), turn) * search;
        float d = shadow_depth.SampleLevel(shadow_depth_sampler, p.xy + offset, 0).r;
        // Blockers further out than the light can reach at their height do not count.
        float height = (receiver + dot(offset, plane) - d) * shadow_size.z;
        float weight = step(0.0, height);
        blockers += weight;
        blocker_depth += height * weight;
    }
    if (blockers == 0.0)
        return 1.0;
    float distance = blocker_depth / blockers;
    float strength = lerp(1.0, FAR_SHADOW, smoothstep(0.25, 1.1, distance));
    float penumbra = clamp(distance * SUN_SOFTNESS, texel * 1.25, MAX_PENUMBRA);
#if PF_QUALITY == 1
    // Deep inside a shadow there is nothing left to filter.
    if (blockers == float(BLOCKER_TAPS))
        return lerp(1.0, 1.0 - strength, border);
#endif
    float radius = penumbra * metres_to_uv;
    float lit = 0.0;
    PF_TAPS for (int j = 0; j < FILTER_TAPS; ++j)
    {
        float2 offset = turned(vogel_disc(j, FILTER_TAPS, 0.0), turn) * radius;
        lit += sample_shadow(p.xy + offset, receiver + dot(offset, plane));
    }
    lit = lerp(1.0, lit / float(FILTER_TAPS), strength);
#endif
    return lerp(1.0, lit, border);
}

#endif
