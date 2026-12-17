//! Palette-decoded glyph pages and renderer font atlases.
//!
//! Font-page materials `0x4E..=0x51` map to `tpage78.bin`..`tpage81.bin`
//! (256 x 256 8-bit palette indices) and share `RPG.PAL` (768 bytes, 256 RGB
//! triples). Palette index `0` is transparent; every other index is opaque.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::renderer::{Renderer, TextureId, UvRect};

use super::{TextError, fnt::FONT_MATERIAL_FIRST, fnt::FONT_MATERIAL_LAST};

/// Width and height of one glyph page in texels.
pub const PAGE_WIDTH: u32 = 256;
/// Height of one glyph page in texels.
pub const PAGE_HEIGHT: u32 = 256;
/// Number of pixels in one glyph page.
pub const PAGE_PIXEL_COUNT: usize = (PAGE_WIDTH as usize) * (PAGE_HEIGHT as usize);
/// Bytes in one 8-bit glyph page (`256 x 256`).
pub const PAGE_FILE_BYTES: usize = PAGE_PIXEL_COUNT;
/// Bytes in `RPG.PAL` (`256 * 3`).
pub const PALETTE_BYTES: usize = 768;

/// Screen-pixel expansion applied to each glyph quad corner.
///
/// The EXE shifts top-left corners by `-1/32` and bottom-right corners by
/// `+1/32` pixels (`0x3678450`/`0x3678454`).
pub const QUAD_PIXEL_BIAS: f32 = 1.0 / 32.0;
/// Texel expansion applied to each glyph UV corner before dividing by 256.
///
/// The glyph flush applies the same `+/-1/32` corner bias in texel space.
pub const UV_TEXEL_BIAS: f32 = 1.0 / 32.0;

/// Return the page file name for a font material, if the material is one of
/// `0x4E..=0x51`.
pub fn material_page_file(material: u32) -> Option<&'static str> {
    match material {
        0x4E => Some("tpage78.bin"),
        0x4F => Some("tpage79.bin"),
        0x50 => Some("tpage80.bin"),
        0x51 => Some("tpage81.bin"),
        _ => None,
    }
}

/// Return the material for a page number `78..=81`.
pub fn page_number_material(page_number: u32) -> Option<u32> {
    match page_number {
        78..=81 => Some(FONT_MATERIAL_FIRST as u32 + (page_number - 78)),
        _ => None,
    }
}

/// Convert a texel rectangle to normalized UV coordinates with no bias.
pub fn page_uv_unbiased(u: f32, v: f32, width: f32, height: f32) -> UvRect {
    let page = PAGE_WIDTH as f32;
    UvRect::new(u / page, v / page, (u + width) / page, (v + height) / page)
}

/// Convert a texel rectangle to normalized UV coordinates with the documented
/// `+/-1/32` texel corner bias.
pub fn page_uv_biased(u: f32, v: f32, width: f32, height: f32) -> UvRect {
    let page = PAGE_WIDTH as f32;
    let bias = UV_TEXEL_BIAS;
    UvRect::new(
        (u - bias) / page,
        (v - bias) / page,
        (u + width + bias) / page,
        (v + height + bias) / page,
    )
}

/// Convert inclusive note UV endpoints (`u0..=u1`, `v0..=v1`) on a 256 x 256
/// page to normalized coordinates.
pub fn uv_from_inclusive_pixels(u0: f32, v0: f32, u1: f32, v1: f32) -> UvRect {
    page_uv_unbiased(u0, v0, u1 - u0 + 1.0, v1 - v0 + 1.0)
}

/// 256-entry RGB palette parsed from a 768-byte `.PAL` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    rgb: [[u8; 3]; 256],
}

impl Palette {
    /// Parse exactly 768 bytes as 256 RGB triples.
    ///
    /// The shipped `RPG.PAL` stores 6-bit VGA DAC components (`0..=63`).
    /// Components in that range are expanded to 8-bit with bit replication
    /// `(v << 2) | (v >> 4)`; components above `63` are kept as already-8-bit
    /// values so synthetic palettes remain usable for tests.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, TextError> {
        if bytes.len() != PALETTE_BYTES {
            return Err(TextError::MalformedPalette(format!(
                "palette is {} bytes, expected {PALETTE_BYTES}",
                bytes.len()
            )));
        }
        let mut rgb = [[0u8; 3]; 256];
        for (index, entry) in rgb.iter_mut().enumerate() {
            let offset = index * 3;
            *entry = [
                expand_palette_component(bytes[offset]),
                expand_palette_component(bytes[offset + 1]),
                expand_palette_component(bytes[offset + 2]),
            ];
        }
        Ok(Self { rgb })
    }

    /// Read and parse a palette file.
    pub fn load(path: &Path) -> Result<Self, TextError> {
        let bytes =
            fs::read(path).map_err(|err| TextError::io(path, format!("read failed: {err}")))?;
        Self::from_bytes(&bytes)
    }

    /// Return the RGB triple for one palette index.
    pub fn rgb(&self, index: u8) -> [u8; 3] {
        self.rgb[index as usize]
    }
}

