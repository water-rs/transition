//! Contract and GPU execution tests for `waterui-transition`.

use core::time::Duration;

use waterui_core::backend::ErasedPayload;
use waterui_core::layout::{LayoutDirection, Point, Rect, Size};
use waterui_core::{Computed, Environment};
use waterui_graphics::backend::filtrate::{EffectFrameTiming, PipelineCache};
use waterui_graphics::backend::{ErasedEffect, FilteredView};
use waterui_graphics::filter_view::{EffectContext, EffectInput, EffectOutput};
use waterui_graphics::gpu::{GpuRuntime, wgpu};
use waterui_structural_transition::{
    AnyTransition, Edge, EmptyBodySlot, EmptyBodyVisitor, PropertyTransition, Transition,
    TransitionFrame, TransitionGeometry, TransitionPhase, TransitionSpec,
};
use waterui_transition::{Burn, Disintegrate, Dissolve, Pixelate, Shatter};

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
        // Empty `()` content leaf ends traversal cleanly.
        native.take::<()>().is_some()
    }
}

fn probe_transition_effect(
    transition: impl Transition,
    phase: TransitionPhase,
    frame: TransitionFrame,
) -> (
    waterui_structural_transition::TransitionState,
    Box<dyn ErasedEffect>,
    waterui_graphics::ParamGuards,
) {
    let spec = TransitionSpec::new(transition).with_animation(
        waterui_animation::animation::Animation::linear(Duration::from_millis(1000)),
    );
    let state = spec.start(phase, false);
    assert!(
        state.captures_content(),
        "pixel transitions must declare captures_content() == true for {phase:?}"
    );
    let mut probe = FilteredProbe {
        effects: Vec::new(),
    };
    let visited =
        state.visit_empty_body(Computed::constant(frame), &mut probe, &Environment::new());
    assert_eq!(
        visited,
        Some(true),
        "pixel transition body must expand to a FilteredView chain"
    );
    assert_eq!(probe.effects.len(), 1);
    let (effect, guards) = probe.effects.pop().expect("one effect extracted");
    (state, effect, guards)
}

#[test]
fn all_five_transitions_declare_capture_and_opacity_reduced_form() {
    let transitions: [AnyTransition; 5] = [
        AnyTransition::new(Disintegrate::new().sweep(Edge::Leading)),
        AnyTransition::new(Dissolve::new()),
        AnyTransition::new(Pixelate::new()),
        AnyTransition::new(Burn::new().edge(Edge::Bottom)),
        AnyTransition::new(Shatter::new()),
    ];
    let geometry = TransitionGeometry::new(Size::new(300.0, 60.0), LayoutDirection::LeftToRight);

    for transition in transitions {
        assert!(transition.captures_content(TransitionPhase::Insertion));
        assert!(transition.captures_content(TransitionPhase::Removal));

        let reduced = transition.reduced();
        assert!(!reduced.captures_content(TransitionPhase::Insertion));
        assert!(!reduced.captures_content(TransitionPhase::Removal));

        let present = reduced.properties(TransitionPhase::Removal, 0.0, geometry);
        let mid = reduced.properties(TransitionPhase::Removal, 0.5, geometry);
        let absent = reduced.properties(TransitionPhase::Removal, 1.0, geometry);
        assert!((present.opacity - 1.0).abs() < 1e-5);
        assert!((mid.opacity - 0.5).abs() < 1e-5);
        assert!(absent.opacity.abs() < 1e-5);
    }
}

#[test]
fn asymmetric_composition_only_captures_pixel_phase() {
    let asymmetric = AnyTransition::asymmetric(
        PropertyTransition::move_in(Edge::Bottom),
        Disintegrate::new().sweep(Edge::Trailing),
    );
    assert!(!asymmetric.captures_content(TransitionPhase::Insertion));
    assert!(asymmetric.captures_content(TransitionPhase::Removal));

    let reduced = asymmetric.reduced();
    assert!(!reduced.captures_content(TransitionPhase::Insertion));
    assert!(!reduced.captures_content(TransitionPhase::Removal));
}

struct GpuHarness<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    pipelines: &'a PipelineCache,
    format: wgpu::TextureFormat,
    input_tex: &'a wgpu::Texture,
    output_tex: &'a wgpu::Texture,
    frame: TransitionFrame,
}

fn verify_both_phases<T: Transition + Clone>(transition: &T, harness: &GpuHarness<'_>) {
    for phase in [TransitionPhase::Removal, TransitionPhase::Insertion] {
        let (mut state, mut effect, _guards) =
            probe_transition_effect(transition.clone(), phase, harness.frame);
        let setup_ctx = EffectContext {
            device: harness.device,
            queue: harness.queue,
            input_format: harness.format,
            output_format: harness.format,
            pipelines: harness.pipelines,
        };
        pollster::block_on(effect.setup(&setup_ctx)).expect("effect GPU setup succeeds");

        for (seq, step) in [
            Duration::ZERO,
            Duration::from_millis(500),
            Duration::from_millis(500),
        ]
        .into_iter()
        .enumerate()
        {
            let _ = state.advance(step);
            let mut encoder = harness
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            let timing = EffectFrameTiming::new(
                Duration::from_millis(seq as u64 * 16),
                Duration::from_millis(16),
                seq as u64,
            );
            let input = EffectInput::new(
                harness.device,
                harness.queue,
                harness.input_tex,
                timing,
                1.0,
            );
            let output = EffectOutput::new(harness.device, harness.queue, harness.output_tex);
            effect
                .encode_render(&input, &output, &mut encoder)
                .expect("effect encode_render succeeds");
            harness.queue.submit([encoder.finish()]);
        }

        effect.trim();
        assert_eq!(effect.retained_memory().targets, 0);
    }
}

#[test]
fn removal_and_insertion_progress_directions_drive_all_five_effects() {
    let runtime = pollster::block_on(GpuRuntime::new())
        .expect("transition GPU tests require a working GPU runtime");
    let ctx = runtime.context();
    let device = ctx.device();
    let queue = ctx.queue();
    let pipelines = PipelineCache::new();
    let format = wgpu::TextureFormat::Rgba8Unorm;

    let input_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Transition Test Input"),
        size: wgpu::Extent3d {
            width: 64,
            height: 32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let solid = [40u8, 140, 240, 255].repeat(64 * 32);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &input_tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &solid,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(64 * 4),
            rows_per_image: Some(32),
        },
        wgpu::Extent3d {
            width: 64,
            height: 32,
            depth_or_array_layers: 1,
        },
    );

    let output_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Transition Test Output"),
        size: wgpu::Extent3d {
            width: 128,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });

    let frame = TransitionFrame::new(
        Rect::new(Point::new(32.0, 16.0), Size::new(64.0, 32.0)),
        Size::new(128.0, 64.0),
        1.0,
        LayoutDirection::LeftToRight,
    );

    let harness = GpuHarness {
        device,
        queue,
        pipelines: &pipelines,
        format,
        input_tex: &input_tex,
        output_tex: &output_tex,
        frame,
    };

    verify_both_phases(&Disintegrate::new(), &harness);
    verify_both_phases(&Dissolve::new(), &harness);
    verify_both_phases(&Pixelate::new(), &harness);
    verify_both_phases(&Burn::new(), &harness);
    verify_both_phases(&Shatter::new(), &harness);
}
