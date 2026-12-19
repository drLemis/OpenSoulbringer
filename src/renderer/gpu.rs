//! Internal wgpu setup: backend selection, pipelines, textures, offscreen
//! target, and readback.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use bytemuck::{Pod, Zeroable};

use super::config::{BackendKind, BackendPreference, RendererError};
use super::types::{
    BlendState, Color, CompareFunction, DrawState, FilterMode, Rect, UvRect, pixel_to_ndc,
};

pub(crate) const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Stride between per-draw alpha-test uniform records. Matches the 256-byte
/// dynamic uniform buffer offset alignment required by D3D12 and Vulkan.
pub(crate) const ALPHA_UNIFORM_STRIDE: u32 = 256;

const SCENE_SHADER: &str = r#"
struct VertexInput {
    @location(0) pos: vec2<f32>,
    @location(1) depth: f32,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = vec4<f32>(input.pos, input.depth, 1.0);
    output.uv = input.uv;
    output.color = input.color;
    return output;
}

@group(0) @binding(0) var scene_texture: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;

struct AlphaParams {
    compare: f32,
    reference: f32,
    enabled: f32,
    _padding: f32,
}

@group(1) @binding(0) var<uniform> alpha_params: AlphaParams;

fn alpha_passes(value: f32) -> bool {
    let func = alpha_params.compare;
    let reference = alpha_params.reference;
    if (func < 0.5) { return false; }
    if (func < 1.5) { return value < reference; }
    if (func < 2.5) { return abs(value - reference) < 0.5; }
    if (func < 3.5) { return value <= reference; }
    if (func < 4.5) { return value > reference; }
    if (func < 5.5) { return abs(value - reference) >= 0.5; }
    if (func < 6.5) { return value >= reference; }
    return true;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = textureSample(scene_texture, scene_sampler, input.uv) * input.color;
    if (alpha_params.enabled > 0.5) {
        let alpha255 = sampled.a * 255.0;
        if (!alpha_passes(alpha255)) {
            discard;
        }
    }
    return sampled;
}
"#;

/// Vertex uploaded to the scene vertex buffer. Layout matches `SCENE_SHADER`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub(crate) struct GpuVertex {
    pub pos: [f32; 2],
    pub z: f32,
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// GPU texture and its two sampler bind groups.
pub(crate) struct TextureGpu {
    pub width: u32,
    pub height: u32,
    nearest: wgpu::BindGroup,
    linear: wgpu::BindGroup,
    texture: wgpu::Texture,
    // Keeps the view alive alongside the bind groups for clarity.
    _view: wgpu::TextureView,
}

impl TextureGpu {
    pub(crate) fn bind_group(&self, filter: FilterMode) -> &wgpu::BindGroup {
        match filter {
            FilterMode::Nearest => &self.nearest,
            FilterMode::Linear => &self.linear,
        }
    }

    /// Replace the full texture contents in place. The caller validates that
    /// `rgba` matches `width * height * 4` and the texture dimensions.
    pub(crate) fn update_rgba(&self, queue: &wgpu::Queue, rgba: &[u8]) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width * 4),
                rows_per_image: Some(self.height),
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// Pipeline cache key: depth and blend state only. Alpha test is driven by a
/// dynamic uniform buffer so it does not multiply the pipeline count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PipelineKey {
    pub depth_compare: CompareFunction,
    pub depth_write: bool,
    pub blend: BlendState,
}

impl PipelineKey {
    pub(crate) fn from_state(state: DrawState) -> Self {
        Self {
            depth_compare: state.depth_compare,
            depth_write: state.depth_write,
            blend: state.blend,
        }
    }
}

/// Pipelines, layouts, samplers, and the 1x1 white fallback texture.
pub(crate) struct SceneResources {
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub alpha_bind_group_layout: wgpu::BindGroupLayout,
    pub sampler_nearest: wgpu::Sampler,
    pub sampler_linear: wgpu::Sampler,
    pub default_texture: Arc<TextureGpu>,
    shader: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<PipelineKey, wgpu::RenderPipeline>,
}

