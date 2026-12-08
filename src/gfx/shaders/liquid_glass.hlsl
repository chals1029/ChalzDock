// ChalzDock Native D3D11 Optical Liquid Glass Shader (SM 5.0)
// Analytical rounded-box SDF, Snell's law meniscus refraction, chromatic edge
// dispersion, Vogel-disc optical frost blur, neighbor-color Fresnel mirror
// reflection, directional studio rim highlights, and WCAG-safe contrast scrim.

Texture2D<float4> g_backdrop : register(t0);
SamplerState g_linear_clamp : register(s0);

cbuffer GlassParams : register(b0) {
    float4 rect_px;          // (left, top, right, bottom) in render-target physical pixels
    float4 surface_and_win;  // (rt_w_px, rt_h_px, origin_screen_x_px, origin_screen_y_px)
    float4 monitor_bounds;   // (mon_left_px, mon_top_px, mon_w_px, mon_h_px)
    float4 shape_and_optics; // (radius_px, dpi_scale, refraction_strength, dispersion_strength)
    float4 frost_and_tint;   // (frost_amount, tint_intensity, role_id, hovered)
    float4 bulge_params;     // (bulge_x_px, bulge_sigma_px, bulge_amp_px, master_opacity)
    float4 accent_params;    // (accent_r, accent_g, accent_b, accent_strength)
    float4 mode_params;      // (use_backdrop_tex, bulge_vertical, 0, 0)
};

struct VSOut {
    float4 pos : SV_Position;
};

