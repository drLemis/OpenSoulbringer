//! `.b16` texture reader for headerless raw pages and level texture containers.
//!
//! Two layouts exist in the retail game data:
//!
//! - Raw page: exactly 131,072 bytes. One 256 x 256 image of little-endian
//!   16-bit `A1R5G5B5` pixels with no header or footer.
//! - Container: a 129-byte header followed by N raw pages. The header is a
//!   constant zero byte at offset 0 plus a 128-entry slot table at offsets
//!   1..=128. Each slot is `0xFF` when unused or holds a zero-based page
//!   index. The N payload pages decode with the same raw page layout.
//!
//! Pixel words use `V = (a << 15) | (r << 10) | (g << 5) | b`, stored
//! little-endian. Five-bit color channels expand to eight bits by bit
//! replication: `(c << 3) | (c >> 2)`. The one-bit alpha value maps to 0 or
//! 255.

use std::fs;
use std::path::Path;

use super::{DataError, DataResult, FileSummary};

/// Width of every stored page in pixels.
pub const WIDTH: u32 = 256;
/// Height of every stored page in pixels.
pub const HEIGHT: u32 = 256;
/// Bits per pixel in a stored page.
pub const BITS_PER_PIXEL: u16 = 16;
/// Bytes per pixel in a stored page.
pub const BYTES_PER_PIXEL: usize = 2;
/// Number of pixels in one page.
pub const PAGE_PIXEL_COUNT: usize = (WIDTH as usize) * (HEIGHT as usize);
/// Bytes in one decoded page (`256 * 256 * 2`).
pub const PAGE_BYTES: usize = PAGE_PIXEL_COUNT * BYTES_PER_PIXEL;
/// Size of a headerless raw `.b16` file.
pub const RAW_FILE_BYTES: usize = PAGE_BYTES;
/// Size of a container header: one prefix byte plus the 128-byte slot table.
pub const CONTAINER_HEADER_BYTES: usize = 129;
/// Number of entries in the container slot table (file offsets 1..=128).
pub const SLOT_COUNT: usize = 128;
/// Slot value that marks an unused table entry.
pub const SLOT_UNUSED: u8 = 0xFF;
/// Observed value of container header byte 0. Its meaning is unknown.
pub const CONTAINER_PREFIX_BYTE: u8 = 0x00;
/// Pixel format name for stored pages.
pub const PIXEL_FORMAT: &str = "A1R5G5B5";

/// One 8-bit RGBA pixel after decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// A packed little-endian 16-bit `A1R5G5B5` pixel word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pixel16(pub u16);

impl Pixel16 {
    /// Read one pixel from two file bytes in little-endian order.
    pub const fn from_le_bytes(bytes: [u8; 2]) -> Self {
        Self(u16::from_le_bytes(bytes))
    }

    /// Write this pixel as two file bytes in little-endian order.
    pub const fn to_le_bytes(self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    /// Raw 5-bit red channel (`0..=31`).
    pub const fn r5(self) -> u8 {
        ((self.0 >> 10) & 0x1F) as u8
    }

    /// Raw 5-bit green channel (`0..=31`).
    pub const fn g5(self) -> u8 {
        ((self.0 >> 5) & 0x1F) as u8
    }

    /// Raw 5-bit blue channel (`0..=31`).
    pub const fn b5(self) -> u8 {
        (self.0 & 0x1F) as u8
    }

    /// Raw 1-bit alpha value (`0` transparent, `1` opaque).
    pub const fn alpha_bit(self) -> u8 {
        ((self.0 >> 15) & 1) as u8
    }

    /// Convert to 8-bit RGBA using bit replication for 5-bit channels.
    pub const fn to_rgba8(self) -> Rgba8 {
        Rgba8 {
            r: expand5(self.r5()),
            g: expand5(self.g5()),
            b: expand5(self.b5()),
            a: if self.alpha_bit() == 0 { 0 } else { 255 },
        }
    }
}

const fn expand5(value: u8) -> u8 {
    (value << 3) | (value >> 2)
}

/// One decoded 256 x 256 raw page with a documented pixel view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<Pixel16>,
}

