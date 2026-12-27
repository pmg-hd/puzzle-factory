// Physically based surface shading, included by the mesh_*.frag.hlsl variants.
//
//   PF_QUALITY  0: fixed small shadow filter, 1: contact hardening shadows,
//               2: the same with more samples
//   PF_GLASS    transparent with Fresnel reflections, premultiplied output
//   PF_GHOST    translucent preview of a part being placed

#include "mesh.hlsli"
#include "frame.hlsli"

cbuffer MaterialUniforms : PF_UNIFORMS_FRAGMENT(1)
{
    float4 material_tint;     // a: opacity
    float4 material_emissive; // a: clearcoat
    float4 material_surface;  // metallic, roughness, normal strength, texture layer
    float4 material_mapping;  // texture repeats per metre
};

PF_TEXTURE(Texture2DArray<real4>, albedo_map, 0);  // a: roughness
PF_TEXTURE(Texture2DArray<real4>, surface_map, 1); // normal xy, ambient occlusion
PF_TEXTURE(TextureCube<real4>, environment_map, 2);
PF_TEXTURE_COMPARE(Texture2D<real>, shadow_map, 3);
PF_TEXTURE(Texture2D<float>, shadow_depth, 4);
PF_TEXTURE(Texture2D<float4>, occlusion_map, 5);

#include "shadow.hlsli"

float distribution_ggx(float n_dot_h, float alpha)
{
    float a2 = alpha * alpha;
    float d = (n_dot_h * a2 - n_dot_h) * n_dot_h + 1.0;
    return a2 / (PI * d * d + 1e-7);
}

// Height-correlated Smith masking including the 1 / (4 NoL NoV) term.
float visibility_smith(float n_dot_v, float n_dot_l, float alpha)
{
    float a2 = alpha * alpha;
    float v = n_dot_l * sqrt((n_dot_v - a2 * n_dot_v) * n_dot_v + a2);
    float l = n_dot_v * sqrt((n_dot_l - a2 * n_dot_l) * n_dot_l + a2);
    return 0.5 / (v + l + 1e-5);
}

float3 fresnel_schlick(float3 f0, float u)
{
    float f = pow5(1.0 - u);
    return f0 + (saturate(50.0 * max3(f0)) - f0) * f;
}

// Scale and bias of f0 after integrating the BRDF over the hemisphere
// (analytic fit by Karis, "Physically Based Shading on Mobile").
real2 environment_brdf(real roughness, real n_dot_v)
{
    real4 r = roughness * real4(-1.0, -0.0275, -0.572, 0.022) + real4(1.0, 0.0425, 1.04, -0.04);
    real a = min(r.x * r.x, exp2(real(-9.28) * n_dot_v)) * r.x + r.y;
    return real2(-1.04, 1.04) * a + r.zw;
}

real3 sample_environment(float3 direction, float roughness)
{
    float lod = roughness * sun_color.w;
    return environment_map.SampleLevel(environment_map_sampler, to_environment(direction), lod).rgb
        * real(sun_direction.w * screen.w);
}

// Occlusion of the specular lobe (Lagarde and de Rousiers, 2014).
real specular_occlusion(real n_dot_v, real occlusion, real roughness)
{
    return saturate(pow(n_dot_v + occlusion, exp2(real(-16.0) * roughness - real(1.0))) - real(1.0) + occlusion);
}

// Light bounced inside occluded areas takes the colour of the surface
// (Jimenez et al., 2016).
real3 bounce_occlusion(real occlusion, real3 albedo)
{
    real3 a = real(2.0404) * albedo - real(0.3324);
    real3 b = real(-4.7951) * albedo + real(0.6417);
    real3 c = real(2.7552) * albedo + real(0.6903);
    return max(occlusion, ((occlusion * a + b) * occlusion + c) * occlusion);
}

// Reads the low resolution occlusion without leaking it across depth edges.
real screen_occlusion(float2 pixel, float depth)
{
    if (screen.z < 0.5)
        return 1.0;
    float2 st = pixel * screen.xy * half_view.xy - 0.5;
    float2 base = floor(st);
    float2 f = st - base;
    float sum = 0.0;
    float total = 0.0;
    for (int i = 0; i < 4; ++i)
    {
        float2 o = float2(i & 1, i >> 1);
        float2 at = clamp(base + o, 0.0, half_view.xy - 1.0) + 0.5;
        float4 s = occlusion_map.SampleLevel(occlusion_map_sampler, at * half_view.zw, 0);
        float2 w2 = lerp(1.0 - f, f, o);
        float gap = abs(unpack_depth(s.gb) * camera_forward.w - depth) / depth;
        float w = (w2.x * w2.y + 0.001) / (0.002 + gap);
        sum += s.r * w;
        total += w;
    }
    return real(sum / total);
}

