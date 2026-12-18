//! Windowed output path built on winit and a wgpu surface.
//!
//! The windowed path renders with the same offscreen [`Renderer`] used by the
//! headless path, then blits the offscreen color texture to the window surface
//! through [`WindowPresenter`]. Windowing never blocks headless initialization
//! or tests: nothing in this module opens a window unless [`run_windowed`] is
//! called.

use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use super::Renderer;
use super::config::{MAX_DIMENSION, OutputMode, RenderConfig, RendererError};
use super::gpu::{
    backend_kind_from_wgpu, backend_order, block_on, create_device, instance_for_backend,
};

const BLIT_SHADER: &str = r#"
struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

struct PresentParams {
    source_size: vec2<f32>,
    dest_size: vec2<f32>,
    gamma_info: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let corner = corners[index];
    var output: VertexOutput;
    output.clip_position = vec4<f32>(corner, 0.0, 1.0);
    output.uv = vec2<f32>((corner.x + 1.0) * 0.5, (1.0 - corner.y) * 0.5);
    return output;
}

@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> params: PresentParams;

fn apply_gamma(color: vec4<f32>) -> vec4<f32> {
    let gamma = max(params.gamma_info.x, 0.01);
    if abs(gamma - 1.0) < 0.0001 {
        return color;
    }
    let corrected = pow(max(color.rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / gamma));
    return vec4<f32>(corrected, color.a);
}

@fragment
fn fs_linear(input: VertexOutput) -> @location(0) vec4<f32> {
    return apply_gamma(textureSample(source_texture, source_sampler, input.uv));
}

@fragment
fn fs_sharp_bilinear(input: VertexOutput) -> @location(0) vec4<f32> {
    let src_size = max(params.source_size, vec2<f32>(1.0));
    let dst_size = max(params.dest_size, vec2<f32>(1.0));
    let scale = max(dst_size / src_size, vec2<f32>(1.0));
    // Source pixel coordinate with texel centers at integers.
    let c = input.uv * src_size - vec2<f32>(0.5);
    let nearest = floor(c + vec2<f32>(0.5));
    let d = c - nearest;
    let limit = max(vec2<f32>(0.0), vec2<f32>(0.5) - vec2<f32>(0.5) / scale);
    let span = max(vec2<f32>(1e-5), vec2<f32>(0.5) - limit);
    let ramp = clamp((abs(d) - limit) / span, vec2<f32>(0.0), vec2<f32>(1.0)) * 0.5;
    let sharp_s = nearest + sign(d) * ramp;
    let sharp_uv = (sharp_s + vec2<f32>(0.5)) / src_size;
    return apply_gamma(textureSample(source_texture, source_sampler, sharp_uv));
}
"#;

/// Present-pass QoL options applied only to the window surface blit.
///
/// Defaults (`false` on every field) keep the historical linear stretch of the
/// renderer's offscreen output to the full presentation surface. Headless
/// `Renderer::end_frame` output never reads these options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PresentOptions {
    /// Letterbox/pillarbox the offscreen output instead of stretching it.
    pub keep_aspect: bool,
    /// Pixel-perfect integer scaling (implies aspect preservation).
    pub integer_scale: bool,
    /// Use the sharp-bilinear present fragment shader.
    pub sharp_bilinear: bool,
}

impl PresentOptions {
    /// True when every present-pass option is at its default.
    pub fn is_default(&self) -> bool {
        !self.keep_aspect && !self.integer_scale && !self.sharp_bilinear
    }
}

/// Destination rectangle for the presented offscreen frame in surface pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PresentRect {
    /// Left edge in surface pixels.
    pub x: u32,
    /// Top edge in surface pixels.
    pub y: u32,
    /// Rectangle width in surface pixels (zero only for a zero-sized surface).
    pub width: u32,
    /// Rectangle height in surface pixels (zero only for a zero-sized surface).
    pub height: u32,
}

impl PresentRect {
    /// Right edge (exclusive).
    pub fn right(&self) -> u32 {
        self.x.saturating_add(self.width)
    }

