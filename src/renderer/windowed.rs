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

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(source_texture, source_sampler, input.uv);
}
"#;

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

/// Presents the renderer's offscreen color target on a window surface.
pub struct WindowPresenter {
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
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
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("renderer-blit-shader"),
            source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("renderer-blit-layout"),
            bind_group_layouts: &[Some(renderer.bind_group_layout())],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("renderer-blit-pipeline"),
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
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = renderer.sampler_linear().clone();

        Ok(Self {
            surface,
            surface_config,
            pipeline,
            sampler,
        })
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

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = renderer
            .device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("renderer-blit-bind-group"),
                layout: renderer.bind_group_layout(),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(renderer.output_view()),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });

        let mut encoder =
            renderer
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("renderer-blit-encoder"),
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
                label: Some("renderer-blit-pass"),
                color_attachments: &[color_attachment],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            };
            let mut pass = encoder.begin_render_pass(&pass_descriptor);
            pass.set_pipeline(&self.pipeline);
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
