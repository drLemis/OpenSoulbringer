//! Texture descriptor validation and source/surface pixel conversion.
//!
//! The adapter supports the formats used by the game paths plus simple
//! conversions for the other 16/32-bit source formats listed in
//! `docs/RENDERER_API.md`.

use crate::renderer::MAX_DIMENSION;

use super::error::D3d7Error;
use super::types::{
    FORMAT_A1R5G5B5, FORMAT_A4R4G4B4, FORMAT_A8R8G8B8, FORMAT_PALETTE8, FORMAT_R5G6B5, FORMAT_RGB8,
    FORMAT_X1R5G5B5, FORMAT_X8R8G8B8, Palette, TextureDesc,
};

pub(crate) fn expand5(value: u8) -> u8 {
    (value << 3) | (value >> 2)
}

pub(crate) fn expand6(value: u8) -> u8 {
    (value << 2) | (value >> 4)
}

pub(crate) fn expand4(value: u8) -> u8 {
    (value << 4) | value
}

fn quantize5(value: u8) -> u8 {
    expand5(value >> 3)
}

fn quantize6(value: u8) -> u8 {
    expand6(value >> 2)
}

fn quantize4(value: u8) -> u8 {
    expand4(value >> 4)
}

/// Compute the requested surface size using the DLL's `FUN_1000f800` rule.
pub(crate) fn surface_size(
    width: u32,
    height: u32,
    size_flags: u32,
) -> Result<(u32, u32), D3d7Error> {
    if width == 0 || height == 0 {
        return Err(D3d7Error::InvalidTextureData(format!(
            "texture dimensions {width}x{height} must be greater than zero"
        )));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(D3d7Error::InvalidTextureData(format!(
            "texture dimensions {width}x{height} exceed maximum {MAX_DIMENSION}"
        )));
    }
    let min_dimension = width.min(height);
    let mut power = 1u32 << min_dimension.ilog2();
    if power >= 512 && (size_flags & 0x80) != 0 {
        power = 256;
    }
    let size = if power == width && power == height {
        power
    } else if (size_flags & 0x20) != 0 {
        power.saturating_mul(2)
    } else {
        power
    };
    if size == 0 || size > MAX_DIMENSION {
        return Err(D3d7Error::InvalidTextureData(format!(
            "surface size {size}x{size} exceeds maximum {MAX_DIMENSION}"
        )));
    }
    Ok((size, size))
}

/// Return true when this adapter can decode the source format code.
pub(crate) fn is_supported_source_format(code: u32) -> bool {
    matches!(
        code,
        FORMAT_PALETTE8
            | FORMAT_A4R4G4B4
            | FORMAT_A1R5G5B5
            | FORMAT_X1R5G5B5
            | FORMAT_R5G6B5
            | FORMAT_RGB8
            | FORMAT_X8R8G8B8
            | FORMAT_A8R8G8B8
    )
}

/// Return true when this adapter can encode the surface format code.
pub(crate) fn is_supported_surface_format(code: u32) -> bool {
    matches!(
        code,
        0 | FORMAT_A4R4G4B4
            | FORMAT_A1R5G5B5
            | FORMAT_X1R5G5B5
            | FORMAT_R5G6B5
            | FORMAT_X8R8G8B8
            | FORMAT_A8R8G8B8
    )
}

pub(crate) fn source_bytes_per_pixel(code: u32) -> Option<usize> {
    match code {
        FORMAT_PALETTE8 => Some(1),
        FORMAT_A4R4G4B4 | FORMAT_A1R5G5B5 | FORMAT_X1R5G5B5 | FORMAT_R5G6B5 => Some(2),
        FORMAT_RGB8 => Some(3),
        FORMAT_X8R8G8B8 | FORMAT_A8R8G8B8 => Some(4),
        _ => None,
    }
}

