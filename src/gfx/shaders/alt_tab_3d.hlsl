cbuffer CardCB : register(b0)
{
    row_major float4x4 mvp;
    // x: card_aspect (w/h), y: brightness, z: focus (0..1), w: alpha
    float4 params0;
    // x: has_texture (>0.5), y: pass_mode (0.0 = main, 1.0 = reflection, 2.0 = drop shadow), z: hairline_px, w: corner_radius
    float4 params1;
    // x: is_liquid (>0.5), y: hover (0..1), z: glass_dispersion (0..1.5), w: placeholder_mix (0..1)
    float4 params2;
    // x: shadow_margin, yz: visible fraction of card_tex (cover crop), w: unused
    float4 params3;
};

// Lengths without a unit suffix are in card heights: p.y spans -0.5 (top) .. 0.5 (bottom).

Texture2D<float4> card_tex : register(t0);
Texture2D<float4> placeholder_tex : register(t1);
SamplerState card_samp : register(s0);

struct VSOut
{
    float4 pos : SV_POSITION;
    float2 uv  : TEXCOORD0;
};

// Dual-source output: `cover` is how much of the destination this pixel hides. It equals the
// colour alpha except for reflections, where a faint reflection still fully hides whatever is
// reflected behind it.
struct PSOut
{
    float4 color : SV_TARGET0;
    float4 cover : SV_TARGET1;
};

VSOut VSMain(uint vid : SV_VertexID)
{
    // Two triangles forming a unit quad [-0.5 .. 0.5] in local X/Y
    static const float2 kQuad[6] = {
        float2(-0.5,  0.5),
        float2( 0.5,  0.5),
        float2(-0.5, -0.5),
        float2( 0.5,  0.5),
        float2( 0.5, -0.5),
        float2(-0.5, -0.5)
    };

    float2 local_xy = kQuad[vid];
    VSOut o;
    o.pos = mul(mvp, float4(local_xy, 0.0, 1.0));
    o.uv  = float2(local_xy.x + 0.5, 0.5 - local_xy.y);
    return o;
}

