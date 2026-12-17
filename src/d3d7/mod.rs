//! D3d7Lib-compatible renderer adapter.
//!
//! [`D3d7Renderer`] mirrors the engine-level behavior of the game's
//! `D3d7Lib.dll` over the wgpu [`Renderer`](crate::renderer::Renderer). It
//! provides the deferred `Add*`/`Commit*` vertex API, five bucket state
//! blocks with the game's startup seeds, texture slots 0..=255 with source
//! format conversion and in-place updates, the z-sorted order table, frame
//! lifecycle flags, and explicit error results for DLL assert stubs.
//!
//! The adapter is a Rust API. Export names use snake_case (for example
//! `RenderStateSet` -> [`D3d7Renderer::render_state_set`]). There is no C ABI
//! layer.
//!
//! # Coordinates and vertices
//!
//! `Add*` vertex memory uses the 32-byte FVF `0x1C4` layout:
//! `x, y, z, rhw: f32`, `diffuse: u32`, `specular: u32`, `u, v: f32`.
//! The game projects vertices on the CPU. The adapter treats `x` and `y` as
//! 640x480 virtual canvas units and scales them to the output frame with the
//! same mapping as [`Renderer::draw_ui_quad`](crate::renderer::Renderer::draw_ui_quad):
//! `x * W / 640`, `y * H / 480`. `z` is clamped to `0.0..=1.0` (lower is
//! nearer). `rhw` and `specular` are stored but do not change rasterization.
//!
//! `diffuse` uses D3D7 `D3DCOLOR` order `0xAARRGGBB` (bytes `B, G, R, A` in
//! memory). See [`d3dcolor_argb`] and [`color_from_d3dcolor`].
//!
//! # Headless capture
//!
//! `start_scene` begins the underlying [`Renderer`] frame.
//! `render_all_buffers` and `end_frame` flush deferred buckets and the order
//! table into that frame. `end_scene` finishes the [`Renderer`] frame, returns
//! the captured [`RgbaFrame`], and updates the present counter unless
//! `OpenMode` suppressed internal presentation.

mod error;
mod state;
mod texture;
mod types;

pub use error::D3d7Error;
pub use state::{
    BucketState, MAX_STAGES, StageState, apply_game_bucket_defaults, blend_factor, compare_function,
};
pub use types::{
    D3DCLEAR_STENCIL, D3DCLEAR_TARGET, D3DCLEAR_ZBUFFER, D3d7InitDesc, D3d7OpenDesc, D3d7Vertex,
    DEFAULT_DRAW_FLAGS, DeviceInfo, FORMAT_A1R5G5B5, FORMAT_A4R4G4B4, FORMAT_A8R8G8B8,
    FORMAT_PALETTE8, FORMAT_R5G6B5, FORMAT_RGB8, FORMAT_X1R5G5B5, FORMAT_X8R8G8B8,
    FVF_XYZRHW_DIFFUSE_SPECULAR_TEX1, GammaRamp, Palette, PrimType, SLOT_STATUS_FAILED,
    SLOT_STATUS_OK, SLOT_STATUS_PENDING, TextureDesc, TextureEndStats, TextureStats,
    color_from_d3dcolor, d3dcolor_argb, d3dcolor_from_color, d3dcolor_rgb,
};

use self::texture as texture_convert;

use crate::renderer::{
    Color, DrawState, FilterMode, MAX_DIMENSION, RenderConfig, Renderer, RgbaFrame, TextureId,
    TriangleBatch, UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH, UvRect, Vertex,
};

/// Fixed index-buffer manager size in the DLL.
pub const INDEX_CAPACITY: usize = 1500;

/// Snapshot of renderer diagnostic counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct D3d7Diagnostics {
    pub frames: u64,
    pub presents: u64,
    pub flips: u64,
    pub replayed_vertices: u64,
    pub order_entries_flushed: u64,
}

#[derive(Debug, Clone)]
struct CommittedBatch {
    material: i32,
    prim: PrimType,
    vertices: Vec<D3d7Vertex>,
    indices: Option<Vec<u16>>,
}

#[derive(Debug, Clone)]
struct BucketRuntime {
    state: BucketState,
    active: bool,
    committed: Vec<CommittedBatch>,
}

#[derive(Debug)]
struct PendingAllocation {
    bucket: usize,
    material: i32,
    prim: PrimType,
    is_indexed: bool,
    vertices: Vec<D3d7Vertex>,
    indices: Vec<u16>,
    order_z: Option<f32>,
}

#[derive(Debug, Clone)]
struct OrderEntry {
    sort_index: usize,
    sequence: u64,
    bucket: usize,
    material: i32,
    prim: PrimType,
    vertices: Vec<D3d7Vertex>,
    indices: Option<Vec<u16>>,
}

#[derive(Debug, Clone)]
struct TextureSlotRecord {
    desc: TextureDesc,
    surface_width: u32,
    surface_height: u32,
    status: u8,
    texture: Option<TextureId>,
}

#[derive(Debug, Clone)]
struct PooledVertexBuffer {
    vertices: Vec<D3d7Vertex>,
    locked: bool,
    active: bool,
}

#[derive(Debug, Clone)]
struct PooledIndexBuffer {
    indices: Vec<u16>,
    locked: bool,
    active: bool,
}

/// Opaque handle returned by `GetVertexBuffer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VertexBufferHandle(pub u32);

/// Opaque handle returned by `GetIndexBuffer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IndexBufferHandle(pub u32);

/// Engine-level D3d7Lib-compatible renderer adapter.
pub struct D3d7Renderer {
    renderer: Renderer,
    init_desc: D3d7InitDesc,
    buckets: Vec<BucketRuntime>,
    active_buckets: Vec<usize>,
    pending: Option<PendingAllocation>,
    order_entries: Vec<OrderEntry>,
    order_sequence: u64,
    clear_flags: u32,
    clear_color: u32,
    in_scene: bool,
    in_frame: bool,
    mode_open: bool,
    open_desc: D3d7OpenDesc,
    selected_device: Option<i32>,
    window_handle: Option<usize>,
    task_switch_active: Option<bool>,
    legacy_draw_flags: [bool; 2],
    gamma_ramp: Option<GammaRamp>,
    textures: Vec<Option<TextureSlotRecord>>,
    texture_creation_open: bool,
    texture_pending_slots: Vec<usize>,
    texture_stats: TextureStats,
    overwrite_count: u64,
    destroy_count: u64,
    transaction_count: u64,
    fog_config: Option<(i32, f32, f32, u32)>,
    fog_enable: bool,
    transforms: [[f32; 16]; 3],
    light_slot_count: usize,
    current_light_slot: i32,
    vertex_buffers: Vec<PooledVertexBuffer>,
    index_buffers: Vec<PooledIndexBuffer>,
    present_count: u64,
    flip_count: u64,
    last_flip_mode: Option<i32>,
    frame_counter: u64,
    replayed_vertices: u64,
    order_entries_flushed: u64,
    last_frame: Option<RgbaFrame>,
}

impl D3d7Renderer {
    /// Create a headless adapter with the rendered game startup descriptor.
    pub fn new(config: &RenderConfig) -> Result<Self, D3d7Error> {
        Self::new_with_desc(config, D3d7InitDesc::default())
    }

    /// Create a headless adapter with an explicit [`D3d7InitDesc`].
    pub fn new_with_desc(config: &RenderConfig, desc: D3d7InitDesc) -> Result<Self, D3d7Error> {
        let renderer = Renderer::new(config)?;
        Self::from_renderer(renderer, desc)
    }

    /// Wrap an existing [`Renderer`] and initialise the adapter state.
    pub fn from_renderer(renderer: Renderer, desc: D3d7InitDesc) -> Result<Self, D3d7Error> {
        let mut adapter = Self {
            renderer,
            init_desc: D3d7InitDesc::game_default(),
            buckets: Vec::new(),
            active_buckets: Vec::new(),
            pending: None,
            order_entries: Vec::new(),
            order_sequence: 0,
            clear_flags: 0,
            clear_color: 0,
            in_scene: false,
            in_frame: false,
            mode_open: false,
            open_desc: D3d7OpenDesc::default(),
            selected_device: None,
            window_handle: None,
            task_switch_active: None,
            legacy_draw_flags: [false, false],
            gamma_ramp: None,
            textures: vec![None; 256],
            texture_creation_open: false,
            texture_pending_slots: Vec::new(),
            texture_stats: TextureStats::default(),
            overwrite_count: 0,
            destroy_count: 0,
            transaction_count: 0,
            fog_config: None,
            fog_enable: false,
            transforms: [[0.0; 16]; 3],
            light_slot_count: 0,
            current_light_slot: -1,
            vertex_buffers: Vec::new(),
            index_buffers: Vec::new(),
            present_count: 0,
            flip_count: 0,
            last_flip_mode: None,
            frame_counter: 0,
            replayed_vertices: 0,
            order_entries_flushed: 0,
            last_frame: None,
        };
        adapter.initialise(desc)?;
        Ok(adapter)
    }

    /// Direct access to the wrapped renderer, for replay tools and tests.
    pub fn renderer(&self) -> &Renderer {
        &self.renderer
    }