fn expand_palette_component(value: u8) -> u8 {
    if value <= 63 {
        (value << 2) | (value >> 4)
    } else {
        value
    }
}

/// One decoded 256 x 256 font page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphPage {
    material: u32,
    indices: Vec<u8>,
    rgba: Vec<u8>,
}

impl GlyphPage {
    /// Decode raw 8-bit indices through `palette`. Index 0 becomes transparent
    /// `(0, 0, 0, 0)`; nonzero indices become opaque `(r, g, b, 255)`.
    pub fn decode(material: u32, indices: &[u8], palette: &Palette) -> Result<Self, TextError> {
        if !(FONT_MATERIAL_FIRST as u32..=FONT_MATERIAL_LAST as u32).contains(&material) {
            return Err(TextError::MalformedPage(format!(
                "material {material:#X} is not in 0x4E..=0x51"
            )));
        }
        if indices.len() != PAGE_FILE_BYTES {
            return Err(TextError::MalformedPage(format!(
                "page {material:#X} is {} bytes, expected {PAGE_FILE_BYTES}",
                indices.len()
            )));
        }
        let mut rgba = Vec::with_capacity(PAGE_PIXEL_COUNT * 4);
        for &index in indices {
            if index == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let [r, g, b] = palette.rgb(index);
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        Ok(Self {
            material,
            indices: indices.to_vec(),
            rgba,
        })
    }

    /// Font material slot (`0x4E..=0x51`).
    pub fn material(&self) -> u32 {
        self.material
    }

    /// Raw 8-bit palette indices, row-major.
    pub fn indices(&self) -> &[u8] {
        &self.indices
    }

    /// Decoded RGBA8 bytes (`256 * 256 * 4`), row-major, top row first.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Read one raw palette index; returns `None` outside the page.
    pub fn index_at(&self, x: u32, y: u32) -> Option<u8> {
        if x >= PAGE_WIDTH || y >= PAGE_HEIGHT {
            return None;
        }
        Some(self.indices[(y as usize) * (PAGE_WIDTH as usize) + (x as usize)])
    }

    /// Read one decoded RGBA pixel; returns `None` outside the page.
    pub fn rgba_at(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= PAGE_WIDTH || y >= PAGE_HEIGHT {
            return None;
        }
        let offset = ((y as usize) * (PAGE_WIDTH as usize) + (x as usize)) * 4;
        Some([
            self.rgba[offset],
            self.rgba[offset + 1],
            self.rgba[offset + 2],
            self.rgba[offset + 3],
        ])
    }
}

/// CPU-side collection of palette-decoded glyph pages keyed by material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlyphPages {
    palette: Palette,
    pages: BTreeMap<u32, GlyphPage>,
}

impl GlyphPages {
    /// Create an empty page collection with a palette.
    pub fn new(palette: Palette) -> Self {
        Self {
            palette,
            pages: BTreeMap::new(),
        }
    }

    /// Decode and insert one raw 65,536-byte page for `material`.
    pub fn insert_page(&mut self, material: u32, indices: &[u8]) -> Result<(), TextError> {
        let page = GlyphPage::decode(material, indices, &self.palette)?;
        self.pages.insert(material, page);
        Ok(())
    }

    /// Build a collection from a palette and raw `(material, page bytes)` pairs.
    pub fn from_raw_pages(palette: Palette, pages: &[(u32, &[u8])]) -> Result<Self, TextError> {
        let mut result = Self::new(palette);
        for &(material, bytes) in pages {
            result.insert_page(material, bytes)?;
        }
        Ok(result)
    }

    /// Load the palette and raw pages from explicit paths.
    pub fn load_from_files(
        palette_path: &Path,
        page_paths: &[(u32, &Path)],
    ) -> Result<Self, TextError> {
        let palette = Palette::load(palette_path)?;
        let mut result = Self::new(palette);
        for &(material, path) in page_paths {
            let bytes =
                fs::read(path).map_err(|err| TextError::io(path, format!("read failed: {err}")))?;
            result.insert_page(material, &bytes)?;
        }
        Ok(result)
    }

    /// Load `RPG.PAL` and `tpage78.bin`..`tpage81.bin` from a game `data`
    /// directory. File names are matched case-insensitively.
    pub fn load(data_dir: &Path) -> Result<Self, TextError> {
        let palette_path = find_file_case_insensitive(data_dir, "RPG.PAL")?;
        let palette = Palette::load(&palette_path)?;
        let mut result = Self::new(palette);
        for material in FONT_MATERIAL_FIRST as u32..=FONT_MATERIAL_LAST as u32 {
            let file_name = material_page_file(material).expect("material in range");
            let path = find_file_case_insensitive(data_dir, file_name)?;
            let bytes = fs::read(&path)
                .map_err(|err| TextError::io(&path, format!("read failed: {err}")))?;
            result.insert_page(material, &bytes)?;
        }
        Ok(result)
    }

