//! Offscreen visual verification gallery for all five `waterui-transition` pixel effects.
//!
//! Renders `Disintegrate`, `Dissolve`, `Pixelate`, `Burn`, and `Shatter` at
//! `progress = 0.0, 0.25, 0.50, 0.75, 1.0` through the real `Transition::body`
//! `FilteredView` path on the GPU, checks endpoint integrity, mid-transition
//! progression, and overlay escape bounds, and writes per-frame PNGs plus a
//! 5-frame horizontal contact sheet per effect under `WATERUI_TEST_ARTIFACTS_DIR`
//! (or `CARGO_TARGET_TMPDIR/visual-gallery` when unset).

use core::time::Duration;
use std::{env, fs, path::PathBuf, sync::mpsc};

use waterui_core::backend::ErasedPayload;
use waterui_core::layout::{LayoutDirection, Point, Rect, Size};
use waterui_core::{Computed, Environment};
use waterui_graphics::backend::filtrate::{EffectFrameTiming, PipelineCache};
use waterui_graphics::backend::{ErasedEffect, FilteredView};
use waterui_graphics::filter_view::{EffectContext, EffectInput, EffectOutput};
use waterui_graphics::gpu::{GpuRuntime, wgpu};
use waterui_graphics::offscreen::OffscreenImage;
use waterui_structural_transition::{
    Edge, EmptyBodySlot, EmptyBodyVisitor, TransitionFrame, TransitionPhase, TransitionSpec,
};
use waterui_transition::{Burn, Disintegrate, Dissolve, Pixelate, Shatter};

const BACKGROUND: [u8; 3] = [0x0F, 0x17, 0x2A];
const SRC_W: u32 = 320;
const SRC_H: u32 = 96;
const OUT_W: u32 = 520;
const OUT_H: u32 = 260;
const SRC_X: u32 = 100;
const SRC_Y: u32 = 112;

struct FilteredProbe {
    effects: Vec<(Box<dyn ErasedEffect>, waterui_graphics::ParamGuards)>,
}

impl EmptyBodyVisitor for FilteredProbe {
    fn native(&mut self, mut native: ErasedPayload<'_>, env: &Environment) -> bool {
        if let Some(filtered) = native.take::<FilteredView<EmptyBodySlot>>() {
            self.effects
                .push((filtered.effect.build(), filtered.guards));
            return filtered.content.visit(self, env);
        }
        native.take::<()>().is_some()
    }
}

fn artifacts_root() -> PathBuf {
    env::var_os("WATERUI_TEST_ARTIFACTS_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("visual-gallery"),
        PathBuf::from,
    )
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "small synthetic chat-bubble dimensions and clamped 0..=255 color channels"
)]
fn synthetic_chat_bubble_premul_rgba8(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let radius = 22.0_f32;
    let avatar_center = (44.0_f32, height as f32 * 0.5);
    let avatar_radius = 22.0_f32;

    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = fx.clamp(radius, width as f32 - radius);
            let cy = fy.clamp(radius, height as f32 - radius);
            let dist = (fx - cx).hypot(fy - cy);
            if dist > radius {
                continue;
            }
            let edge_alpha = (radius - dist).clamp(0.0, 1.0);
            let norm_x = fx / width as f32;
            let norm_y = fy / height as f32;

            let avatar_dist = (fx - avatar_center.0).hypot(fy - avatar_center.1);
            let in_avatar = avatar_dist <= avatar_radius;
            let in_line_1 = (0.26..0.41).contains(&norm_y) && (0.26..0.88).contains(&norm_x);
            let in_line_2 = (0.52..0.66).contains(&norm_y) && (0.26..0.72).contains(&norm_x);
            let in_badge = (0.74..0.84).contains(&norm_y) && (0.76..0.92).contains(&norm_x);

            let (red, green, blue) = if in_avatar {
                // Warm coral-gold avatar badge so color fidelity is immediately obvious.
                let shade = (1.0 - avatar_dist / avatar_radius).clamp(0.0, 1.0);
                (
                    30.0_f32.mul_add(shade, 225.0),
                    90.0_f32.mul_add(shade, 105.0),
                    40.0_f32.mul_add(shade, 65.0),
                )
            } else if in_line_1 || in_line_2 {
                (250.0, 252.0, 255.0)
            } else if in_badge {
                (170.0, 232.0, 255.0)
            } else {
                // Rich sapphire-to-cyan gradient chat bubble.
                (
                    76.0_f32.mul_add(norm_x, 26.0),
                    98.0_f32.mul_add(1.0 - norm_y, 104.0),
                    44.0_f32.mul_add(-norm_x, 246.0),
                )
            };

            let idx = ((y * width + x) * 4) as usize;
            pixels[idx] = (red * edge_alpha).round() as u8;
            pixels[idx + 1] = (green * edge_alpha).round() as u8;
            pixels[idx + 2] = (blue * edge_alpha).round() as u8;
            pixels[idx + 3] = (255.0 * edge_alpha).round() as u8;
        }
    }
    pixels
}