    /// Mutable access to the wrapped renderer.
    pub fn renderer_mut(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    /// Consume the adapter and return the wrapped renderer.
    pub fn into_renderer(self) -> Renderer {
        self.renderer
    }

    /// Adapter diagnostics counters.
    pub fn diagnostics(&self) -> D3d7Diagnostics {
        D3d7Diagnostics {
            frames: self.frame_counter,
            presents: self.present_count,
            flips: self.flip_count,
            replayed_vertices: self.replayed_vertices,
            order_entries_flushed: self.order_entries_flushed,
        }
    }

    /// Most recently captured frame from `EndScene`, if any.
    pub fn last_frame(&self) -> Option<&RgbaFrame> {
        self.last_frame.as_ref()
    }

    /// Clone the most recently captured frame from `EndScene`.
    pub fn capture_frame(&self) -> Result<RgbaFrame, D3d7Error> {
        self.last_frame.clone().ok_or(D3d7Error::FrameState(
            "no frame has been captured yet".to_owned(),
        ))
    }

    // ------------------------------------------------------------------
    // Lifecycle, mode, and viewport
    // ------------------------------------------------------------------

    /// `Initialise`: validate the descriptor and allocate bucket state blocks,
    /// the order table, and vertex/index capacity metadata.
    pub fn initialise(&mut self, desc: D3d7InitDesc) -> Result<(), D3d7Error> {
        if self.in_scene || self.in_frame {
            return Err(D3d7Error::FrameState(
                "initialise cannot run during an open scene or frame".to_owned(),
            ));
        }
        if desc.bucket_count == 0 {
            return Err(D3d7Error::InvalidInit(
                "bucket_count must be greater than zero".to_owned(),
            ));
        }
        if desc.bucket_count > 256 {
            return Err(D3d7Error::InvalidInit(
                "bucket_count exceeds the adapter limit of 256".to_owned(),
            ));
        }
        if desc.order_table_z_slots == 0 {
            return Err(D3d7Error::InvalidInit(
                "order_table_z_slots must be greater than zero".to_owned(),
            ));
        }
        if desc.order_table_entries == 0 {
            return Err(D3d7Error::InvalidInit(
                "order_table_entries must be greater than zero".to_owned(),
            ));
        }
        let mut effective = desc;
        if effective.vertex_capacity == 0 {
            effective.vertex_capacity = 1500;
        }
        if effective.vertex_capacity > 4_000_000 {
            return Err(D3d7Error::InvalidInit(
                "vertex_capacity exceeds the adapter limit of 4000000".to_owned(),
            ));
        }
        self.init_desc = effective;
        self.buckets = (0..effective.bucket_count)
            .map(|bucket| {
                let mut state = BucketState::straight_alpha_seed();
                apply_game_bucket_defaults(bucket, &mut state);
                BucketRuntime {
                    state,
                    active: false,
                    committed: Vec::new(),
                }
            })
            .collect();
        self.active_buckets.clear();
        self.pending = None;
        self.order_entries.clear();
        self.order_sequence = 0;
        Ok(())
    }

    /// `OpenMode`: headless mode setup. Stores present suppression and
    /// antialias descriptor bits.
    pub fn open_mode(&mut self, desc: D3d7OpenDesc) -> Result<(), D3d7Error> {
        if self.mode_open {
            return Err(D3d7Error::InvalidArgument(
                "OpenMode called while a mode is already open".to_owned(),
            ));
        }
        self.open_desc = desc;
        self.mode_open = true;
        Ok(())
    }

    /// `CloseMode`: release texture slots and reset adapter runtime state.
    pub fn close_mode(&mut self) -> Result<(), D3d7Error> {
        if self.renderer.is_in_frame() {
            let _ = self.renderer.end_frame();
        }
        let _ = self.destroy_all_textures();
        for bucket in &mut self.buckets {
            bucket.active = false;
            bucket.committed.clear();
        }
        self.active_buckets.clear();
        self.pending = None;
        self.order_entries.clear();
        self.in_scene = false;
        self.in_frame = false;
        self.mode_open = false;
        Ok(())
    }

    /// `resize`: change the output frame size between frames.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), D3d7Error> {
        self.renderer.resize(width, height)?;
        self.last_frame = None;
        Ok(())
    }

    /// `StartScene`: open a scene and begin the wrapped renderer frame.
    pub fn start_scene(&mut self) -> Result<(), D3d7Error> {
        if self.in_scene {
            return Err(D3d7Error::SceneAlreadyOpen);
        }
        self.renderer.begin_frame()?;
        self.in_scene = true;
        self.apply_clear_config()?;
        Ok(())
    }

    /// `StartFrame`: mark a frame open. Requires an open scene.
    pub fn start_frame(&mut self) -> Result<(), D3d7Error> {
        if !self.in_scene {
            return Err(D3d7Error::NotInScene);
        }
        if self.in_frame {
            return Err(D3d7Error::FrameAlreadyOpen);
        }
        self.in_frame = true;
        Ok(())
    }

    /// `SetBufferClear`: store clear flags and D3DCOLOR. Default flags are 0,
    /// which skips the color clear.
    pub fn set_buffer_clear(&mut self, flags: u32, color: u32) -> Result<(), D3d7Error> {
        self.clear_flags = flags;
        self.clear_color = color;
        Ok(())
    }

    /// Current stored clear flags.
    pub fn clear_flags(&self) -> u32 {
        self.clear_flags
    }

    /// Current stored clear color as RGBA.
    pub fn clear_color(&self) -> Color {
        color_from_d3dcolor(self.clear_color)
    }

    /// `RenderAllBuffers`: flush deferred buckets in active first-use order,
    /// then flush the order table in ascending z order.
    pub fn render_all_buffers(&mut self) -> Result<(), D3d7Error> {
        if !self.renderer.is_in_frame() {
            return Err(D3d7Error::NotInFrame);
        }
        self.flush_deferred()
    }

    /// `EndFrame`: assert scene/frame flags, clear the frame flag, and run the
    /// same deferral flush as `RenderAllBuffers`. Does not capture or present.
    pub fn end_frame(&mut self) -> Result<(), D3d7Error> {
        if !self.in_scene {
            return Err(D3d7Error::NotInScene);
        }
        if !self.in_frame {
            return Err(D3d7Error::FrameState(
                "end_frame requires a matching start_frame".to_owned(),
            ));
        }
        if !self.renderer.is_in_frame() {
            return Err(D3d7Error::NotInFrame);
        }
        self.flush_deferred()?;
        self.in_frame = false;
        self.frame_counter = self.frame_counter.wrapping_add(1);
        Ok(())
    }

    /// `EndScene`: flush any remaining draws, finish the wrapped renderer
    /// frame, return the captured RGBA frame, and update the present boundary.
    pub fn end_scene(&mut self) -> Result<RgbaFrame, D3d7Error> {
        if !self.in_scene {
            return Err(D3d7Error::NotInScene);
        }
        if self.in_frame {
            self.end_frame()?;
        }
        if self.renderer.is_in_frame() {
            self.flush_deferred()?;
            self.apply_clear_config()?;
        }
        let frame = self.renderer.end_frame()?;
        self.in_scene = false;
        self.in_frame = false;
        if !self.open_desc.suppress_internal_present {
            self.present_count = self.present_count.wrapping_add(1);
        }
        self.last_frame = Some(frame.clone());
        Ok(frame)
    }

    /// `FlipScene`: explicit present boundary. Headless mode records the mode
    /// and counter without a display blit.
    pub fn flip_scene(&mut self, mode: i32) -> Result<(), D3d7Error> {
        self.flip_count = self.flip_count.wrapping_add(1);
        self.last_flip_mode = Some(mode);
        self.present_count = self.present_count.wrapping_add(1);
        Ok(())
    }

    /// Last `FlipScene` mode value, if `flip_scene` was called.
    pub fn last_flip_mode(&self) -> Option<i32> {
        self.last_flip_mode
    }

    /// Present counter incremented by `EndScene` (unless suppressed) and `FlipScene`.
    pub fn present_count(&self) -> u64 {
        self.present_count
    }

    fn apply_clear_config(&mut self) -> Result<(), D3d7Error> {
        if self.clear_flags & D3DCLEAR_TARGET != 0 {
            self.renderer.clear(color_from_d3dcolor(self.clear_color))?;
        } else {
            self.renderer.skip_clear()?;
        }
        Ok(())
    }

    /// `OsSetWindowHandle`: store the handle for diagnostics. Headless mode ignores it.
    pub fn os_set_window_handle(&mut self, hwnd: usize) -> Result<(), D3d7Error> {
        self.window_handle = Some(hwnd);
        Ok(())
    }

    /// Stored window handle from `OsSetWindowHandle`.
    pub fn window_handle(&self) -> Option<usize> {
        self.window_handle
    }

    /// `OsTaskSwitch`: headless no-op. Records the active flag and refreshes
    /// state through the existing GPU textures.
    pub fn os_task_switch(&mut self, active: i32) -> Result<(), D3d7Error> {
        self.task_switch_active = Some(active != 0);
        Ok(())
    }

    /// Last `OsTaskSwitch` active flag.
    pub fn task_switch_active(&self) -> Option<bool> {
        self.task_switch_active
    }

    // ------------------------------------------------------------------
    // Bucket and stage state
    // ------------------------------------------------------------------

    /// Number of configured buckets.
    pub fn bucket_count(&self) -> usize {
        self.buckets.len()
    }

    /// Borrow one bucket state block.
    pub fn bucket_state(&self, bucket: i32) -> Result<&BucketState, D3d7Error> {
        let index = self.validate_bucket(bucket)?;
        Ok(&self.buckets[index].state)
    }

    /// Borrow one stage state from a bucket.
    pub fn stage_state(&self, bucket: i32, stage: i32) -> Result<&StageState, D3d7Error> {
        let index = self.validate_bucket(bucket)?;
        if !(0..MAX_STAGES as i32).contains(&stage) {
            return Err(D3d7Error::InvalidStage(stage));
        }
        Ok(&self.buckets[index].state.stages[stage as usize])
    }

    /// Effective wgpu draw state derived from a bucket state block.
    pub fn bucket_draw_state(&self, bucket: i32) -> Result<DrawState, D3d7Error> {
        Ok(self.bucket_state(bucket)?.draw_state())
    }

    /// Effective sampler filter for a bucket's stage 0.
    pub fn bucket_filter(&self, bucket: i32) -> Result<FilterMode, D3d7Error> {
        Ok(self.bucket_state(bucket)?.filter_mode())
    }

    /// `RenderStateSet`: update a bucket state block. State IDs over 99 route
    /// to stage 0.
    pub fn render_state_set(
        &mut self,
        bucket: i32,
        state_id: u32,
        value: u32,
    ) -> Result<(), D3d7Error> {
        let index = self.validate_bucket(bucket)?;
        if state_id >= 100 {
            return self.buckets[index]
                .state
                .set_stage_state(0, state_id, value);
        }
        if state_id == 1 {
            return self.buckets[index].state.apply_seed(value);
        }
        self.buckets[index].state.set_state(state_id, value)
    }

    /// `RenderStateSetStage`: update one stage state in a bucket.
    pub fn render_state_set_stage(
        &mut self,
        bucket: i32,
        stage: i32,
        state_id: u32,
        value: u32,
    ) -> Result<(), D3d7Error> {
        let index = self.validate_bucket(bucket)?;
        self.buckets[index]
            .state
            .set_stage_state(stage, state_id, value)
    }