    /// Palette shared by all pages.
    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Return one decoded page.
    pub fn page(&self, material: u32) -> Option<&GlyphPage> {
        self.pages.get(&material)
    }

    /// Return decoded RGBA bytes for one material.
    pub fn rgba(&self, material: u32) -> Option<&[u8]> {
        self.pages.get(&material).map(GlyphPage::rgba)
    }

    /// Return `(material, page)` entries in material order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &GlyphPage)> {
        self.pages.iter().map(|(&material, page)| (material, page))
    }

    /// Number of loaded pages.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Return true when no pages are loaded.
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Compute the biased normalized UV rectangle for a glyph on `material`,
    /// returning `None` when the page is absent or the texel rectangle is out
    /// of bounds.
    pub fn uv_rect(
        &self,
        material: i32,
        u: i32,
        v: i32,
        width: i32,
        height: i32,
    ) -> Option<UvRect> {
        if material < 0
            || width <= 0
            || height <= 0
            || u < 0
            || v < 0
            || u + width > PAGE_WIDTH as i32
            || v + height > PAGE_HEIGHT as i32
        {
            return None;
        }
        let material = material as u32;
        self.pages
            .contains_key(&material)
            .then(|| page_uv_biased(u as f32, v as f32, width as f32, height as f32))
    }
}

/// GPU texture handles for the font pages, keyed by material.
#[derive(Debug, Clone)]
pub struct FontAtlas {
    textures: BTreeMap<u32, TextureId>,
}

impl FontAtlas {
    /// Upload every page in `pages` as a 256 x 256 RGBA texture.
    ///
    /// On failure, textures created earlier in this call are released before
    /// the error is returned.
    pub fn upload(renderer: &mut Renderer, pages: &GlyphPages) -> Result<Self, TextError> {
        let mut textures = BTreeMap::new();
        for (material, page) in pages.iter() {
            match renderer.create_texture_rgba(PAGE_WIDTH, PAGE_HEIGHT, page.rgba()) {
                Ok(texture) => {
                    textures.insert(material, texture);
                }
                Err(err) => {
                    for texture in textures.values().copied() {
                        let _ = renderer.release_texture(texture);
                    }
                    return Err(TextError::Renderer(err.to_string()));
                }
            }
        }
        Ok(Self { textures })
    }

    /// Texture handle for a font material (`0x4E..=0x51`).
    pub fn texture(&self, material: i32) -> Option<TextureId> {
        u32::try_from(material)
            .ok()
            .and_then(|material| self.textures.get(&material).copied())
    }

    /// Uploaded materials in ascending order.
    pub fn materials(&self) -> impl Iterator<Item = u32> + '_ {
        self.textures.keys().copied()
    }

    /// Number of uploaded page textures.
    pub fn len(&self) -> usize {
        self.textures.len()
    }

    /// Return true when no page textures are uploaded.
    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    /// Return the biased normalized UV rectangle for a glyph on an uploaded
    /// material, or `None` when the material is not in this atlas or the texel
    /// rectangle is invalid.
    pub fn uv_rect(
        &self,
        material: i32,
        u: i32,
        v: i32,
        width: i32,
        height: i32,
    ) -> Option<UvRect> {
        let material = u32::try_from(material).ok()?;
        if !self.textures.contains_key(&material) {
            return None;
        }
        if width <= 0
            || height <= 0
            || u < 0
            || v < 0
            || u + width > PAGE_WIDTH as i32
            || v + height > PAGE_HEIGHT as i32
        {
            return None;
        }
        Some(page_uv_biased(
            u as f32,
            v as f32,
            width as f32,
            height as f32,
        ))
    }

    /// Release all page textures from the renderer.
    pub fn release(self, renderer: &mut Renderer) {
        for texture in self.textures.values().copied() {
            let _ = renderer.release_texture(texture);
        }
    }
}

/// Resolve a file name inside `dir`, trying the exact name first and then a
/// case-insensitive directory scan.
pub(crate) fn find_file_case_insensitive(dir: &Path, name: &str) -> Result<PathBuf, TextError> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Ok(direct);
    }
    let entries = fs::read_dir(dir)
        .map_err(|err| TextError::io(dir, format!("read directory failed: {err}")))?;
    let target = name.to_ascii_lowercase();
    for entry in entries {
        let entry =
            entry.map_err(|err| TextError::io(dir, format!("read directory failed: {err}")))?;
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|file_name| file_name.to_str())
                .is_some_and(|file_name| file_name.to_ascii_lowercase() == target)
        {
            return Ok(path);
        }
    }
    Err(TextError::io(
        direct,
        format!("file '{name}' not found (case-insensitive lookup)"),
    ))
}