impl SceneResources {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("renderer-texture-binding-layout"),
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
            ],
        });
        let alpha_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("renderer-alpha-binding-layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: std::num::NonZeroU64::new(16),
                    },
                    count: None,
                }],
            });

        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("renderer-sampler-nearest"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("renderer-sampler-linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let default_texture = Arc::new(create_texture_gpu(
            device,
            queue,
            &bind_group_layout,
            &sampler_nearest,
            &sampler_linear,
            "renderer-default-white",
            1,
            1,
            &[255, 255, 255, 255],
        ));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("renderer-scene-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout), Some(&alpha_bind_group_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("renderer-scene-shader"),
            source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
        });

        let mut resources = Self {
            bind_group_layout,
            alpha_bind_group_layout,
            sampler_nearest,
            sampler_linear,
            default_texture,
            shader,
            pipeline_layout,
            pipelines: HashMap::new(),
        };
        resources.ensure_pipeline(device, PipelineKey::from_state(DrawState::FLAT));
        resources.ensure_pipeline(device, PipelineKey::from_state(DrawState::WORLD));
        resources
    }

    pub(crate) fn ensure_pipeline(&mut self, device: &wgpu::Device, key: PipelineKey) {
        if self.pipelines.contains_key(&key) {
            return;
        }
        let attributes: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x2,
            1 => Float32,
            2 => Float32x2,
            3 => Float32x4
        ];
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("renderer-scene-pipeline"),
            layout: Some(&self.pipeline_layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(vertex_layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(key.depth_write),
                depth_compare: Some(key.depth_compare.to_wgpu()),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: TARGET_FORMAT,
                    blend: Some(key.blend.to_wgpu()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.pipelines.insert(key, pipeline);
    }

    pub(crate) fn pipeline(&self, key: PipelineKey) -> &wgpu::RenderPipeline {
        self.pipelines
            .get(&key)
            .expect("pipeline must be ensured before rendering")
    }
}

/// Upload an RGBA8 image as an `Rgba8Unorm` texture with nearest and linear
/// bind groups. The caller must validate dimensions and data length first.
pub(crate) fn create_texture_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler_nearest: &wgpu::Sampler,
    sampler_linear: &wgpu::Sampler,
    label: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> TextureGpu {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );

    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let create_binding = |label: &str, sampler: &wgpu::Sampler| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    };

    TextureGpu {
        width,
        height,
        nearest: create_binding(&format!("{label}-nearest"), sampler_nearest),
        linear: create_binding(&format!("{label}-linear"), sampler_linear),
        texture,
        _view: view,
    }
}

/// Offscreen color target, depth buffer, and readback staging buffer.
pub(crate) struct RenderTarget {
    pub width: u32,
    pub height: u32,
    pub color_texture: wgpu::Texture,
    pub color_view: wgpu::TextureView,
    pub depth_view: wgpu::TextureView,
    readback: wgpu::Buffer,
    padded_bytes_per_row: u32,
}

