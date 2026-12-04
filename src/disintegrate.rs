//! Particle disintegration transition backed by `waterui-particle`.

use core::future::{Future, ready};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use bytemuck::{Pod, Zeroable};
use waterui_core::layout::{LayoutDirection, Point, Rect, Size};
use waterui_core::{Signal as _, View};
use waterui_graphics::backend::filtrate::{EffectRedrawCallback, EffectRenderError};
use waterui_graphics::filter_view::{
    Effect, EffectContext, EffectInput, EffectOutput, EffectRenderResult, EffectSetupResult,
    RetainedMemory, TextureViews,
};
use waterui_graphics::gpu::wgpu;
use waterui_graphics::{AnyEffect, FilteredView, ParamGuards};
use waterui_particle::{
    BlendMode, ParticleShape, TextureParticleEmitter, TextureSeedParams, TextureSimState,
};
use waterui_structural_transition::{
    Edge, PropertyTransition, Transition, TransitionContext, TransitionFrame, TransitionPhase,
};

use crate::context::{normalized_source_rect, sweep_direction};
use crate::shaders::{DISINTEGRATE_MASK_SHADER, single_bind_group_layout};

/// Fraction of transition progress spanned by the directional sweep front.
const DEFAULT_SWEEP_SPREAD: f32 = 0.48;
/// Randomized particle lifetime range in progress units; `0.001 + 0.48 + 0.14 + 0.37 = 0.991 < 1.0`.
const DEFAULT_LIFETIME_RANGE: [f32; 2] = [0.22, 0.37];

/// Breaks a view into colour-sampled dust blocks along an advancing sweep front
/// that curl, drift upward, shrink, and fade over randomised lifetimes.
///
/// Plays forward on removal (`progress: 0 -> 1`) and in reverse on insertion
/// (`progress: 1 -> 0`). Under Reduce Motion it maps to opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disintegrate {
    sweep: Edge,
    block_size: f32,
    drift: [f32; 2],
    gravity: [f32; 2],
    curl_strength: f32,
    curl_frequency: f32,
    jitter: f32,
    seed: u32,
}

impl Default for Disintegrate {
    fn default() -> Self {
        Self::new()
    }
}

impl Disintegrate {
    /// Creates a disintegration transition sweeping from [`Edge::Leading`]
    /// with 2 pt blocks, curl-noise swirl, upward drift, and light gravity.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sweep: Edge::Leading,
            block_size: 2.0,
            drift: [0.16, -0.58],
            gravity: [0.0, 0.14],
            curl_strength: 0.72,
            curl_frequency: 5.0,
            jitter: 0.14,
            seed: 0x5741_5445,
        }
    }

    /// Sets the logical edge where erosion starts.
    #[must_use]
    pub const fn sweep(mut self, edge: Edge) -> Self {
        self.sweep = edge;
        self
    }

    /// Sets the emitted block size in logical points (default `2.0`).
    #[must_use]
    pub const fn block_size(mut self, points: f32) -> Self {
        self.block_size = points.max(0.5);
        self
    }

    /// Sets the directional drift velocity in aspect-normalized viewport units.
    #[must_use]
    pub const fn drift(mut self, x: f32, y: f32) -> Self {
        self.drift = [x, y];
        self
    }

    /// Sets the gravity acceleration applied to drifting dust particles.
    #[must_use]
    pub const fn gravity(mut self, x: f32, y: f32) -> Self {
        self.gravity = [x, y];
        self
    }

    /// Sets the divergence-free 2D curl-noise velocity amplitude.
    #[must_use]
    pub const fn curl(mut self, strength: f32) -> Self {
        self.curl_strength = strength.max(0.0);
        self
    }

    /// Sets the spatial frequency of the curl-noise potential field.
    #[must_use]
    pub const fn curl_frequency(mut self, frequency: f32) -> Self {
        self.curl_frequency = frequency.max(0.25);
        self
    }

    /// Sets the start-delay noise jitter amplitude along the sweep front.
    #[must_use]
    pub const fn jitter(mut self, amount: f32) -> Self {
        self.jitter = amount.clamp(0.0, 0.35);
        self
    }

    /// Sets the deterministic seed used for noise jitter, lifetimes, and curl phase.
    #[must_use]
    pub const fn seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }

    /// Creates a standalone [`DisintegrateEffect`] driven by `progress` and `frame`
    /// for direct GPU rendering or testing.
    #[must_use]
    pub fn into_effect(
        self,
        phase: TransitionPhase,
        progress: f32,
        frame: TransitionFrame,
    ) -> DisintegrateEffect {
        DisintegrateEffect::new(
            self,
            phase,
            Arc::new(SharedDisintegrateState::new(progress, frame)),
        )
    }
}

