// Output is premultiplied: purely additive effects write zero alpha.

#include "sprite.hlsli"
#include "frame.hlsli"

PF_TEXTURE(Texture2D<float4>, scene_depth, 0);

// Fades sprites where they touch solid surfaces.
float soft_edge(float2 pixel, float4 position, float range)
{
    float wall = saturate((position.z - environment.w) / range);
    if (screen.z < 0.5)
        return wall;
    float depth = scene_depth.SampleLevel(scene_depth_sampler, pixel * screen.xy * half_view.xy * half_view.zw, 0).x;
    // Zero marks pixels without any solid surface.
    if (depth <= 0.0)
        return 1.0;
    return saturate((depth - position.w) / range);
}

float3 lit(float3 normal, float3 position)
{
    float3 light = ambient_diffuse(real3(normal));
    light += sun_color.rgb * (saturate(dot(normal, sun_direction.xyz) * 0.7 + 0.3) / PI);
    int count = int(environment.z);
    for (int i = 0; i < count; ++i)
    {
        float3 to_light = light_position[i].xyz - position;
        float d2 = dot(to_light, to_light);
        light += light_color[i].rgb * (light_falloff(d2 + 0.01, light_position[i].w) * 0.5 / PI);
    }
    return light;
}

float4 smoke(SpriteVaryings input, float seed)
{
    float2 uv = input.uv;
    float r2 = dot(uv, uv);
    // The corners of the quad, a fifth of it, are always empty.
    if (r2 >= 1.0)
        return 0.0;
    float time = camera_position.w;
    float2 p = uv * 1.3 + seed * float2(37.0, 91.0);
    float2 warp = float2(fbm(p + float2(0.0, -time * 0.25)), fbm(p + float2(5.2, 1.3 - time * 0.2)));
    float density = fbm(p * 1.4 + warp * 1.8);
    float body = saturate(1.0 - r2 - (1.0 - density) * 0.55);
    body = body * body * (3.0 - 2.0 * body);
    // Bumps of the density act as a surface that catches the light.
    float2 slope = (warp - 0.5) * 1.6 + uv * 0.8;
    float3 up = float3(0, 1, 0);
    float3 back = -camera_forward.xyz;
    float3 right = normalize(cross(up, back));
    up = cross(back, right);
    float3 normal = normalize(right * slope.x + up * slope.y + back * 0.75);
    float3 light = lit(normal, input.position.xyz);
    float shade = lerp(0.72, 1.08, density);
    float alpha = saturate(body * 1.25) * input.color.a;
    return float4(input.color.rgb * light * shade * alpha, alpha);
}

float4 fire(SpriteVaryings input, float seed)
{
    float time = camera_position.w;
    float y = input.uv.y * 0.5 + 0.5;
    float phase = seed * 63.0;
    // Turbulence rises with the hot gas and grows towards the tip.
    float sway = (value_noise(float2(phase, y * 1.6 - time * 1.9)) - 0.5) * 0.75 * y * y;
    float flutter = (value_noise(float2(phase + 9.0, y * 5.0 - time * 5.0)) - 0.5) * 0.28 * y;
    float x = input.uv.x + sway + flutter;

    // Teardrop outline: round foot, long pointed tip.
    float profile = 1.9 * pow(max(y, 1e-3), 0.5) * pow(max(1.0 - y, 1e-3), 0.95);
    float across = abs(x) / max(profile * 0.72, 1e-3);
    float body = 1.0 - smoothstep(0.35, 1.0, across);
    float lick = value_noise(float2(x * 3.5 + phase, y * 3.0 - time * 3.4));
    body *= saturate(1.25 - y * 0.55 - lick * 0.6 * smoothstep(0.35, 1.0, y));
    body *= smoothstep(0.0, 0.12, y);

    float heat = saturate(body * 1.35 - y * 0.25);
    float3 color = lerp(float3(1.0, 0.11, 0.008), float3(1.0, 0.34, 0.035), smoothstep(0.05, 0.6, heat));
    color = lerp(color, float3(1.0, 0.66, 0.20), smoothstep(0.55, 1.0, heat));
    float3 flame = color * body * lerp(0.8, 1.9, heat);
    // Blue base of a clean flame, around the dark zone over the wick.
    float base = smoothstep(0.24, 0.05, y) * (1.0 - smoothstep(0.5, 1.0, across)) * smoothstep(0.0, 0.05, y);
    flame = flame * (1.0 - base * 0.8) + float3(0.05, 0.13, 0.55) * base * 0.7;
    // Faint halo of glowing air.
    float halo = exp(-dot(input.uv, input.uv) * 4.5) * saturate(1.0 - dot(input.uv, input.uv));
    flame += float3(1.0, 0.35, 0.08) * halo * 0.10;
    // Hot soot also hides some of what is behind it. This keeps the colour of
    // fires made of many overlapping tongues instead of adding up to white.
    float cover = saturate(body * 0.9) * input.color.a;
    return float4(input.color.rgb * flame * input.color.a, cover);
}