impl RawPage {
    /// Decode one headerless 131,072-byte page.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != PAGE_BYTES {
            return Err(format!(
                "raw page is {} bytes, expected {PAGE_BYTES}",
                bytes.len()
            ));
        }
        let pixels = bytes
            .chunks_exact(BYTES_PER_PIXEL)
            .map(|pair| Pixel16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        Ok(Self {
            width: WIDTH,
            height: HEIGHT,
            pixels,
        })
    }

    /// Decode this page to 65,536 8-bit RGBA pixels in row-major order.
    pub fn rgba8(&self) -> Vec<Rgba8> {
        self.pixels
            .iter()
            .map(|pixel| pixel.to_rgba8())
            .collect()
    }

    /// Decode this page to a flat RGBA8 byte buffer (`r, g, b, a` per pixel).
    pub fn rgba8_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(PAGE_PIXEL_COUNT * 4);
        for pixel in &self.pixels {
            let rgba = pixel.to_rgba8();
            out.extend_from_slice(&[rgba.r, rgba.g, rgba.b, rgba.a]);
        }
        out
    }
}

/// Decode one raw 131,072-byte page to 65,536 RGBA8 pixels.
pub fn decode_raw_rgba8(page: &[u8]) -> Result<Vec<Rgba8>, String> {
    Ok(RawPage::from_bytes(page)?.rgba8())
}

/// Parsed 129-byte container header.
///
/// Byte 0 is stored in `prefix`. Bytes 1..=128 are stored in `slots`, where
/// `slots[i]` is the byte at file offset `i + 1`. An entry is either
/// `SLOT_UNUSED` or a zero-based page index. By the observed layout, the
/// non-unused entries form a permutation of `0..page_count`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerHeader {
    /// Header byte 0. Always `0` in all observed files; meaning unknown.
    pub prefix: u8,
    /// File bytes 1..=128: the 128-entry slot table.
    pub slots: [u8; SLOT_COUNT],
}

impl ContainerHeader {
    /// Validate and parse a container header against a payload page count.
    pub fn parse(header: &[u8], page_count: usize) -> Result<Self, String> {
        if header.len() < CONTAINER_HEADER_BYTES {
            return Err(format!(
                "container header is {} bytes, expected {CONTAINER_HEADER_BYTES}",
                header.len()
            ));
        }
        let prefix = header[0];
        if prefix != CONTAINER_PREFIX_BYTE {
            return Err(format!(
                "bad header: byte 0 is 0x{prefix:02X}, expected 0x{CONTAINER_PREFIX_BYTE:02X}"
            ));
        }
        if page_count == 0 {
            return Err("impossible page count: container has zero pages".to_owned());
        }
        if page_count > SLOT_COUNT {
            return Err(format!(
                "impossible page count: {page_count} pages exceed the {SLOT_COUNT}-entry container slot table"
            ));
        }

        let mut slots = [SLOT_UNUSED; SLOT_COUNT];
        slots.copy_from_slice(&header[1..CONTAINER_HEADER_BYTES]);

        // seen_slot[page] is the 1-based slot offset (file offset 1..=128)
        // that holds this page, or 0 when unseen.
        let mut seen_slot = [0u8; SLOT_COUNT];
        let mut present = 0usize;
        for (index, &page) in slots.iter().enumerate() {
            let slot_offset = index + 1;
            if page == SLOT_UNUSED {
                continue;
            }
            if page as usize >= page_count {
                return Err(format!(
                    "bad header: slot {slot_offset} references page {page}, but payload holds only {page_count} page(s)"
                ));
            }
            let page_index = page as usize;
            if seen_slot[page_index] != 0 {
                return Err(format!(
                    "bad header: duplicate page {page} in slot {slot_offset} (first seen in slot {})",
                    seen_slot[page_index]
                ));
            }
            seen_slot[page_index] = slot_offset as u8;
            present += 1;
        }

        if present != page_count {
            let missing = seen_slot
                .iter()
                .position(|&slot| slot == 0)
                .unwrap_or_default();
            return Err(format!(
                "bad header: slot table has {present} used entries, expected {page_count} (missing page {missing})"
            ));
        }

        Ok(Self { prefix, slots })
    }