impl Transition for Disintegrate {
    fn captures_content(&self, _phase: TransitionPhase) -> bool {
        true
    }

    fn body<V: View>(&self, content: V, transition_context: TransitionContext) -> impl View {
        let initial_progress = transition_context.progress().snapshot();
        let initial_frame = transition_context.frame().snapshot();
        let shared = Arc::new(SharedDisintegrateState::new(
            initial_progress,
            initial_frame,
        ));

        let mut guards = ParamGuards::default();
        let progress_target = Arc::clone(&shared);
        guards.retain(transition_context.progress().watch(move |ctx| {
            progress_target.store_progress(ctx.into_value());
            progress_target.mark_dirty();
        }));
        let frame_target = Arc::clone(&shared);
        guards.retain(transition_context.frame().watch(move |ctx| {
            frame_target.store_frame(ctx.into_value());
            frame_target.mark_dirty();
        }));

        FilteredView {
            content,
            effect: AnyEffect::new(DisintegrateEffect::new(
                *self,
                transition_context.phase(),
                shared,
            )),
            guards,
        }
    }

    fn reduced(&self) -> impl Transition {
        PropertyTransition::opacity()
    }
}

/// Lock-free reactive bridge between the UI thread's `TransitionContext` signals
/// and the render thread's [`DisintegrateEffect`].
struct SharedDisintegrateState {
    progress: AtomicU32,
    src_x: AtomicU32,
    src_y: AtomicU32,
    src_w: AtomicU32,
    src_h: AtomicU32,
    win_w: AtomicU32,
    win_h: AtomicU32,
    scale_factor: AtomicU32,
    rtl: AtomicBool,
    dirty: AtomicBool,
    redraw: OnceLock<EffectRedrawCallback>,
}

impl SharedDisintegrateState {
    fn new(progress: f32, frame: TransitionFrame) -> Self {
        let state = Self {
            progress: AtomicU32::new(progress.to_bits()),
            src_x: AtomicU32::new(0),
            src_y: AtomicU32::new(0),
            src_w: AtomicU32::new(0),
            src_h: AtomicU32::new(0),
            win_w: AtomicU32::new(0),
            win_h: AtomicU32::new(0),
            scale_factor: AtomicU32::new(1.0_f32.to_bits()),
            rtl: AtomicBool::new(false),
            dirty: AtomicBool::new(true),
            redraw: OnceLock::new(),
        };
        state.store_frame(frame);
        state
    }

    fn store_progress(&self, value: f32) {
        self.progress.store(value.to_bits(), Ordering::Release);
    }

    fn load_progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Acquire))
    }

    fn store_frame(&self, frame: TransitionFrame) {
        let source = frame.source();
        let window = frame.window();
        self.src_x.store(source.x().to_bits(), Ordering::Release);
        self.src_y.store(source.y().to_bits(), Ordering::Release);
        self.src_w
            .store(source.width().to_bits(), Ordering::Release);
        self.src_h
            .store(source.height().to_bits(), Ordering::Release);
        self.win_w.store(window.width.to_bits(), Ordering::Release);
        self.win_h.store(window.height.to_bits(), Ordering::Release);
        self.scale_factor
            .store(frame.scale_factor().to_bits(), Ordering::Release);
        self.rtl.store(
            matches!(frame.direction(), LayoutDirection::RightToLeft),
            Ordering::Release,
        );
    }

    fn load_frame(&self) -> TransitionFrame {
        let direction = if self.rtl.load(Ordering::Acquire) {
            LayoutDirection::RightToLeft
        } else {
            LayoutDirection::LeftToRight
        };
        TransitionFrame::new(
            Rect::new(
                Point::new(
                    f32::from_bits(self.src_x.load(Ordering::Acquire)),
                    f32::from_bits(self.src_y.load(Ordering::Acquire)),
                ),
                Size::new(
                    f32::from_bits(self.src_w.load(Ordering::Acquire)),
                    f32::from_bits(self.src_h.load(Ordering::Acquire)),
                ),
            ),
            Size::new(
                f32::from_bits(self.win_w.load(Ordering::Acquire)),
                f32::from_bits(self.win_h.load(Ordering::Acquire)),
            ),
            f32::from_bits(self.scale_factor.load(Ordering::Acquire)),
            direction,
        )
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
        if let Some(callback) = self.redraw.get() {
            callback();
        }
    }
}

