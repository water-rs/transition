//! Progressive block pixelation and dissolve transition.

use waterui_core::View;
use waterui_graphics::filter_view::ShaderEffect;
use waterui_structural_transition::{
    PropertyTransition, Transition, TransitionContext, TransitionPhase,
};

use crate::context::bind_common_shader_params;

const PIXELATE_SHADER: &str = include_str!("shaders/pixelate.wgsl");

/// Progressively quantizes a view into growing mosaic blocks that shrink and
/// dissolve away.
///
/// Plays forward on removal (`progress: 0 -> 1`) and in reverse on insertion
/// (`progress: 1 -> 0`). Under Reduce Motion it maps to opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pixelate {
    max_block_size: f32,
    seed: u32,
}

impl Default for Pixelate {
    fn default() -> Self {
        Self::new()
    }
}

impl Pixelate {
    /// Creates a pixelate transition with a 22 pt peak mosaic block size.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            max_block_size: 22.0,
            seed: 1,
        }
    }

    /// Sets the peak mosaic block size in logical points.
    #[must_use]
    pub const fn max_block_size(mut self, points: f32) -> Self {
        self.max_block_size = points.max(2.0);
        self
    }

    /// Sets the deterministic block-dropout seed.
    #[must_use]
    pub const fn seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }

    #[must_use]
    fn shader_effect() -> ShaderEffect {
        ShaderEffect::new(PIXELATE_SHADER).expect("pixelate transition WGSL must be valid")
    }
}

impl Transition for Pixelate {
    fn captures_content(&self, _phase: TransitionPhase) -> bool {
        true
    }

    fn body<V: View>(&self, content: V, transition_context: TransitionContext) -> impl View {
        #[expect(
            clippy::cast_precision_loss,
            reason = "block dropout seed is hashed in shader space; low 24 bits suffice"
        )]
        let seed_f = (self.seed & 0x00ff_ffff) as f32;
        bind_common_shader_params(content, Self::shader_effect(), &transition_context)
            .param(self.max_block_size)
            .param(seed_f)
    }

    fn reduced(&self) -> impl Transition {
        PropertyTransition::opacity()
    }
}
