struct MaskUniforms {
    source_rect: vec4<f32>,
    sweep_direction: vec2<f32>,
    grid_dims: vec2<u32>,
    progress: f32,
    sweep_spread: f32,
    delay_jitter: f32,
    seed: u32,
}

@group(0) @binding(0) var<uniform> uniforms: MaskUniforms;
@group(0) @binding(1) var input_texture: texture_2d<f32>;
@group(0) @binding(2) var input_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

fn pcg_hash(input: u32) -> u32 {
    let state = input * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn hash_unit(x: u32, y: u32, seed: u32) -> f32 {
    let h = pcg_hash(x * 374761393u ^ y * 668265263u ^ seed * 1442695041u);
    return f32(h) / 4294967295.0;
}

fn sweep_projection(uv: vec2<f32>, dir: vec2<f32>) -> f32 {
    let denom = max(abs(dir.x) + abs(dir.y), 1e-5);
    return clamp(dot(uv - vec2<f32>(0.5, 0.5), dir) / denom + 0.5, 0.0, 1.0);
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    var out: VertexOutput;
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x + 1.0, 1.0 - y) * 0.5;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let src_origin = uniforms.source_rect.xy;
    let src_size = max(uniforms.source_rect.zw, vec2<f32>(1e-5, 1e-5));
    let local_uv = (in.uv - src_origin) / src_size;
    let in_bounds = local_uv.x >= 0.0 && local_uv.x <= 1.0 && local_uv.y >= 0.0 && local_uv.y <= 1.0;

    let sampled = textureSampleLevel(
        input_texture,
        input_sampler,
        clamp(local_uv, vec2<f32>(0.0), vec2<f32>(1.0)),
        0.0,
    );
    let src = select(vec4<f32>(0.0), sampled, in_bounds);

    let progress = clamp(uniforms.progress, 0.0, 1.0);
    if (progress <= 0.0) {
        return src;
    }
    if (progress >= 1.0 || src.a <= 0.0001) {
        return vec4<f32>(0.0);
    }

    let cols = max(uniforms.grid_dims.x, 1u);
    let rows = max(uniforms.grid_dims.y, 1u);
    let bx = min(u32(floor(clamp(local_uv.x, 0.0, 0.999999) * f32(cols))), cols - 1u);
    let by = min(u32(floor(clamp(local_uv.y, 0.0, 0.999999) * f32(rows))), rows - 1u);

    // Match TextureParticleEmitter's exact block start-delay formula so blocks
    // disappear from the intact view at the exact instant their particle spawns.
    let block_center_uv = (vec2<f32>(f32(bx) + 0.5, f32(by) + 0.5)) / vec2<f32>(f32(cols), f32(rows));
    let proj = sweep_projection(block_center_uv, uniforms.sweep_direction);
    let jitter = hash_unit(bx, by, uniforms.seed);
    let start_delay = 0.001 + proj * uniforms.sweep_spread + jitter * uniforms.delay_jitter;

    if (progress >= start_delay) {
        return vec4<f32>(0.0);
    }

    return src;
}