/// Uniform block matching `MaskUniforms` in `src/shaders/disintegrate_mask.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct MaskUniforms {
    source_rect: [f32; 4],
    sweep_direction: [f32; 2],
    grid_dims: [u32; 2],
    progress: f32,
    sweep_spread: f32,
    delay_jitter: f32,
    seed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SeedKey {
    input_width: u32,
    input_height: u32,
    block_size_px: u32,
    sweep_bits: [u32; 2],
}

struct MaskResources {
    input_format: wgpu::TextureFormat,
    output_format: wgpu::TextureFormat,
    mask_pipeline: wgpu::RenderPipeline,
    mask_layout: wgpu::BindGroupLayout,
    mask_uniform_buffer: wgpu::Buffer,
    sampler: wgpu::Sampler,
    emitter: TextureParticleEmitter,
    views: TextureViews,
    seeded: Option<SeedKey>,
}

/// Custom GPU [`Effect`] realizing [`Disintegrate`] through an erosion mask pass
/// composited beneath [`TextureParticleEmitter`].
pub struct DisintegrateEffect {
    config: Disintegrate,
    phase: TransitionPhase,
    shared: Arc<SharedDisintegrateState>,
    resources: Option<MaskResources>,
}

impl core::fmt::Debug for DisintegrateEffect {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DisintegrateEffect")
            .field("config", &self.config)
            .field("phase", &self.phase)
            .field("progress", &self.shared.load_progress())
            .finish_non_exhaustive()
    }
}

impl DisintegrateEffect {
    const fn new(
        config: Disintegrate,
        phase: TransitionPhase,
        shared: Arc<SharedDisintegrateState>,
    ) -> Self {
        Self {
            config,
            phase,
            shared,
            resources: None,
        }
    }

    /// Updates the progress value directly when driving the effect outside a view host.
    pub fn set_progress(&self, progress: f32) {
        self.shared.store_progress(progress);
        self.shared.mark_dirty();
    }

    /// Updates the transition frame directly when driving the effect outside a view host.
    pub fn set_frame(&self, frame: TransitionFrame) {
        self.shared.store_frame(frame);
        self.shared.mark_dirty();
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped positive physical block size fits safely in u32"
)]
fn block_size_pixels(points: f32, scale_factor: f32) -> u32 {
    (points * scale_factor.max(1.0)).round().clamp(1.0, 256.0) as u32
}

impl Effect for DisintegrateEffect {
    fn set_redraw_callback(&mut self, callback: EffectRedrawCallback) {
        let _ = self.shared.redraw.set(callback);
    }