struct Surface
{
    float3 position;
    float3 view;
    float3 normal;
    float3 geometric_normal;
    real3 diffuse;
    real3 f0;
    real roughness;
    float alpha; // roughness squared
    real clearcoat;
    float coat_alpha;
    float n_dot_v;
    real3 energy; // multiple scattering compensation
};

struct Lighting
{
    float3 diffuse;
    float3 specular;
};

static const float CLEARCOAT_ROUGHNESS = 0.09;
static const float CLEARCOAT_ALPHA = CLEARCOAT_ROUGHNESS * CLEARCOAT_ROUGHNESS;

void add_light(inout Lighting lighting, Surface s, float3 l, float3 radiance)
{
    float n_dot_l = saturate(dot(s.normal, l));
    float3 h = normalize(l + s.view);
    float l_dot_h = saturate(dot(l, h));
    float3 f = fresnel_schlick(s.f0, l_dot_h);
    float d = distribution_ggx(saturate(dot(s.normal, h)), s.alpha);
    float v = visibility_smith(s.n_dot_v, max(n_dot_l, 1e-4), s.alpha);

    float attenuation = 1.0;
    if (s.clearcoat > 0.0)
    {
        float cc_n_dot_l = saturate(dot(s.geometric_normal, l));
        float cc_f = (0.04 + 0.96 * pow5(1.0 - l_dot_h)) * s.clearcoat;
        float cc_d = distribution_ggx(saturate(dot(s.geometric_normal, h)), s.coat_alpha);
        // Kelemen visibility is enough for such a smooth layer.
        float cc_v = min(0.25 / max(l_dot_h * l_dot_h, 1e-3), 4.0);
        lighting.specular += radiance * (cc_f * cc_d * cc_v * cc_n_dot_l);
        attenuation = 1.0 - cc_f;
    }
    lighting.diffuse += s.diffuse / PI * radiance * (1.0 - f) * (n_dot_l * attenuation);
    lighting.specular += radiance * f * s.energy * (d * v * n_dot_l * attenuation);
}

