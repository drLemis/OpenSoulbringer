//! Value types for the D3d7Lib-compatible adapter.

use bytemuck::{Pod, Zeroable};

use crate::renderer::Color;

/// D3D7 `D3DCLEAR_TARGET` flag bit.
pub const D3DCLEAR_TARGET: u32 = 0x1;
/// D3D7 `D3DCLEAR_ZBUFFER` flag bit.
pub const D3DCLEAR_ZBUFFER: u32 = 0x2;
/// D3D7 `D3DCLEAR_STENCIL` flag bit.
pub const D3DCLEAR_STENCIL: u32 = 0x4;

/// Fixed FVF used by the deferred `Add*` exports:
/// `XYZRHW | DIFFUSE | SPECULAR | TEX1`.
pub const FVF_XYZRHW_DIFFUSE_SPECULAR_TEX1: u32 = 0x1C4;
/// FVF selection flags passed by the DLL to the vertex format helper.
pub const DEFAULT_DRAW_FLAGS: u32 = 0x49;

/// Source/surface texture format code bit flags from the DLL.
pub const FORMAT_PALETTE8: u32 = 0x1;
pub const FORMAT_A4R4G4B4: u32 = 0x2;
pub const FORMAT_A1R5G5B5: u32 = 0x4;
pub const FORMAT_X1R5G5B5: u32 = 0x8;
pub const FORMAT_R5G6B5: u32 = 0x10;
pub const FORMAT_RGB8: u32 = 0x20;
pub const FORMAT_X8R8G8B8: u32 = 0x40;
pub const FORMAT_A8R8G8B8: u32 = 0x80;

/// Build a D3D7 `D3DCOLOR` value (`0xAARRGGBB`).
pub const fn d3dcolor_argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Build an opaque D3D7 `D3DCOLOR` value.
pub const fn d3dcolor_rgb(r: u8, g: u8, b: u8) -> u32 {
    d3dcolor_argb(255, r, g, b)
}

/// Convert a `D3DCOLOR` value (`0xAARRGGBB`) to straight RGBA.
pub const fn color_from_d3dcolor(value: u32) -> Color {
    Color::rgba(
        ((value >> 16) & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        (value & 0xFF) as u8,
        ((value >> 24) & 0xFF) as u8,
    )
}

/// Convert straight RGBA to a `D3DCOLOR` value (`0xAARRGGBB`).
pub const fn d3dcolor_from_color(color: Color) -> u32 {
    d3dcolor_argb(color.a, color.r, color.g, color.b)
}

/// One 32-byte FVF `0x1C4` vertex:
/// `x, y, z, rhw: f32; diffuse, specular: u32; u, v: f32`.
///
/// The diffuse DWORD follows D3D7 `D3DCOLOR` order (`0xAARRGGBB`, which is
/// bytes `B, G, R, A` in little-endian memory). Use [`color_from_d3dcolor`]
/// or [`D3d7Vertex::color`] to decode it to straight RGBA.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct D3d7Vertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub rhw: f32,
    pub diffuse: u32,
    pub specular: u32,
    pub u: f32,
    pub v: f32,
}

impl D3d7Vertex {
    /// Size of one vertex in bytes.
    pub const SIZE: usize = 32;
    /// FVF selector for this vertex layout.
    pub const FVF: u32 = FVF_XYZRHW_DIFFUSE_SPECULAR_TEX1;

    /// Construct a vertex with `rhw = 1.0` and `specular = 0`.
    pub const fn new(x: f32, y: f32, z: f32, u: f32, v: f32, diffuse: u32) -> Self {
        Self {
            x,
            y,
            z,
            rhw: 1.0,
            diffuse,
            specular: 0,
            u,
            v,
        }
    }

    /// Construct a vertex with every field in DLL memory order.
    pub const fn new_full(
        x: f32,
        y: f32,
        z: f32,
        rhw: f32,
        diffuse: u32,
        specular: u32,
        u: f32,
        v: f32,
    ) -> Self {
        Self {
            x,
            y,
            z,
            rhw,
            diffuse,
            specular,
            u,
            v,
        }
    }

