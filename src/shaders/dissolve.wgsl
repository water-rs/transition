fn hash21(p: vec2<f32>, seed: f32) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21) + vec2<f32>(seed * 0.137, seed * 0.293));
    q += dot(q, q + 45.32);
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
        value += amp * value_noise(p * freq, seed + f32(i) * 19.37);
        freq *= 2.07;
        amp *= 0.48;
    }
    return clamp(value / 1.05, 0.0, 1.0);
}

@fragment
fn main(in: VertexOutput) -> @location(0) vec4<f32> {
    let progress = clamp(effect_param(0u), 0.0, 1.0);
    let src_origin = vec2<f32>(effect_param(1u), effect_param(2u));
    let src_size = max(vec2<f32>(effect_param(3u), effect_param(4u)), vec2<f32>(1e-5, 1e-5));
    let noise_scale = max(effect_param(7u), 1.0);
    let edge_width = clamp(effect_param(8u), 0.01, 0.45);
    let glow_rgb = vec3<f32>(effect_param(9u), effect_param(10u), effect_param(11u));
    let glow_intensity = max(effect_param(12u), 0.0);
    let seed = effect_param(13u);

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
    let noise_coord = vec2<f32>(local_uv.x * aspect, local_uv.y) * noise_scale;
    let n = fbm(noise_coord, seed);

    let threshold = mix(-edge_width, 1.0 + edge_width, progress);
    let delta = n - threshold;

    // 1.0 = intact view, 0.0 = dissolved away.
    let keep_mask = smoothstep(0.0, edge_width * 0.45, delta);
    let edge_active = smoothstep(0.0, 0.05, progress) * (1.0 - smoothstep(0.95, 1.0, progress));
    let outer_glow = smoothstep(-edge_width * 0.35, edge_width * 0.15, delta);
    let inner_falloff = 1.0 - smoothstep(edge_width * 0.15, edge_width * 1.15, delta);
    let glow_band = outer_glow * inner_falloff * edge_active;

    // Luminous rim concentrated near the dissolving contour, weighted by source coverage.
    let core_boost = smoothstep(0.55, 1.0, glow_band);
    let rim_color = mix(glow_rgb, vec3<f32>(1.0, 0.96, 0.85), core_boost * 0.55);
    let out_rgb = src.rgb * keep_mask + rim_color * (glow_intensity * glow_band * src.a);
    let out_alpha = clamp(src.a * max(keep_mask, glow_band * 0.92), 0.0, 1.0);
    return vec4<f32>(out_rgb, out_alpha);
}
