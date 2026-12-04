fn hash22(p: vec2<f32>, seed: f32) -> vec2<f32> {
    let q = vec2<f32>(
        dot(p, vec2<f32>(127.1, 311.7)) + seed * 17.3,
        dot(p, vec2<f32>(269.5, 183.3)) + seed * 31.7,
    );
    return fract(sin(q) * 43758.5453);
}

fn hash21(p: vec2<f32>, seed: f32) -> f32 {
    let h = dot(p, vec2<f32>(127.1, 311.7)) + seed * 53.1;
    return fract(sin(h) * 43758.5453123);
}

fn shard_seed(cell: vec2<i32>, grid: vec2<f32>, seed: f32) -> vec2<f32> {
    let jitter = hash22(vec2<f32>(f32(cell.x), f32(cell.y)), seed);
    return (vec2<f32>(f32(cell.x), f32(cell.y)) + vec2<f32>(0.18, 0.18) + jitter * 0.64) / grid;
}

@fragment
fn main(in: VertexOutput) -> @location(0) vec4<f32> {
    let progress = clamp(effect_param(0u), 0.0, 1.0);
    let src_origin = vec2<f32>(effect_param(1u), effect_param(2u));
    let src_size = max(vec2<f32>(effect_param(3u), effect_param(4u)), vec2<f32>(1e-5, 1e-5));
    let cols = max(floor(effect_param(7u)), 2.0);
    let rows = max(floor(effect_param(8u)), 2.0);
    let spread = max(effect_param(9u), 0.0);
    let gravity = effect_param(10u);
    let spin = effect_param(11u);
    let seed = effect_param(12u);

    let local_p = (in.uv - src_origin) / src_size;

    // Fast path at exact rest so the intact frame has zero fracture seams.
    let rest_in_bounds = local_p.x >= 0.0 && local_p.x <= 1.0 && local_p.y >= 0.0 && local_p.y <= 1.0;
    let rest_sample = textureSampleLevel(
        input_texture,
        input_sampler,
        clamp(local_p, vec2<f32>(0.0), vec2<f32>(1.0)),
        0.0,
    );
    if (progress <= 0.0001) {
        return select(vec4<f32>(0.0), rest_sample, rest_in_bounds);
    }
    if (progress >= 1.0) {
        return vec4<f32>(0.0);
    }

    let grid = vec2<f32>(cols, rows);
    let cols_i = i32(cols);
    let rows_i = i32(rows);
    let aspect = uniforms.input_resolution.x / max(uniforms.input_resolution.y, 1.0);
    let aspect_scale = vec2<f32>(aspect, 1.0);
    let inv_aspect_scale = vec2<f32>(1.0 / aspect, 1.0);

    // Approximate pre-gravity coordinate to center the local search window.
    let approx_pre = local_p - vec2<f32>(0.0, 0.5 * gravity * progress * progress);
    let center_cell = vec2<i32>(floor(approx_pre * grid));

    var hit = false;
    var best_z = -1.0;
    var best_uv = vec2<f32>(0.0, 0.0);
    var best_edge_dist = 1.0;
    var best_alpha = 0.0;

    // Search a 5x5 grid neighborhood around the estimated origin cell.
    for (var dy = -2; dy <= 2; dy += 1) {
        let cy = center_cell.y + dy;
        if (cy < 0 || cy >= rows_i) {
            continue;
        }
        for (var dx = -2; dx <= 2; dx += 1) {
            let cx = center_cell.x + dx;
            if (cx < 0 || cx >= cols_i) {
                continue;
            }
            let cell = vec2<i32>(cx, cy);
            let cell_f = vec2<f32>(f32(cx), f32(cy));
            let c = shard_seed(cell, grid, seed);

            let rnd_a = hash21(cell_f + vec2<f32>(13.7, 5.1), seed);
            let rnd_b = hash21(cell_f + vec2<f32>(41.3, 29.9), seed);
            let rnd_z = hash21(cell_f + vec2<f32>(71.9, 11.3), seed);

            // Radial outward burst + slight per-shard jitter + downward gravity.
            let from_center = (c - vec2<f32>(0.5, 0.5)) * aspect_scale;
            let radial_dir = normalize(from_center + (hash22(cell_f, seed + 5.0) - 0.5) * 0.28 + vec2<f32>(0.0001, -0.0001));
            let vel = (radial_dir * inv_aspect_scale) * spread * (0.55 + 0.85 * rnd_a);
            let disp = vel * progress + vec2<f32>(0.0, 0.5 * gravity * progress * progress);

            // Rotate and slightly recede each shard as it flies apart.
            let angle = (rnd_b - 0.5) * 2.0 * spin * progress;
            let shard_scale = mix(1.0, 0.82, progress * progress);
            let rel = ((local_p - (c + disp)) / shard_scale) * aspect_scale;
            let ca = cos(-angle);
            let sa = sin(-angle);
            let rotated = vec2<f32>(rel.x * ca - rel.y * sa, rel.x * sa + rel.y * ca);
            let q = c + rotated * inv_aspect_scale;

            if (q.x < 0.0 || q.x > 1.0 || q.y < 0.0 || q.y > 1.0) {
                continue;
            }

            // Exact Voronoi membership check against 3x3 neighboring seeds in aspect-corrected space.
            let q_a = q * aspect_scale;
            let c_a = c * aspect_scale;
            let d_self = length(q_a - c_a);
            var is_closest = true;
            var min_bisector = 1e6;

            for (var ny = -1; ny <= 1; ny += 1) {
                let ncy = cy + ny;
                if (ncy < 0 || ncy >= rows_i) {
                    continue;
                }
                for (var nx = -1; nx <= 1; nx += 1) {
                    let ncx = cx + nx;
                    if ((nx == 0 && ny == 0) || ncx < 0 || ncx >= cols_i) {
                        continue;
                    }
                    let nb_a = shard_seed(vec2<i32>(ncx, ncy), grid, seed) * aspect_scale;
                    let d_nb = length(q_a - nb_a);
                    if (d_nb < d_self) {
                        is_closest = false;
                        break;
                    }
                    // Signed perpendicular distance from q_a to the bisector between c_a and nb_a.
                    let to_nb = nb_a - c_a;
                    let len_nb = max(length(to_nb), 1e-5);
                    let mid = 0.5 * (c_a + nb_a);
                    let bisector_dist = dot(mid - q_a, to_nb / len_nb);
                    min_bisector = min(min_bisector, bisector_dist);
                }
                if (!is_closest) {
                    break;
                }
            }

            if (is_closest && rnd_z > best_z) {
                hit = true;
                best_z = rnd_z;
                best_uv = q;
                best_edge_dist = min_bisector;
                let fade_start = 0.45 + 0.25 * rnd_a;
                best_alpha = 1.0 - smoothstep(fade_start, 1.0, progress);
            }
        }
    }

    let shard_sample = textureSampleLevel(
        input_texture,
        input_sampler,
        clamp(best_uv, vec2<f32>(0.0), vec2<f32>(1.0)),
        0.0,
    );
    if (!hit || shard_sample.a <= 0.0001) {
        return vec4<f32>(0.0);
    }

    // Subtle crisp bevel/fracture highlight along shard edges once cracks open.
    let crack_visibility = smoothstep(0.0, 0.10, progress);
    let edge_glint = (1.0 - smoothstep(0.0, 0.014, best_edge_dist)) * 0.35 * crack_visibility;
    let out_rgb = (shard_sample.rgb + vec3<f32>(edge_glint * shard_sample.a)) * best_alpha;
    let out_alpha = clamp(shard_sample.a * best_alpha, 0.0, 1.0);
    return vec4<f32>(out_rgb, out_alpha);
}