float4 main(MeshVaryings input, bool front : SV_IsFrontFace) : SV_Target0
{
    float facing = front ? 1.0 : -1.0;
    float layer = material_surface.w;
    float3 uv = float3(input.uv * material_mapping.x, layer);

    real4 albedo_sample = albedo_map.Sample(albedo_map_sampler, uv);
    real4 surface_sample = surface_map.Sample(surface_map_sampler, uv);

    float3 geometric = normalize(input.normal) * facing;
    float3 tangent = input.tangent.xyz - geometric * dot(geometric, input.tangent.xyz);
    float tangent_length = length(tangent);
    float3 normal = geometric;
    if (tangent_length > 1e-3)
    {
        tangent /= tangent_length;
        float3 bitangent = cross(geometric * facing, tangent) * (input.tangent.w < 0.0 ? -1.0 : 1.0);
        float2 xy = (surface_sample.rg * 2.0 - 1.0) * material_surface.z;
        // Green points to the top of the image, where v decreases.
        float z = sqrt(max(1.0 - dot(xy, xy), 0.05));
        normal = normalize(tangent * xy.x - bitangent * xy.y + geometric * z);
    }

    Surface s;
    s.position = input.position.xyz;
    s.view = normalize(camera_position.xyz - s.position);
    s.geometric_normal = geometric;
    s.normal = normal;
    s.n_dot_v = clamp(abs(dot(normal, s.view)), 0.02, 1.0);

    real3 base = albedo_sample.rgb * real3(material_tint.rgb) * input.tint_glow.rgb * input.color.rgb;
    real metallic = real(saturate(material_surface.x));
    s.diffuse = base * (real(1.0) - metallic);
    s.f0 = lerp(real3(0.04, 0.04, 0.04), base, metallic);

    float roughness = clamp(albedo_sample.a * material_surface.y, 0.045, 1.0);
    // Widen the lobe where the normal varies inside a pixel, which would
    // sparkle otherwise (Tokuyoshi and Kaplanyan, 2019).
    float3 dx = ddx(geometric);
    float3 dy = ddy(geometric);
    float variance = 0.25 * (dot(dx, dx) + dot(dy, dy));
    float widening = min(2.0 * variance, 0.18);
    float alpha = roughness * roughness;
    alpha = sqrt(saturate(alpha * alpha + widening));
    s.alpha = alpha;
    s.roughness = real(sqrt(alpha));
    s.clearcoat = real(saturate(material_emissive.a));
    s.coat_alpha = sqrt(CLEARCOAT_ALPHA * CLEARCOAT_ALPHA + widening);

    real2 brdf = environment_brdf(s.roughness, real(s.n_dot_v));
    s.energy = real(1.0) + s.f0 * (real(1.0) / max(brdf.x + brdf.y, real(0.1)) - real(1.0));

    real baked = input.color.a * lerp(real(1.0), surface_sample.b, real(saturate(material_surface.z)));
#if PF_QUALITY == 0 // There is no other occlusion, not even for glass.
    real occlusion = baked;
#else
    real occlusion = min(baked, screen_occlusion(input.clip.xy, input.position.w));
#endif

    Lighting lighting;
    lighting.diffuse = 0.0;
    lighting.specular = 0.0;

    // Sun.
    float3 sun = sun_direction.xyz;
    if (dot(normal, sun) > 0.0 || s.clearcoat > 0.0)
    {
        float shadow = sun_shadow(s.position, geometric, input.clip.xy);
        // Fade in where the interpolated normal turns away from the light.
        shadow *= saturate(dot(geometric, sun) * 8.0 + 0.4);
        if (shadow > 0.0)
            add_light(lighting, s, sun, sun_color.rgb * shadow);
    }

    // Local lights.
    int light_count = int(environment.z);
    for (int i = 0; i < light_count; ++i)
    {
        float3 to_light = light_position[i].xyz - s.position;
        float distance_squared = dot(to_light, to_light);
        float falloff = light_falloff(distance_squared, light_position[i].w);
        if (falloff <= 0.0)
            continue;
        // Unshadowed lights still should not leak into creases.
        float3 radiance = light_color[i].rgb * (falloff * lerp(0.35, 1.0, occlusion));
        add_light(lighting, s, to_light / sqrt(distance_squared + 1e-6), radiance);
    }

    // Environment.
    float3 reflected = reflect(-s.view, normal);
    // Reflections that would come from below the surface are occluded by it.
    float horizon = square(saturate(1.0 + dot(reflected, geometric)));
    real3 specular_color = (s.f0 * brdf.x + brdf.y) * s.energy;
    float3 rough_direction = lerp(reflected, normal, s.alpha * s.alpha);
    real spec_occlusion = specular_occlusion(real(s.n_dot_v), occlusion, s.roughness) * real(horizon);
    real3 ambient_specular = sample_environment(rough_direction, s.roughness) * specular_color * spec_occlusion;
    real3 ambient = ambient_diffuse(real3(normal)) * s.diffuse * (real(1.0) - specular_color)
        * bounce_occlusion(occlusion, s.diffuse);
    if (s.clearcoat > 0.0)
    {
        float cc_n_dot_v = saturate(dot(geometric, s.view));
        real cc_f = real((0.04 + 0.96 * pow5(1.0 - cc_n_dot_v)) * s.clearcoat);
        real3 coat = sample_environment(reflect(-s.view, geometric), sqrt(s.coat_alpha));
        real coat_occlusion = specular_occlusion(real(cc_n_dot_v), occlusion, real(CLEARCOAT_ROUGHNESS));
        real rest = real(1.0) - cc_f;
        ambient_specular = ambient_specular * (rest * rest) + coat * cc_f * coat_occlusion;
        ambient *= rest;
    }
    lighting.diffuse += ambient;
    lighting.specular += ambient_specular;

    float3 emissive = material_emissive.rgb * input.color.rgb * input.tint_glow.w;
    float edge = 1.0 - s.n_dot_v;
    float rim = edge * edge * edge;

#if defined(PF_GLASS)
    float reflectance = 0.04 + 0.96 * pow5(edge);
    // Edges look denser because light crosses more material there.
    float opacity = lerp(material_tint.a, 1.0, 0.5 * rim);
    float inner = front ? 1.0 : 0.55;
    float3 color = (lighting.diffuse * opacity + lighting.specular) * inner + emissive;
    if (input.overlay > 0.5)
        color += float3(1.0, 0.82, 0.45) * rim * 0.5;
    return float4(min(color, 60.0), saturate((opacity + (1.0 - opacity) * reflectance) * inner));
#elif defined(PF_GHOST)
    bool valid = input.overlay < 3.5;
    float3 signal = valid ? float3(0.12, 0.85, 0.25) : float3(1.0, 0.10, 0.06);
    float3 color = lighting.diffuse + lighting.specular + emissive;
    color = lerp(color, signal * (0.25 + 0.75 * luminance(real3(color))), 0.6) + signal * (rim * 0.9 + 0.06);
    float opacity = 0.62;
    return float4(min(color, 60.0) * opacity, opacity);
#else
    float3 color = lighting.diffuse + lighting.specular + emissive;
    if (input.overlay > 0.5 && input.overlay < 1.5)
        color = color * 1.08 + float3(1.0, 0.82, 0.45) * (rim * 0.55 + 0.015);
    // Extreme highlights would defeat the multisample resolve.
    return float4(min(color, 60.0), 1.0);
#endif
}
