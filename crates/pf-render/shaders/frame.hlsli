// Per-frame lighting data shared by all lit fragment shaders.

#ifndef PF_FRAME_HLSLI
#define PF_FRAME_HLSLI

#include "common.hlsli"

#define MAX_POINT_LIGHTS 16

cbuffer FrameUniforms : PF_UNIFORMS_FRAGMENT(0)
{
    float4 camera_position; // w: time in seconds
    float4 camera_forward;  // w: far plane distance
    float4 sun_direction;   // towards the light, w: ambient intensity
    float4 sun_color;       // w: last environment mip level
    float4x4 shadow_matrix; // world to shadow map uv and depth
    float4 shadow_size;     // texel size in uv, texel size in metres, depth range in metres, uv per metre
    float4 environment;     // cos and sin of the rotation, light count, z of the wall
    float4 screen;          // 1 / render size, 1 if the depth prepass ran, scale of the environment map
    float4 irradiance[9];
    float4 light_position[MAX_POINT_LIGHTS]; // w: cut-off radius
    float4 light_color[MAX_POINT_LIGHTS];
};

float3 to_environment(float3 d)
{
    return float3(environment.x * d.x - environment.y * d.z, d.y,
                  environment.y * d.x + environment.x * d.z);
}

// Ambient light reflected by a white Lambertian surface.
float3 ambient_diffuse(float3 n)
{
    n = to_environment(n);
    float3 e = irradiance[0].rgb * 0.282095
        + 0.488603 * (irradiance[1].rgb * n.y + irradiance[2].rgb * n.z + irradiance[3].rgb * n.x)
        + 1.092548 * (irradiance[4].rgb * n.x * n.y + irradiance[5].rgb * n.y * n.z
                      + irradiance[7].rgb * n.x * n.z)
        + irradiance[6].rgb * 0.315392 * (3.0 * n.z * n.z - 1.0)
        + irradiance[8].rgb * 0.546274 * (n.x * n.x - n.y * n.y);
    return max(e, 0.0) * sun_direction.w;
}

float light_falloff(float distance_squared, float radius)
{
    float ratio = distance_squared / (radius * radius);
    return square(saturate(1.0 - ratio * ratio)) / (distance_squared + 0.003);
}

#endif
