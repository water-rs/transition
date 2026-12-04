# waterui-transition

GPU pixel view transitions for [WaterUI](https://github.com/water-rs/waterui).

## Transitions

- `Disintegrate` — erodes a view along a sweep edge into colour-sampled curling dust particles backed by `waterui-particle`.
- `Dissolve` — fractal noise-threshold dissolve with a luminous edge glow.
- `Pixelate` — progressive mosaic block quantization and tile fade.
- `Burn` — directional fire front with charred scorch darkening and incandescent embers.
- `Shatter` — Voronoi glass-shard fracture with separation, rotation, gravity, and fade.

Each transition implements `waterui_structural_transition::Transition`, plays forward on removal and in reverse on insertion, composes with `AnyTransition::asymmetric`, and declares opacity as its Reduce Motion form.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
