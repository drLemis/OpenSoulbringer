//! Phase 3 renderer: a `wgpu`-backed D3D12/Vulkan/Metal renderer with headless
//! frame capture, `.b16` texture upload, and a 640x480 virtual UI canvas.
//!
//! # Contract
//!
//! [`Renderer`] is created from a [`RenderConfig`] and renders every frame into
//! an offscreen `Rgba8Unorm` color target plus a `Depth32Float` depth buffer.
//! The frame lifecycle is:
//!
//! 1. [`Renderer::begin_frame`] opens a frame and resets the draw list, clip
//!    stack, and clear color.
//! 2. [`Renderer::clear`] chooses the frame clear color (opaque black by default).
//! 3. Draw methods record operations in call order:
//!    - world draws ([`Renderer::draw_world`], [`Renderer::draw_world_quad`],
//!      [`Renderer::draw_world_triangles`]) are in output-frame pixels and use
//!      the depth buffer (`z` in `0.0..=1.0`, lower is nearer, `LessEqual`).
//!    - UI draws ([`Renderer::draw_ui`], [`Renderer::draw_ui_quad`],
//!      [`Renderer::draw_ui_rect`]) are in 640x480 virtual canvas units and map
//!      to the output frame with `x * W / 640`, `y * H / 480`, matching the
//!      original game's canvas mapping. UI draws ignore depth and always draw
//!      over world draws recorded earlier.
//!    - screen draws ([`Renderer::draw_screen_quad`],
//!      [`Renderer::draw_screen_rect`]) are flat 2D output-pixel draws that
//!      ignore depth. Use them for full-output effects such as weather particles
//!      or size-driven overlays; HUD, sprites, markers, and other original-art
//!      screen draws authored in 640x480 canvas units use the UI methods so they
//!      scale with the output frame.
//!    - clipping uses [`Renderer::set_clip_rect`] / [`Renderer::push_clip_rect`] /
//!      [`Renderer::pop_clip_rect`] in output pixels, with UI-coordinate
//!      variants [`Renderer::set_ui_clip_rect`] / [`Renderer::push_ui_clip_rect`].
//! 4. [`Renderer::end_frame`] submits one render pass, reads back the target,
//!    and returns an [`RgbaFrame`] with packed RGBA8 pixels. The same draw
//!    stream produces byte-identical frames.
//!
//! Textures are created with [`Renderer::create_texture_rgba`] for raw RGBA8
//! data, [`Renderer::create_texture_b16_page`] / [`Renderer::upload_b16_page`] /
//! [`Renderer::create_textures_b16`] for `.b16` data decoded through
//! [`crate::data::b16`], and released with [`Renderer::release_texture`].
//! Blending is always enabled with straight-alpha source-over blending.
//!
//! # Backends
//!
//! On Windows, [`BackendPreference::Auto`] (the default) tries Direct3D 12
//! first and falls back to Vulkan. On macOS it uses Metal, and on Linux it
//! uses Vulkan. [`BackendPreference::D3D12`], [`BackendPreference::Vulkan`],
//! and [`BackendPreference::Metal`] require that backend and fail with
//! [`RendererError::NoAdapter`] when it is unavailable. Headless rendering
//! needs no window. For windowed output, call [`run_windowed`]; it owns a winit
//! window, presents the offscreen frame through [`windowed::WindowPresenter`],
//! and is independent from the headless renderer and its tests.
//!
//! # Deferred work
//!
//! Phase 3.2 implements the engine-level contract. Mapping the 76 `D3d7Lib.dll`
//! exports, replaying recorded draw streams, the order-table depth-sorted path,
//! per-bucket sampling/state emulation, font/text layout, and pixel-threshold
//! comparison with original screenshots are Phase 3.3/Phase 4/Phase 5 work.
//! See `docs/notes/renderer-implementation.md`.

mod config;
mod frame;
pub(crate) mod gpu;
mod texture;
mod types;
pub mod windowed;

pub use config::{
    BackendKind, BackendPreference, MAX_DIMENSION, OutputMode, RenderConfig, RendererError,
    UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH,
};
pub use frame::RgbaFrame;
pub use types::{
    AlphaTest, BlendFactor, BlendState, Color, CompareFunction, DrawState, FilterMode, Quad, Rect,
    TextureId, TriangleBatch, UvRect, Vertex, WorldDraw, output_to_ui_point,
};
pub use windowed::{
    PresentOptions, PresentRect, WindowFrame, WindowPresenter, WindowedOptions, present_rect,
    present_uv, run_windowed,
};