/// Decode tightly packed source pixels to RGBA8 using the descriptor format.
///
/// `FORMAT_A8R8G8B8` is accepted as raw bytes `R, G, B, A` and
/// `FORMAT_X8R8G8B8` as bytes `R, G, B, X` with opaque alpha. Other 16/24-bit
/// formats follow their little-endian DirectDraw bit layouts.
pub(crate) fn decode_source(
    desc: &TextureDesc,
    pixels: &[u8],
    palette_override: Option<&Palette>,
) -> Result<Vec<u8>, D3d7Error> {
    if desc.source_width == 0 || desc.source_height == 0 {
        return Err(D3d7Error::InvalidTextureData(format!(
            "source dimensions {}x{} must be greater than zero",
            desc.source_width, desc.source_height
        )));
    }
    let Some(bytes_per_pixel) = source_bytes_per_pixel(desc.source_format) else {
        return Err(D3d7Error::UnsupportedFormat {
            context: "source",
            code: desc.source_format,
        });
    };
    let pixel_count = (desc.source_width as usize)
        .checked_mul(desc.source_height as usize)
        .ok_or_else(|| D3d7Error::InvalidTextureData("source pixel count overflow".to_owned()))?;
    let expected = pixel_count
        .checked_mul(bytes_per_pixel)
        .ok_or_else(|| D3d7Error::InvalidTextureData("source byte count overflow".to_owned()))?;
    if pixels.len() != expected {
        return Err(D3d7Error::InvalidTextureData(format!(
            "source {}x{} format 0x{:X} expects {expected} bytes, got {}",
            desc.source_width,
            desc.source_height,
            desc.source_format,
            pixels.len()
        )));
    }
    let mut out = Vec::with_capacity(pixel_count * 4);
    match desc.source_format {
        FORMAT_PALETTE8 => {
            let palette = palette_override
                .or(desc.palette.as_ref())
                .ok_or(D3d7Error::MissingPalette)?;
            for &index in pixels {
                let entry = palette.rgba(index);
                out.extend_from_slice(&entry);
            }
        }
        FORMAT_A4R4G4B4 => {
            for chunk in pixels.chunks_exact(2) {
                let word = u16::from_le_bytes([chunk[0], chunk[1]]);
                let a = expand4(((word >> 12) & 0xF) as u8);
                let r = expand4(((word >> 8) & 0xF) as u8);
                let g = expand4(((word >> 4) & 0xF) as u8);
                let b = expand4((word & 0xF) as u8);
                out.extend_from_slice(&[r, g, b, a]);
            }
        }
        FORMAT_A1R5G5B5 | FORMAT_X1R5G5B5 => {
            let use_alpha = desc.source_format == FORMAT_A1R5G5B5;
            for chunk in pixels.chunks_exact(2) {
                let word = u16::from_le_bytes([chunk[0], chunk[1]]);
                let a = if use_alpha && ((word >> 15) & 1) == 0 {
                    0
                } else {
                    255
                };
                let r = expand5(((word >> 10) & 0x1F) as u8);
                let g = expand5(((word >> 5) & 0x1F) as u8);
                let b = expand5((word & 0x1F) as u8);
                out.extend_from_slice(&[r, g, b, a]);
            }
        }
        FORMAT_R5G6B5 => {
            for chunk in pixels.chunks_exact(2) {
                let word = u16::from_le_bytes([chunk[0], chunk[1]]);
                let r = expand5(((word >> 11) & 0x1F) as u8);
                let g = expand6(((word >> 5) & 0x3F) as u8);
                let b = expand5((word & 0x1F) as u8);
                out.extend_from_slice(&[r, g, b, 255]);
            }
        }
        FORMAT_RGB8 => {
            for chunk in pixels.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        FORMAT_X8R8G8B8 => {
            for chunk in pixels.chunks_exact(4) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        FORMAT_A8R8G8B8 => {
            out.extend_from_slice(pixels);
        }
        _ => {
            return Err(D3d7Error::UnsupportedFormat {
                context: "source",
                code: desc.source_format,
            });
        }
    }
    Ok(out)
}

/// Resize RGBA8 data with nearest-neighbor sampling (the DLL's `FUN_1000f880`
/// nearest resize path). Returns the input copy when dimensions match.
pub(crate) fn resize_nearest(
    rgba: &[u8],
    source_width: u32,
    source_height: u32,
    dest_width: u32,
    dest_height: u32,
) -> Vec<u8> {
    if source_width == dest_width && source_height == dest_height {
        return rgba.to_vec();
    }
    let mut out = Vec::with_capacity((dest_width as usize) * (dest_height as usize) * 4);
    for y in 0..dest_height {
        let source_y = ((y as u64) * (source_height as u64) / (dest_height as u64))
            .min((source_height - 1) as u64) as u32;
        for x in 0..dest_width {
            let source_x = ((x as u64) * (source_width as u64) / (dest_width as u64))
                .min((source_width - 1) as u64) as u32;
            let offset = ((source_y as usize) * (source_width as usize) + source_x as usize) * 4;
            out.extend_from_slice(&rgba[offset..offset + 4]);
        }
    }
    out
}

/// Quantize RGBA8 pixels to the requested surface format.
///
/// The wgpu renderer always stores `Rgba8Unorm`. The A1R5G5B5, A4R4G4B4,
/// X1R5G5B5, and R5G6B5 paths reproduce the 16-bit surface quantization with
/// bit replication. `0` and `FORMAT_A8R8G8B8` preserve RGBA8 unchanged.
pub(crate) fn quantize_surface(
    rgba: &[u8],
    width: u32,
    height: u32,
    surface_format: u32,
) -> Result<Vec<u8>, D3d7Error> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| D3d7Error::InvalidTextureData("surface pixel count overflow".to_owned()))?;
    if rgba.len() != expected {
        return Err(D3d7Error::InvalidTextureData(format!(
            "surface {width}x{height} expects {expected} RGBA bytes, got {}",
            rgba.len()
        )));
    }
    if !is_supported_surface_format(surface_format) {
        return Err(D3d7Error::UnsupportedFormat {
            context: "surface",
            code: surface_format,
        });
    }
    if surface_format == 0 || surface_format == FORMAT_A8R8G8B8 {
        return Ok(rgba.to_vec());
    }
    let mut out = Vec::with_capacity(rgba.len());
    for pixel in rgba.chunks_exact(4) {
        let r = pixel[0];
        let g = pixel[1];
        let b = pixel[2];
        let a = pixel[3];
        let quantized = match surface_format {
            FORMAT_A1R5G5B5 => [
                quantize5(r),
                quantize5(g),
                quantize5(b),
                if a >= 128 { 255 } else { 0 },
            ],
            FORMAT_X1R5G5B5 => [quantize5(r), quantize5(g), quantize5(b), 255],
            FORMAT_A4R4G4B4 => [quantize4(r), quantize4(g), quantize4(b), quantize4(a)],
            FORMAT_R5G6B5 => [quantize5(r), quantize6(g), quantize5(b), 255],
            FORMAT_X8R8G8B8 => [r, g, b, 255],
            _ => [r, g, b, a],
        };
        out.extend_from_slice(&quantized);
    }
    Ok(out)
}