    /// List `(slot_offset, page)` pairs in ascending file-offset order.
    /// Slot offsets are 1..=128 and match the byte offsets in the file.
    pub fn used_slots(&self) -> Vec<(u8, u8)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, &page)| {
                (page != SLOT_UNUSED).then_some(((index + 1) as u8, page))
            })
            .collect()
    }

    /// Minimum and maximum used slot offsets, or `None` for no used slots.
    pub fn slot_span(&self) -> Option<(u8, u8)> {
        let used = self.used_slots();
        let first = used.first()?;
        let last = used.last()?;
        Some((first.0, last.0))
    }

    /// Return true when used slots are contiguous and hold `0, 1, ..., N-1`.
    pub fn is_contiguous_ascending(&self) -> bool {
        let used = self.used_slots();
        if used.is_empty() {
            return false;
        }
        used.iter().enumerate().all(|(index, &(slot, page))| {
            page as usize == index && (index == 0 || slot == used[index - 1].0 + 1)
        })
    }
}

/// Borrowed container view with validated header and page slices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerView<'a> {
    pub header: ContainerHeader,
    pub pages: Vec<&'a [u8]>,
}

impl<'a> ContainerView<'a> {
    /// Number of payload pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Decode one payload page to its documented pixel view.
    pub fn decode_page(&self, index: usize) -> Result<RawPage, String> {
        let page = self.pages.get(index).ok_or_else(|| {
            format!(
                "page index {index} out of range (container has {} pages)",
                self.pages.len()
            )
        })?;
        RawPage::from_bytes(page)
    }
}

/// Validate and parse a container byte buffer into header and page slices.
pub fn parse_container(bytes: &[u8]) -> Result<ContainerView<'_>, String> {
    let len = bytes.len();
    if len < CONTAINER_HEADER_BYTES {
        return Err(format!(
            "invalid file size: {len} bytes; expected raw {RAW_FILE_BYTES}-byte page or container {CONTAINER_HEADER_BYTES} + N*{PAGE_BYTES} bytes (shorter than {CONTAINER_HEADER_BYTES}-byte header)"
        ));
    }

    let payload_len = len - CONTAINER_HEADER_BYTES;
    let remainder = payload_len % PAGE_BYTES;
    if remainder != 0 {
        let missing = PAGE_BYTES - remainder;
        return Err(format!(
            "invalid file size: {len} bytes is {CONTAINER_HEADER_BYTES} + {payload_len} payload bytes; payload is not a multiple of {PAGE_BYTES} (remainder {remainder}, {missing} bytes short of a whole page; truncated payload or trailing bytes)"
        ));
    }

    let page_count = payload_len / PAGE_BYTES;
    if page_count == 0 {
        return Err(format!(
            "impossible page count: container has zero {PAGE_BYTES}-byte pages (file is only the {CONTAINER_HEADER_BYTES}-byte header)"
        ));
    }
    if page_count > SLOT_COUNT {
        return Err(format!(
            "impossible page count: {page_count} pages exceed the {SLOT_COUNT}-entry container slot table"
        ));
    }

    let header = ContainerHeader::parse(&bytes[..CONTAINER_HEADER_BYTES], page_count)?;
    let pages = bytes[CONTAINER_HEADER_BYTES..]
        .chunks_exact(PAGE_BYTES)
        .collect();
    Ok(ContainerView { header, pages })
}

fn raw_summary_lines(raw: &RawPage) -> FileSummary {
    vec![
        "kind: raw".to_owned(),
        format!("width: {}", raw.width),
        format!("height: {}", raw.height),
        format!("pixel_format: {PIXEL_FORMAT}"),
        format!("bits_per_pixel: {BITS_PER_PIXEL}"),
        "entry_count: 1".to_owned(),
        format!("page_bytes: {PAGE_BYTES}"),
        "header_bytes: 0".to_owned(),
    ]
}

