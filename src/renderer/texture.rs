//! Texture input validation and `.b16` decoding for the renderer.
//!
//! `.b16` parsing lives in [`crate::data::b16`]. This module only validates
//! RGBA8 buffers and converts already-decoded `.b16` pages to RGBA8.

use crate::data::b16;

use super::config::{MAX_DIMENSION, RendererError};

/// Decoded RGBA8 image ready for GPU upload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Validate RGBA texture dimensions and data length.
///
/// Returns the expected byte count on success.
pub(crate) fn validate_rgba(
    width: u32,
    height: u32,
    data_len: usize,
) -> Result<usize, RendererError> {
    if width == 0 || height == 0 {
        return Err(RendererError::InvalidTexture(format!(
            "texture dimensions {width}x{height} must be greater than zero"
        )));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(RendererError::InvalidTexture(format!(
            "texture dimensions {width}x{height} exceed the maximum supported dimension {MAX_DIMENSION}"
        )));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| {
            RendererError::InvalidTexture(format!(
                "texture dimensions {width}x{height} overflow the byte count"
            ))
        })?;
    if data_len != expected {
        return Err(RendererError::InvalidTexture(format!(
            "RGBA texture {width}x{height} expects {expected} bytes ({width}x{height}x4), got {data_len}"
        )));
    }
    Ok(expected)
}

/// Convert one decoded `.b16` page to RGBA8 using the page's public pixel API.
pub(crate) fn raw_page_to_rgba(page: &b16::RawPage) -> Result<RgbaImage, RendererError> {
    let pixel_count = (page.width as usize)
        .checked_mul(page.height as usize)
        .ok_or_else(|| {
            RendererError::InvalidTexture(format!(
                "decoded .b16 page dimensions {}x{} overflow",
                page.width, page.height
            ))
        })?;
    if page.pixels.len() != pixel_count {
        return Err(RendererError::InvalidTexture(format!(
            "decoded .b16 page has {} pixels, expected {pixel_count} for {}x{}",
            page.pixels.len(),
            page.width,
            page.height
        )));
    }
    let pixels = page.rgba8_bytes();
    validate_rgba(page.width, page.height, pixels.len())?;
    Ok(RgbaImage {
        width: page.width,
        height: page.height,
        pixels,
    })
}

/// Decode one headerless raw `.b16` page with [`b16::RawPage::from_bytes`].
pub(crate) fn decode_b16_page(page_bytes: &[u8]) -> Result<RgbaImage, RendererError> {
    let page = b16::RawPage::from_bytes(page_bytes)
        .map_err(|message| RendererError::InvalidTexture(format!("invalid .b16 page: {message}")))?;
    raw_page_to_rgba(&page)
}

