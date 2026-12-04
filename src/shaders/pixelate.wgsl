fn hash21(p: vec2<f32>, seed: f32) -> f32 {
    var q = fract(p * vec2<f32>(234.56, 789.12) + vec2<f32>(seed * 0.173, seed * 0.317));
    q += dot(q, q + 33.41);
    return fract(q.x * q.y);
}

@fragment
fn main(in: VertexOutput) -> @location(0) vec4<f32> {
    let progress = clamp(effect_param(0u), 0.0, 1.0);
    let src_origin = vec2<f32>(effect_param(1u), effect_param(2u));
    let src_size = max(vec2<f32>(effect_param(3u), effect_param(4u)), vec2<f32>(1e-5, 1e-5));
    let scale_factor = max(effect_param(5u), 1.0);
    let max_block_pts = max(effect_param(7u), 2.0);
    let seed = effect_param(8u);

    let local_uv = (in.uv - src_origin) / src_size;
    let in_bounds = local_uv.x >= 0.0 && local_uv.x <= 1.0 && local_uv.y >= 0.0 && local_uv.y <= 1.0;

    let input_res = max(uniforms.input_resolution, vec2<f32>(1.0, 1.0));
    let max_block_px = max(2.0, max_block_pts * scale_factor);

    // Smoothly ramp block size from 1px up to max_block_px.
    let size_curve = progress * (0.25 + 0.75 * progress);
    let block_px = mix(1.0, max_block_px, size_curve);

    let local_px = clamp(local_uv, vec2<f32>(0.0), vec2<f32>(1.0)) * input_res;
    let cell = floor(local_px / block_px);
    let cell_uv = (local_px - cell * block_px) / block_px;
    let sample_uv = clamp(((cell + vec2<f32>(0.5, 0.5)) * block_px) / input_res, vec2<f32>(0.0), vec2<f32>(1.0));

    let crisp_uv = clamp(local_uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let chosen_uv = select(sample_uv, crisp_uv, progress <= 0.001);
    let sampled = textureSampleLevel(input_texture, input_sampler, chosen_uv, 0.0);
    let src = select(vec4<f32>(0.0), sampled, in_bounds);

    if (progress <= 0.001) {
        return src;
    }
    if (progress >= 1.0 || src.a <= 0.0001) {
        return vec4<f32>(0.0);
    }

    // Per-block stochastic dropout with shrinking block tiles as progress advances.
    let cell_rand = hash21(cell, seed);
    let drop_start = mix(0.18, 0.80, cell_rand);
    let drop_t = clamp((progress - drop_start) / 0.20, 0.0, 1.0);
    let tile_keep = 1.0 - smoothstep(0.0, 1.0, drop_t);

    // Shrink each dissolving tile slightly toward its center for crisp block disintegration.
    let half_extent = mix(0.5, 0.12, drop_t);
    let edge_dist = max(abs(cell_uv.x - 0.5), abs(cell_uv.y - 0.5));
    let aa = max(1.0 / block_px, 0.02);
    let tile_shape = 1.0 - smoothstep(half_extent - aa, half_extent + aa, edge_dist);

    // Subtle pixel-grid seam highlight once blocks grow past a few pixels.
    let grid_strength = smoothstep(3.0, 10.0, block_px) * 0.14;
    let border = smoothstep(0.42, 0.5, edge_dist) * grid_strength;

    let overall_fade = 1.0 - smoothstep(0.86, 1.0, progress);
    let alpha_scale = tile_keep * tile_shape * overall_fade;
    let shaded_rgb = src.rgb * (1.0 - border) * alpha_scale;
    return vec4<f32>(shaded_rgb, src.a * alpha_scale);
}
