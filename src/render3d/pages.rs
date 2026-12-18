//! `data/tpageNN.bin` 8-bit pages and `data/RPG.PAL` decoding.
//!
//! The palette loader `0x00511c60` multiplies each 6-bit `RPG.PAL` component by
//! `4.0`, clamps at `256`, converts each channel to 5 bits (`>> 3`), and sets
//! bit 15 (`A1R5G5B5`, all indices opaque). The GPU expands 5-bit channels by
//! bit replication. Raw `.bin` rows are top-down and upload row-for-row so
//! D3D7 `v = 0` samples file row 0. `flip_v` exists only for calibration
//! probes; the retail path (`TerrainRenderOptions::default`) does not flip.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::renderer::{Renderer, RendererError, TextureId};

use super::Render3dError;

/// Width of one `tpageNN.bin` page.
pub const PAGE_WIDTH: u32 = 256;
/// Height of one `tpageNN.bin` page.
pub const PAGE_HEIGHT: u32 = 256;
/// Raw `.bin` page length in bytes.
pub const PAGE_BYTES: usize = 65_536;
/// `RPG.PAL` length in bytes (`256 * 3`).
pub const PALETTE_BYTES: usize = 768;

/// Decoded 256-entry palette from `data/RPG.PAL`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    /// 256 RGBA8 colors after 6-bit to A1R5G5B5 and 5-to-8-bit expansion.
    pub entries: [[u8; 4]; 256],
}

impl Palette {
    /// Parse a 768-byte `RPG.PAL` buffer.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != PALETTE_BYTES {
            return Err(format!(
                "RPG.PAL is {} bytes, expected {PALETTE_BYTES}",
                bytes.len()
            ));
        }
        let mut entries = [[0u8; 4]; 256];
        for (index, entry) in entries.iter_mut().enumerate() {
            let r = expand_6bit(bytes[index * 3]);
            let g = expand_6bit(bytes[index * 3 + 1]);
            let b = expand_6bit(bytes[index * 3 + 2]);
            // Palette index 0 is the transparent color key for object and
            // sprite pages (for example chain fences, trees, and building
            // cutouts). Every nonzero index is opaque.
            let a = if index == 0 { 0 } else { 255 };
            *entry = [r, g, b, a];
        }
        Ok(Self { entries })
    }

    /// Load `RPG.PAL` from `<data_root>/data/RPG.PAL`.
    pub fn load(data_root: &Path) -> Result<Self, Render3dError> {
        let path = data_root.join("data").join("RPG.PAL");
        let bytes = fs::read(&path).map_err(|err| Render3dError::Io {
            path: path.clone(),
            message: err.to_string(),
        })?;
        Self::parse(&bytes).map_err(|message| Render3dError::InvalidData { path, message })
    }
}

fn expand_6bit(value: u8) -> u8 {
    let scaled = (value as u32 * 4).min(255) as u8;
    let v5 = scaled >> 3;
    (v5 << 3) | (v5 >> 2)
}

/// One raw `.bin` page and its decoded RGBA data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexturePage {
    pub width: u32,
    pub height: u32,
    /// Raw palette indices in file order (row 0 is the top scanline).
    pub indices: Vec<u8>,
    /// RGBA8 after palette lookup; rows are flipped only when `flip_v` is set.
    pub rgba: Vec<u8>,
}

impl TexturePage {
    /// Parse a 65,536-byte page and decode it through `palette`.
    pub fn parse(bytes: &[u8], palette: &Palette, flip_v: bool) -> Result<Self, String> {
        if bytes.len() != PAGE_BYTES {
            return Err(format!(
                "raw tpage is {} bytes, expected {PAGE_BYTES}",
                bytes.len()
            ));
        }
        let mut rgba = vec![0u8; PAGE_BYTES * 4];
        for y in 0..PAGE_HEIGHT as usize {
            let src_row = if flip_v {
                (PAGE_HEIGHT as usize - 1) - y
            } else {
                y
            };
            for x in 0..PAGE_WIDTH as usize {
                let index = bytes[src_row * PAGE_WIDTH as usize + x] as usize;
                let color = palette.entries[index];
                let out = (y * PAGE_WIDTH as usize + x) * 4;
                rgba[out..out + 4].copy_from_slice(&color);
            }
        }
        Ok(Self {
            width: PAGE_WIDTH,
            height: PAGE_HEIGHT,
            indices: bytes.to_vec(),
            rgba,
        })
    }