    /// Bottom edge (exclusive).
    pub fn bottom(&self) -> u32 {
        self.y.saturating_add(self.height)
    }
}

/// Compute the centered destination rectangle for presenting
/// `source_width x source_height` on a `surface_width x surface_height`
/// surface.
///
/// * Default options return the full surface (linear stretch).
/// * `keep_aspect` fits the source aspect ratio and centers it with bars.
/// * `integer_scale` uses the largest integer scale that fits (at least 1x).
///   If the surface is smaller than the source, it falls back to aspect-fit.
/// * `integer_scale` implies aspect preservation; combining it with
///   `keep_aspect` produces the same rectangle.
pub fn present_rect(
    source_width: u32,
    source_height: u32,
    surface_width: u32,
    surface_height: u32,
    options: PresentOptions,
) -> PresentRect {
    if surface_width == 0 || surface_height == 0 {
        return PresentRect::default();
    }
    if source_width == 0 || source_height == 0 {
        return PresentRect {
            x: 0,
            y: 0,
            width: surface_width,
            height: surface_height,
        };
    }
    if !options.integer_scale && !options.keep_aspect {
        return PresentRect {
            x: 0,
            y: 0,
            width: surface_width,
            height: surface_height,
        };
    }

    if options.integer_scale {
        let fit = (surface_width as f64 / source_width as f64)
            .min(surface_height as f64 / source_height as f64);
        let integer = fit.floor() as u32;
        if integer >= 1 {
            let width = source_width.saturating_mul(integer).min(surface_width);
            let height = source_height.saturating_mul(integer).min(surface_height);
            return PresentRect {
                x: (surface_width - width) / 2,
                y: (surface_height - height) / 2,
                width,
                height,
            };
        }
    }

    let scale = (surface_width as f64 / source_width as f64)
        .min(surface_height as f64 / source_height as f64);
    let width = ((source_width as f64 * scale).round() as u32).clamp(1, surface_width);
    let height = ((source_height as f64 * scale).round() as u32).clamp(1, surface_height);
    PresentRect {
        x: (surface_width - width) / 2,
        y: (surface_height - height) / 2,
        width,
        height,
    }
}

/// Pure Rust mirror of the sharp-bilinear fragment remap used by the WGSL
/// present shader. Returns the source UV to sample for `uv` in `0..=1`.
///
/// With `sharp_bilinear` off the UV is unchanged. With it on, texels stay
/// flat in the interior of each source texel and blend only near texel
/// boundaries; a 1:1 scale degenerates to linear sampling.
pub fn present_uv(
    uv: [f32; 2],
    source_size: (u32, u32),
    dest_size: (u32, u32),
    options: PresentOptions,
) -> [f32; 2] {
    if !options.sharp_bilinear {
        return uv;
    }
    let src_w = source_size.0.max(1) as f32;
    let src_h = source_size.1.max(1) as f32;
    let dst_w = dest_size.0.max(1) as f32;
    let dst_h = dest_size.1.max(1) as f32;
    let scale_x = (dst_w / src_w).max(1.0);
    let scale_y = (dst_h / src_h).max(1.0);
    let remap = |value: f32, src: f32, scale: f32| -> f32 {
        let c = value * src - 0.5;
        let nearest = (c + 0.5).floor();
        let d = c - nearest;
        let limit = (0.5 - 0.5 / scale).max(0.0);
        let span = (0.5 - limit).max(1e-5);
        let ramp = ((d.abs() - limit) / span).clamp(0.0, 1.0) * 0.5;
        let sharp_s = nearest + d.signum() * ramp;
        (sharp_s + 0.5) / src
    };
    [remap(uv[0], src_w, scale_x), remap(uv[1], src_h, scale_y)]
}

/// Options for [`run_windowed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowedOptions {
    /// Window title.
    pub title: String,
    /// Whether the window can be resized.
    pub resizable: bool,
    /// Stop after this many presented frames. `None` runs until the window is
    /// closed. Useful for automated smoke tests.
    pub max_frames: Option<u64>,
}

impl Default for WindowedOptions {
    fn default() -> Self {
        Self {
            title: "OpenSoulbringer".to_owned(),
            resizable: true,
            max_frames: None,
        }
    }
}