fn container_summary_lines(container: &ContainerView<'_>) -> FileSummary {
    let header = &container.header;
    let used = header.used_slots();
    let (slot_min, slot_max) = header.slot_span().unwrap_or((0, 0));
    let slot_layout = if header.is_contiguous_ascending() {
        "contiguous_ascending"
    } else {
        "permuted"
    };
    vec![
        "kind: container".to_owned(),
        format!("width: {WIDTH}"),
        format!("height: {HEIGHT}"),
        format!("pixel_format: {PIXEL_FORMAT}"),
        format!("bits_per_pixel: {BITS_PER_PIXEL}"),
        format!("entry_count: {}", container.page_count()),
        format!("page_bytes: {PAGE_BYTES}"),
        format!("header_bytes: {CONTAINER_HEADER_BYTES}"),
        format!("header_prefix: {}", header.prefix),
        format!("slot_table_entries: {SLOT_COUNT}"),
        format!("used_slots: {}", used.len()),
        format!("slot_min: {slot_min}"),
        format!("slot_max: {slot_max}"),
        format!("slot_layout: {slot_layout}"),
    ]
}

/// Inspect a `.b16` byte buffer and return stable summary lines.
pub fn inspect_bytes(path: &Path, bytes: &[u8]) -> DataResult<FileSummary> {
    if bytes.len() == RAW_FILE_BYTES {
        let raw = RawPage::from_bytes(bytes).map_err(|msg| DataError::new(path, msg))?;
        return Ok(raw_summary_lines(&raw));
    }
    let container = parse_container(bytes).map_err(|msg| DataError::new(path, msg))?;
    Ok(container_summary_lines(&container))
}