    /// Decode a 65,536-byte page with the given palette and flip setting.
    pub fn decode_rgba(bytes: &[u8], palette: &Palette, flip_v: bool) -> Result<Vec<u8>, String> {
        Ok(Self::parse(bytes, palette, flip_v)?.rgba)
    }

    /// Load `<data_root>/data/tpageNN.bin` and decode it.
    pub fn load(
        data_root: &Path,
        page_id: u8,
        palette: &Palette,
        flip_v: bool,
    ) -> Result<Self, Render3dError> {
        let path = page_path(data_root, page_id);
        let bytes = fs::read(&path).map_err(|err| Render3dError::Io {
            path: path.clone(),
            message: err.to_string(),
        })?;
        Self::parse(&bytes, palette, flip_v)
            .map_err(|message| Render3dError::InvalidData { path, message })
    }

    /// Sample a decoded RGBA pixel with nearest filtering and texture wrapping.
    pub fn sample_rgba(&self, u: f32, v: f32) -> Option<[u8; 4]> {
        if self.rgba.len() != PAGE_BYTES * 4 {
            return None;
        }
        let x = ((u.rem_euclid(1.0) * self.width as f32).floor() as i64)
            .rem_euclid(self.width as i64) as usize;
        let y = ((v.rem_euclid(1.0) * self.height as f32).floor() as i64)
            .rem_euclid(self.height as i64) as usize;
        let at = (y * self.width as usize + x) * 4;
        Some([
            self.rgba[at],
            self.rgba[at + 1],
            self.rgba[at + 2],
            self.rgba[at + 3],
        ])
    }
}

/// Path of one global texture page.
pub fn page_path(data_root: &Path, page_id: u8) -> PathBuf {
    data_root.join("data").join(format!("tpage{page_id}.bin"))
}

/// Level-specific 8-bit page container (`levels/<level>/bins.bin`).
///
/// Layout is the shared 129-byte container header (prefix byte + 128-entry slot
/// table) followed by `N * 65536` pages. Entry `1 + slot` holds the dense page
/// index for that slot. For `eriv`, slots `0..=33` override the global
/// `data/tpageNN.bin` pages and slot `86` holds the `EMPTY` placeholder page.
#[derive(Debug, Clone)]
pub struct LevelPageTable {
    bytes: Vec<u8>,
    slots: [Option<u8>; 128],
}

impl LevelPageTable {
    /// Parse a `bins.bin` container buffer.
    pub fn parse(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.len() < 129 {
            return Err(format!(
                "bins.bin is {} bytes, expected at least 129",
                bytes.len()
            ));
        }
        if (bytes.len() - 129) % PAGE_BYTES != 0 {
            return Err(format!(
                "bins.bin payload {} is not a multiple of {PAGE_BYTES}",
                bytes.len() - 129
            ));
        }
        let pages = (bytes.len() - 129) / PAGE_BYTES;
        let mut slots = [None; 128];
        for (slot, entry) in slots.iter_mut().enumerate() {
            let page = bytes[1 + slot];
            if page != 0xFF {
                if page as usize >= pages {
                    return Err(format!(
                        "slot {slot} references page {page} but container has {pages} pages"
                    ));
                }
                *entry = Some(page);
            }
        }
        Ok(Self { bytes, slots })
    }

    /// Load `<level_dir>/bins.bin` if present.
    pub fn load_level(level_dir: &Path) -> Result<Option<Self>, Render3dError> {
        let path = level_dir.join("bins.bin");
        match fs::read(&path) {
            Ok(bytes) => Self::parse(bytes)
                .map(Some)
                .map_err(|message| Render3dError::InvalidData { path, message }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(Render3dError::Io {
                path,
                message: err.to_string(),
            }),
        }
    }

    /// Raw 65,536-byte page indices for one material slot.
    pub fn page_indices(&self, slot: u8) -> Option<&[u8]> {
        let page = self.slots.get(slot as usize).copied().flatten()? as usize;
        let start = 129 + page * PAGE_BYTES;
        self.bytes.get(start..start + PAGE_BYTES)
    }

    /// True when `slot` is overridden by this container.
    pub fn has_slot(&self, slot: u8) -> bool {
        self.page_indices(slot).is_some()
    }
}

/// GPU page cache for one terrain render.
pub struct TextureCache {
    palette: Palette,
    flip_v: bool,
    level: Option<LevelPageTable>,
    textures: BTreeMap<u8, TextureId>,
    uploaded: Vec<(u8, TextureId)>,
}

impl TextureCache {
    /// Build a cache using the level-independent `data/RPG.PAL` palette.
    pub fn new(data_root: &Path, flip_v: bool) -> Result<Self, Render3dError> {
        Ok(Self {
            palette: Palette::load(data_root)?,
            flip_v,
            level: None,
            textures: BTreeMap::new(),
            uploaded: Vec::new(),
        })
    }