    /// Construct a solid-color vertex with `rhw = 1.0`, `specular = 0`, and UV `(0, 0)`.
    pub const fn solid(x: f32, y: f32, z: f32, diffuse: u32) -> Self {
        Self::new(x, y, z, 0.0, 0.0, diffuse)
    }

    /// Construct a vertex from a straight RGBA [`Color`].
    pub const fn from_color(x: f32, y: f32, z: f32, u: f32, v: f32, color: Color) -> Self {
        Self::new(x, y, z, u, v, d3dcolor_from_color(color))
    }

    /// Decode `diffuse` from `0xAARRGGBB` to straight RGBA.
    pub const fn color(&self) -> Color {
        color_from_d3dcolor(self.diffuse)
    }
}

/// Descriptor passed to `Initialise`.
///
/// The game passes 5 buckets, 2000 vertices per buffer, 65536 order-table z
/// slots, and a dynamic order-table entry count. A `vertex_capacity` of zero
/// selects the DLL default of 1500 vertices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct D3d7InitDesc {
    /// Number of order-table z slots (`desc +0x00`, game `0x10000`).
    pub order_table_z_slots: usize,
    /// Order-table entry capacity (`desc +0x04`).
    pub order_table_entries: usize,
    /// Number of bucket state blocks (`desc +0x08`, game 5).
    pub bucket_count: usize,
    /// Vertex buffer capacity in vertices (`desc +0x28`, game 2000).
    pub vertex_capacity: usize,
}

impl D3d7InitDesc {
    /// Descriptor with the game's startup values.
    pub const fn game_default() -> Self {
        Self {
            order_table_z_slots: 0x10000,
            order_table_entries: 0x10000,
            bucket_count: 5,
            vertex_capacity: 2000,
        }
    }

    /// Construct a descriptor with explicit sizes.
    pub const fn new(
        bucket_count: usize,
        vertex_capacity: usize,
        order_table_z_slots: usize,
        order_table_entries: usize,
    ) -> Self {
        Self {
            bucket_count,
            vertex_capacity,
            order_table_z_slots,
            order_table_entries,
        }
    }
}

impl Default for D3d7InitDesc {
    fn default() -> Self {
        Self::game_default()
    }
}

/// Descriptor passed to `OpenMode`.
///
/// Headless adapters only preserve the present-suppression flag and the
/// antialias bit for diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct D3d7OpenDesc {
    /// Descriptor bit `0x10` suppresses the present issued by `EndScene`.
    pub suppress_internal_present: bool,
    /// Descriptor bit `0x2` requests antialias state in `OpenMode`.
    pub antialias: bool,
    /// Windowed flag byte at descriptor offset `0xd`.
    pub windowed: bool,
}

/// Primitive type values used by `AddPrim`/`AddIndexedPrim`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum PrimType {
    PointList = 1,
    LineList = 2,
    LineStrip = 3,
    TriangleList = 4,
    TriangleStrip = 5,
    TriangleFan = 6,
}

impl PrimType {
    pub const fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::PointList),
            2 => Some(Self::LineList),
            3 => Some(Self::LineStrip),
            4 => Some(Self::TriangleList),
            5 => Some(Self::TriangleStrip),
            6 => Some(Self::TriangleFan),
            _ => None,
        }
    }
}

/// 256-entry RGBA8 palette used by 8-bit palette source conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub entries: [[u8; 4]; 256],
}

impl Palette {
    /// Construct a palette from 256 `[r, g, b, a]` entries.
    pub const fn from_entries(entries: [[u8; 4]; 256]) -> Self {
        Self { entries }
    }

    /// All-zero palette.
    pub const fn zero() -> Self {
        Self {
            entries: [[0, 0, 0, 0]; 256],
        }
    }

    /// Identity grayscale palette with opaque entries.
    pub fn identity() -> Self {
        let mut entries = [[0u8, 0, 0, 255]; 256];
        for (index, entry) in entries.iter_mut().enumerate() {
            let value = index as u8;
            *entry = [value, value, value, 255];
        }
        Self { entries }
    }