float rounded_box_sdf(float2 p, float2 half_ext, float radius)
{
    float2 q = abs(p) - (half_ext - radius);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

// 1 at the shape, easing to exactly 0 at `range` so the shadow quad never shows its own edge.
float shadow_falloff(float dist, float range)
{
    float t = saturate(1.0 - max(dist, 0.0) / range);
    return t * t * t;
}

// Four rotated-grid taps over the pixel footprint keep receding text from shimmering. The taps
// collapse onto one sample when the texture is not minified, so the focused card stays crisp.
float3 sample_filtered(Texture2D<float4> tex, float2 uv, float2 dx, float2 dy)
{
    float2 size;
    tex.GetDimensions(size.x, size.y);
    float texels = max(length(dx * size), length(dy * size));
    float spread = saturate((texels - 1.0) * 2.0);
    dx *= spread;
    dy *= spread;
    float3 sum = tex.SampleLevel(card_samp, uv + dx * 0.125 + dy * 0.375, 0).rgb;
    sum += tex.SampleLevel(card_samp, uv - dx * 0.125 - dy * 0.375, 0).rgb;
    sum += tex.SampleLevel(card_samp, uv + dx * 0.375 - dy * 0.125, 0).rgb;
    sum += tex.SampleLevel(card_samp, uv - dx * 0.375 + dy * 0.125, 0).rgb;
    return sum * 0.25;
}

PSOut make_output(float3 rgb, float alpha, float cover)
{
    PSOut o;
    o.color = float4(saturate(rgb) * alpha, alpha);
    o.cover = cover.xxxx;
    return o;
}

PSOut PSMain(VSOut i)
{
    float aspect = max(params0.x, 0.1);
    float brightness = params0.y;
    float focus = saturate(params0.z);
    float card_alpha = params0.w;

    bool has_tex = params1.x > 0.5;
    bool is_shadow = params1.y > 1.5;
    bool is_refl = !is_shadow && params1.y > 0.5;
    float hairline_px = params1.z;
    float radius = params1.w;

    bool is_liquid = params2.x > 0.5;
    float hover = saturate(params2.y);
    float dispersion = clamp(params2.z, 0.0, 1.5);
    float placeholder_mix = saturate(params2.w);

    float shadow_margin = is_shadow ? params3.x : 0.0;
    float2 half_ext = float2(0.5 * aspect, 0.5);
    float2 p = (i.uv - 0.5) * 2.0 * (half_ext + shadow_margin);
    float sdf = rounded_box_sdf(p, half_ext, radius);
    float px = clamp(length(float2(ddx(sdf), ddy(sdf))), 0.0003, 0.02);
    float2 uv_dx = ddx(i.uv);
    float2 uv_dy = ddy(i.uv);

    if (is_shadow)
    {
        // Wide ambient elevation plus a tight contact shadow, both dropped slightly downward.
        // The card body is masked out so its antialiased edge never darkens twice.
        float ambient = shadow_falloff(rounded_box_sdf(p - float2(0.0, 0.030), half_ext, radius), shadow_margin - 0.032);
        float contact = shadow_falloff(rounded_box_sdf(p - float2(0.0, 0.008), half_ext, radius), 0.040);
        float a = 1.0 - (1.0 - 0.44 * ambient) * (1.0 - 0.30 * contact);
        a *= lerp(0.62, 1.0, focus) * card_alpha * smoothstep(-2.0 * px, -px, sdf);
        return make_output(float3(0.0, 0.0, 0.0), a, a);
    }

    // One-pixel ramp that ends at the quad edge, so tilted straight edges antialias fully.
    float cover = saturate(-sdf / px) * card_alpha;
    float alpha = cover;
    float2 uv = i.uv;
    if (is_refl)
    {
        // The floor reflection decays exponentially and reaches zero before the quad ends.
        float remain = 1.0 - i.uv.y;
        alpha *= 0.25 * exp(-4.4 * i.uv.y) * remain * remain;
        uv.y = remain;
        // Gloss: the reflection softens with distance from the contact line.
        float gloss = 0.022 * i.uv.y;
        uv_dx += float2(gloss / aspect, 0.0);
        uv_dy += float2(0.0, gloss);
    }
    if (cover <= 0.001)
    {
        return make_output(float3(0.0, 0.0, 0.0), 0.0, 0.0);
    }
    if (alpha <= 0.002)
    {
        return make_output(float3(0.0, 0.0, 0.0), 0.0, cover);
    }

    float3 rgb;
    if (has_tex)
    {
        float2 crop = params3.yz;
        float2 card_uv = float2((uv.x - 0.5) * crop.x + 0.5, uv.y * crop.y);
        rgb = sample_filtered(card_tex, card_uv, uv_dx * crop, uv_dy * crop);
        if (placeholder_mix > 0.002)
        {
            rgb = lerp(rgb, sample_filtered(placeholder_tex, uv, uv_dx, uv_dy), placeholder_mix);
        }
    }
    else
    {
        rgb = is_liquid
            ? lerp(float3(0.150, 0.175, 0.235), float3(0.078, 0.094, 0.135), uv.y)
            : lerp(float3(0.098, 0.102, 0.118), float3(0.055, 0.058, 0.068), uv.y);
    }

    // Aerial perspective: receding cards lose light, then saturation, then contrast.
    float recede = 1.0 - brightness;
    float luma = dot(rgb, float3(0.2126, 0.7152, 0.0722));
    float3 haze = is_liquid ? float3(0.070, 0.085, 0.120) : float3(0.045, 0.048, 0.056);
    rgb = lerp(rgb, luma.xxx, 0.30 * recede) * brightness;
    rgb = lerp(rgb, haze, 0.24 * recede);

    if (is_refl)
    {
        // Contact occlusion where the card meets the floor
        rgb *= 1.0 - 0.55 * exp(-34.0 * i.uv.y);
        return make_output(rgb, alpha, cover);
    }

    // Hairline rim lit from above, with the catchlight strongest left of center.
    float2 q = max(abs(p) - (half_ext - radius), 1e-5);
    float2 normal = normalize(q) * sign(p);
    float lit = saturate(-normal.y);
    float along = (i.uv.x - 0.38) * 1.9;
    float catchlight = pow(lit, 1.5) * lerp(0.45, 1.0, exp(-along * along));
    float rim_w = hairline_px * lerp(1.0, 1.35, focus);
    float rim_band = saturate(1.0 + rim_w + sdf / px);
    float rim_a = lerp(0.13, 0.30, focus) + 0.20 * hover * (1.0 - focus);
    rim_a *= 1.0 - 0.35 * saturate(normal.y);
    rim_a += catchlight * lerp(0.16, 0.50, focus);

    float3 rim_rgb = float3(0.945, 0.948, 0.960);
    if (is_liquid)
    {
        // Pearlescent glint: a slow hue drift confined to the lit part of the hairline
        float3 pearl = cos(i.uv.x * 7.0 + i.uv.y * 5.0 + float3(0.0, 2.1, 4.2));
        rim_rgb = float3(0.955, 0.972, 1.0) + pearl * (0.085 * dispersion * catchlight);
        // Thin inner bevel so the glass edge reads as having thickness
        rgb += float3(0.90, 0.95, 1.0) * (0.11 * lit * exp(sdf / 0.012) * lerp(0.45, 1.0, focus));
    }
    rgb = lerp(rgb, saturate(rim_rgb), saturate(rim_a) * rim_band);

    return make_output(rgb, alpha, cover);
}