    /// Build a cache for one level: `<level_dir>/bins.bin` slots override the
    /// global `data/tpageNN.bin` pages (for `eriv`, slots `0..=33`).
    pub fn for_level(
        data_root: &Path,
        level_dir: &Path,
        flip_v: bool,
    ) -> Result<Self, Render3dError> {
        let mut cache = Self::new(data_root, flip_v)?;
        cache.level = LevelPageTable::load_level(level_dir)?;
        Ok(cache)
    }

    /// Borrow the loaded level page table, if any.
    pub fn level_pages(&self) -> Option<&LevelPageTable> {
        self.level.as_ref()
    }

    /// Resolve raw page bytes for `page_id` (level override first).
    pub fn page_bytes(&self, data_root: &Path, page_id: u8) -> Result<Vec<u8>, Render3dError> {
        if let Some(indices) = self
            .level
            .as_ref()
            .and_then(|table| table.page_indices(page_id))
        {
            return Ok(indices.to_vec());
        }
        let path = page_path(data_root, page_id);
        fs::read(&path).map_err(|err| Render3dError::Io {
            path,
            message: err.to_string(),
        })
    }

    /// Borrow the decoded palette.
    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Whether the optional vertical flip calibration probe is enabled.
    pub fn flip_v(&self) -> bool {
        self.flip_v
    }

    /// Decode and return a page's RGBA pixels without uploading it.
    pub fn decode_page(&self, data_root: &Path, page_id: u8) -> Result<TexturePage, Render3dError> {
        let bytes = self.page_bytes(data_root, page_id)?;
        TexturePage::parse(&bytes, &self.palette, self.flip_v).map_err(|message| {
            Render3dError::InvalidData {
                path: page_path(data_root, page_id),
                message,
            }
        })
    }

    /// Upload a page on first use and return its GPU handle.
    pub fn upload_page(
        &mut self,
        renderer: &mut Renderer,
        data_root: &Path,
        page_id: u8,
    ) -> Result<TextureId, Render3dError> {
        if let Some(id) = self.textures.get(&page_id) {
            return Ok(*id);
        }
        let page = self.decode_page(data_root, page_id)?;
        let id = renderer.create_texture_rgba(page.width, page.height, &page.rgba)?;
        self.textures.insert(page_id, id);
        self.uploaded.push((page_id, id));
        Ok(id)
    }

    /// Return an already-uploaded handle for `page_id`.
    pub fn texture(&self, page_id: u8) -> Option<TextureId> {
        self.textures.get(&page_id).copied()
    }

    /// Number of live page handles held by this cache.
    pub fn len(&self) -> usize {
        self.uploaded.len()
    }

    /// True when no page has been uploaded.
    pub fn is_empty(&self) -> bool {
        self.uploaded.is_empty()
    }

    /// Release every uploaded page handle. Safe to call more than once.
    pub fn release(&mut self, renderer: &mut Renderer) {
        for (_, id) in self.uploaded.drain(..) {
            let _ = renderer.release_texture(id);
        }
        self.textures.clear();
    }
}

impl Drop for TextureCache {
    fn drop(&mut self) {
        // GPU handles are owned by the Renderer; callers must call `release`.
        self.uploaded.clear();
        self.textures.clear();
    }
}

/// Upload one decoded page directly, returning its texture id.
pub fn upload_page(
    renderer: &mut Renderer,
    page: &TexturePage,
) -> Result<TextureId, RendererError> {
    renderer.create_texture_rgba(page.width, page.height, &page.rgba)
}

/// Decode one raw 131,072-byte `A1R5G5B5` `.b16` page to RGBA8 matching the
/// original RGB565 output surface: 5-bit red/blue expand by bit replication,
/// and green goes through 6-bit RGB565 (`g6 = (g5 << 1) | (g5 >> 4)`) before
/// 6-to-8 bit replication. Bit 15 set means opaque; clear means transparent.
pub fn decode_b16_page_rgba(bytes: &[u8]) -> Result<Vec<u8>, String> {
    const B16_BYTES: usize = 256 * 256 * 2;
    if bytes.len() != B16_BYTES {
        return Err(format!(
            "b16 page is {} bytes, expected {B16_BYTES}",
            bytes.len()
        ));
    }
    let mut out = vec![0u8; 256 * 256 * 4];
    for (index, pair) in bytes.chunks_exact(2).enumerate() {
        let word = u16::from_le_bytes([pair[0], pair[1]]);
        let r5 = ((word >> 10) & 0x1f) as u8;
        let g5 = ((word >> 5) & 0x1f) as u8;
        let b5 = (word & 0x1f) as u8;
        let alpha = if (word & 0x8000) != 0 { 255 } else { 0 };
        let g6 = (g5 << 1) | (g5 >> 4);
        let at = index * 4;
        out[at] = (r5 << 3) | (r5 >> 2);
        out[at + 1] = (g6 << 2) | (g6 >> 4);
        out[at + 2] = (b5 << 3) | (b5 >> 2);
        out[at + 3] = alpha;
    }
    Ok(out)
}

/// Apply RGB565 output-surface truncation/expansion to RGBA8 pixels in place.
///
/// This reproduces the original 16-bit color target: red/blue keep 5 bits and
/// green keeps 6 bits, then each channel expands back to 8 bits by bit
/// replication. Alpha is left unchanged.
pub fn quantize_rgba_rgb565(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        let r5 = pixel[0] >> 3;
        let g6 = pixel[1] >> 2;
        let b5 = pixel[2] >> 3;
        pixel[0] = (r5 << 3) | (r5 >> 2);
        pixel[1] = (g6 << 2) | (g6 >> 4);
        pixel[2] = (b5 << 3) | (b5 >> 2);
    }
}

