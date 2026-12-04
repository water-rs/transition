//! Noise-threshold dissolve transition with an edge glow.

use waterui_core::View;
use waterui_graphics::{
    color::{Srgb, WorkingColor},
    filter_view::ShaderEffect,
};
use waterui_structural_transition::{
    PropertyTransition, Transition, TransitionContext, TransitionPhase,
};

use crate::context::bind_common_shader_params;

const DISSOLVE_SHADER: &str = include_str!("shaders/dissolve.wgsl");

/// Dissolves a view along a fractal noise threshold with a luminous edge glow.
///
/// Plays forward on removal (`progress: 0 -> 1`) and in reverse on insertion
/// (`progress: 1 -> 0`). Under Reduce Motion it maps to opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dissolve {
    noise_scale: f32,
    edge_width: f32,
    glow_color: WorkingColor,
    glow_intensity: f32,
    seed: u32,
}

impl Default for Dissolve {
    fn default() -> Self {
        Self::new()
    }
}

impl Dissolve {
    /// Creates a dissolve transition with a warm amber edge glow.
    #[must_use]
    pub fn new() -> Self {
        Self {
            noise_scale: 14.0,
            edge_width: 0.11,
            glow_color: WorkingColor::from(Srgb::new(1.0, 0.62, 0.18)),
            glow_intensity: 1.8,
            seed: 1,
        }
    }

    /// Sets the spatial frequency of the dissolve noise field.
    #[must_use]
    pub const fn scale(mut self, noise_scale: f32) -> Self {
        self.noise_scale = noise_scale.max(1.0);
        self
    }

    /// Sets the normalized width of the glowing edge band along the threshold.
    #[must_use]
    pub const fn edge_width(mut self, width: f32) -> Self {
        self.edge_width = width.clamp(0.01, 0.45);
        self
    }

    /// Sets the glow color traced along the dissolving contour.
    #[must_use]
    pub fn glow_color(mut self, color: impl Into<WorkingColor>) -> Self {
        self.glow_color = color.into();
        self
    }

    /// Sets the luminous intensity multiplier for the dissolve edge glow.
    #[must_use]
    pub const fn glow_intensity(mut self, intensity: f32) -> Self {
        self.glow_intensity = intensity.max(0.0);
        self
    }

    /// Sets the deterministic noise seed.
    #[must_use]
    pub const fn seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }

    /// Builds the configured [`ShaderEffect`] with its static parameters bound
    /// after the seven common transition parameters.
    #[must_use]
    fn shader_effect() -> ShaderEffect {
        ShaderEffect::new(DISSOLVE_SHADER).expect("dissolve transition WGSL must be valid")
    }
}

impl Transition for Dissolve {
    fn captures_content(&self, _phase: TransitionPhase) -> bool {
        true
    }

    fn body<V: View>(&self, content: V, transition_context: TransitionContext) -> impl View {
        let [r, g, b, _] = self.glow_color.components;
        #[expect(
            clippy::cast_precision_loss,
            reason = "noise seed is hashed in shader space; low 24 bits suffice"
        )]
        let seed_f = (self.seed & 0x00ff_ffff) as f32;
        bind_common_shader_params(content, Self::shader_effect(), &transition_context)
            .param(self.noise_scale)
            .param(self.edge_width)
            .param(r)
            .param(g)
            .param(b)
            .param(self.glow_intensity)
            .param(seed_f)
    }

    fn reduced(&self) -> impl Transition {
        PropertyTransition::opacity()
    }
}