impl RenderTarget {
    pub(crate) fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let color_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("renderer-target-color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let color_view = color_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("renderer-target-depth"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_view = depth_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = (width * 4).div_ceil(align) * align;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("renderer-target-readback"),
            size: (padded_bytes_per_row as u64) * (height as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Self {
            width,
            height,
            color_texture,
            color_view,
            depth_view,
            readback,
            padded_bytes_per_row,
        }
    }

    /// Copy the color target to the staging buffer and return tightly packed
    /// RGBA8 rows.
    pub(crate) fn read_pixels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u8>, RendererError> {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("renderer-readback-encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.color_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));

        let slice = self.readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|err| {
                RendererError::Device(format!("device poll failed during readback: {err}"))
            })?;
        let map_result = receiver.try_recv().map_err(|_| {
            RendererError::Device("readback mapping callback did not run".to_owned())
        })?;
        map_result.map_err(|err| {
            RendererError::Device(format!("readback buffer mapping failed: {err}"))
        })?;

        let data = slice.get_mapped_range().map_err(|err| {
            RendererError::Device(format!("readback buffer access failed: {err}"))
        })?;
        let row_bytes = (self.width as usize) * 4;
        let padded_row = self.padded_bytes_per_row as usize;
        let mut pixels = Vec::with_capacity(row_bytes * (self.height as usize));
        for row in 0..self.height as usize {
            let start = row * padded_row;
            let end = start + row_bytes;
            let row_data = data.get(start..end).ok_or_else(|| {
                RendererError::Device("readback buffer was smaller than expected".to_owned())
            })?;
            pixels.extend_from_slice(row_data);
        }
        drop(data);
        self.readback.unmap();
        Ok(pixels)
    }
}

/// Six vertices for a screen-space quad, converted to normalized device
/// coordinates and wound top-left, top-right, bottom-right, bottom-left.
pub(crate) fn quad_vertices(
    dest: Rect,
    uv: UvRect,
    color: Color,
    z: f32,
    width: u32,
    height: u32,
) -> [GpuVertex; 6] {
    let color = color.to_f32();
    let vertex = |x: f32, y: f32, u: f32, v: f32| GpuVertex {
        pos: pixel_to_ndc(x, y, width, height),
        z,
        uv: [u, v],
        color,
    };
    let top_left = vertex(dest.x, dest.y, uv.u0, uv.v0);
    let top_right = vertex(dest.right(), dest.y, uv.u1, uv.v0);
    let bottom_right = vertex(dest.right(), dest.bottom(), uv.u1, uv.v1);
    let bottom_left = vertex(dest.x, dest.bottom(), uv.u0, uv.v1);
    [
        top_left,
        top_right,
        bottom_right,
        top_left,
        bottom_right,
        bottom_left,
    ]
}

pub(crate) fn backend_order(preference: BackendPreference) -> &'static [BackendKind] {
    const AUTO_WINDOWS: [BackendKind; 2] = [BackendKind::D3D12, BackendKind::Vulkan];
    const AUTO_MACOS: [BackendKind; 1] = [BackendKind::Metal];
    const AUTO_OTHER: [BackendKind; 1] = [BackendKind::Vulkan];
    const D3D12_ONLY: [BackendKind; 1] = [BackendKind::D3D12];
    const VULKAN_ONLY: [BackendKind; 1] = [BackendKind::Vulkan];
    const METAL_ONLY: [BackendKind; 1] = [BackendKind::Metal];
    match preference {
        BackendPreference::Auto => {
            if cfg!(windows) {
                &AUTO_WINDOWS
            } else if cfg!(target_os = "macos") {
                &AUTO_MACOS
            } else {
                &AUTO_OTHER
            }
        }
        BackendPreference::D3D12 => &D3D12_ONLY,
        BackendPreference::Vulkan => &VULKAN_ONLY,
        BackendPreference::Metal => &METAL_ONLY,
    }
}

/// Instance flags for a renderer backend.
///
/// The D3D12 debug/validation layer is process-global and corrupts the heap
/// when multiple devices create or destroy resources concurrently on
/// different threads (`D3D12SDKLayers.dll`). Debug builds default to enabling
/// it, which makes parallel test binaries and multi-renderer processes
/// unstable, so `VALIDATION` is removed for D3D12 while keeping wgpu's other
/// debug-build checks.
pub(crate) fn instance_flags_for_backend(kind: BackendKind) -> wgpu::InstanceFlags {
    let mut flags = wgpu::InstanceFlags::from_build_config();
    if kind == BackendKind::D3D12 {
        flags.remove(wgpu::InstanceFlags::VALIDATION | wgpu::InstanceFlags::GPU_BASED_VALIDATION);
    }
    flags
}

pub(crate) fn instance_for_backend(kind: BackendKind) -> wgpu::Instance {
    let backends = match kind {
        BackendKind::D3D12 => wgpu::Backends::DX12,
        BackendKind::Vulkan => wgpu::Backends::VULKAN,
        BackendKind::Metal => wgpu::Backends::METAL,
    };
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    descriptor.flags = instance_flags_for_backend(kind);
    wgpu::Instance::new(descriptor)
}

