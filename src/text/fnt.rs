//! `.fnt` bitmap-font parser and font set loader.
//!
//! The shipped `.fnt` files start with a little-endian `u16` record count,
//! followed by 32-byte glyph records, followed (in the 110,664-byte files) by
//! a kerning block. See `ghidra/notes/text-ui.md` sections 1.1 and 1.2.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::TextError;

/// Size of one glyph record in bytes.
pub const FNT_RECORD_BYTES: usize = 32;
/// Marker stored at record offset `+0x02` in every valid record.
pub const FNT_RECORD_MARKER: u16 = 0xBFF7;
/// Constant `u16` stored at record offset `+0x1E` in every shipped record.
pub const FNT_RECORD_TAIL: u16 = 0x0065;
/// First font-page material slot.
pub const FONT_MATERIAL_FIRST: u8 = 0x4E;
/// Last font-page material slot.
pub const FONT_MATERIAL_LAST: u8 = 0x51;

/// One parsed 32-byte `.fnt` glyph record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontRecord {
    /// UTF-16 code unit.
    pub code: u16,
    /// Texture material: `0` for non-textured glyphs (spaces) or `0x4E..=0x51`.
    pub material: i32,
    /// Source texel `u` in the 256 x 256 page.
    pub u: i32,
    /// Source texel `v` in the 256 x 256 page.
    pub v: i32,
    /// Glyph width in screen pixels and texels.
    pub width: i32,
    /// Glyph height in screen pixels and texels.
    pub height: i32,
    /// Rotated flag. Shipped fonts use `0`; layout draws the unrotated path.
    pub rotated: i32,
    /// Vertical offset from the pen line to the glyph top.
    pub y_offset: i16,
}

impl FontRecord {
    /// Return true when this record has no drawable texture or zero area.
    pub fn is_blank(&self) -> bool {
        self.material == 0 || self.width <= 0 || self.height <= 0
    }
}

/// Parsed `.fnt` font with sorted lookup and optional kerning table.
#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    /// All records sorted by code. Duplicate codes keep file order.
    records: Vec<FontRecord>,
    /// Indices into `records` for each code, in sorted/file order.
    by_code: BTreeMap<u16, Vec<usize>>,
    /// Kerning adjustments keyed by group code, then next code.
    kerning: BTreeMap<u16, BTreeMap<u16, i32>>,
    kerning_pair_count: usize,
    /// Maximum of `y_offset + height` over all records.
    pub line_height: i32,
    /// Line gap added to `line_height` for line stepping. Default `1`.
    pub line_gap: i32,
    /// Letter spacing in pixels added to every glyph advance. Default `0`.
    /// The font-set loader sets `-1` on `16xy`/`16xb`/`16xx` at width >= 1000.
    pub letter_spacing: i32,
    /// Opt-in UI text scale applied to destination metrics and advances.
    /// Default `1.0` keeps the original 1:1 texel mapping byte-identical.
    scale: f32,
}

impl Font {
    /// Return all records sorted by code. Duplicate codes keep file order.
    pub fn records(&self) -> &[FontRecord] {
        &self.records
    }

    /// Return the primary glyph record for `code` (the first record in file
    /// order when a code is duplicated, for example the space glyph).
    pub fn glyph(&self, code: u16) -> Option<&FontRecord> {
        let indices = self.by_code.get(&code)?;
        let index = *indices.first()?;
        self.records.get(index)
    }

    /// Return every record for `code` in file order.
    pub fn glyphs(&self, code: u16) -> impl Iterator<Item = &FontRecord> {
        let records = &self.records;
        self.by_code
            .get(&code)
            .into_iter()
            .flat_map(move |indices| indices.iter().map(move |&index| &records[index]))
    }

    /// Total number of glyph records before duplicate grouping.
    pub fn record_count(&self) -> usize {
        self.records.len()
    }

    /// Number of distinct glyph codes.
    pub fn distinct_code_count(&self) -> usize {
        self.by_code.len()
    }