use std::sync::Arc;

use crate::data::b16;

use config::validate_output_size;
use gpu::{
    ALPHA_UNIFORM_STRIDE, GpuVertex, PipelineKey, RenderTarget, SceneResources, TextureGpu,
    backend_kind_from_wgpu, backend_order, block_on, create_device, create_texture_gpu,
    instance_for_backend, quad_vertices,
};
use texture::{decode_b16_page, decode_b16_pages, raw_page_to_rgba, validate_rgba};
use types::{ScissorRect, pixel_to_ndc, scissor_rect, ui_to_output_point};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrawKind {
    /// Flat 2D draw: depth test Always, no depth write.
    Flat,
    /// Depth-tested, depth-writing world draw: LessEqual.
    World,
}

struct DrawCommand {
    state: DrawState,
    scissor: ScissorRect,
    texture: Arc<TextureGpu>,
    filter: FilterMode,
    vertices: Vec<GpuVertex>,
}

struct TextureSlot {
    generation: u32,
    gpu: Option<Arc<TextureGpu>>,
}

/// The Phase 3 renderer.
///
/// See the module documentation for the frame lifecycle, coordinate spaces,
/// backend selection, and texture handling.
pub struct Renderer {
    config: RenderConfig,
    backend: BackendKind,
    adapter_name: String,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    target: RenderTarget,
    scene: SceneResources,
    textures: Vec<TextureSlot>,
    free_texture_slots: Vec<u32>,
    in_frame: bool,
    clear_color: Color,
    clear_skip: bool,
    target_initialized: bool,
    clip_stack: Vec<Rect>,
    commands: Vec<DrawCommand>,
    last_frame: Option<RgbaFrame>,
}

impl Renderer {
    /// Initialize the renderer from a configuration.
    ///
    /// This validates the config before touching the GPU. Headless
    /// initialization creates no window and needs no surface.
    ///
    /// # Errors
    ///
    /// - [`RendererError::InvalidConfig`] for zero or oversized output sizes.
    /// - [`RendererError::NoAdapter`] when no adapter is available for the
    ///   requested backend (per-backend reasons are included in the message).
    /// - [`RendererError::UnsupportedBackend`] when an adapter reports a
    ///   backend other than D3D12, Vulkan, or Metal.
    /// - [`RendererError::Device`] or [`RendererError::InvalidFrame`] when GPU
    ///   setup or frame target creation fails.
    pub fn new(config: &RenderConfig) -> Result<Self, RendererError> {
        config.validate()?;
        let mut failures: Vec<String> = Vec::new();
        for &kind in backend_order(config.backend) {
            let instance = instance_for_backend(kind);
            let options = wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            };
            let adapter = match block_on(instance.request_adapter(&options)) {
                Ok(adapter) => adapter,
                Err(err) => {
                    failures.push(format!("{}: {err}", kind.as_str()));
                    continue;
                }
            };
            let info = adapter.get_info();
            let Some(actual_backend) = backend_kind_from_wgpu(info.backend) else {
                return Err(RendererError::UnsupportedBackend(format!(
                    "adapter '{}' uses backend {:?}; only D3D12, Vulkan, and Metal are supported",
                    info.name, info.backend
                )));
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
            return Ok(Self::from_parts(
                config.clone(),
                actual_backend,
                info.name,
                adapter,
                device,
                queue,
            ));
        }
        Err(RendererError::NoAdapter {
            requested: config.backend,
            reason: failures.join("; "),
        })
    }