/// Information passed to the [`run_windowed`] draw callback for one frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowFrame {
    /// Zero-based frame index for this run.
    pub index: u64,
    /// Renderer output width in pixels.
    pub width: u32,
    /// Renderer output height in pixels.
    pub height: u32,
}

/// Build the bind-group layout and linear/sharp blit pipelines shared by the
/// window presenter and the offscreen present-pass test.
fn create_present_pipelines(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> (
    wgpu::BindGroupLayout,
    wgpu::RenderPipeline,
    wgpu::RenderPipeline,
) {
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("renderer-present-binding-layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(32),
                },
                count: None,
            },
        ],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("renderer-present-shader"),
        source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("renderer-present-layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    });
    let make_pipeline = |entry_point: &'static str, label: &'static str| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let linear_pipeline = make_pipeline("fs_linear", "renderer-present-linear-pipeline");
    let sharp_pipeline = make_pipeline("fs_sharp_bilinear", "renderer-present-sharp-pipeline");
    (bind_group_layout, linear_pipeline, sharp_pipeline)
}

/// Presents the renderer's offscreen color target on a window surface.
pub struct WindowPresenter {
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    bind_group_layout: wgpu::BindGroupLayout,
    linear_pipeline: wgpu::RenderPipeline,
    sharp_pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    params_buffer: wgpu::Buffer,
    present_options: PresentOptions,
    gamma: f32,
}

impl WindowPresenter {
    pub(crate) fn new(
        surface: wgpu::Surface<'static>,
        renderer: &Renderer,
        width: u32,
        height: u32,
    ) -> Result<Self, RendererError> {
        Self::new_with_vsync(surface, renderer, width, height, true)
    }

    /// Create a presenter with an explicit VSync preference. `vsync = true`
    /// uses FIFO; `false` selects `AutoNoVsync` (falling back per wgpu rules).
    pub(crate) fn new_with_vsync(
        surface: wgpu::Surface<'static>,
        renderer: &Renderer,
        width: u32,
        height: u32,
        vsync: bool,
    ) -> Result<Self, RendererError> {
        Self::new_with_options(
            surface,
            renderer,
            width,
            height,
            vsync,
            PresentOptions::default(),
        )
    }

    /// Create a presenter with explicit VSync and present-pass QoL options.
    pub(crate) fn new_with_options(
        surface: wgpu::Surface<'static>,
        renderer: &Renderer,
        width: u32,
        height: u32,
        vsync: bool,
        present_options: PresentOptions,
    ) -> Result<Self, RendererError> {
        let capabilities = surface.get_capabilities(renderer.adapter());
        let Some(&fallback_format) = capabilities.formats.first() else {
            return Err(RendererError::Surface(
                "window surface reports no supported texture formats for the selected adapter"
                    .to_owned(),
            ));
        };
        // Prefer a non-sRGB format so raw 8-bit target values reach the display
        // without an extra gamma conversion. Fall back to the first supported format.
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| {
                matches!(
                    format,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .unwrap_or(fallback_format);
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let mut surface_config = surface
            .get_default_config(renderer.adapter(), width, height)
            .ok_or_else(|| {
                RendererError::Surface(
                    "window surface does not support a default swap-chain configuration".to_owned(),
                )
            })?;
        surface_config.format = format;
        surface_config.present_mode = if vsync {
            wgpu::PresentMode::Fifo
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        surface_config.alpha_mode = alpha_mode;
        surface_config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface.configure(renderer.device(), &surface_config);

        let device = renderer.device();
        let (bind_group_layout, linear_pipeline, sharp_pipeline) =
            create_present_pipelines(device, format);
        let sampler = renderer.sampler_linear().clone();
        let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("renderer-present-params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Ok(Self {
            surface,
            surface_config,
            bind_group_layout,
            linear_pipeline,
            sharp_pipeline,
            sampler,
            params_buffer,
            present_options,
            gamma: 1.0,
        })
    }

    /// Present-pass options currently used by this presenter.
    pub fn present_options(&self) -> PresentOptions {
        self.present_options
    }

    /// Set the output gamma applied to the presented surface. `1.0` is
    /// neutral; values above `1.0` brighten and values below `1.0` darken.
    /// This affects only windowed presentation, never offscreen/headless
    /// replay frames.
    pub fn set_gamma(&mut self, gamma: f32) {
        if gamma.is_finite() {
            self.gamma = gamma.clamp(0.25, 4.0);
        }
    }

    /// Current present-pass gamma value.
    pub fn gamma(&self) -> f32 {
        self.gamma
    }

    /// Current destination content rectangle for the given renderer output.
    pub fn content_rect(&self, source_width: u32, source_height: u32) -> PresentRect {
        present_rect(
            source_width,
            source_height,
            self.surface_config.width,
            self.surface_config.height,
            self.present_options,
        )
    }

    /// Window surface format chosen for presentation.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.surface_config.format
    }

    /// Reconfigure the swap chain for a new window size.
    pub fn resize(&mut self, renderer: &Renderer, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.surface_config.width = width;
        self.surface_config.height = height;
        self.surface
            .configure(renderer.device(), &self.surface_config);
    }

    /// Acquire a surface texture, blit the renderer's latest offscreen frame,
    /// and present it. Transient conditions such as a minimized window or an
    /// outdated surface skip presentation and return `Ok(())`.
    pub fn present(&mut self, renderer: &Renderer) -> Result<(), RendererError> {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface
                    .configure(renderer.device(), &self.surface_config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RendererError::Surface(
                    "surface texture acquisition failed validation".to_owned(),
                ));
            }
        };