    /// Number of kerning groups in the trailing kerning block.
    pub fn kerning_group_count(&self) -> usize {
        self.kerning.len()
    }

    /// Total number of kerning pairs in the trailing kerning block.
    pub fn kerning_pair_count(&self) -> usize {
        self.kerning_pair_count
    }

    /// Look up a kerning adjustment for `group_code` followed by `next_code`.
    ///
    /// A `Some(adjust)` replaces the default `+1` advance step. `None` means
    /// no pair exists (or the file has no kerning block).
    pub fn kerning(&self, group_code: u16, next_code: u16) -> Option<i32> {
        self.kerning
            .get(&group_code)
            .and_then(|pairs| pairs.get(&next_code))
            .copied()
    }

    /// Width of the primary space glyph, or `10` when `0x20` is absent.
    pub fn space_width(&self) -> i32 {
        self.glyph(0x20).map(|record| record.width).unwrap_or(10)
    }

    /// Line step used by wrapped paragraphs:
    /// `line_height + line_gap + extra_leading`.
    pub fn line_step(&self, extra_leading: i32) -> i32 {
        self.line_height + self.line_gap + extra_leading
    }

    /// Opt-in destination scale (`1.0` for original metrics).
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Set the opt-in destination scale, clamped to the supported range.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
    }

    /// Scaled font line height in canvas pixels.
    pub fn scaled_line_height(&self) -> f32 {
        self.line_height as f32 * self.scale
    }

    /// Scaled line step for wrapped paragraphs in canvas pixels.
    pub fn scaled_line_step(&self, extra_leading: i32) -> f32 {
        self.line_step(extra_leading) as f32 * self.scale
    }
}

/// Parse a `.fnt` file from raw bytes.
///
/// The parser validates the record count, every 32-byte record's `0xBFF7`
/// marker and `0x0065` tail, non-negative sizes, and in-page texel bounds for
/// textured glyphs. If bytes remain after the record table, they must form a
/// complete kerning block (`u16 group_count`, `u16 pair_counts[group_count]`,
/// then group-major 8-byte `{ group_code, pair_code, adjust }` pairs).
pub fn parse_fnt(bytes: &[u8]) -> Result<Font, TextError> {
    if bytes.len() < 2 {
        return Err(TextError::MalformedFnt(format!(
            "file is {} bytes; need at least 2 for the record count",
            bytes.len()
        )));
    }
    let count = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
    let records_bytes = count
        .checked_mul(FNT_RECORD_BYTES)
        .ok_or_else(|| TextError::MalformedFnt("record count overflows table size".to_owned()))?;
    let table_end = 2usize
        .checked_add(records_bytes)
        .ok_or_else(|| TextError::MalformedFnt("record table size overflows file".to_owned()))?;
    if bytes.len() < table_end {
        return Err(TextError::MalformedFnt(format!(
            "truncated record table: count {count} needs {table_end} bytes, file has {}",
            bytes.len()
        )));
    }

    let mut records = Vec::with_capacity(count);
    let mut line_height = 0i32;
    for index in 0..count {
        let offset = 2 + index * FNT_RECORD_BYTES;
        let raw = &bytes[offset..offset + FNT_RECORD_BYTES];
        let code = read_u16(raw, 0);
        let marker = read_u16(raw, 2);
        if marker != FNT_RECORD_MARKER {
            return Err(TextError::MalformedFnt(format!(
                "record {index} at offset {offset}: marker 0x{marker:04X}, expected 0x{FNT_RECORD_MARKER:04X}"
            )));
        }
        let material = read_i32(raw, 4);
        let u = read_i32(raw, 8);
        let v = read_i32(raw, 12);
        let width = read_i32(raw, 16);
        let height = read_i32(raw, 20);
        let rotated = read_i32(raw, 24);
        let y_offset = read_i16(raw, 28);
        let tail = read_u16(raw, 30);
        if tail != FNT_RECORD_TAIL {
            return Err(TextError::MalformedFnt(format!(
                "record {index} ({code:#06X}): tail 0x{tail:04X}, expected 0x{FNT_RECORD_TAIL:04X}"
            )));
        }
        if width < 0 || height < 0 {
            return Err(TextError::MalformedFnt(format!(
                "record {index} ({code:#06X}): negative size {width}x{height}"
            )));
        }
        if material != 0
            && !(FONT_MATERIAL_FIRST as i32..=FONT_MATERIAL_LAST as i32).contains(&material)
        {
            return Err(TextError::MalformedFnt(format!(
                "record {index} ({code:#06X}): material {material:#X} is not 0 or 0x4E..=0x51"
            )));
        }
        if material != 0 {
            if u < 0 || v < 0 {
                return Err(TextError::MalformedFnt(format!(
                    "record {index} ({code:#06X}): negative texel origin ({u}, {v})"
                )));
            }
            if u + width > 256 || v + height > 256 {
                return Err(TextError::MalformedFnt(format!(
                    "record {index} ({code:#06X}): texel rect ({u},{v}) {width}x{height} leaves the 256x256 page"
                )));
            }
        }
        line_height = line_height.max(y_offset as i32 + height);
        records.push(FontRecord {
            code,
            material,
            u,
            v,
            width,
            height,
            rotated,
            y_offset,
        });
    }

    // Stable sort by code: duplicate codes (the space glyphs) keep file order.
    records.sort_by_key(|record| record.code);
    let mut by_code: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    for (index, record) in records.iter().enumerate() {
        by_code.entry(record.code).or_default().push(index);
    }

    let (kerning, kerning_pair_count) = if table_end == bytes.len() {
        (BTreeMap::new(), 0)
    } else {
        parse_kerning(&bytes[table_end..])?
    };

    Ok(Font {
        records,
        by_code,
        kerning,
        kerning_pair_count,
        line_height,
        line_gap: 1,
        letter_spacing: 0,
        scale: 1.0,
    })
}