    /// Parse 256 tightly packed RGB triples (768 bytes). Entry alpha is 255.
    pub fn from_rgb_bytes(bytes: &[u8]) -> Result<Self, crate::d3d7::D3d7Error> {
        if bytes.len() != 256 * 3 {
            return Err(crate::d3d7::D3d7Error::InvalidTextureData(format!(
                "RGB palette expects 768 bytes, got {}",
                bytes.len()
            )));
        }
        let mut entries = [[0u8, 0, 0, 255]; 256];
        for (index, chunk) in bytes.chunks_exact(3).enumerate() {
            entries[index] = [chunk[0], chunk[1], chunk[2], 255];
        }
        Ok(Self { entries })
    }

    /// Parse 256 tightly packed RGBA quads (1024 bytes).
    pub fn from_rgba_bytes(bytes: &[u8]) -> Result<Self, crate::d3d7::D3d7Error> {
        if bytes.len() != 256 * 4 {
            return Err(crate::d3d7::D3d7Error::InvalidTextureData(format!(
                "RGBA palette expects 1024 bytes, got {}",
                bytes.len()
            )));
        }
        let mut entries = [[0u8; 4]; 256];
        for (index, chunk) in bytes.chunks_exact(4).enumerate() {
            entries[index] = [chunk[0], chunk[1], chunk[2], chunk[3]];
        }
        Ok(Self { entries })
    }

    /// Parse 256 little-endian `0x00BBGGRR` RGBQUAD DWORD entries (1024 bytes).
    pub fn from_bgrx_bytes(bytes: &[u8]) -> Result<Self, crate::d3d7::D3d7Error> {
        if bytes.len() != 256 * 4 {
            return Err(crate::d3d7::D3d7Error::InvalidTextureData(format!(
                "BGRX palette expects 1024 bytes, got {}",
                bytes.len()
            )));
        }
        let mut entries = [[0u8; 4]; 256];
        for (index, chunk) in bytes.chunks_exact(4).enumerate() {
            entries[index] = [chunk[2], chunk[1], chunk[0], 255];
        }
        Ok(Self { entries })
    }

    /// Look up one palette entry as straight RGBA.
    pub fn rgba(&self, index: u8) -> [u8; 4] {
        self.entries[index as usize]
    }
}

/// Descriptor passed to `CreateTexture`.
///
/// The layout matches the 0x3c-byte DLL descriptor. The DLL stores the palette
/// pointer at `+0x34`; this Rust descriptor stores owned palette entries there
/// instead. Use [`TextureDesc::new`] for defaults and builder methods for
/// optional fields.
#[derive(Debug, Clone, PartialEq)]
pub struct TextureDesc {
    /// Offset `+0x00` stored field (not interpreted for sizing).
    pub reserved0: u32,
    /// Source width at `+0x04`.
    pub source_width: u32,
    /// Source height at `+0x08`.
    pub source_height: u32,
    /// Source format code bits at `+0x0C`.
    pub source_format: u32,
    /// Requested surface format code bits at `+0x10`.
    pub surface_format: u32,
    /// Descriptor flags at `+0x14`: bit 0 dynamic, bit 1 opaque, bit 6 DXT1 override.
    pub flags: u32,
    /// Decoder byte at `+0x18`.
    pub decoder_byte: u8,
    /// Decoder DWORD at `+0x1C`.
    pub decoder_dword: u32,
    /// Mip source count at `+0x20`.
    pub mip_count: u32,
    /// Texture stage field at `+0x24`.
    pub texture_stage: u32,
    /// Stored field at `+0x28`.
    pub field_28: u32,
    /// Stored field at `+0x2C`.
    pub field_2c: u32,
    /// Size flags at `+0x30`: bit 0x10 force one mip, 0x20 double, 0x80 clamp to 256.
    pub size_flags: u32,
    /// Palette used by 8-bit palette sources (`+0x34` pointer in the DLL).
    pub palette: Option<Palette>,
    /// Float intensity offset at `+0x38` (record stores value + 1.0).
    pub intensity_offset: f32,
}

impl TextureDesc {
    /// Construct a descriptor with game-like defaults:
    /// `decoder_byte = 1`, `size_flags = 0x10`, `field_28 = 1`, `field_2c = 2`.
    pub const fn new(width: u32, height: u32, source_format: u32, surface_format: u32) -> Self {
        Self {
            reserved0: 0,
            source_width: width,
            source_height: height,
            source_format,
            surface_format,
            flags: 0,
            decoder_byte: 1,
            decoder_dword: 0,
            mip_count: 0,
            texture_stage: 0,
            field_28: 1,
            field_2c: 2,
            size_flags: 0x10,
            palette: None,
            intensity_offset: 0.0,
        }
    }