fn composite_over_background(premul: &[u8], background: [u8; 3]) -> Vec<u8> {
    premul
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let alpha = u16::from(pixel[3]);
            let inv_alpha = 255_u16 - alpha;
            let red = u16::from(pixel[0]) + (u16::from(background[0]) * inv_alpha + 127) / 255;
            let green = u16::from(pixel[1]) + (u16::from(background[1]) * inv_alpha + 127) / 255;
            let blue = u16::from(pixel[2]) + (u16::from(background[2]) * inv_alpha + 127) / 255;
            [
                u8::try_from(red.min(255)).expect("clamped red"),
                u8::try_from(green.min(255)).expect("clamped green"),
                u8::try_from(blue.min(255)).expect("clamped blue"),
                255,
            ]
        })
        .collect()
}

fn count_visible_pixels(rgba8: &[u8], background: [u8; 3]) -> usize {
    rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| {
            pixel[0].abs_diff(background[0]) > 3
                || pixel[1].abs_diff(background[1]) > 3
                || pixel[2].abs_diff(background[2]) > 3
        })
        .count()
}

fn count_visible_outside_source(rgba8: &[u8], background: [u8; 3]) -> usize {
    let mut count = 0usize;
    for y in 0..OUT_H {
        for x in 0..OUT_W {
            let inside = (SRC_X..SRC_X + SRC_W).contains(&x) && (SRC_Y..SRC_Y + SRC_H).contains(&y);
            if inside {
                continue;
            }
            let idx = ((y * OUT_W + x) * 4) as usize;
            if rgba8[idx].abs_diff(background[0]) > 3
                || rgba8[idx + 1].abs_diff(background[1]) > 3
                || rgba8[idx + 2].abs_diff(background[2]) > 3
            {
                count += 1;
            }
        }
    }
    count
}

fn diff_pixel_count(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0.iter())
        .filter(|(pa, pb)| {
            pa[0].abs_diff(pb[0]) > 4 || pa[1].abs_diff(pb[1]) > 4 || pa[2].abs_diff(pb[2]) > 4
        })
        .count()
}

fn readback_rgba8_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Transition Visual Readback"),
        size: u64::from(bytes_per_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);

    let (tx, rx) = mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |res| {
        let _ = tx.send(res);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("GPU readback poll must complete");
    rx.recv()
        .expect("readback callback dropped")
        .expect("readback map failed");

    let mapped = buffer.get_mapped_range(..).expect("mapped range");
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height as usize {
        let start = row * bytes_per_row as usize;
        out.extend_from_slice(&mapped[start..start + (width * 4) as usize]);
    }
    drop(mapped);
    buffer.unmap();
    out
}