fn parse_kerning(bytes: &[u8]) -> Result<(BTreeMap<u16, BTreeMap<u16, i32>>, usize), TextError> {
    if bytes.len() < 2 {
        return Err(TextError::MalformedKerning(format!(
            "{} trailing byte(s) cannot hold the group count",
            bytes.len()
        )));
    }
    let group_count = read_u16(bytes, 0) as usize;
    let counts_end = 2usize
        .checked_add(group_count * 2)
        .ok_or_else(|| TextError::MalformedKerning("group count overflows".to_owned()))?;
    if bytes.len() < counts_end {
        return Err(TextError::MalformedKerning(format!(
            "truncated pair-count table: {group_count} groups need {counts_end} bytes, block has {}",
            bytes.len()
        )));
    }
    let mut pair_counts = Vec::with_capacity(group_count);
    let mut pair_total = 0usize;
    for index in 0..group_count {
        let count = read_u16(bytes, 2 + index * 2) as usize;
        pair_total = pair_total
            .checked_add(count)
            .ok_or_else(|| TextError::MalformedKerning("pair count overflows".to_owned()))?;
        pair_counts.push(count);
    }
    let pair_bytes = pair_total
        .checked_mul(8)
        .ok_or_else(|| TextError::MalformedKerning("pair table size overflows".to_owned()))?;
    let expected_len = counts_end
        .checked_add(pair_bytes)
        .ok_or_else(|| TextError::MalformedKerning("kerning block size overflows".to_owned()))?;
    if bytes.len() != expected_len {
        return Err(TextError::MalformedKerning(format!(
            "kerning block size mismatch: {group_count} groups with {pair_total} pairs need {expected_len} bytes, got {}",
            bytes.len()
        )));
    }

    let mut kerning: BTreeMap<u16, BTreeMap<u16, i32>> = BTreeMap::new();
    let mut position = counts_end;
    let mut parsed_pairs = 0usize;
    for (group_index, count) in pair_counts.into_iter().enumerate() {
        let mut group_code: Option<u16> = None;
        for pair_index in 0..count {
            let record_group = read_u16(bytes, position);
            let pair_code = read_u16(bytes, position + 2);
            let adjust = read_i32(bytes, position + 4);
            position += 8;
            parsed_pairs += 1;
            match group_code {
                None => group_code = Some(record_group),
                Some(expected) if expected != record_group => {
                    return Err(TextError::MalformedKerning(format!(
                        "group {group_index} pair {pair_index}: group code 0x{record_group:04X}, expected 0x{expected:04X}"
                    )));
                }
                Some(_) => {}
            }
            if let Some(code) = group_code {
                kerning.entry(code).or_default().insert(pair_code, adjust);
            }
        }
    }
    debug_assert_eq!(position, expected_len);
    Ok((kerning, parsed_pairs))
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_i16(bytes: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Read and parse one `.fnt` file.
pub fn load_fnt(path: &Path) -> Result<Font, TextError> {
    let bytes = fs::read(path).map_err(|err| TextError::io(path, format!("read failed: {err}")))?;
    parse_fnt(&bytes)
}

/// Font roles used by the UI screens, mapped to file names by screen width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontRole {
    /// Main menu buttons, copyright, quit prompt, conversations, save/credits lists.
    MainMenu,
    /// Tooltips, place names, HUD bar labels, message boxes.
    Tooltip,
    /// Interface labels (options, stats, HUD column labels).
    Interface,
    /// Selected HUD slot label.
    InterfaceSelected,
    /// Alternate HUD label state.
    InterfaceAlt,
    /// Small red text.
    SmallRed,
    /// Small blue/black text.
    SmallBlue,
    /// Red numbers.
    NumbersRed,
    /// Green numbers.
    NumbersGreen,
    /// Separate big bold font object.
    BigBold,
    /// Credits roll.
    Credits,
    /// Journal text.
    Journal,
    /// World name text, green.
    WorldNameGreen,
    /// World name text, red.
    WorldNameRed,
}

impl FontRole {
    /// Return the file name selected by the shipped loader at `screen_width`.
    ///
    /// Widths below 1000 select the `5px*` fonts; width 1000 or more selects
    /// the `16x*` fonts.
    pub fn file_name(self, screen_width: u32) -> &'static str {
        match self {
            Self::MainMenu => "magc.fnt",
            Self::Tooltip => "hbut.fnt",
            Self::Interface => {
                if screen_width < 1000 {
                    "5pxy.fnt"
                } else {
                    "16xy.fnt"
                }
            }
            Self::InterfaceSelected => {
                if screen_width < 1000 {
                    "5pxb.fnt"
                } else {
                    "16xb.fnt"
                }
            }
            Self::InterfaceAlt => {
                if screen_width < 1000 {
                    "5pxx.fnt"
                } else {
                    "16xx.fnt"
                }
            }
            Self::SmallRed => "5pxr.fnt",
            Self::SmallBlue => "5pxb.fnt",
            Self::NumbersRed => "numr.fnt",
            Self::NumbersGreen => "numg.fnt",
            Self::BigBold => "16xB.fnt",
            Self::Credits => "cred.fnt",
            Self::Journal => "phil.fnt",
            Self::WorldNameGreen => "mgrn.fnt",
            Self::WorldNameRed => "mred.fnt",
        }
    }
}

