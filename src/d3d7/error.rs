//! Error type for the D3d7Lib-compatible adapter.

use std::fmt;

use crate::renderer::RendererError;

/// Error returned by adapter lifecycle, state, texture, and draw operations.
///
/// Adapter methods return `Result` values instead of raising asserts or
/// panicking. A call that reaches an assert stub in the DLL returns
/// [`D3d7Error::StubAssert`].
#[derive(Debug, Clone, PartialEq)]
pub enum D3d7Error {
    /// The underlying wgpu renderer rejected an operation.
    Renderer(RendererError),
    /// `Initialise` received an invalid descriptor.
    InvalidInit(String),
    /// A general argument was outside its accepted range.
    InvalidArgument(String),
    /// The frame/scene lifecycle order is wrong.
    FrameState(String),
    /// `start_scene` was called while a scene is already open.
    SceneAlreadyOpen,
    /// `start_frame` was called while a frame is already open.
    FrameAlreadyOpen,
    /// A frame or scene operation requires an open scene.
    NotInScene,
    /// A deferred draw or commit requires an open frame between `start_frame` and `end_frame`.
    NotInFrame,
    /// A draw or state call named a bucket outside `0..bucket_count`.
    InvalidBucket { bucket: i32, count: usize },
    /// A material/texture argument was outside `0..=255`.
    InvalidMaterial(i32),
    /// A texture slot was outside `0..=255`.
    InvalidSlot(i32),
    /// A texture stage was outside `0..=7`.
    InvalidStage(i32),
    /// `RenderStateSet` received an unsupported state ID.
    InvalidStateId { state_id: u32 },
    /// `RenderStateSet` received a value outside the range of that state ID.
    InvalidStateValue { state_id: u32, value: u32 },
    /// `RenderStateSetStage` received an unsupported stage state ID.
    InvalidStageStateId { state_id: u32 },
    /// `RenderStateSetStage` received a value outside the range of that state ID.
    InvalidStageStateValue { state_id: u32, value: u32 },
    /// A source or surface texture format code is not supported by this adapter.
    UnsupportedFormat { context: &'static str, code: u32 },
    /// An 8-bit palette source format needs a palette and none was supplied.
    MissingPalette,
    /// Pixel data length, dimensions, or palette bytes are invalid.
    InvalidTextureData(String),
    /// A texture-creation call occurred outside the Begin/End transaction or in the wrong order.
    TextureCreationState(String),
    /// The slot has no texture allocated or was destroyed.
    SlotNotCreated(i32),
    /// `CreateTexture` tried to allocate a slot that is already in use.
    DuplicateSlot(i32),
    /// The slot exists but has no GPU texture yet or failed surface creation.
    TextureNotReady(i32),
    /// An `Add*` call occurred while another deferred allocation is not committed.
    PendingAllocation,
    /// A `Commit*` call occurred without a matching `Add*`.
    NoPendingAllocation,
    /// A `Commit*` call did not match the pending allocation's bucket, material, kind, or count.
    CommitMismatch(String),
    /// A requested deferred vertex allocation exceeds the configured vertex capacity.
    VertexBufferOverflow { requested: usize, capacity: usize },
    /// A commit count exceeds the number of vertices or indices reserved by `Add*`.
    CommitOverflow { requested: usize, reserved: usize },
    /// An indexed primitive named an index outside the committed vertex array.
    IndexOutOfRange {
        index: usize,
        vertex_count: usize,
        element: usize,
    },
    /// A primitive type, primitive vertex count, or index count is invalid.
    InvalidPrimitive(String),
    /// An order-table z value is not finite or is outside `0.0..=1.0`.
    InvalidOrderZ(f32),
    /// The committed order table would exceed its configured entry capacity.
    OrderTableOverflow { capacity: usize },
    /// A vertex coordinate, depth, UV, or color input is not finite.
    InvalidVertexData(String),
    /// The export is an assert stub in the DLL and was reached.
    StubAssert {
        export: &'static str,
        message: &'static str,
    },
    /// `ViewTexture` named a slot with no live texture.
    MissingTexture(i32),
}

impl D3d7Error {
    pub(crate) fn stub(export: &'static str, message: &'static str) -> Self {
        Self::StubAssert { export, message }
    }
}

impl fmt::Display for D3d7Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Renderer(error) => write!(f, "renderer error: {error}"),
            Self::InvalidInit(message) => {
                write!(f, "invalid D3d7 initialise descriptor: {message}")
            }
            Self::InvalidArgument(message) => write!(f, "invalid argument: {message}"),
            Self::FrameState(message) => write!(f, "invalid frame or scene state: {message}"),
            Self::SceneAlreadyOpen => write!(f, "start_scene requires a closed scene"),
            Self::FrameAlreadyOpen => write!(f, "start_frame requires no open frame"),
            Self::NotInScene => write!(f, "operation requires an open scene"),
            Self::NotInFrame => write!(f, "operation requires an open frame"),
            Self::InvalidBucket { bucket, count } => {
                write!(f, "bucket {bucket} is outside 0..{count}")
            }
            Self::InvalidMaterial(material) => {
                write!(f, "material {material} is outside 0..=255")
            }
            Self::InvalidSlot(slot) => write!(f, "texture slot {slot} is outside 0..=255"),
            Self::InvalidStage(stage) => write!(f, "texture stage {stage} is outside 0..=7"),
            Self::InvalidStateId { state_id } => {
                write!(f, "unsupported render state ID {state_id}")
            }
            Self::InvalidStateValue { state_id, value } => {
                write!(f, "value {value} is invalid for render state ID {state_id}")
            }
            Self::InvalidStageStateId { state_id } => {
                write!(f, "unsupported stage state ID {state_id}")
            }
            Self::InvalidStageStateValue { state_id, value } => {
                write!(f, "value {value} is invalid for stage state ID {state_id}")
            }
            Self::UnsupportedFormat { context, code } => {
                write!(f, "unsupported {context} format code 0x{code:X}")
            }
            Self::MissingPalette => {
                write!(f, "8-bit palette source format requires a palette")
            }
            Self::InvalidTextureData(message) => write!(f, "invalid texture data: {message}"),
            Self::TextureCreationState(message) => {
                write!(f, "invalid texture creation state: {message}")
            }
            Self::SlotNotCreated(slot) => write!(f, "texture slot {slot} is not created"),
            Self::DuplicateSlot(slot) => write!(f, "texture slot {slot} is already created"),
            Self::TextureNotReady(slot) => write!(f, "texture slot {slot} is not ready"),
            Self::PendingAllocation => {
                write!(f, "a deferred Add allocation is already pending commit")
            }
            Self::NoPendingAllocation => {
                write!(f, "Commit requires a matching pending Add allocation")
            }
            Self::CommitMismatch(message) => write!(f, "commit mismatch: {message}"),
            Self::VertexBufferOverflow {
                requested,
                capacity,
            } => write!(
                f,
                "vertex buffer overflow: requested {requested} vertices, capacity {capacity}"
            ),
            Self::CommitOverflow {
                requested,
                reserved,
            } => write!(
                f,
                "vertex buffer overflow: commit uses {requested} vertices, Add reserved {reserved}"
            ),
            Self::IndexOutOfRange {
                index,
                vertex_count,
                element,
            } => write!(
                f,
                "index {index} at element {element} is outside vertex count {vertex_count}"
            ),
            Self::InvalidPrimitive(message) => write!(f, "invalid primitive: {message}"),
            Self::InvalidOrderZ(z) => {
                write!(f, "order-table z {z} is not finite or is outside 0..=1")
            }
            Self::OrderTableOverflow { capacity } => {
                write!(f, "order table entry capacity {capacity} is full")
            }
            Self::InvalidVertexData(message) => write!(f, "invalid vertex data: {message}"),
            Self::StubAssert { export, message } => {
                write!(f, "assert stub reached: {export}: {message}")
            }
            Self::MissingTexture(slot) => {
                write!(f, "texture slot {slot} has no live texture")
            }
        }
    }
}

impl std::error::Error for D3d7Error {}

impl From<RendererError> for D3d7Error {
    fn from(error: RendererError) -> Self {
        Self::Renderer(error)
    }
}
