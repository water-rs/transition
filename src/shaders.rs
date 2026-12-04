//! Build-time compiled shaders for custom transition effects.

use shaderloom::CompiledShader;
use waterui_graphics::gpu::wgpu;

pub const DISINTEGRATE_MASK_SHADER: CompiledShader =
    include!(concat!(env!("OUT_DIR"), "/disintegrate_mask.rs"));

/// The mask shader declares a single bind group.
pub fn single_bind_group_layout(
    shader: &CompiledShader,
    device: &wgpu::Device,
) -> wgpu::BindGroupLayout {
    let [layout]: [_; 1] = shader
        .create_bind_group_layouts(device)
        .try_into()
        .expect("disintegrate mask shader must declare one bind group");
    layout
}