    /// Build a renderer from an adapter, device, and queue that the windowed
    /// path already selected with a compatible surface.
    pub(crate) fn from_parts(
        config: RenderConfig,
        backend: BackendKind,
        adapter_name: String,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Self {
        let scene = SceneResources::new(&device, &queue);
        let target = RenderTarget::new(&device, config.width, config.height);
        Self {
            config,
            backend,
            adapter_name,
            adapter,
            device,
            queue,
            target,
            scene,
            textures: Vec::new(),
            free_texture_slots: Vec::new(),
            in_frame: false,
            clear_color: Color::BLACK,
            clear_skip: false,
            target_initialized: false,
            clip_stack: Vec::new(),
            commands: Vec::new(),
            last_frame: None,
        }
    }

    /// Configuration passed to [`Renderer::new`], with the current output size
    /// after any [`Renderer::resize`].
    pub fn config(&self) -> &RenderConfig {
        &self.config
    }

    /// Backend that the renderer actually selected.
    pub fn resolved_backend(&self) -> BackendKind {
        self.backend
    }

    /// Human-readable adapter name reported by the backend.
    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// Current output frame size in pixels.
    pub fn output_size(&self) -> (u32, u32) {
        (self.target.width, self.target.height)
    }

    /// Fixed virtual UI canvas size, `(640, 480)`.
    pub fn ui_canvas_size(&self) -> (u32, u32) {
        (UI_CANVAS_WIDTH, UI_CANVAS_HEIGHT)
    }

    /// Convert a rectangle in 640x480 canvas units to output-frame pixels.
    pub fn ui_to_output_rect(&self, canvas: Rect) -> Rect {
        let (x0, y0) =
            ui_to_output_point(canvas.x, canvas.y, self.target.width, self.target.height);
        let (x1, y1) = ui_to_output_point(
            canvas.right(),
            canvas.bottom(),
            self.target.width,
            self.target.height,
        );
        Rect::from_min_max(x0, y0, x1, y1)
    }

    /// Change the output frame size. Only valid between frames.
    ///
    /// Clears the cached last frame. Existing textures remain valid.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), RendererError> {
        if self.in_frame {
            return Err(RendererError::FrameState(
                "resize cannot be called between begin_frame and end_frame".to_owned(),
            ));
        }
        validate_output_size(width, height)?;
        if width == self.target.width && height == self.target.height {
            return Ok(());
        }
        self.target = RenderTarget::new(&self.device, width, height);
        self.config.width = width;
        self.config.height = height;
        self.target_initialized = false;
        self.clip_stack.clear();
        self.last_frame = None;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Frame lifecycle
    // ------------------------------------------------------------------

    /// Open a frame and reset per-frame draw state.
    ///
    /// The clear color resets to opaque black. Call [`Renderer::end_frame`] to
    /// execute and finish the frame.
    pub fn begin_frame(&mut self) -> Result<(), RendererError> {
        if self.in_frame {
            return Err(RendererError::FrameState(
                "begin_frame called while a frame is already open".to_owned(),
            ));
        }
        self.in_frame = true;
        self.clear_color = Color::BLACK;
        self.clear_skip = false;
        self.clip_stack.clear();
        self.clip_stack.push(Rect::new(
            0.0,
            0.0,
            self.target.width as f32,
            self.target.height as f32,
        ));
        self.commands.clear();
        Ok(())
    }

    /// Set the color used to clear the color target at the start of the frame.
    pub fn clear(&mut self, color: Color) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        self.clear_color = color;
        self.clear_skip = false;
        Ok(())
    }

