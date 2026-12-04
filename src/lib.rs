//! GPU pixel transitions for `WaterUI`.
//!
//! Provides five self-drawn pixel [`Transition`](waterui_structural_transition::Transition)
//! effects built on `waterui-graphics` and `waterui-particle`:
//!
//! - [`Disintegrate`]: erodes a view into colour-sampled curling dust blocks along a sweep front.
//! - [`Dissolve`]: noise-threshold dissolve with a luminous edge glow.
//! - [`Pixelate`]: progressive mosaic block quantization and fade.
//! - [`Burn`]: advancing directional fire front with scorch darkening and incandescent embers.
//! - [`Shatter`]: Voronoi glass-shard fracture with separation, rotation, gravity, and fade.
//!
//! Each transition plays forward on removal (`progress: 0 -> 1`), plays in
//! reverse on insertion (`progress: 1 -> 0`), composes with
//! [`AnyTransition::asymmetric`](waterui_structural_transition::AnyTransition::asymmetric),
//! and declares opacity as its Reduce Motion mapping.

mod burn;
mod context;
mod disintegrate;
mod dissolve;
mod pixelate;
mod shaders;
mod shatter;

pub use burn::Burn;
pub use disintegrate::{Disintegrate, DisintegrateEffect};
pub use dissolve::Dissolve;
pub use pixelate::Pixelate;
pub use shatter::Shatter;
pub use waterui_structural_transition::Edge;
