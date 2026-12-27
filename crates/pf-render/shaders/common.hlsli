// Shared declarations.
//
// Resource binding follows the rules of the SDL GPU API:
//   vertex stage:   textures and samplers in space0, uniform buffers in space1
//   fragment stage: textures and samplers in space2, uniform buffers in space3
// Vulkan wants combined image samplers, Direct3D 12 separate ones; the macros
// below declare a texture and its sampler for both.
//
// Uniform blocks contain only 16-byte members so that the std140, DXIL and
// Rust `repr(C)` layouts are identical (see `uniforms.rs`).

#ifndef PF_COMMON_HLSLI
#define PF_COMMON_HLSLI

#ifdef __spirv__
#define PF_COMBINED [[vk::combinedImageSampler]]
#define PF_LOCATION(n) [[vk::location(n)]]
#else
#define PF_COMBINED
#define PF_LOCATION(n)
#endif

#define PF_TEXTURE(type, name, slot)                                                               \
    PF_COMBINED type name : register(t##slot, space2);                                             \
    PF_COMBINED SamplerState name##_sampler : register(s##slot, space2)

#define PF_TEXTURE_COMPARE(type, name, slot)                                                       \
    PF_COMBINED type name : register(t##slot, space2);                                             \
    PF_COMBINED SamplerComparisonState name##_sampler : register(s##slot, space2)

#define PF_UNIFORMS_VERTEX(slot) register(b##slot, space1)
#define PF_UNIFORMS_FRAGMENT(slot) register(b##slot, space3)

// Half precision for colours, weights and everything else that neither needs
// more than three digits nor leaves the range up to 65000. The GPUs of phones
// calculate twice as fast with it, and vertices take less memory on their way
// to the pixels. Desktop GPUs use full precision everywhere.
#ifdef __spirv__
typedef min16float real;
typedef min16float2 real2;
typedef min16float3 real3;
typedef min16float4 real4;
typedef min16float3x3 real3x3;
#else
typedef float real;
typedef float2 real2;
typedef float3 real3;
typedef float4 real4;
typedef float3x3 real3x3;
#endif

static const float PI = 3.14159265358979;

float square(float x) { return x * x; }

float pow5(float x) { return square(square(x)) * x; }

float max3(float3 v) { return max(v.x, max(v.y, v.z)); }

real luminance(real3 c) { return dot(c, real3(0.2126, 0.7152, 0.0722)); }

// Interleaved gradient noise: cheap, and its error is spread so evenly that
// small blurs or the eye average it out.
float gradient_noise(float2 pixel)
{
    return frac(52.9829189 * frac(dot(pixel, float2(0.06711056, 0.00583715))));
}

// Turns points by an angle whose cosine and sine are given.
float2 turned(float2 p, float2 rotation)
{
    return float2(p.x * rotation.x - p.y * rotation.y, p.x * rotation.y + p.y * rotation.x);
}

// Point `i` of `count` on a unit disc, evenly spread along a golden spiral.
float2 vogel_disc(int i, int count, float rotation)
{
    float r = sqrt((float(i) + 0.5) / float(count));
    float theta = float(i) * 2.39996323 + rotation;
    float s, c;
    sincos(theta, s, c);
    return float2(c, s) * r;
}

float hash21(float2 p)
{
    float3 q = frac(float3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return frac((q.x + q.y) * q.z);
}

float value_noise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    f = f * f * (3.0 - 2.0 * f);
    float a = hash21(i);
    float b = hash21(i + float2(1, 0));
    float c = hash21(i + float2(0, 1));
    float d = hash21(i + float2(1, 1));
    return lerp(lerp(a, b, f.x), lerp(c, d, f.x), f.y);
}

float fbm(float2 p)
{
    float sum = 0.0;
    float weight = 0.5;
    for (int i = 0; i < 4; ++i)
    {
        sum += value_noise(p) * weight;
        p = float2(p.x * 1.6 - p.y * 1.2, p.x * 1.2 + p.y * 1.6) + 17.3;
        weight *= 0.5;
    }
    return sum / 0.9375;
}

real3 srgb_encode(real3 c)
{
    c = saturate(c);
    real3 curve = real(1.055) * pow(max(c, real(1e-4)), real(1.0 / 2.4)) - real(0.055);
    return lerp(curve, real(12.92) * c, step(c, real(0.0031308)));
}

// Unit vector from its octahedral mapping, see `geometry.rs`.
float3 unfold(float2 e)
{
    float3 n = float3(e, 1.0 - abs(e.x) - abs(e.y));
    float t = saturate(-n.z);
    n.x += n.x >= 0.0 ? -t : t;
    n.y += n.y >= 0.0 ? -t : t;
    return normalize(n);
}

// Depth in [0, 1) as two 8-bit channels.
float2 pack_depth(float d)
{
    float v = saturate(d) * 255.0;
    float hi = floor(v);
    return float2(hi / 255.0, v - hi);
}

float unpack_depth(float2 v) { return v.x + v.y / 255.0; }

#endif