    /// Skip the color and depth clear for this frame.
    ///
    /// The first frame on a new target clears to opaque black and depth 1.0 so
    /// the result is deterministic. Later frames load the previous target
    /// contents, matching a D3D7 frame with clear flags 0 on a persistent
    /// back buffer. This is an adapter extension; existing [`Renderer`] calls
    /// keep clearing to the configured clear color.
    pub fn skip_clear(&mut self) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        self.clear_skip = true;
        Ok(())
    }

    /// Finish the frame, render all recorded draws, and return the RGBA8 frame.
    ///
    /// The color target is cleared to the frame clear color and the depth
    /// buffer is cleared to `1.0`. Draws execute in recorded order with one
    /// render pass. In headless mode the frame is read back to CPU memory. The
    /// same draw stream produces byte-identical frames on the same backend.
    pub fn end_frame(&mut self) -> Result<RgbaFrame, RendererError> {
        if !self.in_frame {
            return Err(RendererError::FrameState(
                "end_frame called without a matching begin_frame".to_owned(),
            ));
        }
        self.in_frame = false;

        let keys: Vec<PipelineKey> = self
            .commands
            .iter()
            .map(|command| PipelineKey::from_state(command.state))
            .collect();
        for key in keys {
            self.scene.ensure_pipeline(&self.device, key);
        }

        let mut vertices: Vec<GpuVertex> = Vec::new();
        let mut ranges: Vec<(u32, u32)> = Vec::with_capacity(self.commands.len());
        for command in &self.commands {
            let first = vertices.len() as u32;
            let count = command.vertices.len() as u32;
            vertices.extend_from_slice(&command.vertices);
            ranges.push((first, count));
        }
        let vertex_buffer = if vertices.is_empty() {
            None
        } else {
            let byte_len = (vertices.len() * std::mem::size_of::<GpuVertex>()) as u64;
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("renderer-frame-vertices"),
                size: byte_len,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue
                .write_buffer(&buffer, 0, bytemuck::cast_slice(&vertices));
            Some(buffer)
        };

        let alpha_stride = ALPHA_UNIFORM_STRIDE as usize;
        let alpha_buffer = if self.commands.is_empty() {
            None
        } else {
            let mut data = vec![0u8; self.commands.len() * alpha_stride];
            for (index, command) in self.commands.iter().enumerate() {
                let alpha_test = command.state.alpha_test;
                let params: [f32; 4] = [
                    alpha_test.compare.shader_code(),
                    alpha_test.reference as f32,
                    if alpha_test.enabled { 1.0 } else { 0.0 },
                    0.0,
                ];
                let bytes = bytemuck::cast_slice(&params);
                let start = index * alpha_stride;
                data[start..start + 16].copy_from_slice(bytes);
            }
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("renderer-frame-alpha-params"),
                size: data.len() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&buffer, 0, &data);
            Some(buffer)
        };
        let alpha_bind_group = alpha_buffer.as_ref().map(|buffer| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("renderer-frame-alpha-bind-group"),
                layout: &self.scene.alpha_bind_group_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer,
                        offset: 0,
                        size: std::num::NonZeroU64::new(16),
                    }),
                }],
            })
        });

        let clear = self.clear_color;
        let clear_color = wgpu::Color {
            r: clear.r as f64 / 255.0,
            g: clear.g as f64 / 255.0,
            b: clear.b as f64 / 255.0,
            a: clear.a as f64 / 255.0,
        };
        let preserve = self.clear_skip && self.target_initialized;
        let color_load = if preserve {
            wgpu::LoadOp::Load
        } else {
            wgpu::LoadOp::Clear(clear_color)
        };
        let depth_load = if preserve {
            wgpu::LoadOp::Load
        } else {
            wgpu::LoadOp::Clear(1.0)
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("renderer-frame-encoder"),
            });
        {
            let color_attachment = Some(wgpu::RenderPassColorAttachment {
                view: &self.target.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: color_load,
                    store: wgpu::StoreOp::Store,
                },
            });
            let depth_attachment = Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.target.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: depth_load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            });
            let pass_descriptor = wgpu::RenderPassDescriptor {
                label: Some("renderer-frame-pass"),
                color_attachments: &[color_attachment],
                depth_stencil_attachment: depth_attachment,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            };
            let mut pass = encoder.begin_render_pass(&pass_descriptor);
            if let Some(buffer) = &vertex_buffer {
                pass.set_vertex_buffer(0, buffer.slice(..));
                let mut current_pipeline: Option<PipelineKey> = None;
                for (index, (command, &(first, count))) in
                    self.commands.iter().zip(ranges.iter()).enumerate()
                {
                    let key = PipelineKey::from_state(command.state);
                    if current_pipeline != Some(key) {
                        pass.set_pipeline(self.scene.pipeline(key));
                        current_pipeline = Some(key);
                    }
                    pass.set_bind_group(0, command.texture.bind_group(command.filter), &[]);
                    if let Some(group) = &alpha_bind_group {
                        pass.set_bind_group(1, group, &[(index as u32) * ALPHA_UNIFORM_STRIDE]);
                    }
                    pass.set_scissor_rect(
                        command.scissor.x,
                        command.scissor.y,
                        command.scissor.width,
                        command.scissor.height,
                    );
                    pass.draw(first..first + count, 0..1);
                }
            }
        }
        self.queue.submit(Some(encoder.finish()));
        self.target_initialized = true;
        let pixels = self.target.read_pixels(&self.device, &self.queue)?;
        self.commands.clear();
        let frame = RgbaFrame::new(self.target.width, self.target.height, pixels)?;
        self.last_frame = Some(frame.clone());
        Ok(frame)
    }

    /// Return true between [`Renderer::begin_frame`] and [`Renderer::end_frame`].
    pub fn is_in_frame(&self) -> bool {
        self.in_frame
    }

    /// Borrow the most recently rendered frame, if any.
    pub fn last_frame(&self) -> Option<&RgbaFrame> {
        self.last_frame.as_ref()
    }

    /// Clone the most recently rendered frame, or return
    /// [`RendererError::NoFrameAvailable`] before the first `end_frame`.
    pub fn capture_frame(&self) -> Result<RgbaFrame, RendererError> {
        self.last_frame
            .clone()
            .ok_or(RendererError::NoFrameAvailable)
    }

    // ------------------------------------------------------------------
    // Clipping
    // ------------------------------------------------------------------

    fn full_frame_rect(&self) -> Rect {
        Rect::new(
            0.0,
            0.0,
            self.target.width as f32,
            self.target.height as f32,
        )
    }

    fn effective_clip(&self) -> Rect {
        self.clip_stack
            .last()
            .copied()
            .unwrap_or_else(|| self.full_frame_rect())
    }

    /// Replace the base clip rectangle in output-frame pixels. `None` restores
    /// the full output frame.
    pub fn set_clip_rect(&mut self, rect: Option<Rect>) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        let base = match rect {
            Some(rect) => {
                rect.validate("clip rectangle")?;
                rect
            }
            None => self.full_frame_rect(),
        };
        self.clip_stack.clear();
        self.clip_stack.push(base);
        Ok(())
    }

    /// Intersect the clip region with `rect` (output-frame pixels) and push it.
    /// Match every call with [`Renderer::pop_clip_rect`].
    pub fn push_clip_rect(&mut self, rect: Rect) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        rect.validate("clip rectangle")?;
        let current = self.effective_clip();
        self.clip_stack.push(current.intersect(rect));
        Ok(())
    }

    /// Remove the most recent [`Renderer::push_clip_rect`] or
    /// [`Renderer::push_ui_clip_rect`] entry. The base clip cannot be popped.
    pub fn pop_clip_rect(&mut self) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        if self.clip_stack.len() <= 1 {
            return Err(RendererError::FrameState(
                "pop_clip_rect called without a matching push_clip_rect".to_owned(),
            ));
        }
        self.clip_stack.pop();
        Ok(())
    }

    /// Effective clip rectangle in output-frame pixels.
    pub fn current_clip_rect(&self) -> Rect {
        self.effective_clip()
    }

    /// Replace the base clip rectangle using 640x480 canvas units.
    pub fn set_ui_clip_rect(&mut self, rect: Option<Rect>) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        let mapped = match rect {
            Some(rect) => {
                rect.validate("UI clip rectangle")?;
                Some(self.ui_to_output_rect(rect))
            }
            None => None,
        };
        self.set_clip_rect(mapped)
    }

    /// Intersect the clip region with a rectangle in 640x480 canvas units.
    pub fn push_ui_clip_rect(&mut self, rect: Rect) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        rect.validate("UI clip rectangle")?;
        let mapped = self.ui_to_output_rect(rect);
        self.push_clip_rect(mapped)
    }

    // ------------------------------------------------------------------
    // Textures
    // ------------------------------------------------------------------

    /// Create a texture from tightly packed RGBA8 pixels (`width * height * 4`
    /// bytes, top row first).
    ///
    /// # Errors
    ///
    /// Returns [`RendererError::InvalidTexture`] for zero or oversized
    /// dimensions or when `rgba.len()` does not equal `width * height * 4`.
    pub fn create_texture_rgba(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<TextureId, RendererError> {
        validate_rgba(width, height, rgba.len())?;
        let gpu = create_texture_gpu(
            &self.device,
            &self.queue,
            &self.scene.bind_group_layout,
            &self.scene.sampler_nearest,
            &self.scene.sampler_linear,
            "renderer-texture",
            width,
            height,
            rgba,
        );
        Ok(self.insert_texture(Arc::new(gpu)))
    }

    /// Replace the contents of an existing texture in place.
    ///
    /// The new data must be tightly packed RGBA8 and have the same dimensions
    /// as the existing texture. Existing handles remain valid and already
    /// recorded draws see the updated contents. This is the adapter extension
    /// used by `OverWriteTexture` refresh semantics.
    pub fn update_texture_rgba(
        &mut self,
        texture: TextureId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<(), RendererError> {
        validate_rgba(width, height, rgba.len())?;
        let gpu = self.lookup_texture(texture)?;
        if gpu.width != width || gpu.height != height {
            return Err(RendererError::InvalidTexture(format!(
                "texture {texture:?} is {}x{}, cannot update it with {}x{} data",
                gpu.width, gpu.height, width, height
            )));
        }
        gpu.update_rgba(&self.queue, rgba);
        Ok(())
    }

    /// Decode one headerless raw `.b16` page (131,072 bytes) through
    /// [`crate::data::b16`] and upload it as a 256x256 texture.
    pub fn create_texture_b16_page(
        &mut self,
        page_bytes: &[u8],
    ) -> Result<TextureId, RendererError> {
        let image = decode_b16_page(page_bytes)?;
        self.create_texture_rgba(image.width, image.height, &image.pixels)
    }

    /// Upload an already-decoded [`crate::data::b16::RawPage`] using its RGBA8
    /// conversion. Rejects pages whose pixel count does not match their
    /// dimensions.
    pub fn upload_b16_page(&mut self, page: &b16::RawPage) -> Result<TextureId, RendererError> {
        let image = raw_page_to_rgba(page)?;
        self.create_texture_rgba(image.width, image.height, &image.pixels)
    }

    /// Decode a raw `.b16` page or a `.b16` container through
    /// [`crate::data::b16`] and upload one texture per page.
    ///
    /// A raw 131,072-byte page returns one texture. A container returns one
    /// texture per payload page in page-index order. On failure, any textures
    /// created by this call are released before returning the error.
    pub fn create_textures_b16(&mut self, bytes: &[u8]) -> Result<Vec<TextureId>, RendererError> {
        let images = decode_b16_pages(bytes)?;
        let mut ids = Vec::with_capacity(images.len());
        for image in images {
            match self.create_texture_rgba(image.width, image.height, &image.pixels) {
                Ok(id) => ids.push(id),
                Err(err) => {
                    for id in ids {
                        let _ = self.release_texture(id);
                    }
                    return Err(err);
                }
            }
        }
        Ok(ids)
    }

    /// Release a texture and invalidate its handle. Existing handles become
    /// unknown; the slot can be reused for new textures with a new handle.
    pub fn release_texture(&mut self, texture: TextureId) -> Result<(), RendererError> {
        let index = texture.index as usize;
        let slot = self
            .textures
            .get_mut(index)
            .ok_or_else(|| unknown_texture_error(texture))?;
        if slot.generation != texture.generation || slot.gpu.is_none() {
            return Err(unknown_texture_error(texture));
        }
        slot.gpu = None;
        slot.generation = slot.generation.wrapping_add(1);
        self.free_texture_slots.push(texture.index);
        Ok(())
    }

    /// Return the pixel dimensions of a live texture.
    pub fn texture_size(&self, texture: TextureId) -> Result<(u32, u32), RendererError> {
        let gpu = self.lookup_texture(texture)?;
        Ok((gpu.width, gpu.height))
    }

    /// Number of live textures. The internal 1x1 white texture is not counted.
    pub fn texture_count(&self) -> usize {
        self.textures
            .iter()
            .filter(|slot| slot.gpu.is_some())
            .count()
    }

    fn insert_texture(&mut self, gpu: Arc<TextureGpu>) -> TextureId {
        if let Some(index) = self.free_texture_slots.pop() {
            let slot = &mut self.textures[index as usize];
            let generation = slot.generation;
            slot.gpu = Some(gpu);
            TextureId { index, generation }
        } else {
            let index = self.textures.len() as u32;
            self.textures.push(TextureSlot {
                generation: 0,
                gpu: Some(gpu),
            });
            TextureId {
                index,
                generation: 0,
            }
        }
    }

    fn lookup_texture(&self, texture: TextureId) -> Result<Arc<TextureGpu>, RendererError> {
        let slot = self
            .textures
            .get(texture.index as usize)
            .ok_or_else(|| unknown_texture_error(texture))?;
        if slot.generation != texture.generation {
            return Err(unknown_texture_error(texture));
        }
        slot.gpu
            .clone()
            .ok_or_else(|| unknown_texture_error(texture))
    }

    // ------------------------------------------------------------------
    // Draw recording
    // ------------------------------------------------------------------

    fn ensure_in_frame(&self) -> Result<(), RendererError> {
        if self.in_frame {
            Ok(())
        } else {
            Err(RendererError::FrameState(
                "draw state and draw calls require an open frame between begin_frame and end_frame"
                    .to_owned(),
            ))
        }
    }

    fn record_quad(
        &mut self,
        quad: &Quad,
        kind: DrawKind,
        ui_space: bool,
        state: DrawState,
    ) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        quad.dest.validate("quad destination rectangle")?;
        quad.uv.validate()?;
        if kind == DrawKind::World && (!quad.z.is_finite() || !(0.0..=1.0).contains(&quad.z)) {
            return Err(RendererError::InvalidDraw(format!(
                "world quad depth z must be finite and in 0.0..=1.0, got {}",
                quad.z
            )));
        }
        let texture = match quad.texture {
            Some(id) => self.lookup_texture(id)?,
            None => Arc::clone(&self.scene.default_texture),
        };
        if quad.dest.is_empty() {
            return Ok(());
        }
        let Some(scissor) =
            scissor_rect(self.effective_clip(), self.target.width, self.target.height)
        else {
            return Ok(());
        };
        let dest = if ui_space {
            self.ui_to_output_rect(quad.dest)
        } else {
            quad.dest
        };
        let z = if kind == DrawKind::World { quad.z } else { 0.0 };
        let vertices = quad_vertices(
            dest,
            quad.uv,
            quad.color,
            z,
            self.target.width,
            self.target.height,
        )
        .to_vec();
        self.commands.push(DrawCommand {
            state,
            scissor,
            texture,
            filter: quad.filter,
            vertices,
        });
        Ok(())
    }

    fn record_triangles(
        &mut self,
        batch: &TriangleBatch,
        state: DrawState,
    ) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        let texture = match batch.texture {
            Some(id) => self.lookup_texture(id)?,
            None => Arc::clone(&self.scene.default_texture),
        };
        if batch.vertices.is_empty() {
            return Ok(());
        }
        if batch.vertices.len() % 3 != 0 {
            return Err(RendererError::InvalidDraw(format!(
                "triangle batch has {} vertices; expected a multiple of 3",
                batch.vertices.len()
            )));
        }
        for (index, vertex) in batch.vertices.iter().enumerate() {
            if !vertex.x.is_finite() || !vertex.y.is_finite() {
                return Err(RendererError::InvalidDraw(format!(
                    "triangle vertex {index} position ({}, {}) must be finite",
                    vertex.x, vertex.y
                )));
            }
            if !vertex.z.is_finite() || !(0.0..=1.0).contains(&vertex.z) {
                return Err(RendererError::InvalidDraw(format!(
                    "triangle vertex {index} depth z must be finite and in 0.0..=1.0, got {}",
                    vertex.z
                )));
            }
            if !vertex.u.is_finite() || !vertex.v.is_finite() {
                return Err(RendererError::InvalidDraw(format!(
                    "triangle vertex {index} UV ({}, {}) must be finite",
                    vertex.u, vertex.v
                )));
            }
        }
        let Some(scissor) =
            scissor_rect(self.effective_clip(), self.target.width, self.target.height)
        else {
            return Ok(());
        };
        let width = self.target.width;
        let height = self.target.height;
        let vertices: Vec<GpuVertex> = batch
            .vertices
            .iter()
            .map(|vertex| GpuVertex {
                pos: pixel_to_ndc(vertex.x, vertex.y, width, height),
                z: vertex.z,
                uv: [vertex.u, vertex.v],
                color: vertex.color.to_f32(),
            })
            .collect();
        self.commands.push(DrawCommand {
            state,
            scissor,
            texture,
            filter: batch.filter,
            vertices,
        });
        Ok(())
    }

    /// Record a depth-tested world quad in output-frame pixels.
    pub fn draw_world_quad(&mut self, quad: &Quad) -> Result<(), RendererError> {
        self.record_quad(quad, DrawKind::World, false, DrawState::WORLD)
    }

    /// Record a depth-tested world quad with explicit blend, depth, and alpha-test state.
    pub fn draw_world_quad_with_state(
        &mut self,
        quad: &Quad,
        state: DrawState,
    ) -> Result<(), RendererError> {
        self.record_quad(quad, DrawKind::World, false, state)
    }

    /// Record a depth-tested world triangle list in output-frame pixels.
    pub fn draw_world_triangles(&mut self, batch: &TriangleBatch) -> Result<(), RendererError> {
        self.record_triangles(batch, DrawState::WORLD)
    }

    /// Record a triangle list with explicit blend, depth, and alpha-test state.
    pub fn draw_world_triangles_with_state(
        &mut self,
        batch: &TriangleBatch,
        state: DrawState,
    ) -> Result<(), RendererError> {
        self.record_triangles(batch, state)
    }

    /// Record a list of depth-tested world draws in order.
    pub fn draw_world(&mut self, draws: &[WorldDraw]) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        for draw in draws {
            match draw {
                WorldDraw::Quad(quad) => self.draw_world_quad(quad)?,
                WorldDraw::Triangles(batch) => self.draw_world_triangles(batch)?,
            }
        }
        Ok(())
    }

    /// Record a textured or solid quad in 640x480 virtual canvas units.
    ///
    /// Destinations are scaled to the output frame with `x * W / 640`,
    /// `y * H / 480`. Depth is ignored; UI draws are flat and blend over
    /// earlier draws.
    pub fn draw_ui_quad(&mut self, quad: &Quad) -> Result<(), RendererError> {
        self.record_quad(quad, DrawKind::Flat, true, DrawState::FLAT)
    }

    /// Record a canvas-authored screen quad in 640x480 virtual canvas units
    /// with explicit blend, alpha-test, and depth-test state.
    ///
    /// `dest` and clipping remain in canvas/output units respectively: the
    /// destination rectangle maps through [`Renderer::ui_to_output_rect`], while
    /// the depth value recorded is `0.0` and `state` controls depth compare/write
    /// and blending.
    pub fn draw_ui_quad_with_state(
        &mut self,
        quad: &Quad,
        state: DrawState,
    ) -> Result<(), RendererError> {
        self.record_quad(quad, DrawKind::Flat, true, state)
    }

    /// Record a list of UI quads in 640x480 canvas units, in order.
    pub fn draw_ui(&mut self, quads: &[Quad]) -> Result<(), RendererError> {
        self.ensure_in_frame()?;
        for quad in quads {
            self.draw_ui_quad(quad)?;
        }
        Ok(())
    }

    /// Record a solid UI rectangle in 640x480 canvas units.
    pub fn draw_ui_rect(&mut self, dest_canvas: Rect, color: Color) -> Result<(), RendererError> {
        self.draw_ui_quad(&Quad::solid(dest_canvas, color))
    }

    /// Record a flat, non-depth-tested quad in output-frame pixels.
    ///
    /// For a flat 2D draw authored in 640x480 canvas units that must scale with
    /// the output frame, use [`Renderer::draw_ui_quad`] or
    /// [`Renderer::draw_ui_quad_with_state`] instead.
    pub fn draw_screen_quad(&mut self, quad: &Quad) -> Result<(), RendererError> {
        self.record_quad(quad, DrawKind::Flat, false, DrawState::FLAT)
    }

    /// Record a flat screen quad in output-frame pixels with explicit draw state.
    ///
    /// `dest` remains in output pixels; only the explicit blend, alpha-test, and
    /// depth-test state apply. Use [`Renderer::draw_ui_quad_with_state`] for
    /// canvas-scaled quads.
    pub fn draw_screen_quad_with_state(
        &mut self,
        quad: &Quad,
        state: DrawState,
    ) -> Result<(), RendererError> {
        self.record_quad(quad, DrawKind::Flat, false, state)
    }

    /// Record a flat, non-depth-tested solid rectangle in output-frame pixels.
    pub fn draw_screen_rect(&mut self, dest: Rect, color: Color) -> Result<(), RendererError> {
        self.draw_screen_quad(&Quad::solid(dest, color))
    }

    // ------------------------------------------------------------------
    // Internal accessors used by the windowed presenter and unit tests
    // ------------------------------------------------------------------

    pub(crate) fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub(crate) fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub(crate) fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub(crate) fn output_view(&self) -> &wgpu::TextureView {
        &self.target.color_view
    }

    pub(crate) fn sampler_linear(&self) -> &wgpu::Sampler {
        &self.scene.sampler_linear
    }
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Renderer")
            .field("config", &self.config)
            .field("resolved_backend", &self.backend)
            .field("adapter_name", &self.adapter_name)
            .field("output_size", &self.output_size())
            .finish()
    }
}

fn unknown_texture_error(texture: TextureId) -> RendererError {
    RendererError::InvalidTexture(format!(
        "texture {texture:?} is not allocated or was released"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_config_is_rejected_before_gpu_access() {
        let err = Renderer::new(&RenderConfig::headless(0, 64)).expect_err("zero width");
        assert!(matches!(err, RendererError::InvalidConfig(_)));
        assert!(err.to_string().contains("width"));

        let err = Renderer::new(&RenderConfig::headless(MAX_DIMENSION + 1, 64))
            .expect_err("oversized width");
        assert!(matches!(err, RendererError::InvalidConfig(_)));

        let err = Renderer::new(&RenderConfig::headless(64, 0)).expect_err("zero height");
        assert!(matches!(err, RendererError::InvalidConfig(_)));
    }

    #[test]
    fn no_frame_error_is_clear() {
        let err = RendererError::NoFrameAvailable;
        assert_eq!(err.to_string(), "no rendered frame is available yet");
    }
}