        let (source_width, source_height) = renderer.output_size();
        let rect = present_rect(
            source_width,
            source_height,
            self.surface_config.width,
            self.surface_config.height,
            self.present_options,
        );
        if rect.width == 0 || rect.height == 0 {
            return Ok(());
        }
        let params: [f32; 8] = [
            source_width as f32,
            source_height as f32,
            rect.width as f32,
            rect.height as f32,
            self.gamma,
            0.0,
            0.0,
            0.0,
        ];
        renderer
            .queue()
            .write_buffer(&self.params_buffer, 0, bytemuck::cast_slice(&params));

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = renderer
            .device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("renderer-present-bind-group"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(renderer.output_view()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.params_buffer.as_entire_binding(),
                    },
                ],
            });

        let mut encoder =
            renderer
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("renderer-present-encoder"),
                });
        {
            let color_attachment = Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            });
            let pass_descriptor = wgpu::RenderPassDescriptor {
                label: Some("renderer-present-pass"),
                color_attachments: &[color_attachment],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            };
            let mut pass = encoder.begin_render_pass(&pass_descriptor);
            pass.set_pipeline(if self.present_options.sharp_bilinear {
                &self.sharp_pipeline
            } else {
                &self.linear_pipeline
            });
            pass.set_viewport(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                0.0,
                1.0,
            );
            pass.set_scissor_rect(rect.x, rect.y, rect.width, rect.height);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        renderer.queue().submit(Some(encoder.finish()));
        renderer.queue().present(frame);
        Ok(())
    }
}

struct WindowedApp<F> {
    config: RenderConfig,
    options: WindowedOptions,
    draw: F,
    window: Option<Arc<Window>>,
    instance: Option<wgpu::Instance>,
    renderer: Option<Renderer>,
    presenter: Option<WindowPresenter>,
    frame_index: u64,
    outcome: Option<Result<(), RendererError>>,
}