    fn setup(&mut self, ctx: &EffectContext<'_>) -> impl Future<Output = EffectSetupResult> {
        let device = ctx.device;
        let (vertex_shader, fragment_shader) =
            DISINTEGRATE_MASK_SHADER.create_render_stages(device, "vs_main", "fs_main");
        let mask_layout = single_bind_group_layout(&DISINTEGRATE_MASK_SHADER, device);
        let mask_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Disintegrate Mask PL"),
            bind_group_layouts: &[Some(&mask_layout)],
            immediate_size: 0,
        });
        let mask_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Disintegrate Mask Pipeline"),
            layout: Some(&mask_pipeline_layout),
            vertex: wgpu::VertexState {
                module: vertex_shader.module(),
                entry_point: Some(vertex_shader.entry_point()),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: fragment_shader.module(),
                entry_point: Some(fragment_shader.entry_point()),
                targets: &[Some(wgpu::ColorTargetState {
                    format: ctx.output_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let mask_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Disintegrate Mask Uniforms"),
            size: u64::try_from(core::mem::size_of::<MaskUniforms>())
                .expect("MaskUniforms size fits u64"),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Disintegrate Input Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let emitter = TextureParticleEmitter::new(device, ctx.output_format, BlendMode::Alpha);

        self.resources = Some(MaskResources {
            input_format: ctx.input_format,
            output_format: ctx.output_format,
            mask_pipeline,
            mask_layout,
            mask_uniform_buffer,
            sampler,
            emitter,
            views: TextureViews::new(),
            seeded: None,
        });
        ready(Ok(()))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "two-pass GPU encode coordinates texture seeding, erosion mask pass, and particle overlay pass"
    )]
    fn encode_render(
        &mut self,
        input: &EffectInput<'_>,
        output: &EffectOutput<'_>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> EffectRenderResult {
        let Some(res) = self.resources.as_mut() else {
            return Err(EffectRenderError::NotSetUp);
        };
        if input.format() != res.input_format || output.format() != res.output_format {
            return Err(EffectRenderError::FormatMismatch {
                input: input.format(),
                output: output.format(),
                setup_input: res.input_format,
                setup_output: res.output_format,
            });
        }

        let progress = self.shared.load_progress().clamp(0.0, 1.0);
        let frame = self.shared.load_frame();
        let source_rect = normalized_source_rect(frame);
        let sweep_dir = sweep_direction(self.config.sweep, frame.direction());
        let scale = frame.scale_factor().max(input.length_scale()).max(1.0);
        let block_size_px = block_size_pixels(self.config.block_size, scale);

        let (in_w, in_h) = input.size();
        let output_size = output.size();
        let seed_key = SeedKey {
            input_width: in_w,
            input_height: in_h,
            block_size_px,
            sweep_bits: [sweep_dir[0].to_bits(), sweep_dir[1].to_bits()],
        };

        // Removal captures a frozen texture once; insertion captures live content per frame.
        let needs_seed =
            matches!(self.phase, TransitionPhase::Insertion) || res.seeded != Some(seed_key);
        if needs_seed {
            let sweep_spread = DEFAULT_SWEEP_SPREAD
                .min(0.85 - self.config.jitter)
                .max(0.15);
            res.emitter.encode_seed(
                input.device(),
                input.queue(),
                encoder,
                input.texture(),
                &TextureSeedParams {
                    block_size_px,
                    sweep_direction: sweep_dir,
                    sweep_spread,
                    delay_jitter: self.config.jitter,
                    alpha_threshold: 0.01,
                    lifetime_range: DEFAULT_LIFETIME_RANGE,
                    seed: self.config.seed,
                    custom_delays: None,
                },
            );
            res.seeded = Some(seed_key);
        }

        let (grid_cols, grid_rows) = res.emitter.grid_size();
        let sweep_spread = DEFAULT_SWEEP_SPREAD
            .min(0.85 - self.config.jitter)
            .max(0.15);
        let mask_uniforms = MaskUniforms {
            source_rect,
            sweep_direction: sweep_dir,
            grid_dims: [grid_cols.max(1), grid_rows.max(1)],
            progress,
            sweep_spread,
            delay_jitter: self.config.jitter,
            seed: self.config.seed,
        };
        input.queue().write_buffer(
            &res.mask_uniform_buffer,
            0,
            bytemuck::bytes_of(&mask_uniforms),
        );

        let sequence = input.timing().sequence();
        let input_view = res.views.view(input.texture(), sequence);
        let output_view = res.views.view(output.texture(), sequence);

        let mask_bind_group = input
            .device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Disintegrate Mask BG"),
                layout: &res.mask_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: res.mask_uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&res.sampler),
                    },
                ],
            });

        // Pass 1: Draw the intact un-eroded region of the source texture masked by the sweep front.
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Disintegrate Mask Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &output_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rpass.set_pipeline(&res.mask_pipeline);
            rpass.set_bind_group(0, &mask_bind_group, &[]);
            rpass.draw(0..3, 0..1);
        }

        // Pass 2: Simulate and composite texture-seeded dust particles over the eroding view.
        if progress > 0.0 && progress < 1.0 {
            res.emitter.encode_simulate(
                input.queue(),
                encoder,
                &TextureSimState {
                    progress,
                    source_rect,
                    viewport_size: output_size.into(),
                    drift: self.config.drift,
                    gravity: self.config.gravity,
                    curl_strength: self.config.curl_strength,
                    curl_frequency: self.config.curl_frequency,
                    shape: ParticleShape::Circle,
                    ..TextureSimState::default()
                },
            );
            res.emitter
                .encode_render(encoder, &output_view, wgpu::LoadOp::Load);
        }

        self.shared.dirty.store(false, Ordering::Release);
        Ok(false)
    }

    fn redraw_hint(&self) -> bool {
        self.shared.dirty.load(Ordering::Acquire)
    }

    fn retained_memory(&self) -> RetainedMemory {
        let targets = self
            .resources
            .as_ref()
            .map_or(0, |res| res.emitter.retained_bytes());
        RetainedMemory { targets, images: 0 }
    }

    fn trim(&mut self) {
        if let Some(res) = self.resources.as_mut() {
            res.emitter.reset();
            res.seeded = None;
        }
    }
}
