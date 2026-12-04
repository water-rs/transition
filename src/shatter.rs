//! Voronoi glass-shard shatter transition.

use waterui_core::View;
use waterui_graphics::filter_view::ShaderEffect;
use waterui_structural_transition::{
    PropertyTransition, Transition, TransitionContext, TransitionPhase,
};

use crate::context::bind_common_shader_params;

const SHATTER_SHADER: &str = include_str!("shaders/shatter.wgsl");

/// Fractures a view into Voronoi polygon shards that fly apart with rotation,
/// gravity, and fade.
///
/// Plays forward on removal (`progress: 0 -> 1`) and in reverse on insertion
/// (`progress: 1 -> 0`). Under Reduce Motion it maps to opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shatter {
    columns: u32,
    rows: u32,
    spread: f32,
    gravity: f32,
    spin: f32,
    seed: u32,
}

impl Default for Shatter {
    fn default() -> Self {
        Self::new()
    }
}

impl Shatter {
    /// Creates a shatter transition with a 6x4 Voronoi fracture grid.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            columns: 6,
            rows: 4,
            spread: 0.48,
            gravity: 0.90,
            spin: 2.6,
            seed: 1,
        }
    }

    /// Sets the Voronoi shard grid dimensions (each clamped to at least 2).
    #[must_use]
    pub const fn grid(mut self, columns: u32, rows: u32) -> Self {
        self.columns = if columns < 2 { 2 } else { columns };
        self.rows = if rows < 2 { 2 } else { rows };
        self
    }

    /// Sets the outward radial separation distance in normalized view units.
    #[must_use]
    pub const fn spread(mut self, spread: f32) -> Self {
        self.spread = spread.max(0.0);
        self
    }

    /// Sets the downward gravity acceleration applied to flying shards.
    #[must_use]
    pub const fn gravity(mut self, gravity: f32) -> Self {
        self.gravity = gravity;
        self
    }

    /// Sets the peak shard rotation speed in radians over the transition.
    #[must_use]
    pub const fn spin(mut self, radians: f32) -> Self {
        self.spin = radians;
        self
    }

    /// Sets the deterministic Voronoi fracture seed.
    #[must_use]
    pub const fn seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }

    #[must_use]
    fn shader_effect() -> ShaderEffect {
        ShaderEffect::new(SHATTER_SHADER).expect("shatter transition WGSL must be valid")
    }
}

impl Transition for Shatter {
    fn captures_content(&self, _phase: TransitionPhase) -> bool {
        true
    }

    fn body<V: View>(&self, content: V, transition_context: TransitionContext) -> impl View {
        #[expect(
            clippy::cast_precision_loss,
            reason = "small grid dimensions and low 24-bit seed convert cleanly to f32"
        )]
        let (cols_f, rows_f, seed_f) = (
            self.columns as f32,
            self.rows as f32,
            (self.seed & 0x00ff_ffff) as f32,
        );
        bind_common_shader_params(content, Self::shader_effect(), &transition_context)
            .param(cols_f)
            .param(rows_f)
            .param(self.spread)
            .param(self.gravity)
            .param(self.spin)
            .param(seed_f)
    }

    fn reduced(&self) -> impl Transition {
        PropertyTransition::opacity()
    }
}