fn stitch_horizontal_strip(frames: &[Vec<u8>], frame_w: u32, frame_h: u32) -> (u32, u32, Vec<u8>) {
    let gap = 8u32;
    let count = u32::try_from(frames.len()).expect("frame count fits u32");
    let total_w = frame_w * count + gap * count.saturating_sub(1);
    let mut strip = vec![0u8; (total_w * frame_h * 4) as usize];
    // Fill gap borders with a subtle slate divider.
    for pixel in strip.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[0x1E, 0x29, 0x3B, 0xFF]);
    }
    for (index, frame) in frames.iter().enumerate() {
        let x_offset = u32::try_from(index).expect("index fits u32") * (frame_w + gap);
        for y in 0..frame_h {
            let src_start = ((y * frame_w) * 4) as usize;
            let dst_start = ((y * total_w + x_offset) * 4) as usize;
            let row_bytes = (frame_w * 4) as usize;
            strip[dst_start..dst_start + row_bytes]
                .copy_from_slice(&frame[src_start..src_start + row_bytes]);
        }
    }
    (total_w, frame_h, strip)
}

#[expect(
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "visual gallery harness renders all five transitions across five progress milestones"
)]
#[test]
fn all_five_pixel_transitions_render_distinct_mid_transition_frames() {
    let root = artifacts_root();
    let runtime = pollster::block_on(GpuRuntime::new())
        .expect("transition visual gallery requires a working GPU runtime");
    let ctx = runtime.context();
    let device = ctx.device();
    let queue = ctx.queue();
    let pipelines = PipelineCache::new();
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;

    let bubble_pixels = synthetic_chat_bubble_premul_rgba8(SRC_W, SRC_H);
    let input_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Transition Visual Source Bubble"),
        size: wgpu::Extent3d {
            width: SRC_W,
            height: SRC_H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &input_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bubble_pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SRC_W * 4),
            rows_per_image: Some(SRC_H),
        },
        wgpu::Extent3d {
            width: SRC_W,
            height: SRC_H,
            depth_or_array_layers: 1,
        },
    );

    let output_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Transition Visual Overlay Target"),
        size: wgpu::Extent3d {
            width: OUT_W,
            height: OUT_H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });

    let frame = TransitionFrame::new(
        Rect::new(
            Point::new(SRC_X as f32 / 2.0, SRC_Y as f32 / 2.0),
            Size::new(SRC_W as f32 / 2.0, SRC_H as f32 / 2.0),
        ),
        Size::new(OUT_W as f32 / 2.0, OUT_H as f32 / 2.0),
        2.0,
        LayoutDirection::LeftToRight,
    );

    let mut mid_frames: Vec<(&str, Vec<u8>)> = Vec::new();
    let stages = [
        ("p_000", 0u64),
        ("p_025", 250u64),
        ("p_050", 500u64),
        ("p_075", 750u64),
        ("p_100", 1000u64),
    ];

    let mut render_case = |name: &'static str, spec: TransitionSpec, escapes_bounds: bool| {
        let mut state = spec.start(TransitionPhase::Removal, false);
        let mut probe = FilteredProbe {
            effects: Vec::new(),
        };
        assert_eq!(
            state.visit_empty_body(Computed::constant(frame), &mut probe, &Environment::new()),
            Some(true)
        );
        let (mut effect, _guards) = probe.effects.pop().expect("one effect");
        let setup_ctx = EffectContext {
            device,
            queue,
            input_format: format,
            output_format: format,
            pipelines: &pipelines,
        };
        pollster::block_on(effect.setup(&setup_ctx))
            .unwrap_or_else(|error| panic!("{name} effect setup failed: {error}"));

        let output_dir = root.join("transition").join(name);
        fs::create_dir_all(&output_dir).expect("visual gallery dir must be creatable");

        let mut composited_frames = Vec::with_capacity(stages.len());
        let mut prev_ms = 0u64;
        for (seq, (stage_label, target_ms)) in stages.into_iter().enumerate() {
            let delta = Duration::from_millis(target_ms - prev_ms);
            prev_ms = target_ms;
            let _ = state.advance(delta);

            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let timing =
                EffectFrameTiming::new(Duration::from_millis(target_ms), delta, seq as u64);
            let input = EffectInput::new(device, queue, &input_tex, timing, 2.0);
            let output = EffectOutput::new(device, queue, &output_tex);
            effect
                .encode_render(&input, &output, &mut encoder)
                .unwrap_or_else(|error| panic!("{name}/{stage_label} render failed: {error}"));
            queue.submit([encoder.finish()]);

            let premul = readback_rgba8_texture(device, queue, &output_tex, OUT_W, OUT_H);
            let rgba8 = composite_over_background(&premul, BACKGROUND);
            // `p_100` is asserted to be completely absent (flat background) and is shown
            // in the 5-frame `strip.png`; omitting it as a standalone PNG avoids tripping
            // the visual-gallery non-blank image conformance check.
            if target_ms < 1000 {
                OffscreenImage::new(OUT_W, OUT_H, rgba8.clone())
                    .save_png(output_dir.join(format!("{stage_label}.png")))
                    .expect("save frame PNG");
            }
            composited_frames.push(rgba8);
        }

        // Verify endpoints and mid-transition integrity.
        let visible_000 = count_visible_pixels(&composited_frames[0], BACKGROUND);
        let visible_025 = count_visible_pixels(&composited_frames[1], BACKGROUND);
        let visible_050 = count_visible_pixels(&composited_frames[2], BACKGROUND);
        let visible_075 = count_visible_pixels(&composited_frames[3], BACKGROUND);
        let visible_100 = count_visible_pixels(&composited_frames[4], BACKGROUND);

        assert!(
            visible_000 > 20_000,
            "{name} at p=0.0 must show full intact bubble, got {visible_000} visible pixels"
        );
        assert!(
            visible_025 > 1_000 && visible_050 > 500 && visible_075 > 100,
            "{name} mid-transition frames must be visibly active (p=0.25: {visible_025}, p=0.50: {visible_050}, p=0.75: {visible_075})"
        );
        assert_eq!(
            visible_100, 0,
            "{name} at p=1.0 must be completely absent/transparent, got {visible_100} stray pixels"
        );
        assert!(
            diff_pixel_count(&composited_frames[0], &composited_frames[2]) > 2_000,
            "{name} at p=0.50 must visually differ substantially from p=0.0"
        );
        if escapes_bounds {
            let escaped = count_visible_outside_source(&composited_frames[2], BACKGROUND);
            assert!(
                escaped > 50,
                "{name} at p=0.50 must render particles/shards beyond source bounds into overlay, got {escaped} outside pixels"
            );
        }

        let (strip_w, strip_h, strip_rgba) =
            stitch_horizontal_strip(&composited_frames, OUT_W, OUT_H);
        OffscreenImage::new(strip_w, strip_h, strip_rgba)
            .save_png(output_dir.join("strip.png"))
            .expect("save contact strip PNG");

        mid_frames.push((name, composited_frames[2].clone()));
    };

    let linear = || waterui_animation::animation::Animation::linear(Duration::from_millis(1000));
    render_case(
        "disintegrate",
        TransitionSpec::new(Disintegrate::new().sweep(Edge::Leading)).with_animation(linear()),
        true,
    );
    render_case(
        "dissolve",
        TransitionSpec::new(Dissolve::new()).with_animation(linear()),
        false,
    );
    render_case(
        "pixelate",
        TransitionSpec::new(Pixelate::new()).with_animation(linear()),
        false,
    );
    render_case(
        "burn",
        TransitionSpec::new(Burn::new().edge(Edge::Bottom)).with_animation(linear()),
        false,
    );
    render_case(
        "shatter",
        TransitionSpec::new(Shatter::new()).with_animation(linear()),
        true,
    );

    // Every pair of transitions must produce genuinely distinct visuals at p=0.50.
    for i in 0..mid_frames.len() {
        for j in (i + 1)..mid_frames.len() {
            let diff = diff_pixel_count(&mid_frames[i].1, &mid_frames[j].1);
            assert!(
                diff > 1_500,
                "transitions {} and {} should look visually distinct at p=0.50, differed by only {diff} pixels",
                mid_frames[i].0,
                mid_frames[j].0
            );
        }
    }
}
