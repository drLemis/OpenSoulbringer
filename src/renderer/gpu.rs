//! Internal wgpu setup: backend selection, pipelines, textures, offscreen
//! target, and readback.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use bytemuck::{Pod, Zeroable};

use super::config::{BackendKind, BackendPreference, RendererError};
use super::types::{Color, FilterMode, Rect, UvRect, pixel_to_ndc};

pub(crate) const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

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

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(scene_texture, scene_sampler, input.uv) * input.color;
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
}

/// Pipelines, layout, samplers, and the 1x1 white fallback texture.
pub(crate) struct SceneResources {
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub sampler_nearest: wgpu::Sampler,
    pub sampler_linear: wgpu::Sampler,
    pub default_texture: Arc<TextureGpu>,
    pub pipeline_flat: wgpu::RenderPipeline,
    pub pipeline_world: wgpu::RenderPipeline,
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
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("renderer-scene-shader"),
            source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
        });

        const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x2,
            1 => Float32,
            2 => Float32x2,
            3 => Float32x4
        ];
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        };

        let create_pipeline = |label: &'static str,
                               depth_write: Option<bool>,
                               depth_compare: wgpu::CompareFunction| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(vertex_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: depth_write,
                    depth_compare: Some(depth_compare),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        // Flat UI/screen draws ignore the depth buffer but still use the same
        // depth attachment format as the render pass.
        let pipeline_flat = create_pipeline(
            "renderer-flat-pipeline",
            Some(false),
            wgpu::CompareFunction::Always,
        );
        // World draws test and write depth, with lower z values nearer.
        let pipeline_world = create_pipeline(
            "renderer-world-pipeline",
            Some(true),
            wgpu::CompareFunction::LessEqual,
        );

        Self {
            bind_group_layout,
            sampler_nearest,
            sampler_linear,
            default_texture,
            pipeline_flat,
            pipeline_world,
        }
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
    const AUTO_OTHER: [BackendKind; 1] = [BackendKind::Vulkan];
    const D3D12_ONLY: [BackendKind; 1] = [BackendKind::D3D12];
    const VULKAN_ONLY: [BackendKind; 1] = [BackendKind::Vulkan];
    match preference {
        BackendPreference::Auto => {
            if cfg!(windows) {
                &AUTO_WINDOWS
            } else {
                &AUTO_OTHER
            }
        }
        BackendPreference::D3D12 => &D3D12_ONLY,
        BackendPreference::Vulkan => &VULKAN_ONLY,
    }
}

pub(crate) fn instance_for_backend(kind: BackendKind) -> wgpu::Instance {
    let backends = match kind {
        BackendKind::D3D12 => wgpu::Backends::DX12,
        BackendKind::Vulkan => wgpu::Backends::VULKAN,
    };
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    wgpu::Instance::new(descriptor)
}

pub(crate) fn backend_kind_from_wgpu(backend: wgpu::Backend) -> Option<BackendKind> {
    match backend {
        wgpu::Backend::Dx12 => Some(BackendKind::D3D12),
        wgpu::Backend::Vulkan => Some(BackendKind::Vulkan),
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
    fn backend_order_prefers_d3d12_on_windows() {
        let order = backend_order(BackendPreference::Auto);
        if cfg!(windows) {
            assert_eq!(order[0], BackendKind::D3D12);
            assert_eq!(order[1], BackendKind::Vulkan);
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
    }
}