/// Decode a raw `.b16` page or a `.b16` container into one image per page.
///
/// Raw pages produce a single image. Containers produce one image per payload
/// page in page-index order (0..page_count), using
/// [`b16::parse_container`] and [`b16::ContainerView::decode_page`].
pub(crate) fn decode_b16_pages(bytes: &[u8]) -> Result<Vec<RgbaImage>, RendererError> {
    if bytes.len() == b16::RAW_FILE_BYTES {
        return Ok(vec![decode_b16_page(bytes)?]);
    }

    let container = b16::parse_container(bytes).map_err(|message| {
        RendererError::InvalidTexture(format!("invalid .b16 container: {message}"))
    })?;
    let mut images = Vec::with_capacity(container.page_count());
    for index in 0..container.page_count() {
        let page = container.decode_page(index).map_err(|message| {
            RendererError::InvalidTexture(format!(
                "invalid .b16 container page {index}: {message}"
            ))
        })?;
        images.push(raw_page_to_rgba(&page)?);
    }
    Ok(images)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::b16::{CONTAINER_HEADER_BYTES, PAGE_BYTES, RAW_FILE_BYTES, SLOT_UNUSED};
    use crate::renderer::config::RendererError;

    fn synthetic_page() -> Vec<u8> {
        let mut bytes = vec![0u8; RAW_FILE_BYTES];
        // Pixel 0 (top-left): opaque red, r = 31 -> V = 0x8000 | 0x7C00 = 0xFC00.
        bytes[0..2].copy_from_slice(&0xFC00u16.to_le_bytes());
        // Pixel 1: opaque green, g = 31 -> V = 0x8000 | 0x03E0 = 0x83E0.
        bytes[2..4].copy_from_slice(&0x83E0u16.to_le_bytes());
        // Pixel 2: transparent (alpha bit 0), r = 31, g = 31, b = 31.
        bytes[4..6].copy_from_slice(&0x7FFFu16.to_le_bytes());
        // Last pixel: opaque blue, b = 31 -> V = 0x801F.
        let last = PAGE_BYTES - 2;
        bytes[last..last + 2].copy_from_slice(&0x801Fu16.to_le_bytes());
        bytes
    }

    #[test]
    fn validate_rgba_rejects_bad_dimensions_and_lengths() {
        assert_eq!(validate_rgba(2, 2, 16).unwrap(), 16);
        assert!(matches!(
            validate_rgba(0, 2, 0),
            Err(RendererError::InvalidTexture(_))
        ));
        assert!(matches!(
            validate_rgba(2, 0, 0),
            Err(RendererError::InvalidTexture(_))
        ));
        assert!(matches!(
            validate_rgba(MAX_DIMENSION + 1, 1, 0),
            Err(RendererError::InvalidTexture(_))
        ));
        let err = validate_rgba(2, 2, 15).unwrap_err();
        assert!(err.to_string().contains("expects 16 bytes"));
    }

    #[test]
    fn decode_b16_page_uses_b16_pixel_decoding() {
        let image = decode_b16_page(&synthetic_page()).expect("decode page");
        assert_eq!((image.width, image.height), (256, 256));
        assert_eq!(image.pixels.len(), 256 * 256 * 4);
        assert_eq!(&image.pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&image.pixels[4..8], &[0, 255, 0, 255]);
        assert_eq!(&image.pixels[8..12], &[255, 255, 255, 0]);
        assert_eq!(
            &image.pixels[image.pixels.len() - 4..],
            &[0, 0, 255, 255]
        );

        let err = decode_b16_page(&[0u8; 16]).expect_err("short page");
        assert!(matches!(err, RendererError::InvalidTexture(_)));
        assert!(err.to_string().contains("invalid .b16 page"));
    }

    #[test]
    fn malformed_decoded_page_is_rejected_without_panic() {
        let page = b16::RawPage {
            width: 2,
            height: 2,
            pixels: vec![b16::Pixel16(0)],
        };
        let err = raw_page_to_rgba(&page).expect_err("pixel count mismatch");
        assert!(matches!(err, RendererError::InvalidTexture(_)));
        assert!(err.to_string().contains("expected 4"));
    }

    #[test]
    fn decode_b16_pages_handles_raw_and_container_inputs() {
        let raw = decode_b16_pages(&synthetic_page()).expect("raw pages");
        assert_eq!(raw.len(), 1);
        assert_eq!(raw[0].width, 256);

        let mut container = vec![SLOT_UNUSED; CONTAINER_HEADER_BYTES];
        container[0] = 0;
        container[35] = 0;
        container[36] = 1;
        container.extend_from_slice(&synthetic_page());
        let mut second = vec![0u8; PAGE_BYTES];
        second[0..2].copy_from_slice(&0x801Fu16.to_le_bytes());
        container.extend_from_slice(&second);

        let pages = decode_b16_pages(&container).expect("container pages");
        assert_eq!(pages.len(), 2);
        assert_eq!(&pages[0].pixels[0..4], &[255, 0, 0, 255]);
        assert_eq!(&pages[1].pixels[0..4], &[0, 0, 255, 255]);

        let err = decode_b16_pages(&[0u8; 7]).expect_err("truncated input");
        assert!(matches!(err, RendererError::InvalidTexture(_)));
        assert!(err.to_string().contains("invalid .b16 container"));
    }
}