impl<F> ApplicationHandler for WindowedApp<F>
where
    F: FnMut(&mut Renderer, WindowFrame) -> Result<(), RendererError> + 'static,
{
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() || self.outcome.is_some() {
            return;
        }

        let attributes = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(LogicalSize::new(
                self.config.width as f64,
                self.config.height as f64,
            ))
            .with_resizable(self.options.resizable);
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                self.outcome = Some(Err(RendererError::Surface(format!(
                    "failed to create window: {err}"
                ))));
                event_loop.exit();
                return;
            }
        };

        let initial_size = window.inner_size();
        let width = initial_size.width.clamp(1, MAX_DIMENSION);
        let height = initial_size.height.clamp(1, MAX_DIMENSION);

        let mut failures: Vec<String> = Vec::new();
        let mut created: Option<(wgpu::Instance, wgpu::Surface<'static>, Renderer)> = None;
        for &kind in backend_order(self.config.backend) {
            let instance = instance_for_backend(kind);
            let surface = match instance.create_surface(window.clone()) {
                Ok(surface) => surface,
                Err(err) => {
                    failures.push(format!("{}: create surface failed: {err}", kind.as_str()));
                    continue;
                }
            };
            let adapter = {
                let options = wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: Some(&surface),
                    apply_limit_buckets: false,
                };
                match block_on(instance.request_adapter(&options)) {
                    Ok(adapter) => adapter,
                    Err(err) => {
                        failures.push(format!("{}: {err}", kind.as_str()));
                        continue;
                    }
                }
            };
            let info = adapter.get_info();
            let Some(actual_backend) = backend_kind_from_wgpu(info.backend) else {
                failures.push(format!(
                    "{}: adapter '{}' reported unsupported backend {:?}",
                    kind.as_str(),
                    info.name,
                    info.backend
                ));
                continue;
            };
            let (device, queue) = match create_device(&adapter) {
                Ok(pair) => pair,
                Err(err) => {
                    failures.push(format!(
                        "{}: device request failed for adapter '{}': {err}",
                        kind.as_str(),
                        info.name
                    ));
                    continue;
                }
            };
            let mut render_config = self.config.clone();
            render_config.width = width;
            render_config.height = height;
            render_config.output = OutputMode::Windowed;
            let renderer = Renderer::from_parts(
                render_config,
                actual_backend,
                info.name,
                adapter,
                device,
                queue,
            );
            created = Some((instance, surface, renderer));
            break;
        }

        let Some((instance, surface, renderer)) = created else {
            self.outcome = Some(Err(RendererError::NoAdapter {
                requested: self.config.backend,
                reason: failures.join("; "),
            }));
            event_loop.exit();
            return;
        };
        let presenter = match WindowPresenter::new(surface, &renderer, width, height) {
            Ok(presenter) => presenter,
            Err(err) => {
                self.outcome = Some(Err(err));
                event_loop.exit();
                return;
            }
        };

        self.instance = Some(instance);
        self.renderer = Some(renderer);
        self.presenter = Some(presenter);
        self.window = Some(window.clone());
        window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let window = match self.window.as_ref() {
            Some(window) if window.id() == window_id => Arc::clone(window),
            _ => return,
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    return;
                }
                let width = size.width.clamp(1, MAX_DIMENSION);
                let height = size.height.clamp(1, MAX_DIMENSION);
                let Some(renderer) = self.renderer.as_mut() else {
                    return;
                };
                if let Err(err) = renderer.resize(width, height) {
                    self.outcome = Some(Err(err));
                    event_loop.exit();
                    return;
                }
                if let Some(presenter) = self.presenter.as_mut() {
                    presenter.resize(renderer, width, height);
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => self.render_frame(event_loop),
            _ => {}
        }
    }
}

impl<F> WindowedApp<F>
where
    F: FnMut(&mut Renderer, WindowFrame) -> Result<(), RendererError> + 'static,
{
    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let Some(presenter) = self.presenter.as_mut() else {
            return;
        };
        let (width, height) = renderer.output_size();
        let frame_info = WindowFrame {
            index: self.frame_index,
            width,
            height,
        };
        let draw = &mut self.draw;
        let result = (|| -> Result<(), RendererError> {
            renderer.begin_frame()?;
            draw(renderer, frame_info)?;
            let _frame = renderer.end_frame()?;
            presenter.present(renderer)?;
            Ok(())
        })();

        match result {
            Ok(()) => {
                self.frame_index += 1;
                if let Some(max_frames) = self.options.max_frames {
                    if self.frame_index >= max_frames {
                        event_loop.exit();
                        return;
                    }
                }
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            Err(err) => {
                self.outcome = Some(Err(err));
                event_loop.exit();
            }
        }
    }
}