pub(crate) fn backend_kind_from_wgpu(backend: wgpu::Backend) -> Option<BackendKind> {
    match backend {
        wgpu::Backend::Dx12 => Some(BackendKind::D3D12),
        wgpu::Backend::Vulkan => Some(BackendKind::Vulkan),
        wgpu::Backend::Metal => Some(BackendKind::Metal),
        _ => None,
    }
}

pub(crate) fn device_descriptor() -> wgpu::DeviceDescriptor<'static> {
    wgpu::DeviceDescriptor {
        label: Some("opensoulbringer-renderer"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }
}

/// Request a device and queue from an adapter with the renderer's fixed descriptor.
pub(crate) fn create_device(
    adapter: &wgpu::Adapter,
) -> Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError> {
    block_on(adapter.request_device(&device_descriptor()))
}

/// Minimal executor for wgpu's request futures. wgpu only returns `Pending`
/// while it schedules the request, so parking the thread is enough.
pub(crate) fn block_on<F: Future>(future: F) -> F::Output {
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = Box::pin(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_vertex_layout_is_packed_without_padding() {
        assert_eq!(std::mem::size_of::<GpuVertex>(), 36);
        assert_eq!(std::mem::offset_of!(GpuVertex, pos), 0);
        assert_eq!(std::mem::offset_of!(GpuVertex, z), 8);
        assert_eq!(std::mem::offset_of!(GpuVertex, uv), 12);
        assert_eq!(std::mem::offset_of!(GpuVertex, color), 20);
    }

    #[test]
    fn quad_vertices_cover_destination_with_expected_uvs() {
        let quad = quad_vertices(
            Rect::new(0.0, 0.0, 64.0, 64.0),
            UvRect::new(0.0, 0.0, 1.0, 1.0),
            Color::WHITE,
            0.5,
            64,
            64,
        );
        assert_eq!(quad[0].pos, [-1.0, 1.0]);
        assert_eq!(quad[1].pos, [1.0, 1.0]);
        assert_eq!(quad[2].pos, [1.0, -1.0]);
        assert_eq!(quad[5].pos, [-1.0, -1.0]);
        assert_eq!(quad[0].uv, [0.0, 0.0]);
        assert_eq!(quad[2].uv, [1.0, 1.0]);
        assert!(quad.iter().all(|vertex| vertex.z == 0.5));
    }

    #[test]
    fn backend_order_uses_platform_default_then_explicit_choices() {
        let order = backend_order(BackendPreference::Auto);
        if cfg!(windows) {
            assert_eq!(order[0], BackendKind::D3D12);
            assert_eq!(order[1], BackendKind::Vulkan);
        } else if cfg!(target_os = "macos") {
            assert_eq!(order, &[BackendKind::Metal]);
        } else {
            assert_eq!(order, &[BackendKind::Vulkan]);
        }
        assert_eq!(
            backend_order(BackendPreference::D3D12),
            &[BackendKind::D3D12]
        );
        assert_eq!(
            backend_order(BackendPreference::Vulkan),
            &[BackendKind::Vulkan]
        );
        assert_eq!(
            backend_order(BackendPreference::Metal),
            &[BackendKind::Metal]
        );
    }

    #[test]
    fn d3d12_instance_flags_disable_process_global_debug_layer() {
        let dx12 = instance_flags_for_backend(BackendKind::D3D12);
        assert!(!dx12.contains(wgpu::InstanceFlags::VALIDATION));
        assert!(!dx12.contains(wgpu::InstanceFlags::GPU_BASED_VALIDATION));
        let baseline = wgpu::InstanceFlags::from_build_config();
        assert_eq!(
            dx12.contains(wgpu::InstanceFlags::DEBUG),
            baseline.contains(wgpu::InstanceFlags::DEBUG)
        );
        assert_eq!(instance_flags_for_backend(BackendKind::Vulkan), baseline);
    }
}