/// Collection of loaded `.fnt` fonts keyed by lowercase file stem.
#[derive(Debug, Clone, Default)]
pub struct FontSet {
    fonts: BTreeMap<String, Font>,
}

impl FontSet {
    /// Create an empty font set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Load every `.fnt` file in `data_dir`. File names are matched
    /// case-insensitively and stored under their lowercase stem.
    pub fn load_dir(data_dir: &Path) -> Result<Self, TextError> {
        let entries = fs::read_dir(data_dir)
            .map_err(|err| TextError::io(data_dir, format!("read directory failed: {err}")))?;
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry
                .map_err(|err| TextError::io(data_dir, format!("read directory failed: {err}")))?;
            let path = entry.path();
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("fnt"))
            {
                files.push(path);
            }
        }
        files.sort();
        let mut set = Self::new();
        for path in files {
            set.insert_file(&path)?;
        }
        Ok(set)
    }

    /// Load every `.fnt` file in `data_dir` and apply the screen-width letter
    /// spacing rule: `16xy`, `16xb`, and `16xx` get spacing `-1` when
    /// `screen_width >= 1000`.
    pub fn load_dir_with_width(data_dir: &Path, screen_width: u32) -> Result<Self, TextError> {
        let mut set = Self::load_dir(data_dir)?;
        set.apply_screen_width(screen_width);
        Ok(set)
    }

    /// Load a selected list of fonts from `data_dir`, resolving each name
    /// case-insensitively (for example `"16xX.fnt"` matches `16xx.fnt`).
    pub fn load_selected<S: AsRef<str>>(data_dir: &Path, names: &[S]) -> Result<Self, TextError> {
        let entries = fs::read_dir(data_dir)
            .map_err(|err| TextError::io(data_dir, format!("read directory failed: {err}")))?;
        let mut by_lower_name: BTreeMap<String, PathBuf> = BTreeMap::new();
        for entry in entries {
            let entry = entry
                .map_err(|err| TextError::io(data_dir, format!("read directory failed: {err}")))?;
            let path = entry.path();
            if let Some(file_name) = path.file_name().and_then(|name| name.to_str()) {
                by_lower_name.insert(file_name.to_ascii_lowercase(), path);
            }
        }
        let mut set = Self::new();
        for name in names {
            let requested = normalize_font_name(name.as_ref());
            let file_name = format!("{requested}.fnt");
            let path = by_lower_name.get(&file_name).ok_or_else(|| {
                TextError::io(
                    data_dir.join(&file_name),
                    format!("font file '{file_name}' not found (case-insensitive lookup)"),
                )
            })?;
            set.insert_file(path)?;
        }
        Ok(set)
    }

    /// Apply the screen-width letter spacing rule to loaded fonts.
    pub fn apply_screen_width(&mut self, screen_width: u32) {
        if screen_width < 1000 {
            return;
        }
        for name in ["16xy", "16xb", "16xx"] {
            if let Some(font) = self.fonts.get_mut(name) {
                font.letter_spacing = -1;
            }
        }
    }

    /// Apply an opt-in UI text scale to every loaded font. The default `1.0`
    /// restores original metrics; supported range is `1.0..=2.0`.
    pub fn apply_text_scale(&mut self, scale: f32) {
        for font in self.fonts.values_mut() {
            font.set_scale(scale);
        }
    }

    fn insert_file(&mut self, path: &Path) -> Result<(), TextError> {
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| TextError::io(path, "file name is not valid UTF-8"))?
            .to_ascii_lowercase();
        let font = load_fnt(path)?;
        self.fonts.insert(stem, font);
        Ok(())
    }

    /// Look up a font by name or file name, case-insensitively.
    pub fn font(&self, name: &str) -> Option<&Font> {
        self.fonts.get(&normalize_font_name(name))
    }

    /// Look up a font by name or file name and return [`TextError::MissingFont`]
    /// when it is absent.
    pub fn require(&self, name: &str) -> Result<&Font, TextError> {
        self.font(name)
            .ok_or_else(|| TextError::MissingFont(name.to_owned()))
    }

    /// Look up the font for `role` at `screen_width`.
    pub fn role(&self, role: FontRole, screen_width: u32) -> Option<&Font> {
        self.font(role.file_name(screen_width))
    }

    /// Look up the font for `role` at `screen_width` and return
    /// [`TextError::MissingFont`] if it is not loaded.
    pub fn require_role(&self, role: FontRole, screen_width: u32) -> Result<&Font, TextError> {
        let name = role.file_name(screen_width);
        self.font(name)
            .ok_or_else(|| TextError::MissingFont(name.to_owned()))
    }

    /// Return loaded font stems in sorted order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.fonts.keys().map(String::as_str)
    }

    /// Number of loaded fonts.
    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    /// Return true when no fonts are loaded.
    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }
}

fn normalize_font_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    lower.strip_suffix(".fnt").unwrap_or(&lower).to_owned()
}
