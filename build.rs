//! Compiles the custom transition GPU shaders for the selected target.

use std::path::PathBuf;

fn main() {
    let shaders_root =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"))
            .join("src")
            .join("shaders");
    shaderloom::build::compile_wgsl_shader(
        shaders_root.join("disintegrate_mask.wgsl"),
        "disintegrate_mask",
    );
}