// A rolling ball of burning gas. It cools down while its opacity drops: from
// yellow over orange to a dark red that breaks up into shreds.
float4 fireball(SpriteVaryings input, float seed)
{
    float2 uv = input.uv;
    float r2 = dot(uv, uv);
    if (r2 >= 1.0)
        return 0.0;
    float time = camera_position.w;
    float life = input.color.a;
    float2 p = uv * 1.5 + seed * float2(41.0, 77.0);
    float2 warp = float2(fbm(p + float2(0.0, -time * 0.9)), fbm(p + float2(3.1, 7.7 - time * 0.7)));
    float density = fbm(p * 1.3 + warp * 2.2);
    float body = saturate((1.0 - r2 - (1.0 - density) * lerp(1.15, 0.55, life)) * 1.7);
    body = body * body * (3.0 - 2.0 * body);
    float heat = saturate(body * 0.55 + density * 0.75 - 0.45 + (life - 0.5) * 0.6);
    float3 color = lerp(float3(0.10, 0.012, 0.002), float3(1.0, 0.16, 0.012), smoothstep(0.0, 0.35, heat));
    color = lerp(color, float3(1.0, 0.42, 0.07), smoothstep(0.3, 0.7, heat));
    color = lerp(color, float3(1.0, 0.74, 0.32), smoothstep(0.7, 1.0, heat));
    float alpha = body * saturate(life * 2.0);
    return float4(input.color.rgb * color * (lerp(0.25, 1.0, heat) * alpha), alpha * 0.92);
}

float4 spark(SpriteVaryings input)
{
    // The head is at u = +1, the tail fades out behind it.
    float along = input.uv.x * 0.5 + 0.5;
    float taper = lerp(0.25, 1.0, along);
    float across = input.uv.y / taper;
    float line_core = exp(-across * across * 14.0);
    float glow = exp(-across * across * 3.0) * 0.18 * (1.0 - across * across > 0.0 ? 1.0 : 0.0);
    float strength = along * along * smoothstep(1.0, 0.9, along);
    float3 color = lerp(input.color.rgb, max3(input.color.rgb), line_core * along * 0.6);
    return float4(color * ((line_core + glow) * strength * input.color.a), 0.0);
}

float4 debris(SpriteVaryings input)
{
    float2 width = max(fwidth(input.uv), 1e-4);
    float2 edge = saturate((1.0 - abs(input.uv)) / width + 0.5);
    float alpha = edge.x * edge.y * input.color.a;
    float3 view = normalize(camera_position.xyz - input.position.xyz);
    float3 normal = input.normal * (dot(input.normal, view) < 0.0 ? -1.0 : 1.0);
    float3 color = input.color.rgb * lit(normal, input.position.xyz);
    float3 h = normalize(view + sun_direction.xyz);
    color += sun_color.rgb * pow(saturate(dot(normal, h)), 60.0) * 0.25;
    return float4(color * alpha, alpha);
}

float4 glow(SpriteVaryings input)
{
    float r2 = dot(input.uv, input.uv);
    float edge = saturate(1.0 - r2);
    float shape = (exp(-r2 * 18.0) + 0.22 * exp(-r2 * 4.0)) * edge * edge;
    return float4(input.color.rgb * (shape * input.color.a), 0.0);
}

// Specks of dust that drift through a beam and glint.
float motes(float2 p, float time)
{
    p = p * 14.0 + float2(time * 0.35, time * -0.22);
    float2 cell = floor(p);
    float pick = hash21(cell);
    if (pick < 0.72)
        return 0.0;
    float2 centre = 0.5 + 0.3 * float2(hash21(cell + 7.1) - 0.5, hash21(cell + 3.7) - 0.5) * 2.0;
    float2 d = frac(p) - centre;
    float size = lerp(260.0, 90.0, frac(pick * 57.0));
    return exp(-dot(d, d) * size) * (0.5 + 0.5 * sin(time * 1.7 + pick * 80.0));
}

float4 beam(SpriteVaryings input, float ratio)
{
    // `ratio` is the start radius divided by the end radius (or the inverse,
    // negated, for beams that converge).
    float along = input.uv.x * 0.5 + 0.5;
    float radius = ratio >= 0.0 ? lerp(ratio, 1.0, along) : lerp(1.0, -ratio, along);
    float narrowest = ratio >= 0.0 ? ratio : -ratio;
    // The quad is wider than the cone, so that the light can fade out softly.
    float across = input.uv.y * BEAM_MARGIN / max(radius, 1e-3);
    float r2 = across * across;
    float rim = 1.0 - square(input.uv.y);
    // Light path through a cone of lit dust with a hot middle and a wide,
    // faint glow of light that was scattered more than once.
    float body = 0.62 * exp(-r2 * 2.6) + 0.42 * exp(-r2 * 9.0) + 0.06 * exp(-r2 * 0.7);
    // The same light spreads over a growing cross-section.
    float density = sqrt(narrowest / max(radius, 1e-3));
    float fade = lerp(1.0, density, 0.75) * exp(-along * 0.9)
        * (1.0 - smoothstep(0.45, 1.0, along)) * smoothstep(0.0, 0.03, along);
    float time = camera_position.w;
    float2 p = input.position.xy;
    float haze = 0.62 + 0.76 * fbm(p * 1.9 + float2(time * 0.09, -time * 0.05));
    float strength = body * rim * fade * (haze * 0.42 + motes(p, time) * 0.9);
    return float4(input.color.rgb * (strength * input.color.a), 0.0);
}

float4 main(SpriteVaryings input) : SV_Target0
{
    int kind = int(input.shape.x + 0.5);
    float seed = input.shape.y;
    float4 color;
    if (kind == SPRITE_SMOKE)
        color = smoke(input, seed);
    else if (kind == SPRITE_FIRE)
        color = input.shape.z > 0.5 ? fireball(input, seed) : fire(input, seed);
    else if (kind == SPRITE_SPARK)
        color = spark(input);
    else if (kind == SPRITE_DEBRIS)
        color = debris(input);
    else if (kind == SPRITE_GLOW)
        color = glow(input);
    else
        color = beam(input, input.shape.z);

    if (kind != SPRITE_DEBRIS && kind != SPRITE_SPARK)
        color *= soft_edge(input.clip.xy, input.position, max(input.shape.w * 0.5, 0.01));
    return color;
}