/// Open a window and present frames rendered by [`Renderer`].
///
/// This must be called on the main thread because winit event loops are
/// tied to it. `config.width` and `config.height` set the initial window and
/// render size. On each frame the callback runs between `begin_frame` and
/// `end_frame`; it should call `clear` and any draw methods. The renderer's
/// frame is then presented to the window.
///
/// The window uses the backend selection rules of `config.backend`: Direct3D
/// 12 is preferred and Vulkan is selectable or used as fallback.
pub fn run_windowed<F>(
    config: &RenderConfig,
    options: WindowedOptions,
    draw: F,
) -> Result<(), RendererError>
where
    F: FnMut(&mut Renderer, WindowFrame) -> Result<(), RendererError> + 'static,
{
    let mut windowed_config = config.clone();
    windowed_config.validate()?;
    windowed_config.output = OutputMode::Windowed;

    // On Windows the event loop may run on a non-main thread, which keeps the
    // ignored smoke test usable from cargo's test threads. On other platforms
    // winit requires the main thread; convert that panic into an error.
    let event_loop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut builder = EventLoop::builder();
        #[cfg(windows)]
        {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            builder.with_any_thread(true);
        }
        builder.build()
    }));
    let event_loop = match event_loop_result {
        Ok(Ok(event_loop)) => event_loop,
        Ok(Err(err)) => {
            return Err(RendererError::Surface(format!(
                "failed to create event loop: {err}"
            )));
        }
        Err(_) => {
            return Err(RendererError::Surface(
                "failed to create event loop: windowing requires the main thread on this platform"
                    .to_owned(),
            ));
        }
    };
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = WindowedApp {
        config: windowed_config,
        options,
        draw,
        window: None,
        instance: None,
        renderer: None,
        presenter: None,
        frame_index: 0,
        outcome: None,
    };
    event_loop.run_app(&mut app).map_err(|err| {
        RendererError::Surface(format!("window event loop terminated with an error: {err}"))
    })?;
    match app.outcome.take() {
        Some(result) => result,
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_present_rect_stretches_to_full_surface() {
        let rect = present_rect(640, 480, 1280, 720, PresentOptions::default());
        assert_eq!(
            rect,
            PresentRect {
                x: 0,
                y: 0,
                width: 1280,
                height: 720
            }
        );
        let same = present_rect(640, 480, 640, 480, PresentOptions::default());
        assert_eq!(same.width, 640);
        assert_eq!(same.height, 480);
    }

    #[test]
    fn keep_aspect_letterboxes_and_pillarboxes() {
        let opts = PresentOptions {
            keep_aspect: true,
            ..PresentOptions::default()
        };
        // 16:9 surface: 4:3 source gets pillarbox bars.
        let wide = present_rect(640, 480, 1280, 720, opts);
        assert_eq!(
            wide,
            PresentRect {
                x: 160,
                y: 0,
                width: 960,
                height: 720
            }
        );
        // 4:3 surface fits exactly.
        let exact = present_rect(640, 480, 800, 600, opts);
        assert_eq!(
            exact,
            PresentRect {
                x: 0,
                y: 0,
                width: 800,
                height: 600
            }
        );
        // Tall surface: letterbox bars top and bottom.
        let tall = present_rect(640, 480, 800, 900, opts);
        assert_eq!(
            tall,
            PresentRect {
                x: 0,
                y: 150,
                width: 800,
                height: 600
            }
        );
    }

    #[test]
    fn integer_scale_uses_largest_whole_multiple_and_centers() {
        let opts = PresentOptions {
            integer_scale: true,
            ..PresentOptions::default()
        };
        // 1280x720 fits one 640x480 copy; keep_aspect makes no difference.
        let one = present_rect(640, 480, 1280, 720, opts);
        assert_eq!(
            one,
            PresentRect {
                x: 320,
                y: 120,
                width: 640,
                height: 480
            }
        );
        let one_with_aspect = present_rect(
            640,
            480,
            1280,
            720,
            PresentOptions {
                keep_aspect: true,
                ..opts
            },
        );
        assert_eq!(one, one_with_aspect);

        // 1920x1080 fits two copies.
        let two = present_rect(640, 480, 1920, 1080, opts);
        assert_eq!(
            two,
            PresentRect {
                x: 320,
                y: 60,
                width: 1280,
                height: 960
            }
        );
        // 2560x1920 is exactly four copies.
        let four = present_rect(640, 480, 2560, 1920, opts);
        assert_eq!(
            four,
            PresentRect {
                x: 0,
                y: 0,
                width: 2560,
                height: 1920
            }
        );
        // Smaller than source falls back to fitting the surface.
        let small = present_rect(640, 480, 320, 240, opts);
        assert_eq!(
            small,
            PresentRect {
                x: 0,
                y: 0,
                width: 320,
                height: 240
            }
        );
    }

    #[test]
    fn present_rect_handles_zero_dimensions_without_panicking() {
        let opts = PresentOptions {
            keep_aspect: true,
            integer_scale: true,
            sharp_bilinear: true,
        };
        assert_eq!(present_rect(640, 480, 0, 720, opts), PresentRect::default());
        let source_zero = present_rect(0, 480, 100, 100, opts);
        assert_eq!(source_zero.width, 100);
        assert_eq!(source_zero.height, 100);
    }

    #[test]
    fn sharp_bilinear_uv_is_identity_at_one_to_one_and_keeps_centers() {
        let off = PresentOptions::default();
        let uv = [0.3125, 0.625];
        assert_eq!(present_uv(uv, (640, 480), (640, 480), off), uv);

        let sharp = PresentOptions {
            sharp_bilinear: true,
            ..PresentOptions::default()
        };
        for raw in [[0.0, 0.0], [0.25, 0.5], [0.3125, 0.625], [1.0, 1.0]] {
            let out = present_uv(raw, (640, 480), (640, 480), sharp);
            assert!((out[0] - raw[0]).abs() < 1e-5, "{raw:?} -> {out:?}");
            assert!((out[1] - raw[1]).abs() < 1e-5, "{raw:?} -> {out:?}");
        }
    }

    #[test]
    fn sharp_bilinear_uv_snaps_to_texel_centers_at_integer_scale() {
        let sharp = PresentOptions {
            sharp_bilinear: true,
            ..PresentOptions::default()
        };
        // Source 2x2 shown at 4x4 (2x integer scale). Sample positions at
        // output pixel centers map to source coords 0.25, 0.75, 1.25, 1.75.
        let src = (2, 2);
        let dst = (4, 4);
        for (uv, expected) in [
            ([0.25 / 2.0, 0.25 / 2.0], [0.25, 0.25]),
            ([0.75 / 2.0, 0.75 / 2.0], [0.25, 0.25]),
            ([1.25 / 2.0, 1.25 / 2.0], [0.75, 0.75]),
            ([1.75 / 2.0, 1.75 / 2.0], [0.75, 0.75]),
        ] {
            let out = present_uv(uv, src, dst, sharp);
            assert!((out[0] - expected[0]).abs() < 1e-5, "{uv:?} -> {out:?}");
            assert!((out[1] - expected[1]).abs() < 1e-5, "{uv:?} -> {out:?}");
        }
    }

    #[test]
    fn sharp_bilinear_uv_only_blends_near_texel_boundaries() {
        let sharp = PresentOptions {
            sharp_bilinear: true,
            ..PresentOptions::default()
        };
        // 1.5x scale: plateau is 2/3 of each source texel around the center.
        let src = (2, 2);
        let dst = (3, 3);
        // Near texel center stays center.
        let center = present_uv([0.5 / 2.0, 0.5 / 2.0], src, dst, sharp);
        assert!((center[0] - 0.25).abs() < 1e-5);
        // Close to the boundary blends toward it.
        let edge = present_uv([0.95 / 2.0, 0.5 / 2.0], src, dst, sharp);
        assert!(edge[0] > 0.25 && edge[0] <= 0.5 + 1e-5, "edge {edge:?}");
        assert!((edge[1] - 0.25).abs() < 1e-5);
    }

    #[test]
    #[ignore = "requires a GPU; run manually with --ignored --test-threads=1"]
    fn offscreen_present_blit_letterboxes_and_integer_scales() {
        let render_config = RenderConfig::headless(4, 4);
        let mut renderer = Renderer::new(&render_config).expect("create headless renderer");
        renderer.begin_frame().expect("begin frame");
        renderer
            .clear(crate::renderer::Color::WHITE)
            .expect("clear white");
        renderer.end_frame().expect("end source frame");

        let device = renderer.device();
        let queue = renderer.queue();
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let (bind_group_layout, linear_pipeline, _sharp_pipeline) =
            create_present_pipelines(device, format);
        let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test-present-params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        for (surface_width, surface_height, options, expected) in [
            (
                12u32,
                8u32,
                PresentOptions {
                    integer_scale: true,
                    ..PresentOptions::default()
                },
                PresentRect {
                    x: 2,
                    y: 0,
                    width: 8,
                    height: 8,
                },
            ),
            (
                12u32,
                6u32,
                PresentOptions {
                    keep_aspect: true,
                    ..PresentOptions::default()
                },
                PresentRect {
                    x: 3,
                    y: 0,
                    width: 6,
                    height: 6,
                },
            ),
            (
                8u32,
                8u32,
                PresentOptions::default(),
                PresentRect {
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 8,
                },
            ),
        ] {
            let rect = present_rect(4, 4, surface_width, surface_height, options);
            assert_eq!(
                rect, expected,
                "layout for {surface_width}x{surface_height}"
            );
            let params: [f32; 4] = [4.0, 4.0, rect.width as f32, rect.height as f32];
            queue.write_buffer(&params_buffer, 0, bytemuck::cast_slice(&params));

            let target = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("test-present-target"),
                size: wgpu::Extent3d {
                    width: surface_width,
                    height: surface_height,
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
            let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("test-present-bind-group"),
                layout: &bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(renderer.output_view()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(renderer.sampler_linear()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: params_buffer.as_entire_binding(),
                    },
                ],
            });

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("test-present-encoder"),
            });
            {
                let attachment = Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                });
                let descriptor = wgpu::RenderPassDescriptor {
                    label: Some("test-present-pass"),
                    color_attachments: &[attachment],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                };
                let mut pass = encoder.begin_render_pass(&descriptor);
                pass.set_pipeline(&linear_pipeline);
                pass.set_viewport(
                    rect.x as f32,
                    rect.y as f32,
                    rect.width as f32,
                    rect.height as f32,
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(rect.x, rect.y, rect.width, rect.height);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.draw(0..3, 0..1);
            }

            let padded_row = (surface_width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
                * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("test-present-readback"),
                size: u64::from(padded_row) * u64::from(surface_height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_row),
                        rows_per_image: Some(surface_height),
                    },
                },
                wgpu::Extent3d {
                    width: surface_width,
                    height: surface_height,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(Some(encoder.finish()));

            let slice = readback.slice(..);
            let (sender, receiver) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll for readback");
            receiver
                .try_recv()
                .expect("map callback")
                .expect("map result");
            let data = slice.get_mapped_range().expect("mapped range");
            let pixel = |x: u32, y: u32| -> [u8; 4] {
                let offset = (y * padded_row + x * 4) as usize;
                [
                    data[offset],
                    data[offset + 1],
                    data[offset + 2],
                    data[offset + 3],
                ]
            };
            // Center of the content rectangle is white; a bar pixel is black.
            let center = pixel(surface_width / 2, surface_height / 2);
            assert_eq!(center, [255, 255, 255, 255], "content pixel");
            if rect.x > 0 {
                assert_eq!(pixel(0, surface_height / 2), [0, 0, 0, 255], "left bar");
                assert_eq!(
                    pixel(surface_width - 1, surface_height / 2),
                    [0, 0, 0, 255],
                    "right bar"
                );
            } else if rect.y > 0 {
                assert_eq!(pixel(surface_width / 2, 0), [0, 0, 0, 255], "top bar");
            }
            drop(data);
            readback.unmap();
        }
    }
}