// Fullscreen triangle (3 vertices, zero vertex buffer allocation).
// Scissor rect in D3D11 rasterizer constrains shading tightly to rect_px.
VSOut VSMain(uint vid : SV_VertexID) {
    float2 uv = float2((vid << 1) & 2, vid & 2);
    VSOut o;
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

float sdRoundedBox(float2 p, float2 half_size, float r) {
    float2 q = abs(p) - (half_size - r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float2 sdRoundedBoxGrad(float2 p, float2 half_size, float r) {
    float2 q = abs(p) - (half_size - r);
    float2 sgn = float2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    float2 g_out = max(q, 0.0);
    float g_len = length(g_out);
    if (g_len > 1e-4) {
        return (g_out / g_len) * sgn;
    }
    return (q.x > q.y) ? float2(sgn.x, 0.0) : float2(0.0, sgn.y);
}

float interleavedGradientNoise(float2 px) {
    float3 magic = float3(0.06711056, 0.00583715, 52.9829189);
    return frac(magic.z * frac(dot(px, magic.xy)));
}

float2 clampUv(float2 uv) {
    return clamp(uv, float2(0.001, 0.001), float2(0.999, 0.999));
}

float3 boostSaturation(float3 c, float sat) {
    float luma = dot(c, float3(0.2126, 0.7152, 0.0722));
    return saturate(lerp(float3(luma, luma, luma), c, sat));
}

float4 compositeOver(float4 dst_premul, float3 src_rgb, float src_a) {
    float a = saturate(src_a);
    float3 rgb = saturate(src_rgb) * a + dst_premul.rgb * (1.0 - a);
    float out_a = a + dst_premul.a * (1.0 - a);
    return float4(rgb, out_a);
}

float4 PSMain(VSOut input) : SV_Target {
    float2 px = input.pos.xy;
    float2 half_size = 0.5 * (rect_px.zw - rect_px.xy);
    float2 center = 0.5 * (rect_px.xy + rect_px.zw);
    float min_half = max(1.0, min(half_size.x, half_size.y));

    float dpi = max(0.5, shape_and_optics.y);
    float radius = clamp(shape_and_optics.x, 0.0, min_half);
    float refraction = clamp(shape_and_optics.z, 0.0, 2.0);
    float dispersion = clamp(shape_and_optics.w, 0.0, 1.5);
    float frost = clamp(frost_and_tint.x, 0.0, 1.0);
    float tint_intensity = clamp(frost_and_tint.y, 0.5, 1.35);
    int role = (int)round(frost_and_tint.z);
    float hovered = saturate(frost_and_tint.w);

    float bulge_x = bulge_params.x;
    float bulge_sigma = max(bulge_params.y, 1.0);
    float bulge_amp = max(bulge_params.z, 0.0);
    float master_opacity = saturate(bulge_params.w);
    if (master_opacity <= 0.001) {
        discard;
    }

    float3 accent_rgb = saturate(accent_params.rgb);
    float accent_str = saturate(accent_params.w);
    bool use_backdrop_tex = (mode_params.x > 0.5);
    bool bulge_vertical = (mode_params.y > 0.5);

    // 1. Analytical Rounded-Box SDF (with optional Dock membrane surface-tension bulge) & crisp 1px AA silhouette
    float2 p = px - center;
    float2 eff_half_size = half_size;
    float bulge_slope = 0.0;
    if (role == 0 && bulge_amp > 0.001) {
        if (bulge_vertical) {
            float dy = (px.y - bulge_x) / bulge_sigma;
            float endcap_fade = saturate((half_size.y - abs(p.y) - radius * 0.45) / max(radius * 0.65, 1.0));
            float g = exp(-0.5 * dy * dy) * endcap_fade;
            eff_half_size.x += bulge_amp * g;
            bulge_slope = bulge_amp * (dy / bulge_sigma) * g;
        } else {
            float dx = (px.x - bulge_x) / bulge_sigma;
            float endcap_fade = saturate((half_size.x - abs(p.x) - radius * 0.45) / max(radius * 0.65, 1.0));
            float g = exp(-0.5 * dx * dx) * endcap_fade;
            eff_half_size.y += bulge_amp * g;
            bulge_slope = bulge_amp * (dx / bulge_sigma) * g;
        }
    }

    float eff_min_half = max(1.0, min(eff_half_size.x, eff_half_size.y));
    float eff_radius = clamp(radius, 0.0, eff_min_half);
    float sd = sdRoundedBox(p, eff_half_size, eff_radius);
    float alpha = saturate(0.5 - sd);
    if (alpha <= 0.001) {
        discard;
    }

    float dist_in = max(0.0, -sd);
    float2 grad = sdRoundedBoxGrad(p, eff_half_size, eff_radius);
    if (role == 0 && abs(bulge_slope) > 1e-4) {
        if (bulge_vertical && abs(grad.x) > 0.5) {
            grad = normalize(grad + float2(0.0, bulge_slope * 0.65));
        } else if (!bulge_vertical && abs(grad.y) > 0.5) {
            grad = normalize(grad + float2(bulge_slope * 0.65, 0.0));
        }
    }

    // 2. Convex optical meniscus bevel geometry
    float bevel_cap = (role == 5) ? eff_min_half : ((role == 2 || role == 3) ? (30.0 * dpi) : (26.0 * dpi));
    float bevel_frac = (role == 5) ? 0.88 : ((role == 2 || role == 3) ? 0.42 : 0.62);
    float bevel_px = clamp(eff_min_half * bevel_frac, 6.0 * dpi, min(bevel_cap, eff_min_half));

    float t_in = saturate(dist_in / max(bevel_px, 1.0)); // 0 at outer rim -> 1 on flat crown
    float u_edge = 1.0 - t_in;                           // 1 at outer rim -> 0 on flat crown

    // Smooth convex glass dome slope peaking along the curved bezel
    float2 n_xy;
    if (role == 5) {
        // LiquidDroplet: strong convex dome lens + steep refractive meniscus rim
        float dome_slope = pow(u_edge, 1.55) * 1.32;
        float2 norm_p = p / max(eff_half_size, float2(1.0, 1.0));
        n_xy = grad * dome_slope + norm_p * 0.34;
    } else {
        float bevel_slope = pow(u_edge, 1.85) * (0.88 + 0.68 * u_edge * u_edge);
        float role_bevel_gain = (role == 4) ? 0.72 : ((role == 3) ? 0.86 : 1.05);
        n_xy = grad * bevel_slope * role_bevel_gain;

        // Gentle optical lens curvature across compact capsules (Dock & Dynamic Island)
        if (role == 0 || role == 1) {
            float2 norm_p = p / max(eff_half_size, float2(1.0, 1.0));
            n_xy += norm_p * (0.075 * (1.0 - 0.35 * u_edge));
        }
    }

    float3 N = normalize(float3(n_xy, 1.0));
    float3 V = float3(0.0, 0.0, -1.0);
    float fresnel = pow(saturate(1.0 - N.z), 2.25);

    float v_grad = saturate((px.y - rect_px.y) / max(rect_px.w - rect_px.y, 1.0));
    float rim_1px = smoothstep(1.85 * dpi, 0.0, dist_in);
    float rim_inner = smoothstep(5.5 * dpi, 0.0, dist_in);
    float key_align = saturate(dot(grad, normalize(float2(-0.56, -0.83))) * 0.5 + 0.5);
    float caustic_align = saturate(dot(grad, normalize(float2(0.44, 0.90))) * 0.5 + 0.5);

    // -------------------------------------------------------------------------
    // Default Screen-Share-Safe Transparent Optical Glass (use_backdrop_tex == 0)
    // True premultiplied alpha shell so Windows' live compositor shows open windows
    // (light or dark) directly through the glass without stamping static wallpaper.
    // -------------------------------------------------------------------------
    if (!use_backdrop_tex) {
        if (role == 5) {
            // LiquidDroplet: crystal-clear transparent glass orb with curved Fresnel rim,
            // subtle chromatic glint, and directional hovered-icon accent bleed.
            float sheer = saturate(hovered);
            float tint_mod = lerp(0.88, 1.12, saturate((tint_intensity - 0.5) / 0.85));
            float center_a = clamp(lerp(0.15, 0.10, sheer) * tint_mod, 0.10, 0.18);

            float upper_arc = saturate(-grad.y * 0.72 + 0.34);
            float shoulder_bleed = pow(u_edge, 1.45) * (0.24 + 0.76 * upper_arc);
            float rim_ring = smoothstep(1.95 * dpi, 0.0, dist_in);
            float inner_halo = smoothstep(7.0 * dpi, 0.0, dist_in);

            float3 dome_body = float3(0.075, 0.105, 0.160);
            float4 out_p = float4(dome_body * center_a, center_a);

            // Subtle dark refractive contour just inside the outer bevel so the orb reads cleanly over white windows
            float bevel_contour_a = pow(u_edge, 2.4) * (1.0 - rim_ring) * 0.11 * saturate(max(refraction, 0.65));
            out_p = compositeOver(out_p, float3(0.04, 0.055, 0.085), bevel_contour_a);

            // Soft convex top dome sheen
            float dome_sheen_a = pow(1.0 - v_grad, 2.2) * 0.085;
            out_p = compositeOver(out_p, float3(0.95, 0.98, 1.0), dome_sheen_a);

            // Subtle luminous meniscus scatter along curved perimeter
            float meniscus_a = pow(u_edge, 2.5) * 0.16 + fresnel * smoothstep(0.30, 1.0, u_edge) * 0.14;
            out_p = compositeOver(out_p, float3(0.94, 0.97, 1.0), meniscus_a);

            // Directional hovered-icon dominant accent color bleeding inward from upper curved rim
            if (accent_str > 0.01) {
                float bleed_a = shoulder_bleed * 0.38 * accent_str;
                out_p = compositeOver(out_p, accent_rgb, bleed_a);
            }

            float3 rim_accent = lerp(accent_rgb, float3(1.0, 0.96, 0.92), 0.32);
            float3 droplet_rim_tint = lerp(
                float3(0.96, 0.98, 1.0),
                rim_accent,
                saturate(upper_arc * 0.85 * accent_str)
            );
            if (dispersion > 0.02) {
                float prism = saturate(dispersion * 0.60) * 0.30;
                float warm_side = saturate(-grad.x - grad.y * 0.4);
                float cool_side = saturate(grad.x + grad.y * 0.4);
                droplet_rim_tint = saturate(droplet_rim_tint + float3(
                    prism * warm_side - prism * 0.18 * cool_side,
                    prism * 0.06,
                    prism * cool_side - prism * 0.18 * warm_side
                ));
            }

            float top_meniscus_a = inner_halo * saturate(-grad.y) * 0.22;
            out_p = compositeOver(
                out_p,
                lerp(float3(1.0, 1.0, 1.0), rim_accent, saturate(0.65 * accent_str)),
                top_meniscus_a
            );

            float bot_caustic_a = fresnel * smoothstep(bevel_px * 0.85, 0.0, dist_in)
                * saturate(grad.y) * 0.22;
            out_p = compositeOver(out_p, float3(0.90, 0.95, 1.0), bot_caustic_a);

            float droplet_rim_a = rim_ring * (0.40 + 0.48 * pow(key_align, 1.8) + 0.28 * pow(caustic_align, 2.0));
            out_p = compositeOver(out_p, droplet_rim_tint, droplet_rim_a);

            return out_p * (alpha * master_opacity);
        }

        // Role-tuned transparent optical glass center opacity
        float center_a;
        if (role == 0) {
            // DockCapsule: sheer luminous smoked-crystal glass
            center_a = clamp(0.26 * tint_intensity, 0.14, 0.52);
        } else if (role == 1) {
            // IslandPill: richer optical dark-crystal pill
            center_a = clamp(0.44 * tint_intensity, 0.28, 0.68);
        } else if (role == 2) {
            // ControlCenterTray: airy translucent glass
            center_a = clamp(0.34 * tint_intensity, 0.20, 0.56);
        } else if (role == 3) {
            // DenseOverlay: legible translucent glass (WCAG-readable over white browsers)
            center_a = clamp(0.58 * tint_intensity, 0.42, 0.78);
        } else {
            // GlassCard (role 4): subtle elevated glass sheen
            center_a = clamp(lerp(0.20, 0.26, hovered) * tint_intensity, 0.10, 0.36);
        }

        float3 body_rgb = float3(0.050, 0.065, 0.096);
        float body_a = saturate(center_a + frost * ((role == 0) ? 0.035 : 0.025));
        float4 out_p = float4(body_rgb * body_a, body_a);

        // Subtle curved-bevel depth contour just inside the outer rim for clean edge separation on white windows
        float bevel_depth_a = pow(u_edge, 2.3) * (1.0 - rim_1px) * ((role == 4) ? 0.07 : 0.11) * saturate(max(refraction, 0.5));
        out_p = compositeOver(out_p, float3(0.032, 0.044, 0.068), bevel_depth_a);

        // Subtle frosty milky veil proportional to optical frost
        float frost_veil_a = frost * ((role == 0) ? 0.050 : ((role == 3) ? 0.035 : 0.045));
        out_p = compositeOver(out_p, float3(0.90, 0.94, 1.0), frost_veil_a);

        // Top-to-bottom interior crystal specular sheen
        float top_sheen_a = pow(1.0 - v_grad, 2.6) * ((role == 4) ? 0.075 : 0.095);
        out_p = compositeOver(out_p, float3(0.93, 0.96, 1.0), top_sheen_a);

        // Curved Fresnel meniscus catchlight
        float side_fresnel_a = fresnel * smoothstep(0.28, 1.0, u_edge) * ((role == 4) ? 0.14 : 0.20);
        out_p = compositeOver(out_p, float3(0.92, 0.96, 1.0), side_fresnel_a);

        // Soft top meniscus lip + bottom caustic bounce
        float top_lip_a = rim_inner * saturate(-grad.y) * ((role == 4) ? 0.18 : 0.19);
        out_p = compositeOver(out_p, float3(1.0, 1.0, 1.0), top_lip_a);

        float bottom_caustic_a = fresnel * smoothstep(bevel_px * 0.85, 0.0, dist_in)
            * saturate(grad.y) * (0.16 + 0.08 * saturate(refraction));
        out_p = compositeOver(out_p, float3(0.86, 0.93, 1.0), bottom_caustic_a);

        // Crisp bright Fresnel bevel rim + subtle prismatic RGB chromatic edge dispersion
        float rim_a = rim_1px * (0.20 + 0.56 * pow(key_align, 2.2) + 0.28 * pow(caustic_align, 2.4));
        rim_a *= lerp(1.0, 1.18, hovered);

        float3 rim_tint = float3(0.96, 0.98, 1.0);
        if (dispersion > 0.02) {
            float prism = saturate(dispersion * 0.65) * 0.30;
            float warm_side = saturate(-grad.x - grad.y * 0.4);
            float cool_side = saturate(grad.x + grad.y * 0.4);
            rim_tint = saturate(rim_tint + float3(
                prism * warm_side - prism * 0.18 * cool_side,
                prism * 0.06,
                prism * cool_side - prism * 0.18 * warm_side
            ));
        }
        out_p = compositeOver(out_p, rim_tint, rim_a);

        return out_p * (alpha * master_opacity);
    }

    // -------------------------------------------------------------------------
    // Live Desktop DXGI Refraction Mode (use_backdrop_tex == 1)
    // -------------------------------------------------------------------------
    // 3. Snell's law UV refraction + chromatic edge dispersion
    float2 screen_px = surface_and_win.zw + px;
    float2 mon_origin = monitor_bounds.xy;
    float2 mon_size = max(monitor_bounds.zw, float2(1.0, 1.0));
    float2 base_uv = (screen_px - mon_origin) / mon_size;

    float2 offset_r_px = float2(0.0, 0.0);
    float2 offset_g_px = float2(0.0, 0.0);
    float2 offset_b_px = float2(0.0, 0.0);

    float eff_refraction = (role == 5) ? max(refraction, 0.85) * 1.25 : refraction;
    if (eff_refraction > 0.001) {
        float ior_g = 1.0 + 0.52 * eff_refraction;
        float disp_edge = dispersion * u_edge * u_edge;
        float ior_r = max(1.001, ior_g - 0.062 * disp_edge);
        float ior_b = ior_g + 0.068 * disp_edge;

        float3 refr_g = refract(V, N, 1.0 / ior_g);
        float3 refr_r = refract(V, N, 1.0 / ior_r);
        float3 refr_b = refract(V, N, 1.0 / ior_b);

        float thickness_px = bevel_px * ((role == 5) ? (1.35 + 0.45 * eff_refraction) : (1.15 + 0.42 * eff_refraction));
        offset_g_px = (refr_g.xy / max(abs(refr_g.z), 0.18)) * thickness_px;
        offset_r_px = (refr_r.xy / max(abs(refr_r.z), 0.18)) * thickness_px;
        offset_b_px = (refr_b.xy / max(abs(refr_b.z), 0.18)) * thickness_px;
    }

    float2 uv_r = clampUv(base_uv + offset_r_px / mon_size);
    float2 uv_g = clampUv(base_uv + offset_g_px / mon_size);
    float2 uv_b = clampUv(base_uv + offset_b_px / mon_size);

    // 4. Controllable Vogel-disc optical frost blur (1 tap when crystal clear, 16 taps when frosted)
    float frost_scale = (role == 5) ? 2.4 : ((role == 3) ? 16.0 : ((role == 4) ? 10.0 : 12.5));
    float blur_px = frost * frost_scale * dpi;
    // Slightly soften high-curvature grazing rim so refracted edges look glassy rather than aliased
    blur_px += u_edge * u_edge * ((role == 5) ? 1.45 : 1.15) * dpi * saturate(eff_refraction);

    float disp_len = length(offset_r_px - offset_b_px);
    bool split_rgb = (disp_len > 0.25);

    float3 refr_rgb;
    if (blur_px < 0.35) {
        if (split_rgb) {
            float r_ch = g_backdrop.SampleLevel(g_linear_clamp, uv_r, 0.0).r;
            float g_ch = g_backdrop.SampleLevel(g_linear_clamp, uv_g, 0.0).g;
            float b_ch = g_backdrop.SampleLevel(g_linear_clamp, uv_b, 0.0).b;
            refr_rgb = float3(r_ch, g_ch, b_ch);
        } else {
            refr_rgb = g_backdrop.SampleLevel(g_linear_clamp, uv_g, 0.0).rgb;
        }
    } else {
        static const int TAPS = 16;
        static const float GOLDEN_ANGLE = 2.39996323;
        float rot = interleavedGradientNoise(px) * 6.2831853;
        float2 inv_mon = 1.0 / mon_size;

        float3 acc = float3(0.0, 0.0, 0.0);
        float w_sum = 0.0;
        [unroll]
        for (int i = 0; i < TAPS; ++i) {
            float frac_i = ((float)i + 0.5) / (float)TAPS;
            float rad = sqrt(frac_i);
            float ang = (float)i * GOLDEN_ANGLE + rot;
            float2 tap_uv = float2(cos(ang), sin(ang)) * (rad * blur_px) * inv_mon;
            float w = exp(-2.1 * frac_i);

            if (split_rgb) {
                float r_ch = g_backdrop.SampleLevel(g_linear_clamp, clampUv(uv_r + tap_uv), 0.0).r;
                float g_ch = g_backdrop.SampleLevel(g_linear_clamp, clampUv(uv_g + tap_uv), 0.0).g;
                float b_ch = g_backdrop.SampleLevel(g_linear_clamp, clampUv(uv_b + tap_uv), 0.0).b;
                acc += float3(r_ch, g_ch, b_ch) * w;
            } else {
                acc += g_backdrop.SampleLevel(g_linear_clamp, clampUv(uv_g + tap_uv), 0.0).rgb * w;
            }
            w_sum += w;
        }
        refr_rgb = acc / max(w_sum, 1e-4);
    }

    // Subtle optical vibrancy lift (crown glass deepens color instead of greying it out)
    refr_rgb = boostSaturation(refr_rgb, 1.14);

    // 5. Fresnel rim + neighbor-color mirror reflection (liquidglass.onemorethink.dev style)
    float mirror_weight = fresnel * smoothstep(0.32, 1.0, u_edge) * ((role == 4) ? 0.30 : 0.44);
    if (mirror_weight > 0.005) {
        float2 mirror_uv = clampUv(base_uv + grad * ((5.0 + 11.0 * u_edge) * dpi) / mon_size);
        float3 mirror_rgb = boostSaturation(
            g_backdrop.SampleLevel(g_linear_clamp, mirror_uv, 0.0).rgb,
            1.20
        );
        refr_rgb = lerp(refr_rgb, mirror_rgb, mirror_weight);
    }

    // 6. Role-tuned WCAG-safe adaptive contrast scrim (keeps white text >= 4.5:1 even over white)
    float lum = dot(refr_rgb, float3(0.2126, 0.7152, 0.0722));
    float base_scrim;
    float adaptive_boost;
    if (role == 0) {
        // DockCapsule: sheerest crystal liquid glass
        base_scrim = 0.15;
        adaptive_boost = 0.30 * smoothstep(0.40, 0.95, lum);
    } else if (role == 1) {
        // IslandPill: obsidian-crystal pill for high-legibility waveform/text
        base_scrim = 0.38;
        adaptive_boost = 0.28 * smoothstep(0.30, 0.90, lum);
    } else if (role == 2) {
        // ControlCenterTray: luminous frosted tray
        base_scrim = 0.24;
        adaptive_boost = 0.30 * smoothstep(0.36, 0.92, lum);
    } else if (role == 3) {
        // DenseOverlay: Settings, Start, Spotlight, Run, Stats, Clock
        base_scrim = 0.42;
        adaptive_boost = 0.28 * smoothstep(0.32, 0.90, lum);
    } else if (role == 5) {
        // LiquidDroplet: ultra-clear crystal dome lens
        base_scrim = 0.12;
        adaptive_boost = 0.16 * smoothstep(0.45, 0.95, lum);
    } else {
        // Card: floating glass sub-capsule inside overlays
        base_scrim = lerp(0.22, 0.16, hovered);
        adaptive_boost = 0.22 * smoothstep(0.42, 0.95, lum);
    }

    float scrim_alpha = saturate((base_scrim + adaptive_boost) * tint_intensity);
    // Keep neutral cool-obsidian crystal tint aligned with Chalz monochrome palette
    float3 glass_body_tint = float3(0.052, 0.070, 0.112);
    float3 glass_col = lerp(refr_rgb, glass_body_tint, scrim_alpha);

    // Subtle frosty milky veil proportional to optical frost
    float frost_veil = frost * ((role == 5) ? 0.025 : ((role == 0) ? 0.065 : 0.045));
    glass_col = lerp(glass_col, float3(0.92, 0.95, 1.0), frost_veil);

    // Subtle interior top-to-bottom crystal depth sheen
    glass_col += float3(0.92, 0.96, 1.0) * (pow(1.0 - v_grad, 2.6) * ((role == 4) ? 0.055 : 0.075));

    // 7. Directional top-left studio specular rim + bottom-right caustic edge glow
    if (role == 5) {
        // LiquidDroplet: directional dominant-icon/neighbor accent bleed + crisp bright crystal rim
        float upper_arc = saturate(-grad.y * 0.72 + 0.34);
        float shoulder_bleed = pow(u_edge, 1.45) * (0.24 + 0.76 * upper_arc);
        float rim_ring = smoothstep(1.95 * dpi, 0.0, dist_in);
        float inner_halo = smoothstep(7.0 * dpi, 0.0, dist_in);

        // Soft warm/vibrant color bleeding inward from upper curved rim
        glass_col += accent_rgb * (shoulder_bleed * 0.46 * accent_str);
        // Subtle luminous white glass scatter along curved meniscus
        glass_col += float3(0.95, 0.98, 1.0) * (pow(u_edge, 2.6) * 0.18);

        float3 rim_accent = lerp(accent_rgb, float3(1.0, 0.96, 0.92), 0.32);
        float3 droplet_rim_tint = lerp(
            float3(0.96, 0.98, 1.0),
            rim_accent,
            saturate(upper_arc * 0.88 * accent_str)
        );
        if (dispersion > 0.02) {
            float prism = saturate(dispersion * 0.55) * rim_ring * 0.22;
            droplet_rim_tint += float3(
                prism * saturate(-grad.x - grad.y * 0.4),
                prism * 0.10,
                prism * saturate(grad.x + grad.y * 0.4)
            );
        }

        float droplet_rim_spec = rim_ring * (0.38 + 0.52 * pow(key_align, 1.8) + 0.30 * pow(caustic_align, 2.0));
        float top_meniscus = inner_halo * saturate(-grad.y) * 0.22;
        float bot_caustic = fresnel * smoothstep(bevel_px * 0.85, 0.0, dist_in)
            * saturate(grad.y) * 0.22;

        float3 droplet_rgb = saturate(
            glass_col
            + droplet_rim_tint * droplet_rim_spec
            + lerp(float3(1.0, 1.0, 1.0), rim_accent, saturate(0.65 * accent_str)) * top_meniscus
            + float3(0.90, 0.95, 1.0) * bot_caustic
        );

        // When hovered > 0.5 (sheer slider/toggle lens mode), keep crystal center transparent
        // so the underlying slider track & fill shine crisply through the curved glass orb.
        float sheer = saturate(hovered);
        float sheer_body = lerp(
            0.30,
            0.98,
            saturate(pow(u_edge, 1.35) + rim_ring * 0.90 + shoulder_bleed * 0.50 * accent_str)
        );
        float out_alpha = alpha * master_opacity * lerp(1.0, sheer_body, sheer);
        return float4(droplet_rgb * out_alpha, out_alpha);
    }

    float rim_spec = rim_1px * (0.16 + 0.56 * pow(key_align, 2.2) + 0.28 * pow(caustic_align, 2.4));
    rim_spec *= lerp(1.0, 1.18, hovered);

    // Subtle chromatic edge shimmer on the specular rim when dispersion > 0
    float3 rim_tint = float3(0.96, 0.98, 1.0);
    if (dispersion > 0.02) {
        float prism = saturate(dispersion * 0.65) * rim_1px * 0.24;
        rim_tint += float3(
            prism * saturate(-grad.x - grad.y * 0.4),
            prism * 0.12,
            prism * saturate(grad.x + grad.y * 0.4)
        );
    }

    // Soft top meniscus highlight + lower caustic bounce
    float top_lip = rim_inner * saturate(-grad.y) * 0.16;
    float bottom_caustic = fresnel * smoothstep(bevel_px * 0.8, 0.0, dist_in)
        * saturate(grad.y) * (0.14 + 0.08 * saturate(refraction));

    float3 final_rgb = saturate(
        glass_col
        + rim_tint * rim_spec
        + float3(1.0, 1.0, 1.0) * top_lip
        + float3(0.86, 0.93, 1.0) * bottom_caustic
    );

    // Output premultiplied RGBA (hardware swizzles to B8G8R8A8_UNORM)
    float out_alpha = alpha * master_opacity;
    return float4(final_rgb * out_alpha, out_alpha);
}
