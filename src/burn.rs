//! Directional burning-edge transition with ember glow and scorch darkening.

use waterui_core::View;
use waterui_graphics::filter_view::ShaderEffect;
use waterui_structural_transition::{
    Edge, PropertyTransition, Transition, TransitionContext, TransitionPhase,
};

use crate::context::{bind_common_shader_params, edge_code};

const BURN_SHADER: &str = include_str!("shaders/burn.wgsl");

/// Burns a view away along an advancing fire front with scorched darkening and
/// incandescent ember glow.
///
/// Plays forward on removal (`progress: 0 -> 1`) and in reverse on insertion
/// (`progress: 1 -> 0`). Under Reduce Motion it maps to opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burn {
    edge: Edge,
    flame_width: f32,
    char_width: f32,
    noise_scale: f32,
    seed: u32,
}

impl Default for Burn {
    fn default() -> Self {
        Self::new()
    }
}

impl Burn {
    /// Creates a burn transition igniting from [`Edge::Bottom`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            edge: Edge::Bottom,
            flame_width: 0.14,
            char_width: 0.12,
            noise_scale: 9.0,
            seed: 1,
        }
    }

    /// Sets the logical edge where the burn front starts.
    #[must_use]
    pub const fn edge(mut self, edge: Edge) -> Self {
        self.edge = edge;
        self
    }

    /// Sets the normalized width of the incandescent flame front.
    #[must_use]
    pub const fn flame_width(mut self, width: f32) -> Self {
        self.flame_width = width.clamp(0.02, 0.35);
        self
    }

    /// Sets the normalized width of the charred scorch band ahead of the flame.
    #[must_use]
    pub const fn char_width(mut self, width: f32) -> Self {
        self.char_width = width.clamp(0.02, 0.35);
        self
    }

    /// Sets the spatial frequency of the billowing flame noise.
    #[must_use]
    pub const fn noise_scale(mut self, scale: f32) -> Self {
        self.noise_scale = scale.max(1.0);
        self
    }

    /// Sets the deterministic noise seed.
    #[must_use]
    pub const fn seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }

    #[must_use]
    fn shader_effect() -> ShaderEffect {
        ShaderEffect::new(BURN_SHADER).expect("burn transition WGSL must be valid")
    }
}

impl Transition for Burn {
    fn captures_content(&self, _phase: TransitionPhase) -> bool {
        true
    }

    fn body<V: View>(&self, content: V, transition_context: TransitionContext) -> impl View {
        #[expect(
            clippy::cast_precision_loss,
            reason = "noise seed is hashed in shader space; low 24 bits suffice"
        )]
        let seed_f = (self.seed & 0x00ff_ffff) as f32;
        bind_common_shader_params(content, Self::shader_effect(), &transition_context)
            .param(edge_code(self.edge))
            .param(self.flame_width)
            .param(self.char_width)
            .param(self.noise_scale)
            .param(seed_f)
    }

    fn reduced(&self) -> impl Transition {
        PropertyTransition::opacity()
    }
}