/// Quantize all RGB channels and return a new RGBA8 buffer.
pub fn quantize_rgb565_buffer(pixels: &[u8]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    quantize_rgba_rgb565(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_palette() -> Vec<u8> {
        let mut bytes = vec![0u8; PALETTE_BYTES];
        bytes[0..3].copy_from_slice(&[1, 2, 3]);
        bytes[3..6].copy_from_slice(&[63, 31, 0]);
        bytes[3 * 105..3 * 105 + 3].copy_from_slice(&[49, 0, 0]);
        bytes
    }

    #[test]
    fn palette_expands_six_bit_components_to_a1r5g5b5_rgba() {
        let palette = Palette::parse(&synthetic_palette()).expect("palette");
        // index 0: 1*4=4 -> v5=0 -> 0; 2*4=8 -> v5=1 -> 8; 3*4=12 -> v5=1 -> 8
        assert_eq!(palette.entries[0], [0, 8, 8, 0]);
        // index 1: 63 -> 252 -> v5=31 -> 255; 31 ->124 -> v5=15 -> 123; 0 -> 0
        assert_eq!(palette.entries[1], [255, 123, 0, 255]);
        let err = Palette::parse(&[0u8; 10]).expect_err("short palette");
        assert!(err.contains("768"));
    }

    #[test]
    fn page_decode_applies_palette_and_optional_flip() {
        let palette = Palette::parse(&synthetic_palette()).expect("palette");
        let mut bytes = vec![0u8; PAGE_BYTES];
        bytes[0] = 1; // file row 0, column 0
        bytes[PAGE_WIDTH as usize] = 105; // file row 1, column 0

        // Default top-down decode: output row 0 samples file row 0.
        let unflipped = TexturePage::parse(&bytes, &palette, false).expect("page");
        assert_eq!(unflipped.width, 256);
        assert_eq!(unflipped.height, 256);
        assert_eq!(
            unflipped.sample_rgba(0.0, 0.5 / 256.0),
            Some([255, 123, 0, 255])
        );
        assert_eq!(
            unflipped.sample_rgba(0.0, 1.5 / 256.0),
            Some([198, 0, 0, 255])
        );

        // Optional flip probe: output row 255 samples file row 0.
        let flipped = TexturePage::parse(&bytes, &palette, true).expect("page");
        assert_eq!(
            flipped.sample_rgba(0.0, 255.5 / 256.0),
            Some([255, 123, 0, 255])
        );
        assert_eq!(
            flipped.sample_rgba(0.0, 254.5 / 256.0),
            Some([198, 0, 0, 255])
        );
        // Wrap sampling.
        assert_eq!(
            unflipped.sample_rgba(1.0, 0.5 / 256.0),
            Some([255, 123, 0, 255])
        );
    }

    #[test]
    fn page_rejects_bad_sizes() {
        let palette = Palette::parse(&synthetic_palette()).expect("palette");
        let err = TexturePage::parse(&[0u8; 100], &palette, true).expect_err("short page");
        assert!(err.contains("65536"));
        let err =
            TexturePage::parse(&vec![0u8; PAGE_BYTES + 1], &palette, true).expect_err("long page");
        assert!(err.contains("65536"));
    }
}