    /// Convenience descriptor for tightly packed RGBA8 source data.
    ///
    /// `FORMAT_A8R8G8B8` is read as bytes `R, G, B, A` by this adapter. The
    /// surface format is also `FORMAT_A8R8G8B8`, so colors are not quantized.
    pub const fn raw_rgba(width: u32, height: u32) -> Self {
        Self::new(width, height, FORMAT_A8R8G8B8, FORMAT_A8R8G8B8)
    }

    /// Convenience descriptor for an A1R5G5B5 `.b16` page (16-bit words).
    pub const fn b16_a1r5g5b5(width: u32, height: u32) -> Self {
        Self::new(width, height, FORMAT_A1R5G5B5, FORMAT_A1R5G5B5)
    }

    /// Convenience descriptor for 8-bit palette indices with an A1R5G5B5 surface.
    pub fn palette8(width: u32, height: u32, palette: Option<Palette>) -> Self {
        let mut desc = Self::new(width, height, FORMAT_PALETTE8, FORMAT_A1R5G5B5);
        desc.palette = palette;
        desc
    }

    pub fn with_flags(mut self, flags: u32) -> Self {
        self.flags = flags;
        self
    }

    pub fn with_size_flags(mut self, size_flags: u32) -> Self {
        self.size_flags = size_flags;
        self
    }

    pub fn with_mip_count(mut self, mip_count: u32) -> Self {
        self.mip_count = mip_count;
        self
    }

    pub fn with_palette(mut self, palette: Palette) -> Self {
        self.palette = Some(palette);
        self
    }

    pub fn with_palette_opt(mut self, palette: Option<Palette>) -> Self {
        self.palette = palette;
        self
    }

    pub fn with_intensity_offset(mut self, offset: f32) -> Self {
        self.intensity_offset = offset;
        self
    }
}

/// Per-slot status values in [`TextureStats::slot_status`].
pub const SLOT_STATUS_OK: u8 = 0;
/// Slot creation failed.
pub const SLOT_STATUS_FAILED: u8 = 1;
/// Slot record exists but no surface was created yet.
pub const SLOT_STATUS_PENDING: u8 = 2;

/// Texture cache statistics reported by `EndTextureCreation` and queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureStats {
    /// Number of texture slots created by the last `EndTextureCreation` call.
    pub created_slots: usize,
    /// Number of slots that currently own a live GPU texture.
    pub live_slots: usize,
    /// Number of slots whose surface creation failed.
    pub failed_slots: usize,
    /// Number of `OverWriteTexture` calls that refreshed a live slot.
    pub overwrites: u64,
    /// Number of `DestroyAllTextures` calls.
    pub destroy_count: u64,
    /// Number of completed `BeginTextureCreation`/`EndTextureCreation` transactions.
    pub creation_transactions: u64,
    /// Per-slot status flags (`0` ok, `1` failed, `2` pending).
    pub slot_status: [u8; 256],
}

impl Default for TextureStats {
    fn default() -> Self {
        Self {
            created_slots: 0,
            live_slots: 0,
            failed_slots: 0,
            overwrites: 0,
            destroy_count: 0,
            creation_transactions: 0,
            slot_status: [255; 256],
        }
    }
}

/// Alias matching the `EndTextureCreation` out-buffer name in the DLL notes.
pub type TextureEndStats = TextureStats;

/// Gamma ramp returned by `StealthExtension(1)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GammaRamp {
    pub red: [u16; 256],
    pub green: [u16; 256],
    pub blue: [u16; 256],
}

impl Default for GammaRamp {
    fn default() -> Self {
        let mut ramp = Self {
            red: [0; 256],
            green: [0; 256],
            blue: [0; 256],
        };
        for index in 0..256 {
            let value = (index as u16) * 257;
            ramp.red[index] = value;
            ramp.green[index] = value;
            ramp.blue[index] = value;
        }
        ramp
    }
}

/// One adapter/mode record returned by the metadata `Detect` helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub adapter_name: String,
    pub backend: String,
    pub display_mode: String,
}
