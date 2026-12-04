fn hash21(p: vec2<f32>, seed: f32) -> f32 {
    var q = fract(p * vec2<f32>(127.1, 311.7) + vec2<f32>(seed * 0.113, seed * 0.271));
    q += dot(q, q + 19.19);
    return fract(q.x * q.y);
}

fn value_noise(p: vec2<f32>, seed: f32) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);

    let a = hash21(i + vec2<f32>(0.0, 0.0), seed);
    let b = hash21(i + vec2<f32>(1.0, 0.0), seed);
    let c = hash21(i + vec2<f32>(0.0, 1.0), seed);
    let d = hash21(i + vec2<f32>(1.0, 1.0), seed);

    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>, seed: f32) -> f32 {
    var value = 0.0;
    var amp = 0.55;
    var freq = 1.0;
    for (var i = 0u; i < 4u; i += 1u) {
        value += amp * value_noise(p * freq, seed + f32(i) * 23.17);
        freq *= 2.05;
        amp *= 0.48;
    }
    return clamp(value / 1.05, 0.0, 1.0);
}

fn sweep_coordinate(uv: vec2<f32>, edge_code: f32, rtl: f32) -> f32 {
    if (edge_code < 0.5) {
        // Leading: left->right in LTR, right->left in RTL
        return select(uv.x, 1.0 - uv.x, rtl > 0.5);
    }
    if (edge_code < 1.5) {
        // Trailing: right->left in LTR, left->right in RTL
        return select(1.0 - uv.x, uv.x, rtl > 0.5);
    }
    if (edge_code < 2.5) {
        // Top: top->bottom
        return uv.y;
    }
    // Bottom: bottom->top
    return 1.0 - uv.y;
}

@fragment
fn main(in: VertexOutput) -> @location(0) vec4<f32> {
    let progress = clamp(effect_param(0u), 0.0, 1.0);
    let src_origin = vec2<f32>(effect_param(1u), effect_param(2u));
    let src_size = max(vec2<f32>(effect_param(3u), effect_param(4u)), vec2<f32>(1e-5, 1e-5));
    let rtl = effect_param(6u);
    let edge_code = effect_param(7u);
    let flame_width = clamp(effect_param(8u), 0.02, 0.35);
    let char_width = clamp(effect_param(9u), 0.02, 0.35);
    let noise_scale = max(effect_param(10u), 1.0);
    let seed = effect_param(11u);

    let local_uv = (in.uv - src_origin) / src_size;
    let in_bounds = local_uv.x >= 0.0 && local_uv.x <= 1.0 && local_uv.y >= 0.0 && local_uv.y <= 1.0;
    let sampled = textureSampleLevel(
        input_texture,
        input_sampler,
        clamp(local_uv, vec2<f32>(0.0), vec2<f32>(1.0)),
        0.0,
    );
    let src = select(vec4<f32>(0.0), sampled, in_bounds);

    if (progress <= 0.0) {
        return src;
    }
    if (progress >= 1.0 || src.a <= 0.0001) {
        return vec4<f32>(0.0);
    }

    let aspect = uniforms.input_resolution.x / max(uniforms.input_resolution.y, 1.0);
    let aspect_uv = vec2<f32>(local_uv.x * aspect, local_uv.y);

    // Billowing flame noise warps the advancing burn front.
    let warp = fbm(aspect_uv * noise_scale, seed);
    let fine = fbm(aspect_uv * noise_scale * 2.8 + vec2<f32>(3.1, -progress * 4.0), seed + 7.0);
    let sweep = sweep_coordinate(local_uv, edge_code, rtl);
    let burn_field = sweep * 0.78 + warp * 0.22;

    let margin = flame_width + char_width;
    let front = mix(-margin, 1.0 + margin, progress);
    // dist > 0: unburned, dist <= 0: consumed into ash.
    let dist = burn_field - front;

    let burn_active = smoothstep(0.0, 0.06, progress) * (1.0 - smoothstep(0.94, 1.0, progress));

    // Charred scorch band ahead of the flame front.
    let char_factor = (1.0 - smoothstep(flame_width * 0.55, flame_width + char_width, dist)) * burn_active;
    let luma = dot(src.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let scorched_rgb = mix(src.rgb, vec3<f32>(luma * 0.14, luma * 0.08, luma * 0.05), char_factor * 0.90);

    // Incandescent ember/flame band along the burning edge.
    let flame_rise = smoothstep(-flame_width * 0.15, flame_width * 0.28, dist);
    let flame_tail = 1.0 - smoothstep(flame_width * 0.28, flame_width * 1.05, dist);
    let flame_band = flame_rise * flame_tail * burn_active;
    let heat = clamp(flame_band * (0.75 + 0.55 * fine), 0.0, 1.25);

    // Blackbody ember gradient: crimson -> bright orange -> white-hot core.
    let crimson = vec3<f32>(0.85, 0.11, 0.02);
    let orange = vec3<f32>(1.35, 0.48, 0.05);
    let white_hot = vec3<f32>(1.65, 1.35, 0.72);
    var fire_rgb = mix(crimson, orange, smoothstep(0.15, 0.65, heat));
    fire_rgb = mix(fire_rgb, white_hot, smoothstep(0.65, 1.10, heat));

    // Crisp burned-away cutout behind the fire front.
    let body_mask = smoothstep(0.0, flame_width * 0.35, dist);
    let ember_sparks = smoothstep(-flame_width * 0.45, 0.0, dist)
        * (1.0 - smoothstep(0.0, flame_width * 0.15, dist))
        * smoothstep(0.68, 0.90, fine)
        * burn_active;

    let out_rgb = scorched_rgb * body_mask
        + fire_rgb * (heat * 1.15 * src.a)
        + orange * (ember_sparks * 1.4 * src.a);
    let out_alpha = clamp(src.a * max(body_mask, max(flame_band * 0.95, ember_sparks)), 0.0, 1.0);
    return vec4<f32>(out_rgb, out_alpha);
}