/// Inspect one `.b16` file and return stable summary lines without the path.
pub fn inspect_file(path: &Path) -> DataResult<FileSummary> {
    let bytes =
        fs::read(path).map_err(|err| DataError::new(path, format!("read failed: {err}")))?;
    inspect_bytes(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn synthetic_header(page_count: usize, first_slot: usize) -> [u8; CONTAINER_HEADER_BYTES] {
        let mut header = [SLOT_UNUSED; CONTAINER_HEADER_BYTES];
        header[0] = CONTAINER_PREFIX_BYTE;
        for page in 0..page_count {
            header[first_slot + page] = page as u8;
        }
        header
    }

    fn synthetic_container(page_count: usize, first_slot: usize) -> Vec<u8> {
        let header = synthetic_header(page_count, first_slot);
        let mut bytes = Vec::with_capacity(CONTAINER_HEADER_BYTES + page_count * PAGE_BYTES);
        bytes.extend_from_slice(&header);
        for page_index in 0..page_count {
            let mut page = vec![0u8; PAGE_BYTES];
            let tag = (page_index as u16 + 1).to_le_bytes();
            page[0..2].copy_from_slice(&tag);
            page[PAGE_BYTES - 2..].copy_from_slice(&tag);
            bytes.extend_from_slice(&page);
        }
        bytes
    }

    #[test]
    fn decodes_raw_page_little_endian_a1r5g5b5() {
        let mut bytes = vec![0u8; RAW_FILE_BYTES];
        // Pixel 10: opaque, r=31, g=0, b=1 -> V = 0x8000 | 0x7C00 | 1 = 0xFC01.
        bytes[20..22].copy_from_slice(&[0x01, 0xFC]);
        // Pixel 11: transparent, r=0, g=31, b=0 -> V = 0x03E0.
        bytes[22..24].copy_from_slice(&[0xE0, 0x03]);
        // Pixel 12: opaque, r=0, g=0, b=31 -> V = 0x801F.
        bytes[24..26].copy_from_slice(&[0x1F, 0x80]);

        let page = RawPage::from_bytes(&bytes).expect("decode raw page");
        assert_eq!(page.width, 256);
        assert_eq!(page.height, 256);
        assert_eq!(page.pixels.len(), PAGE_PIXEL_COUNT);

        assert_eq!(page.pixels[10], Pixel16(0xFC01));
        assert_eq!(page.pixels[10].r5(), 31);
        assert_eq!(page.pixels[10].g5(), 0);
        assert_eq!(page.pixels[10].b5(), 1);
        assert_eq!(page.pixels[10].alpha_bit(), 1);
        assert_eq!(
            page.pixels[10].to_rgba8(),
            Rgba8 {
                r: 255,
                g: 0,
                b: 8,
                a: 255
            }
        );

        assert_eq!(page.pixels[11], Pixel16(0x03E0));
        assert_eq!(page.pixels[11].alpha_bit(), 0);
        assert_eq!(
            page.pixels[11].to_rgba8(),
            Rgba8 {
                r: 0,
                g: 255,
                b: 0,
                a: 0
            }
        );

        assert_eq!(page.pixels[12].to_rgba8().b, 255);
        assert_eq!(page.pixels[12].to_rgba8().a, 255);
        assert_eq!(page.pixels[0], Pixel16(0));
        assert_eq!(page.pixels[0].to_rgba8().a, 0);

        let rgba = page.rgba8_bytes();
        assert_eq!(rgba.len(), PAGE_PIXEL_COUNT * 4);
        assert_eq!(&rgba[40..44], &[255, 0, 8, 255]);
        assert_eq!(&rgba[44..48], &[0, 255, 0, 0]);
        assert_eq!(decode_raw_rgba8(&bytes).unwrap(), page.rgba8());
    }

    #[test]
    fn raw_summary_reports_raw_layout() {
        let bytes = vec![0u8; RAW_FILE_BYTES];
        let lines = inspect_bytes(Path::new("synthetic.b16"), &bytes).expect("raw summary");
        assert_eq!(
            lines,
            vec![
                "kind: raw".to_owned(),
                "width: 256".to_owned(),
                "height: 256".to_owned(),
                "pixel_format: A1R5G5B5".to_owned(),
                "bits_per_pixel: 16".to_owned(),
                "entry_count: 1".to_owned(),
                "page_bytes: 131072".to_owned(),
                "header_bytes: 0".to_owned(),
            ]
        );
    }

    #[test]
    fn parses_container_header_and_pages() {
        let bytes = synthetic_container(3, 35);
        let view = parse_container(&bytes).expect("parse container");

        assert_eq!(view.page_count(), 3);
        assert_eq!(view.header.prefix, 0);
        assert_eq!(view.header.used_slots(), vec![(35, 0), (36, 1), (37, 2)]);
        assert_eq!(view.header.slot_span(), Some((35, 37)));
        assert!(view.header.is_contiguous_ascending());
        assert_eq!(view.pages[0].len(), PAGE_BYTES);

        let page = view.decode_page(1).expect("decode page 1");
        assert_eq!(page.width, 256);
        assert_eq!(page.height, 256);
        assert_eq!(page.pixels.len(), PAGE_PIXEL_COUNT);
        assert_eq!(page.pixels[0], Pixel16(2));
        assert_eq!(page.pixels[PAGE_PIXEL_COUNT - 1], Pixel16(2));

        let err = view.decode_page(3).expect_err("out of range page");
        assert!(err.contains("out of range"));
    }

    #[test]
    fn container_summary_reports_metadata_and_slots() {
        let bytes = synthetic_container(2, 35);
        let lines = inspect_bytes(Path::new("synthetic.b16"), &bytes).expect("summary");
        assert_eq!(
            lines,
            vec![
                "kind: container".to_owned(),
                "width: 256".to_owned(),
                "height: 256".to_owned(),
                "pixel_format: A1R5G5B5".to_owned(),
                "bits_per_pixel: 16".to_owned(),
                "entry_count: 2".to_owned(),
                "page_bytes: 131072".to_owned(),
                "header_bytes: 129".to_owned(),
                "header_prefix: 0".to_owned(),
                "slot_table_entries: 128".to_owned(),
                "used_slots: 2".to_owned(),
                "slot_min: 35".to_owned(),
                "slot_max: 36".to_owned(),
                "slot_layout: contiguous_ascending".to_owned(),
            ]
        );
    }

    #[test]
    fn accepts_permuted_slot_table_and_reports_layout() {
        let mut header = synthetic_header(2, 35);
        header[35] = 1;
        header[36] = 0;
        let mut bytes = header.to_vec();
        bytes.extend_from_slice(&vec![0u8; PAGE_BYTES]);
        bytes.extend_from_slice(&vec![0u8; PAGE_BYTES]);

        let view = parse_container(&bytes).expect("permuted container");
        assert!(!view.header.is_contiguous_ascending());
        let lines = inspect_bytes(Path::new("synthetic.b16"), &bytes).expect("summary");
        assert!(lines.contains(&"slot_layout: permuted".to_owned()));
    }

    #[test]
    fn rejects_invalid_file_sizes_and_truncated_payloads() {
        let err = RawPage::from_bytes(&vec![0u8; PAGE_BYTES - 2]).expect_err("short raw page");
        assert!(err.contains("expected 131072"));

        let err = inspect_bytes(Path::new("short.b16"), &vec![0u8; 64]).expect_err("tiny file");
        assert!(err.message.contains("invalid file size"));
        assert!(err.message.contains("shorter than 129-byte header"));

        let err = inspect_bytes(Path::new("short-raw.b16"), &vec![0u8; RAW_FILE_BYTES - 1])
            .expect_err("truncated raw candidate");
        assert!(err.message.contains("invalid file size"));
        assert!(err.message.contains("not a multiple of 131072"));

        let bytes = synthetic_container(2, 35);
        let err = inspect_bytes(Path::new("truncated.b16"), &bytes[..bytes.len() - 7])
            .expect_err("truncated payload");
        assert!(err.message.contains("invalid file size"));
        assert!(err.message.contains("truncated payload"));

        let mut trailing = bytes.clone();
        trailing.push(0);
        let err = inspect_bytes(Path::new("trailing.b16"), &trailing).expect_err("trailing byte");
        assert!(err.message.contains("invalid file size"));
        assert!(err.message.contains("trailing bytes"));
    }

    #[test]
    fn rejects_impossible_page_counts() {
        let header_only = vec![0u8; CONTAINER_HEADER_BYTES];
        let err = inspect_bytes(Path::new("empty.b16"), &header_only).expect_err("zero pages");
        assert!(err.message.contains("impossible page count"));
        assert!(err.message.contains("zero"));

        let too_many = vec![0u8; CONTAINER_HEADER_BYTES + (SLOT_COUNT + 1) * PAGE_BYTES];
        let err = inspect_bytes(Path::new("huge.b16"), &too_many).expect_err("too many pages");
        assert!(err.message.contains("impossible page count"));
        assert!(err.message.contains("exceed"));
    }

    #[test]
    fn rejects_bad_container_headers() {
        let good = synthetic_container(2, 35);

        let mut bad_prefix = good.clone();
        bad_prefix[0] = 1;
        let err = inspect_bytes(Path::new("prefix.b16"), &bad_prefix).expect_err("bad prefix");
        assert!(err.message.contains("bad header"));
        assert!(err.message.contains("byte 0"));

        let mut out_of_range = good.clone();
        out_of_range[36] = 2;
        let err =
            inspect_bytes(Path::new("range.b16"), &out_of_range).expect_err("page out of range");
        assert!(err.message.contains("bad header"));
        assert!(err.message.contains("references page 2"));

        let mut duplicate = good.clone();
        duplicate[36] = 0;
        let err = inspect_bytes(Path::new("duplicate.b16"), &duplicate).expect_err("duplicate");
        assert!(err.message.contains("bad header"));
        assert!(err.message.contains("duplicate page 0"));

        let mut missing = good;
        missing[36] = SLOT_UNUSED;
        let err = inspect_bytes(Path::new("missing.b16"), &missing).expect_err("missing page");
        assert!(err.message.contains("bad header"));
        assert!(err.message.contains("has 1 used entries, expected 2"));
        assert!(err.message.contains("missing page 1"));
    }

    #[test]
    fn missing_file_returns_read_error() {
        let err = inspect_file(Path::new("definitely-not-a-real-b16-file.b16"))
            .expect_err("missing file must fail");
        assert!(err.message.contains("read failed"));
    }
}
