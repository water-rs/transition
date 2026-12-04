//! Shared helpers binding [`TransitionContext`] signals to GPU effects.

use waterui_core::layout::LayoutDirection;
use waterui_core::{SignalExt as _, View};
use waterui_graphics::{WithEffect, filter_view::ShaderEffect};
use waterui_structural_transition::{Edge, TransitionContext, TransitionFrame};

/// Converts `frame` into normalized `[x0, y0, width, height]` inside the overlay.
#[must_use]
pub fn normalized_source_rect(frame: TransitionFrame) -> [f32; 4] {
    let window = frame.window();
    let source = frame.source();
    if window.width > 0.0 && window.height > 0.0 && source.width() > 0.0 && source.height() > 0.0 {
        [
            source.x() / window.width,
            source.y() / window.height,
            source.width() / window.width,
            source.height() / window.height,
        ]
    } else {
        [0.0, 0.0, 1.0, 1.0]
    }
}

/// Returns `1.0` for right-to-left layouts and `0.0` for left-to-right layouts.
#[must_use]
pub const fn rtl_flag(direction: LayoutDirection) -> f32 {
    match direction {
        LayoutDirection::LeftToRight => 0.0,
        LayoutDirection::RightToLeft => 1.0,
    }
}

/// Encodes [`Edge`] as a stable shader constant: Leading=0, Trailing=1, Top=2, Bottom=3.
#[must_use]
pub const fn edge_code(edge: Edge) -> f32 {
    match edge {
        Edge::Leading => 0.0,
        Edge::Trailing => 1.0,
        Edge::Top => 2.0,
        Edge::Bottom => 3.0,
    }
}

/// Resolves an [`Edge`] into the inward sweep direction vector in local UV space.
///
/// Sweeping from `Edge::Leading` in LTR moves left-to-right (`[1.0, 0.0]`),
/// eroding the leading edge first and trailing edge last.
#[must_use]
pub const fn sweep_direction(edge: Edge, direction: LayoutDirection) -> [f32; 2] {
    let outward = edge.vector(direction);
    [-outward[0], -outward[1]]
}

/// Binds the seven common transition parameters (`0..=6`) to a [`WithEffect`].
///
/// Layout:
/// - `0`: progress in `[0, 1]`
/// - `1..=4`: normalized source rect `(x0, y0, w, h)` in the overlay
/// - `5`: display scale factor (device pixels per logical point)
/// - `6`: RTL layout flag (`0.0` LTR, `1.0` RTL)
pub fn bind_common_shader_params<V: View>(
    content: V,
    shader: ShaderEffect,
    transition_context: &TransitionContext,
) -> WithEffect<V, ShaderEffect> {
    let progress = transition_context.progress().clone();
    let frame = transition_context.frame();
    let src_x = frame.map(|f| normalized_source_rect(f)[0]);
    let src_y = frame.map(|f| normalized_source_rect(f)[1]);
    let src_w = frame.map(|f| normalized_source_rect(f)[2]);
    let src_h = frame.map(|f| normalized_source_rect(f)[3]);
    let scale = frame.map(|f| f.scale_factor().max(1.0));
    let rtl = frame.map(|f| rtl_flag(f.direction()));

    WithEffect::new(content, shader)
        .param(progress)
        .param(src_x)
        .param(src_y)
        .param(src_w)
        .param(src_h)
        .param(scale)
        .param(rtl)
}