    /// `RenderStateValidate`: validate a bucket and its stage material slots.
    /// Returns `Ok(())` for a valid configuration, matching a passing
    /// `ValidateDevice` call (the DLL returns nonzero on failure).
    pub fn render_state_validate(
        &mut self,
        bucket: i32,
        stage_materials: &[i32],
    ) -> Result<(), D3d7Error> {
        let _ = self.validate_bucket(bucket)?;
        for &material in stage_materials {
            if material < -1 || material > 255 {
                return Err(D3d7Error::InvalidMaterial(material));
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Texture lifecycle
    // ------------------------------------------------------------------

    /// `BeginTextureCreation`: open a texture-creation transaction.
    pub fn begin_texture_creation(&mut self) -> Result<(), D3d7Error> {
        if self.texture_creation_open {
            return Err(D3d7Error::TextureCreationState(
                "BeginTextureCreation called while a transaction is already open".to_owned(),
            ));
        }
        self.texture_creation_open = true;
        self.texture_pending_slots.clear();
        Ok(())
    }

    /// `CreateTexture`: register a texture slot descriptor. Surfaces are
    /// created by [`D3d7Renderer::end_texture_creation`].
    pub fn create_texture(&mut self, slot: i32, desc: &TextureDesc) -> Result<(), D3d7Error> {
        self.create_texture_with_palette(slot, desc, None)
    }

    /// `CreateTexture` with an explicit palette override for 8-bit sources.
    pub fn create_texture_with_palette(
        &mut self,
        slot: i32,
        desc: &TextureDesc,
        palette: Option<&Palette>,
    ) -> Result<(), D3d7Error> {
        if !self.texture_creation_open {
            return Err(D3d7Error::TextureCreationState(
                "CreateTexture requires BeginTextureCreation".to_owned(),
            ));
        }
        let slot_index = validate_slot(slot)?;
        if self.textures[slot_index].is_some() {
            return Err(D3d7Error::DuplicateSlot(slot));
        }
        if !texture_convert::is_supported_source_format(desc.source_format) {
            return Err(D3d7Error::UnsupportedFormat {
                context: "source",
                code: desc.source_format,
            });
        }
        if !texture_convert::is_supported_surface_format(desc.surface_format) {
            return Err(D3d7Error::UnsupportedFormat {
                context: "surface",
                code: desc.surface_format,
            });
        }
        if desc.source_width == 0 || desc.source_height == 0 {
            return Err(D3d7Error::InvalidTextureData(format!(
                "source dimensions {}x{} must be greater than zero",
                desc.source_width, desc.source_height
            )));
        }
        if desc.source_width > MAX_DIMENSION || desc.source_height > MAX_DIMENSION {
            return Err(D3d7Error::InvalidTextureData(format!(
                "source dimensions {}x{} exceed maximum {MAX_DIMENSION}",
                desc.source_width, desc.source_height
            )));
        }
        let (surface_width, surface_height) =
            texture_convert::surface_size(desc.source_width, desc.source_height, desc.size_flags)?;
        let mut stored = desc.clone();
        if stored.palette.is_none() {
            stored.palette = palette.cloned();
        }
        if stored.palette.is_some() && palette.is_some() {
            stored.palette = palette.cloned();
        }
        self.textures[slot_index] = Some(TextureSlotRecord {
            desc: stored,
            surface_width,
            surface_height,
            status: SLOT_STATUS_PENDING,
            texture: None,
        });
        self.texture_pending_slots.push(slot_index);
        Ok(())
    }

    /// `EndTextureCreation`: create a transparent placeholder surface for each
    /// slot registered since `BeginTextureCreation` and return stats.
    pub fn end_texture_creation(&mut self) -> Result<TextureStats, D3d7Error> {
        if !self.texture_creation_open {
            return Err(D3d7Error::TextureCreationState(
                "EndTextureCreation requires BeginTextureCreation".to_owned(),
            ));
        }
        self.texture_creation_open = false;
        self.transaction_count = self.transaction_count.wrapping_add(1);
        let mut pending = std::mem::take(&mut self.texture_pending_slots);
        pending.sort_unstable();
        pending.dedup();
        let mut first_error: Option<D3d7Error> = None;
        for slot_index in pending {
            let Some(record) = self.textures[slot_index].as_ref() else {
                continue;
            };
            let width = record.surface_width;
            let height = record.surface_height;
            let byte_len = (width as usize)
                .checked_mul(height as usize)
                .and_then(|count| count.checked_mul(4))
                .ok_or_else(|| {
                    D3d7Error::InvalidTextureData("surface byte count overflow".to_owned())
                })?;
            let pixels = vec![0u8; byte_len];
            match self.renderer.create_texture_rgba(width, height, &pixels) {
                Ok(texture) => {
                    if let Some(record) = self.textures[slot_index].as_mut() {
                        record.texture = Some(texture);
                        record.status = SLOT_STATUS_OK;
                    }
                }
                Err(error) => {
                    if let Some(record) = self.textures[slot_index].as_mut() {
                        record.status = SLOT_STATUS_FAILED;
                    }
                    if first_error.is_none() {
                        first_error = Some(D3d7Error::from(error));
                    }
                }
            }
            if let Some(record) = self.textures[slot_index].as_ref() {
                self.texture_stats.slot_status[slot_index] = record.status;
            }
        }
        self.refresh_texture_stats();
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(self.texture_stats.clone())
    }

    /// `OverWriteTexture`: decode source pixels with the slot descriptor
    /// palette, resize to the surface size, and replace the GPU texture in
    /// place. `arg2` is reserved and ignored, matching the game call sites.
    pub fn overwrite_texture(
        &mut self,
        slot: i32,
        arg2: i32,
        pixels: &[u8],
    ) -> Result<(), D3d7Error> {
        let _ = arg2;
        self.overwrite_texture_inner(slot, pixels, None)
    }

    /// `OverWriteTexture` with an explicit palette override for 8-bit sources.
    pub fn overwrite_texture_with_palette(
        &mut self,
        slot: i32,
        arg2: i32,
        pixels: &[u8],
        palette: &Palette,
    ) -> Result<(), D3d7Error> {
        let _ = arg2;
        self.overwrite_texture_inner(slot, pixels, Some(palette))
    }

    fn overwrite_texture_inner(
        &mut self,
        slot: i32,
        pixels: &[u8],
        palette_override: Option<&Palette>,
    ) -> Result<(), D3d7Error> {
        let slot_index = validate_slot(slot)?;
        let record = self.textures[slot_index]
            .as_ref()
            .ok_or(D3d7Error::SlotNotCreated(slot))?;
        let texture = record.texture.ok_or(D3d7Error::TextureNotReady(slot))?;
        let desc = record.desc.clone();
        let surface_width = record.surface_width;
        let surface_height = record.surface_height;
        let decoded = texture_convert::decode_source(
            &desc,
            pixels,
            palette_override.or(desc.palette.as_ref()),
        )?;
        let resized = texture_convert::resize_nearest(
            &decoded,
            desc.source_width,
            desc.source_height,
            surface_width,
            surface_height,
        );
        let quantized = texture_convert::quantize_surface(
            &resized,
            surface_width,
            surface_height,
            desc.surface_format,
        )?;
        self.renderer
            .update_texture_rgba(texture, surface_width, surface_height, &quantized)?;
        if let Some(palette) = palette_override {
            if let Some(record) = self.textures[slot_index].as_mut() {
                record.desc.palette = Some(palette.clone());
            }
        }
        if let Some(record) = self.textures[slot_index].as_mut() {
            record.status = SLOT_STATUS_OK;
        }
        self.overwrite_count = self.overwrite_count.wrapping_add(1);
        self.refresh_texture_stats();
        Ok(())
    }

    /// `DestroyAllTextures`: release every live texture slot and reset records.
    pub fn destroy_all_textures(&mut self) -> Result<(), D3d7Error> {
        for slot in 0..self.textures.len() {
            if let Some(record) = self.textures[slot].take() {
                if let Some(texture) = record.texture {
                    let _ = self.renderer.release_texture(texture);
                }
            }
        }
        self.texture_creation_open = false;
        self.texture_pending_slots.clear();
        self.destroy_count = self.destroy_count.wrapping_add(1);
        self.refresh_texture_stats();
        Ok(())
    }

    /// `SetGlobalPalette`: no-op in the Direct3D 7 path (the same VA as
    /// `SetMaterial` in the DLL). Palette conversion happens in `OverWriteTexture`.
    pub fn set_global_palette(
        &mut self,
        _first: i32,
        _count: i32,
        _palette: Option<&Palette>,
    ) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `SetMaterial`: legacy no-op alias of `SetGlobalPalette`.
    pub fn set_material(&mut self) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// Current texture cache statistics.
    pub fn texture_stats(&self) -> TextureStats {
        let mut stats = self.texture_stats.clone();
        stats.created_slots = self
            .textures
            .iter()
            .filter(|slot| matches!(slot, Some(record) if record.texture.is_some()))
            .count();
        stats.live_slots = stats.created_slots;
        stats.failed_slots = self
            .textures
            .iter()
            .filter(|slot| matches!(slot, Some(record) if record.status == SLOT_STATUS_FAILED))
            .count();
        stats
    }

    /// Return the GPU texture handle for a slot, or `None` for an unallocated slot.
    pub fn slot_handle(&self, slot: i32) -> Result<Option<TextureId>, D3d7Error> {
        let slot_index = validate_slot(slot)?;
        Ok(self.textures[slot_index]
            .as_ref()
            .and_then(|record| record.texture))
    }

    /// Alias of [`D3d7Renderer::slot_handle`] that emphasizes the texture ID.
    pub fn slot_texture_id(&self, slot: i32) -> Result<Option<TextureId>, D3d7Error> {
        self.slot_handle(slot)
    }

    /// Return the descriptor registered for a slot, if allocated.
    pub fn slot_descriptor(&self, slot: i32) -> Result<Option<&TextureDesc>, D3d7Error> {
        let slot_index = validate_slot(slot)?;
        Ok(self.textures[slot_index]
            .as_ref()
            .map(|record| &record.desc))
    }

    /// Number of live texture slots.
    pub fn texture_count(&self) -> usize {
        self.textures
            .iter()
            .filter(|slot| matches!(slot, Some(record) if record.texture.is_some()))
            .count()
    }

    fn refresh_texture_stats(&mut self) {
        let mut status = [255u8; 256];
        for (index, slot) in self.textures.iter().enumerate() {
            if let Some(record) = slot {
                status[index] = record.status;
            }
        }
        let live = self
            .textures
            .iter()
            .filter(|slot| matches!(slot, Some(record) if record.texture.is_some()))
            .count();
        let failed = self
            .textures
            .iter()
            .filter(|slot| matches!(slot, Some(record) if record.status == SLOT_STATUS_FAILED))
            .count();
        self.texture_stats = TextureStats {
            created_slots: live,
            live_slots: live,
            failed_slots: failed,
            overwrites: self.overwrite_count,
            destroy_count: self.destroy_count,
            creation_transactions: self.transaction_count,
            slot_status: status,
        };
    }

    // ------------------------------------------------------------------
    // Deferred Add*/Commit* primitives
    // ------------------------------------------------------------------

    /// `AddTri`: reserve `3 * tri_count` vertices for a triangle list.
    pub fn add_tri(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let vertex_count = (tri_count as usize)
            .checked_mul(3)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.begin_allocation(
            bucket,
            material,
            PrimType::TriangleList,
            vertex_count,
            0,
            false,
            None,
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddTriStrip`: reserve `tri_count + 2` vertices for a triangle strip.
    pub fn add_tri_strip(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let vertex_count = (tri_count as usize)
            .checked_add(2)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.begin_allocation(
            bucket,
            material,
            PrimType::TriangleStrip,
            vertex_count,
            0,
            false,
            None,
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddLine`: reserve `2 * line_count` vertices. A `line_count` of `-1`
    /// is the game sentinel that reserves the configured vertex capacity.
    pub fn add_line(
        &mut self,
        bucket: i32,
        material: i32,
        line_count: i32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        let vertex_count = if line_count == -1 {
            self.init_desc.vertex_capacity
        } else {
            if line_count < 0 {
                return Err(D3d7Error::InvalidPrimitive(format!(
                    "line_count {line_count} must be non-negative or -1"
                )));
            }
            (line_count as usize)
                .checked_mul(2)
                .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?
        };
        self.begin_allocation(
            bucket,
            material,
            PrimType::LineList,
            vertex_count,
            0,
            false,
            None,
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddDot`: reserve `count` point vertices.
    pub fn add_dot(
        &mut self,
        bucket: i32,
        material: i32,
        count: i32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        if count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "dot count {count} must be non-negative"
            )));
        }
        self.begin_allocation(
            bucket,
            material,
            PrimType::PointList,
            count as usize,
            0,
            false,
            None,
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddPrim`: reserve `vertex_count` vertices for an explicit primitive type.
    /// The out-start pointer is omitted because the returned slice starts at offset 0.
    pub fn add_prim(
        &mut self,
        bucket: i32,
        material: i32,
        prim_type: i32,
        vertex_count: i32,
        flags: u32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        let prim = PrimType::from_i32(prim_type).ok_or_else(|| {
            D3d7Error::InvalidPrimitive(format!("unsupported primitive type {prim_type}"))
        })?;
        validate_vertex_flags(flags)?;
        if vertex_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "vertex_count {vertex_count} must be non-negative"
            )));
        }
        self.begin_allocation(
            bucket,
            material,
            prim,
            vertex_count as usize,
            0,
            false,
            None,
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddIndexedPrim`: reserve vertex and index buffers for an explicit
    /// primitive type. The returned slices start at offset 0; the DLL's
    /// out-start pointers are omitted.
    pub fn add_indexed_prim(
        &mut self,
        bucket: i32,
        material: i32,
        prim_type: i32,
        vertex_count: i32,
        index_count: i32,
        flags: u32,
    ) -> Result<(&mut [D3d7Vertex], &mut [u16]), D3d7Error> {
        let prim = PrimType::from_i32(prim_type).ok_or_else(|| {
            D3d7Error::InvalidPrimitive(format!("unsupported primitive type {prim_type}"))
        })?;
        validate_vertex_flags(flags)?;
        if vertex_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "vertex_count {vertex_count} must be non-negative"
            )));
        }
        if index_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "index_count {index_count} must be non-negative"
            )));
        }
        self.begin_allocation(
            bucket,
            material,
            prim,
            vertex_count as usize,
            index_count as usize,
            true,
            None,
        )?;
        let pending = self
            .pending
            .as_mut()
            .ok_or(D3d7Error::NoPendingAllocation)?;
        Ok((
            pending.vertices.as_mut_slice(),
            pending.indices.as_mut_slice(),
        ))
    }

    /// `CommitTri`: publish `tri_count` triangles from the pending triangle-list allocation.
    pub fn commit_tri(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            false,
            Some(PrimType::TriangleList),
            Some(false),
        )?;
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let used = (tri_count as usize)
            .checked_mul(3)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.finish_regular_commit(pending, used, None)
    }

    /// `CommitTriStrip`: publish `tri_count + 2` vertices from the pending strip allocation.
    pub fn commit_tri_strip(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            false,
            Some(PrimType::TriangleStrip),
            Some(false),
        )?;
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let used = (tri_count as usize)
            .checked_add(2)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.finish_regular_commit(pending, used, None)
    }

    /// `CommitLine`: publish `2 * line_count` vertices from the pending line-list allocation.
    pub fn commit_line(
        &mut self,
        bucket: i32,
        material: i32,
        line_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            false,
            Some(PrimType::LineList),
            Some(false),
        )?;
        if line_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "line_count {line_count} must be non-negative"
            )));
        }
        let used = (line_count as usize)
            .checked_mul(2)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.finish_regular_commit(pending, used, None)
    }

    /// `CommitDot`: publish `count` point vertices from the pending point allocation.
    pub fn commit_dot(&mut self, bucket: i32, material: i32, count: i32) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            false,
            Some(PrimType::PointList),
            Some(false),
        )?;
        if count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "dot count {count} must be non-negative"
            )));
        }
        self.finish_regular_commit(pending, count as usize, None)
    }

    /// `CommitPrim`: publish `vertex_count` vertices from a generic pending allocation.
    pub fn commit_prim(
        &mut self,
        bucket: i32,
        material: i32,
        vertex_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(bucket, material, false, None, Some(false))?;
        if vertex_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "vertex_count {vertex_count} must be non-negative"
            )));
        }
        self.finish_regular_commit(pending, vertex_count as usize, None)
    }

    /// `CommitIndexedPrim`: publish vertex and index counts from a pending indexed allocation.
    pub fn commit_indexed_prim(
        &mut self,
        bucket: i32,
        material: i32,
        vertex_count: i32,
        index_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(bucket, material, false, None, Some(true))?;
        if vertex_count < 0 || index_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "indexed counts {vertex_count}/{index_count} must be non-negative"
            )));
        }
        self.finish_regular_commit(pending, vertex_count as usize, Some(index_count as usize))
    }

    /// `DirectCommitPrim`: submit an already-filled vertex list without Add/Commit.
    ///
    /// Inferred roles: the DLL arguments `count`, `bucket`, `materialPtr`,
    /// `primType`, and descriptor pointer describe an already-locked buffer
    /// and transform/light state. This Rust method takes the bucket, material,
    /// primitive type, and vertex slice directly.
    pub fn direct_commit_prim(
        &mut self,
        bucket: i32,
        material: i32,
        prim_type: i32,
        vertices: &[D3d7Vertex],
    ) -> Result<(), D3d7Error> {
        self.validate_draw_frame()?;
        let bucket_index = self.validate_bucket(bucket)?;
        validate_material(material)?;
        let prim = PrimType::from_i32(prim_type).ok_or_else(|| {
            D3d7Error::InvalidPrimitive(format!("unsupported primitive type {prim_type}"))
        })?;
        validate_primitive_shape(prim, vertices.len(), None)?;
        if vertices.len() > self.init_desc.vertex_capacity {
            return Err(D3d7Error::VertexBufferOverflow {
                requested: vertices.len(),
                capacity: self.init_desc.vertex_capacity,
            });
        }
        if !vertices.is_empty() {
            self.buckets[bucket_index].committed.push(CommittedBatch {
                material,
                prim,
                vertices: vertices.to_vec(),
                indices: None,
            });
            self.mark_active(bucket_index);
        }
        Ok(())
    }

    /// `DirectIndexedCommitPrim`: submit an already-filled indexed primitive.
    ///
    /// Inferred roles: the DLL creates an indexed lock record in the selected
    /// bucket/material chain. This Rust method takes the vertex and index
    /// slices and validates every index before queueing.
    pub fn direct_indexed_commit_prim(
        &mut self,
        bucket: i32,
        material: i32,
        prim_type: i32,
        vertices: &[D3d7Vertex],
        indices: &[u16],
    ) -> Result<(), D3d7Error> {
        self.validate_draw_frame()?;
        let bucket_index = self.validate_bucket(bucket)?;
        validate_material(material)?;
        let prim = PrimType::from_i32(prim_type).ok_or_else(|| {
            D3d7Error::InvalidPrimitive(format!("unsupported primitive type {prim_type}"))
        })?;
        validate_primitive_shape(prim, vertices.len(), Some(indices.len()))?;
        if vertices.len() > self.init_desc.vertex_capacity {
            return Err(D3d7Error::VertexBufferOverflow {
                requested: vertices.len(),
                capacity: self.init_desc.vertex_capacity,
            });
        }
        validate_indices(indices, vertices.len())?;
        if !vertices.is_empty() && !indices.is_empty() {
            self.buckets[bucket_index].committed.push(CommittedBatch {
                material,
                prim,
                vertices: vertices.to_vec(),
                indices: Some(indices.to_vec()),
            });
            self.mark_active(bucket_index);
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Order-table Add*/Commit*
    // ------------------------------------------------------------------

    /// `AddTriToOrderTable`: reserve triangle-list vertices and a caller z key.
    pub fn add_tri_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
        z: f32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let vertex_count = (tri_count as usize)
            .checked_mul(3)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.begin_allocation(
            bucket,
            material,
            PrimType::TriangleList,
            vertex_count,
            0,
            false,
            Some(z),
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddTriStripToOrderTable`: reserve strip vertices and a caller z key.
    pub fn add_tri_strip_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
        z: f32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let vertex_count = (tri_count as usize)
            .checked_add(2)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.begin_allocation(
            bucket,
            material,
            PrimType::TriangleStrip,
            vertex_count,
            0,
            false,
            Some(z),
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddLineToOrderTable`: reserve line-list vertices and a caller z key.
    /// A `line_count` of `-1` reserves the configured vertex capacity.
    pub fn add_line_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        line_count: i32,
        z: f32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        let vertex_count = if line_count == -1 {
            self.init_desc.vertex_capacity
        } else {
            if line_count < 0 {
                return Err(D3d7Error::InvalidPrimitive(format!(
                    "line_count {line_count} must be non-negative or -1"
                )));
            }
            (line_count as usize)
                .checked_mul(2)
                .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?
        };
        self.begin_allocation(
            bucket,
            material,
            PrimType::LineList,
            vertex_count,
            0,
            false,
            Some(z),
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `AddDotToOrderTable`: reserve point vertices and a caller z key.
    pub fn add_dot_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        count: i32,
        z: f32,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        if count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "dot count {count} must be non-negative"
            )));
        }
        self.begin_allocation(
            bucket,
            material,
            PrimType::PointList,
            count as usize,
            0,
            false,
            Some(z),
        )?;
        Ok(self.pending_vertex_slice())
    }

    /// `CommitTriToOrderTable`: finalize a triangle-list entry into its z bucket.
    pub fn commit_tri_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            true,
            Some(PrimType::TriangleList),
            Some(false),
        )?;
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let used = (tri_count as usize)
            .checked_mul(3)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.finish_order_commit(pending, used, None)
    }

    /// `CommitTriStripToOrderTable`: finalize a triangle-strip order-table entry.
    pub fn commit_tri_strip_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        tri_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            true,
            Some(PrimType::TriangleStrip),
            Some(false),
        )?;
        if tri_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "tri_count {tri_count} must be non-negative"
            )));
        }
        let used = (tri_count as usize)
            .checked_add(2)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.finish_order_commit(pending, used, None)
    }

    /// `CommitLineToOrderTable`: finalize a line-list order-table entry.
    pub fn commit_line_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        line_count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            true,
            Some(PrimType::LineList),
            Some(false),
        )?;
        if line_count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "line_count {line_count} must be non-negative"
            )));
        }
        let used = (line_count as usize)
            .checked_mul(2)
            .ok_or_else(|| D3d7Error::InvalidPrimitive("vertex count overflow".to_owned()))?;
        self.finish_order_commit(pending, used, None)
    }

    /// `CommitDotToOrderTable`: finalize a point-list order-table entry.
    pub fn commit_dot_to_order_table(
        &mut self,
        bucket: i32,
        material: i32,
        count: i32,
    ) -> Result<(), D3d7Error> {
        let pending = self.take_pending(
            bucket,
            material,
            true,
            Some(PrimType::PointList),
            Some(false),
        )?;
        if count < 0 {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "dot count {count} must be non-negative"
            )));
        }
        self.finish_order_commit(pending, count as usize, None)
    }

    // ------------------------------------------------------------------
    // Diagnostics and non-game exports
    // ------------------------------------------------------------------

    /// `RenderTest`: reset-style diagnostic triangle fan with fixed colors.
    pub fn render_test(&mut self) -> Result<(), D3d7Error> {
        if !self.renderer.is_in_frame() {
            return Err(D3d7Error::NotInFrame);
        }
        let (out_width, out_height) = self.renderer.output_size();
        let canvas_points = [
            (320.0f32, 240.0f32),
            (160.04, 120.0),
            (480.0, 120.0),
            (480.0, 360.0),
            (160.0, 360.0),
        ];
        let colors = [
            d3dcolor_rgb(255, 255, 255),
            d3dcolor_rgb(220, 40, 40),
            d3dcolor_rgb(40, 220, 40),
            d3dcolor_rgb(40, 40, 220),
            d3dcolor_rgb(220, 220, 40),
        ];
        let mut converted = Vec::with_capacity(canvas_points.len());
        for (index, (x, y)) in canvas_points.iter().enumerate() {
            let (mx, my) = map_canvas_point(*x, *y, out_width, out_height);
            converted.push(Vertex::new(
                mx,
                my,
                0.0,
                0.0,
                0.0,
                color_from_d3dcolor(colors[index]),
            ));
        }
        let mut triangles = Vec::new();
        for index in 1..converted.len() - 1 {
            triangles.push(converted[0]);
            triangles.push(converted[index]);
            triangles.push(converted[index + 1]);
        }
        let state = DrawState::new(
            crate::renderer::BlendState::STRAIGHT_ALPHA,
            crate::renderer::CompareFunction::LessEqual,
            true,
            crate::renderer::AlphaTest::GREATER_ZERO,
        );
        let batch = TriangleBatch::new(None, triangles);
        self.renderer
            .draw_world_triangles_with_state(&batch, state)?;
        Ok(())
    }

    /// `ViewTexture`: draw one texture slot (1-based export argument) as a
    /// textured quad. Returns [`D3d7Error::MissingTexture`] for a missing slot.
    pub fn view_texture(
        &mut self,
        slot_1based: i32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        z_or_alpha: f32,
    ) -> Result<(), D3d7Error> {
        if !(1..=256).contains(&slot_1based) {
            return Err(D3d7Error::MissingTexture(slot_1based));
        }
        let slot = slot_1based - 1;
        let texture = self
            .slot_handle(slot)?
            .ok_or(D3d7Error::MissingTexture(slot))?;
        if !self.renderer.is_in_frame() {
            return Err(D3d7Error::NotInFrame);
        }
        if !x.is_finite()
            || !y.is_finite()
            || !w.is_finite()
            || !h.is_finite()
            || w < 0.0
            || h < 0.0
        {
            return Err(D3d7Error::InvalidArgument(
                "ViewTexture rectangle must be finite with non-negative size".to_owned(),
            ));
        }
        let z = if z_or_alpha.is_finite() {
            z_or_alpha.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let quad = crate::renderer::Quad::textured(texture, crate::renderer::Rect::new(x, y, w, h))
            .with_uv(UvRect::FULL)
            .with_z(z)
            .with_filter(FilterMode::Linear);
        let state = DrawState::new(
            crate::renderer::BlendState::STRAIGHT_ALPHA,
            crate::renderer::CompareFunction::LessEqual,
            true,
            crate::renderer::AlphaTest::GREATER_ZERO,
        );
        self.renderer.draw_ui_quad_with_state(&quad, state)?;
        Ok(())
    }

    /// `DumpScene`: assert stub in the DLL; returns an explicit stub error.
    pub fn dump_scene(&mut self) -> Result<(), D3d7Error> {
        Err(D3d7Error::stub("DumpScene", "DumpScene Api Call Missing!"))
    }

    /// `RenderLogo`: assert stub in the DLL; returns an explicit stub error.
    pub fn render_logo(&mut self) -> Result<(), D3d7Error> {
        Err(D3d7Error::stub(
            "RenderLogo",
            "RenderLogo Api Call Missing!",
        ))
    }

    /// `BufferLock`: assert stub in the DLL; returns an explicit stub error.
    pub fn buffer_lock(&mut self) -> Result<(), D3d7Error> {
        Err(D3d7Error::stub(
            "BufferLock",
            "FrameWork Function:BufferLock Api Call Missing!",
        ))
    }

    /// `BufferUnLock`: assert stub in the DLL; returns an explicit stub error.
    pub fn buffer_unlock(&mut self) -> Result<(), D3d7Error> {
        Err(D3d7Error::stub(
            "BufferUnLock",
            "FrameWork Function:BufferUnLock Api Call Missing!",
        ))
    }

    /// `GetStatusData`: assert stub in the DLL; returns an explicit stub error.
    pub fn get_status_data(&mut self) -> Result<(), D3d7Error> {
        Err(D3d7Error::stub(
            "GetStatusData",
            "FrameWork Function:GetStatusData Api Call Missing!",
        ))
    }

    /// `SetRenderTarget`: assert stub in the DLL; returns an explicit stub error.
    pub fn set_render_target(&mut self) -> Result<(), D3d7Error> {
        Err(D3d7Error::stub(
            "SetRenderTarget",
            "AddScPrim Api Call Missing!",
        ))
    }

    /// `StealthExtension`: selector 1 stores and returns an identity gamma ramp
    /// object; selectors 2 and 4 set legacy draw flags; other selectors return `None`.
    pub fn stealth_extension(&mut self, selector: i32) -> Option<&GammaRamp> {
        match selector {
            1 => {
                if self.gamma_ramp.is_none() {
                    self.gamma_ramp = Some(GammaRamp::default());
                }
                self.gamma_ramp.as_ref()
            }
            2 => {
                self.legacy_draw_flags[0] = true;
                None
            }
            4 => {
                self.legacy_draw_flags[1] = true;
                None
            }
            _ => None,
        }
    }

    /// Stored gamma ramp from `StealthExtension(1)`, if requested.
    pub fn gamma_ramp(&self) -> Option<&GammaRamp> {
        self.gamma_ramp.as_ref()
    }

    /// Legacy draw flags set by `StealthExtension(2)` and `(4)`.
    pub fn stealth_draw_flags(&self) -> [bool; 2] {
        self.legacy_draw_flags
    }

    /// `GetDllDescription`: return the identity/version/time/date string.
    pub fn get_dll_description(&self) -> String {
        "Stealth II: Type: Direct3D 7 Render Dll(C) Copyright Infogrames Interactive Ltd 1999. Version:0.9(Beta), Build:0 \nTime:14:40:20, Date:Apr 13 2000\n".to_owned()
    }

    /// `Detect`: return one adapter/mode record for the resolved backend.
    pub fn detect(&self) -> Vec<DeviceInfo> {
        let (width, height) = self.renderer.output_size();
        vec![DeviceInfo {
            adapter_name: self.renderer.adapter_name().to_owned(),
            backend: self.renderer.resolved_backend().as_str().to_owned(),
            display_mode: format!("{width}x{height}"),
        }]
    }

    /// `SelectDevice`: select a detected device index for metadata purposes.
    pub fn select_device(&mut self, index: i32) -> Result<(), D3d7Error> {
        if index < 0 {
            return Err(D3d7Error::InvalidArgument(format!(
                "device index {index} must be non-negative"
            )));
        }
        self.selected_device = Some(index);
        Ok(())
    }

    /// Currently selected device index from `SelectDevice`.
    pub fn selected_device(&self) -> Option<i32> {
        self.selected_device
    }

    // ------------------------------------------------------------------
    // Fog, transforms, and lights (stored no-ops for the CPU-projected path)
    // ------------------------------------------------------------------

    /// `SetUpFog`: store fog parameters. The wgpu renderer has no fog stage.
    pub fn set_up_fog(
        &mut self,
        fog_mode: i32,
        start: f32,
        end: f32,
        color: u32,
    ) -> Result<(), D3d7Error> {
        self.fog_config = Some((fog_mode, start, end, color));
        Ok(())
    }

    /// `SetFog`: store fog enable. The wgpu renderer has no fog stage.
    pub fn set_fog(&mut self, enable: u32) -> Result<(), D3d7Error> {
        self.fog_enable = enable != 0;
        Ok(())
    }

    /// Stored fog configuration.
    pub fn fog_config(&self) -> Option<(i32, f32, f32, u32)> {
        self.fog_config
    }

    /// Stored fog enable flag.
    pub fn fog_enabled(&self) -> bool {
        self.fog_enable
    }

    /// `SetLocalToWorldTransform`: store a model matrix. D3D7 draw flags with
    /// bit 0x20 would apply it; the game projects vertices on the CPU.
    pub fn set_local_to_world_transform(&mut self, matrix: &[f32; 16]) -> Result<(), D3d7Error> {
        self.transforms[0] = *matrix;
        Ok(())
    }

    /// `SetWorldToViewTransform`: store a view matrix.
    pub fn set_world_to_view_transform(&mut self, matrix: &[f32; 16]) -> Result<(), D3d7Error> {
        self.transforms[1] = *matrix;
        Ok(())
    }

    /// `SetViewToScreenTransform`: store a projection matrix.
    pub fn set_view_to_screen_transform(&mut self, matrix: &[f32; 16]) -> Result<(), D3d7Error> {
        self.transforms[2] = *matrix;
        Ok(())
    }

    /// Stored transform matrices: `[world, view, projection]`.
    pub fn transforms(&self) -> &[[f32; 16]; 3] {
        &self.transforms
    }

    /// `CreateLightSlot`: bookkeeping only.
    pub fn create_light_slot(&mut self) -> Result<(), D3d7Error> {
        self.light_slot_count = self.light_slot_count.saturating_add(1);
        Ok(())
    }

    /// `AddLight`: stored no-op; lighting is not applied to CPU-projected vertices.
    pub fn add_light(
        &mut self,
        _slot_id: i32,
        _light_id: i32,
        _desc: &[u8],
    ) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `SetLightState`: stored no-op.
    pub fn set_light_state(
        &mut self,
        _slot_id: i32,
        _light_id: i32,
        _state: u32,
    ) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `SetLightPosition`: stored no-op.
    pub fn set_light_position(
        &mut self,
        _slot_id: i32,
        _light_id: i32,
        _xyz: &[f32; 3],
    ) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `SetLightDirection`: stored no-op.
    pub fn set_light_direction(
        &mut self,
        _slot_id: i32,
        _light_id: i32,
        _xyz: &[f32; 3],
    ) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `SetLightColour`: stored no-op.
    pub fn set_light_colour(
        &mut self,
        _slot_id: i32,
        _light_id: i32,
        _argb: &[f32; 4],
    ) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `DestroyLight`: stored no-op.
    pub fn destroy_light(
        &mut self,
        _slot_id: i32,
        _list_id: i32,
        _light_id: i32,
    ) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `DestroyLightSlot`: stored no-op.
    pub fn destroy_light_slot(&mut self, _slot_id: i32) -> Result<(), D3d7Error> {
        Ok(())
    }

    /// `SetCurrentLights`: store the current light-slot ID.
    pub fn set_current_lights(&mut self, light_slot_id: i32) -> Result<(), D3d7Error> {
        self.current_light_slot = light_slot_id;
        Ok(())
    }

    /// Number of created light slots.
    pub fn light_slot_count(&self) -> usize {
        self.light_slot_count
    }

    /// Current light-slot ID from `SetCurrentLights`.
    pub fn current_light_slot(&self) -> i32 {
        self.current_light_slot
    }

    // ------------------------------------------------------------------
    // Vertex/index buffer pool helpers
    // ------------------------------------------------------------------

    /// `GetVertexBuffer`: acquire a pooled vertex buffer of at least
    /// `min_vertices` entries.
    pub fn get_vertex_buffer(
        &mut self,
        min_vertices: i32,
        _flags: u32,
    ) -> Result<VertexBufferHandle, D3d7Error> {
        if min_vertices < 0 {
            return Err(D3d7Error::InvalidArgument(format!(
                "min_vertices {min_vertices} must be non-negative"
            )));
        }
        let required = min_vertices as usize;
        if let Some(index) = self.vertex_buffers.iter().position(|buffer| !buffer.active) {
            let buffer = &mut self.vertex_buffers[index];
            if buffer.vertices.len() < required {
                buffer
                    .vertices
                    .resize(required, bytemuck::Zeroable::zeroed());
            }
            buffer.active = true;
            buffer.locked = false;
            return Ok(VertexBufferHandle(index as u32));
        }
        self.vertex_buffers.push(PooledVertexBuffer {
            vertices: vec![bytemuck::Zeroable::zeroed(); required],
            locked: false,
            active: true,
        });
        Ok(VertexBufferHandle((self.vertex_buffers.len() - 1) as u32))
    }

    /// `ReturnVertexBuffer`: return a pool handle to the free list.
    pub fn return_vertex_buffer(&mut self, handle: VertexBufferHandle) -> Result<(), D3d7Error> {
        let buffer = self
            .vertex_buffers
            .get_mut(handle.0 as usize)
            .ok_or_else(|| D3d7Error::InvalidArgument("unknown vertex buffer handle".to_owned()))?;
        if !buffer.active {
            return Err(D3d7Error::InvalidArgument(
                "vertex buffer handle is not active".to_owned(),
            ));
        }
        buffer.active = false;
        buffer.locked = false;
        Ok(())
    }

    /// `LockVertexBuffer`: mark a pooled vertex buffer locked.
    pub fn lock_vertex_buffer(&mut self, handle: VertexBufferHandle) -> Result<(), D3d7Error> {
        let buffer = self
            .vertex_buffers
            .get_mut(handle.0 as usize)
            .ok_or_else(|| D3d7Error::InvalidArgument("unknown vertex buffer handle".to_owned()))?;
        if !buffer.active {
            return Err(D3d7Error::InvalidArgument(
                "vertex buffer handle is not active".to_owned(),
            ));
        }
        buffer.locked = true;
        Ok(())
    }

    /// Borrow the contents of a pooled vertex buffer.
    pub fn vertex_buffer_slice(
        &mut self,
        handle: VertexBufferHandle,
    ) -> Result<&mut [D3d7Vertex], D3d7Error> {
        let buffer = self
            .vertex_buffers
            .get_mut(handle.0 as usize)
            .ok_or_else(|| D3d7Error::InvalidArgument("unknown vertex buffer handle".to_owned()))?;
        if !buffer.active {
            return Err(D3d7Error::InvalidArgument(
                "vertex buffer handle is not active".to_owned(),
            ));
        }
        Ok(buffer.vertices.as_mut_slice())
    }

    /// `UnLockVertexBuffer`: clear the locked flag.
    pub fn unlock_vertex_buffer(&mut self, handle: VertexBufferHandle) -> Result<(), D3d7Error> {
        let buffer = self
            .vertex_buffers
            .get_mut(handle.0 as usize)
            .ok_or_else(|| D3d7Error::InvalidArgument("unknown vertex buffer handle".to_owned()))?;
        if !buffer.active {
            return Err(D3d7Error::InvalidArgument(
                "vertex buffer handle is not active".to_owned(),
            ));
        }
        buffer.locked = false;
        Ok(())
    }

    /// `GetIndexBuffer`: acquire a pooled index buffer of at least
    /// `min_index_count` entries.
    pub fn get_index_buffer(
        &mut self,
        min_index_count: i32,
    ) -> Result<IndexBufferHandle, D3d7Error> {
        if min_index_count < 0 {
            return Err(D3d7Error::InvalidArgument(format!(
                "min_index_count {min_index_count} must be non-negative"
            )));
        }
        let required = min_index_count as usize;
        if let Some(index) = self.index_buffers.iter().position(|buffer| !buffer.active) {
            let buffer = &mut self.index_buffers[index];
            if buffer.indices.len() < required {
                buffer.indices.resize(required, 0);
            }
            buffer.active = true;
            buffer.locked = false;
            return Ok(IndexBufferHandle(index as u32));
        }
        self.index_buffers.push(PooledIndexBuffer {
            indices: vec![0; required],
            locked: false,
            active: true,
        });
        Ok(IndexBufferHandle((self.index_buffers.len() - 1) as u32))
    }

    /// `ReturnIndexBuffer`: return a pool handle to the free list.
    pub fn return_index_buffer(&mut self, handle: IndexBufferHandle) -> Result<(), D3d7Error> {
        let buffer = self
            .index_buffers
            .get_mut(handle.0 as usize)
            .ok_or_else(|| D3d7Error::InvalidArgument("unknown index buffer handle".to_owned()))?;
        if !buffer.active {
            return Err(D3d7Error::InvalidArgument(
                "index buffer handle is not active".to_owned(),
            ));
        }
        buffer.active = false;
        buffer.locked = false;
        Ok(())
    }

    /// Borrow the contents of a pooled index buffer.
    pub fn index_buffer_slice(
        &mut self,
        handle: IndexBufferHandle,
    ) -> Result<&mut [u16], D3d7Error> {
        let buffer = self
            .index_buffers
            .get_mut(handle.0 as usize)
            .ok_or_else(|| D3d7Error::InvalidArgument("unknown index buffer handle".to_owned()))?;
        if !buffer.active {
            return Err(D3d7Error::InvalidArgument(
                "index buffer handle is not active".to_owned(),
            ));
        }
        Ok(buffer.indices.as_mut_slice())
    }

    // ------------------------------------------------------------------
    // Internal allocation, commit, and flush logic
    // ------------------------------------------------------------------

    fn validate_bucket(&self, bucket: i32) -> Result<usize, D3d7Error> {
        if bucket < 0 || bucket as usize >= self.buckets.len() {
            return Err(D3d7Error::InvalidBucket {
                bucket,
                count: self.buckets.len(),
            });
        }
        Ok(bucket as usize)
    }

    fn validate_draw_frame(&self) -> Result<(), D3d7Error> {
        if !self.in_frame {
            return Err(D3d7Error::NotInFrame);
        }
        if !self.renderer.is_in_frame() {
            return Err(D3d7Error::NotInFrame);
        }
        Ok(())
    }

    fn mark_active(&mut self, bucket: usize) {
        if !self.buckets[bucket].active {
            self.buckets[bucket].active = true;
            self.active_buckets.push(bucket);
        }
    }

    fn begin_allocation(
        &mut self,
        bucket: i32,
        material: i32,
        prim: PrimType,
        vertex_count: usize,
        index_count: usize,
        is_indexed: bool,
        order_z: Option<f32>,
    ) -> Result<(), D3d7Error> {
        self.validate_draw_frame()?;
        let bucket_index = self.validate_bucket(bucket)?;
        validate_material(material)?;
        if self.pending.is_some() {
            return Err(D3d7Error::PendingAllocation);
        }
        if vertex_count > self.init_desc.vertex_capacity {
            return Err(D3d7Error::VertexBufferOverflow {
                requested: vertex_count,
                capacity: self.init_desc.vertex_capacity,
            });
        }
        if is_indexed && index_count > INDEX_CAPACITY {
            return Err(D3d7Error::InvalidPrimitive(format!(
                "index count {index_count} exceeds index capacity {INDEX_CAPACITY}"
            )));
        }
        if let Some(z) = order_z {
            if !z.is_finite() || !(0.0..=1.0).contains(&z) {
                return Err(D3d7Error::InvalidOrderZ(z));
            }
        }
        self.pending = Some(PendingAllocation {
            bucket: bucket_index,
            material,
            prim,
            is_indexed,
            vertices: vec![bytemuck::Zeroable::zeroed(); vertex_count],
            indices: vec![0; if is_indexed { index_count } else { 0 }],
            order_z,
        });
        if order_z.is_none() {
            self.mark_active(bucket_index);
        }
        Ok(())
    }

    fn pending_vertex_slice(&mut self) -> &mut [D3d7Vertex] {
        self.pending
            .as_mut()
            .expect("begin_allocation sets pending")
            .vertices
            .as_mut_slice()
    }

    fn take_pending(
        &mut self,
        bucket: i32,
        material: i32,
        expect_order: bool,
        expect_prim: Option<PrimType>,
        expect_indexed: Option<bool>,
    ) -> Result<PendingAllocation, D3d7Error> {
        self.validate_draw_frame()?;
        let bucket_index = self.validate_bucket(bucket)?;
        validate_material(material)?;
        let Some(pending) = self.pending.take() else {
            return Err(D3d7Error::NoPendingAllocation);
        };
        if pending.bucket != bucket_index || pending.material != material {
            return Err(D3d7Error::CommitMismatch(
                "pending allocation bucket or material differs from commit arguments".to_owned(),
            ));
        }
        if (pending.order_z.is_some()) != expect_order {
            return Err(D3d7Error::CommitMismatch(if expect_order {
                "pending allocation is not an order-table entry".to_owned()
            } else {
                "pending allocation is an order-table entry; use Commit*ToOrderTable".to_owned()
            }));
        }
        if let Some(expected) = expect_prim {
            if pending.prim != expected {
                return Err(D3d7Error::CommitMismatch(format!(
                    "pending primitive {:?} does not match commit primitive {expected:?}",
                    pending.prim
                )));
            }
        }
        if let Some(expected) = expect_indexed {
            if pending.is_indexed != expected {
                return Err(D3d7Error::CommitMismatch(
                    "pending allocation indexed flag does not match commit call".to_owned(),
                ));
            }
        }
        Ok(pending)
    }

    fn finish_regular_commit(
        &mut self,
        mut pending: PendingAllocation,
        used_vertices: usize,
        used_indices: Option<usize>,
    ) -> Result<(), D3d7Error> {
        if used_vertices > pending.vertices.len() {
            return Err(D3d7Error::CommitOverflow {
                requested: used_vertices,
                reserved: pending.vertices.len(),
            });
        }
        let used_index_count = if pending.is_indexed {
            let used = used_indices.ok_or_else(|| {
                D3d7Error::CommitMismatch("indexed commit did not supply an index count".to_owned())
            })?;
            if used > pending.indices.len() {
                return Err(D3d7Error::CommitOverflow {
                    requested: used,
                    reserved: pending.indices.len(),
                });
            }
            Some(used)
        } else {
            if used_indices.is_some() {
                return Err(D3d7Error::CommitMismatch(
                    "non-indexed commit cannot supply an index count".to_owned(),
                ));
            }
            None
        };
        validate_primitive_shape(pending.prim, used_vertices, used_index_count)?;
        pending.vertices.truncate(used_vertices);
        let indices = if let Some(used) = used_index_count {
            pending.indices.truncate(used);
            validate_indices(&pending.indices, used_vertices)?;
            Some(pending.indices)
        } else {
            None
        };
        if pending.vertices.is_empty() {
            return Ok(());
        }
        let bucket = pending.bucket;
        self.buckets[bucket].committed.push(CommittedBatch {
            material: pending.material,
            prim: pending.prim,
            vertices: pending.vertices,
            indices,
        });
        self.mark_active(bucket);
        Ok(())
    }

    fn finish_order_commit(
        &mut self,
        mut pending: PendingAllocation,
        used_vertices: usize,
        used_indices: Option<usize>,
    ) -> Result<(), D3d7Error> {
        let z = pending.order_z.ok_or_else(|| {
            D3d7Error::CommitMismatch("pending allocation has no order-table z".to_owned())
        })?;
        if used_vertices > pending.vertices.len() {
            return Err(D3d7Error::CommitOverflow {
                requested: used_vertices,
                reserved: pending.vertices.len(),
            });
        }
        let used_index_count = if pending.is_indexed {
            let used = used_indices.ok_or_else(|| {
                D3d7Error::CommitMismatch("indexed commit did not supply an index count".to_owned())
            })?;
            if used > pending.indices.len() {
                return Err(D3d7Error::CommitOverflow {
                    requested: used,
                    reserved: pending.indices.len(),
                });
            }
            Some(used)
        } else {
            None
        };
        validate_primitive_shape(pending.prim, used_vertices, used_index_count)?;
        let z_slots = self.init_desc.order_table_z_slots;
        let scaled = ((z_slots as f64) - 1.0) * (z as f64);
        let sort_index = scaled.trunc();
        if !sort_index.is_finite() || sort_index < 0.0 || sort_index >= z_slots as f64 {
            return Err(D3d7Error::InvalidOrderZ(z));
        }
        let sort_index = sort_index as usize;
        pending.vertices.truncate(used_vertices);
        let indices = if let Some(used) = used_index_count {
            pending.indices.truncate(used);
            validate_indices(&pending.indices, used_vertices)?;
            Some(pending.indices)
        } else {
            None
        };
        if pending.vertices.is_empty() {
            return Ok(());
        }
        if self.order_entries.len() >= self.init_desc.order_table_entries {
            return Err(D3d7Error::OrderTableOverflow {
                capacity: self.init_desc.order_table_entries,
            });
        }
        let sequence = self.order_sequence;
        self.order_sequence = self.order_sequence.wrapping_add(1);
        self.order_entries.push(OrderEntry {
            sort_index,
            sequence,
            bucket: pending.bucket,
            material: pending.material,
            prim: pending.prim,
            vertices: pending.vertices,
            indices,
        });
        Ok(())
    }

    fn flush_deferred(&mut self) -> Result<(), D3d7Error> {
        let active = std::mem::take(&mut self.active_buckets);
        let mut first_error: Option<D3d7Error> = None;
        for bucket_index in active {
            if bucket_index >= self.buckets.len() {
                continue;
            }
            self.buckets[bucket_index].active = false;
            let batches = std::mem::take(&mut self.buckets[bucket_index].committed);
            for batch in batches {
                if first_error.is_some() {
                    continue;
                }
                if let Err(error) = self.draw_batch(
                    bucket_index,
                    batch.material,
                    batch.prim,
                    &batch.vertices,
                    batch.indices.as_deref(),
                ) {
                    first_error = Some(error);
                }
            }
        }
        let mut entries = std::mem::take(&mut self.order_entries);
        self.order_sequence = 0;
        entries.sort_by(|left, right| {
            left.sort_index
                .cmp(&right.sort_index)
                .then(left.sequence.cmp(&right.sequence))
        });
        for entry in entries {
            if first_error.is_some() {
                continue;
            }
            if let Err(error) = self.draw_batch(
                entry.bucket,
                entry.material,
                entry.prim,
                &entry.vertices,
                entry.indices.as_deref(),
            ) {
                first_error = Some(error);
            } else {
                self.order_entries_flushed = self.order_entries_flushed.wrapping_add(1);
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        Ok(())
    }

    fn material_texture(&self, material: i32) -> Result<Option<TextureId>, D3d7Error> {
        let slot = validate_slot(material)?;
        Ok(self.textures[slot]
            .as_ref()
            .and_then(|record| record.texture))
    }

    fn draw_batch(
        &mut self,
        bucket_index: usize,
        material: i32,
        prim: PrimType,
        vertices: &[D3d7Vertex],
        indices: Option<&[u16]>,
    ) -> Result<(), D3d7Error> {
        if vertices.is_empty() {
            return Ok(());
        }
        let state = self
            .buckets
            .get(bucket_index)
            .ok_or_else(|| D3d7Error::InvalidBucket {
                bucket: bucket_index as i32,
                count: self.buckets.len(),
            })?
            .state
            .clone();
        let filter = state.filter_mode();
        let draw_state = state.draw_state();
        let texture = self.material_texture(material)?;
        let (width, height) = self.renderer.output_size();
        let render_vertices = build_renderer_vertices(prim, vertices, indices, width, height)?;
        if render_vertices.is_empty() {
            return Ok(());
        }
        self.replayed_vertices = self
            .replayed_vertices
            .wrapping_add(render_vertices.len() as u64);
        let batch = TriangleBatch::new(texture, render_vertices).with_filter(filter);
        self.renderer
            .draw_world_triangles_with_state(&batch, draw_state)?;
        Ok(())
    }
}

impl std::fmt::Debug for D3d7Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("D3d7Renderer")
            .field("buckets", &self.buckets.len())
            .field("in_scene", &self.in_scene)
            .field("in_frame", &self.in_frame)
            .field("output_size", &self.renderer.output_size())
            .field("live_textures", &self.texture_count())
            .finish()
    }
}

fn validate_slot(slot: i32) -> Result<usize, D3d7Error> {
    if !(0..=255).contains(&slot) {
        return Err(D3d7Error::InvalidSlot(slot));
    }
    Ok(slot as usize)
}

fn validate_material(material: i32) -> Result<(), D3d7Error> {
    if !(0..=255).contains(&material) {
        return Err(D3d7Error::InvalidMaterial(material));
    }
    Ok(())
}

fn validate_vertex_flags(flags: u32) -> Result<(), D3d7Error> {
    if flags != 0 && (flags & 0x3F) != (DEFAULT_DRAW_FLAGS & 0x3F) {
        return Err(D3d7Error::InvalidArgument(format!(
            "vertex flags 0x{flags:X} do not select the 32-byte FVF 0x1C4 layout"
        )));
    }
    Ok(())
}

fn validate_primitive_shape(
    prim: PrimType,
    vertex_count: usize,
    index_count: Option<usize>,
) -> Result<(), D3d7Error> {
    if let Some(count) = index_count {
        match prim {
            PrimType::PointList => {}
            PrimType::LineList => {
                if count % 2 != 0 {
                    return Err(D3d7Error::InvalidPrimitive(format!(
                        "line-list index count {count} is not a multiple of 2"
                    )));
                }
            }
            PrimType::LineStrip => {
                if count == 1 {
                    return Err(D3d7Error::InvalidPrimitive(
                        "line-strip index count 1 is invalid".to_owned(),
                    ));
                }
            }
            PrimType::TriangleList => {
                if count % 3 != 0 {
                    return Err(D3d7Error::InvalidPrimitive(format!(
                        "triangle-list index count {count} is not a multiple of 3"
                    )));
                }
            }
            PrimType::TriangleStrip | PrimType::TriangleFan => {
                if count != 0 && count < 3 {
                    return Err(D3d7Error::InvalidPrimitive(format!(
                        "triangle strip/fan index count {count} must be 0 or at least 3"
                    )));
                }
            }
        }
        let _ = vertex_count;
        return Ok(());
    }
    match prim {
        PrimType::PointList => {}
        PrimType::LineList => {
            if vertex_count % 2 != 0 {
                return Err(D3d7Error::InvalidPrimitive(format!(
                    "line-list vertex count {vertex_count} is not a multiple of 2"
                )));
            }
        }
        PrimType::LineStrip => {
            if vertex_count == 1 {
                return Err(D3d7Error::InvalidPrimitive(
                    "line-strip vertex count 1 is invalid".to_owned(),
                ));
            }
        }
        PrimType::TriangleList => {
            if vertex_count % 3 != 0 {
                return Err(D3d7Error::InvalidPrimitive(format!(
                    "triangle-list vertex count {vertex_count} is not a multiple of 3"
                )));
            }
        }
        PrimType::TriangleStrip | PrimType::TriangleFan => {
            if vertex_count != 0 && vertex_count < 3 {
                return Err(D3d7Error::InvalidPrimitive(format!(
                    "triangle strip/fan vertex count {vertex_count} must be 0 or at least 3"
                )));
            }
        }
    }
    Ok(())
}

fn validate_indices(indices: &[u16], vertex_count: usize) -> Result<(), D3d7Error> {
    for (element, &index) in indices.iter().enumerate() {
        if index as usize >= vertex_count {
            return Err(D3d7Error::IndexOutOfRange {
                index: index as usize,
                vertex_count,
                element,
            });
        }
    }
    Ok(())
}

fn map_canvas_point(x: f32, y: f32, out_width: u32, out_height: u32) -> (f32, f32) {
    (
        x * out_width as f32 / UI_CANVAS_WIDTH as f32,
        y * out_height as f32 / UI_CANVAS_HEIGHT as f32,
    )
}

#[derive(Debug, Clone, Copy)]
struct MappedVertex {
    x: f32,
    y: f32,
    z: f32,
    u: f32,
    v: f32,
    color: Color,
}

impl MappedVertex {
    fn to_renderer(self) -> Vertex {
        Vertex::new(self.x, self.y, self.z, self.u, self.v, self.color)
    }
}

fn map_vertex(
    vertex: &D3d7Vertex,
    index: usize,
    out_width: u32,
    out_height: u32,
) -> Result<MappedVertex, D3d7Error> {
    if !vertex.x.is_finite()
        || !vertex.y.is_finite()
        || !vertex.z.is_finite()
        || !vertex.u.is_finite()
        || !vertex.v.is_finite()
    {
        return Err(D3d7Error::InvalidVertexData(format!(
            "vertex {index} has a non-finite position, depth, or UV"
        )));
    }
    let (x, y) = map_canvas_point(vertex.x, vertex.y, out_width, out_height);
    Ok(MappedVertex {
        x,
        y,
        z: vertex.z.clamp(0.0, 1.0),
        u: vertex.u,
        v: vertex.v,
        color: vertex.color(),
    })
}

fn build_renderer_vertices(
    prim: PrimType,
    vertices: &[D3d7Vertex],
    indices: Option<&[u16]>,
    out_width: u32,
    out_height: u32,
) -> Result<Vec<Vertex>, D3d7Error> {
    let mut mapped = Vec::with_capacity(vertices.len());
    for (index, vertex) in vertices.iter().enumerate() {
        mapped.push(map_vertex(vertex, index, out_width, out_height)?);
    }
    let sequence: Vec<MappedVertex> = match indices {
        Some(indices) => {
            validate_indices(indices, mapped.len())?;
            indices
                .iter()
                .map(|&index| mapped[index as usize])
                .collect()
        }
        None => mapped,
    };
    let mut out: Vec<Vertex> = Vec::new();
    match prim {
        PrimType::PointList => {
            for point in &sequence {
                push_dot(&mut out, *point);
            }
        }
        PrimType::LineList => {
            for pair in sequence.chunks_exact(2) {
                push_line(&mut out, pair[0], pair[1]);
            }
        }
        PrimType::LineStrip => {
            for pair in sequence.windows(2) {
                push_line(&mut out, pair[0], pair[1]);
            }
        }
        PrimType::TriangleList => {
            for triangle in sequence.chunks_exact(3) {
                push_triangle(&mut out, triangle[0], triangle[1], triangle[2]);
            }
        }
        PrimType::TriangleStrip => {
            if sequence.len() >= 3 {
                for index in 2..sequence.len() {
                    let a = sequence[index - 2];
                    let b = sequence[index - 1];
                    let c = sequence[index];
                    if index % 2 == 0 {
                        push_triangle(&mut out, a, b, c);
                    } else {
                        push_triangle(&mut out, b, a, c);
                    }
                }
            }
        }
        PrimType::TriangleFan => {
            if sequence.len() >= 3 {
                let hub = sequence[0];
                for index in 1..sequence.len() - 1 {
                    push_triangle(&mut out, hub, sequence[index], sequence[index + 1]);
                }
            }
        }
    }
    Ok(out)
}

fn push_triangle(out: &mut Vec<Vertex>, a: MappedVertex, b: MappedVertex, c: MappedVertex) {
    out.push(a.to_renderer());
    out.push(b.to_renderer());
    out.push(c.to_renderer());
}

fn push_quad(out: &mut Vec<Vertex>, corners: [(MappedVertex, f32, f32); 4]) {
    // Corners are top-left, top-right, bottom-right, bottom-left.
    let make = |(source, x, y): (MappedVertex, f32, f32)| -> Vertex {
        Vertex::new(x, y, source.z, source.u, source.v, source.color)
    };
    let tl = make(corners[0]);
    let tr = make(corners[1]);
    let br = make(corners[2]);
    let bl = make(corners[3]);
    out.push(tl);
    out.push(tr);
    out.push(br);
    out.push(tl);
    out.push(br);
    out.push(bl);
}

fn push_dot(out: &mut Vec<Vertex>, point: MappedVertex) {
    let x0 = point.x.floor();
    let y0 = point.y.floor();
    let x1 = x0 + 1.0;
    let y1 = y0 + 1.0;
    push_quad(
        out,
        [
            (point, x0, y0),
            (point, x1, y0),
            (point, x1, y1),
            (point, x0, y1),
        ],
    );
}

fn push_line(out: &mut Vec<Vertex>, a: MappedVertex, b: MappedVertex) {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    if dx.abs() <= 1e-4 && dy.abs() <= 1e-4 {
        push_dot(out, a);
        return;
    }
    if dy.abs() <= 1e-4 {
        // Horizontal line: cover the integer row containing the y coordinate.
        let y0 = a.y.floor();
        let mut x0 = a.x.min(b.x);
        let x1 = a.x.max(b.x);
        if x1 - x0 < 1.0 {
            x0 = x0.floor();
            let x1 = x0 + 1.0;
            push_quad(
                out,
                [
                    (a, x0, y0),
                    (b, x1, y0),
                    (b, x1, y0 + 1.0),
                    (a, x0, y0 + 1.0),
                ],
            );
            return;
        }
        let (left, right) = if a.x <= b.x { (a, b) } else { (b, a) };
        push_quad(
            out,
            [
                (left, x0, y0),
                (right, x1, y0),
                (right, x1, y0 + 1.0),
                (left, x0, y0 + 1.0),
            ],
        );
        return;
    }
    if dx.abs() <= 1e-4 {
        // Vertical line: cover the integer column containing the x coordinate.
        let x0 = a.x.floor();
        let mut y0 = a.y.min(b.y);
        let y1 = a.y.max(b.y);
        if y1 - y0 < 1.0 {
            y0 = y0.floor();
            let y1 = y0 + 1.0;
            push_quad(
                out,
                [
                    (a, x0, y0),
                    (b, x0 + 1.0, y0),
                    (b, x0 + 1.0, y1),
                    (a, x0, y1),
                ],
            );
            return;
        }
        let (top, bottom) = if a.y <= b.y { (a, b) } else { (b, a) };
        push_quad(
            out,
            [
                (top, x0, y0),
                (top, x0 + 1.0, y0),
                (bottom, x0 + 1.0, y1),
                (bottom, x0, y1),
            ],
        );
        return;
    }
    let length = (dx * dx + dy * dy).sqrt();
    let nx = -dy / length * 0.5;
    let ny = dx / length * 0.5;
    push_quad(
        out,
        [
            (a, a.x + nx, a.y + ny),
            (b, b.x + nx, b.y + ny),
            (b, b.x - nx, b.y - ny),
            (a, a.x - nx, a.y - ny),
        ],
    );
}
