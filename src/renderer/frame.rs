//! CPU-side RGBA frame target and PNG capture.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::Path;

use super::config::RendererError;

/// One rendered RGBA8 frame in row-major order, top row first.
///
/// Each pixel is four bytes: `r, g, b, a`. The renderer target and textures use
/// the non-sRGB `Rgba8Unorm` format, so stored bytes match the 8-bit color
/// values shown here without gamma conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaFrame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl RgbaFrame {
    /// Build a frame from raw RGBA8 bytes.
    ///
    /// Returns [`RendererError::InvalidFrame`] when a dimension is zero,
    /// exceeds `u32` size limits, or `pixels.len()` is not `width * height * 4`.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, RendererError> {
        if width == 0 || height == 0 {
            return Err(RendererError::InvalidFrame(format!(
                "frame dimensions {width}x{height} must be greater than zero"
            )));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|count| count.checked_mul(4))
            .ok_or_else(|| {
                RendererError::InvalidFrame(format!(
                    "frame dimensions {width}x{height} overflow the byte count"
                ))
            })?;
        if pixels.len() != expected {
            return Err(RendererError::InvalidFrame(format!(
                "frame {width}x{height} expects {expected} RGBA bytes, got {}",
                pixels.len()
            )));
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Frame width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Frame height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed RGBA8 pixels, row-major from the top row.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Consume the frame and return its RGBA8 bytes.
    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    /// Read one pixel as `[r, g, b, a]`, or `None` when out of bounds.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let offset = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let px = self.pixels.get(offset..offset + 4)?;
        Some([px[0], px[1], px[2], px[3]])
    }

    /// Encode the frame as an 8-bit RGBA PNG at `path`.
    ///
    /// Parent directories are created when missing. Errors are returned as
    /// [`RendererError::Io`] and never panic.
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), RendererError> {
        let path = path.as_ref();
        let path_text = path.display().to_string();

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|err| RendererError::Io {
                    path: path_text.clone(),
                    message: format!("cannot create parent directory: {err}"),
                })?;
            }
        }

        let file = File::create(path).map_err(|err| RendererError::Io {
            path: path_text.clone(),
            message: format!("cannot create file: {err}"),
        })?;
        let writer = BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);

        let io_err = |err: png::EncodingError| RendererError::Io {
            path: path_text.clone(),
            message: format!("PNG encode failed: {err}"),
        };
        let mut png_writer = encoder.write_header().map_err(io_err)?;
        png_writer.write_image_data(&self.pixels).map_err(io_err)?;
        png_writer.finish().map_err(io_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    fn temp_path(name: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push("opensoulbringer_renderer_unit_tests");
        path.push(format!("{}_{}.png", name, std::process::id()));
        path
    }

    #[test]
    fn frame_validates_size_and_data_length() {
        let frame = RgbaFrame::new(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]).expect("valid frame");
        assert_eq!(frame.width(), 2);
        assert_eq!(frame.height(), 1);
        assert_eq!(frame.pixels().len(), 8);
        assert_eq!(frame.pixel(0, 0), Some([1, 2, 3, 4]));
        assert_eq!(frame.pixel(1, 0), Some([5, 6, 7, 8]));
        assert_eq!(frame.pixel(2, 0), None);
        assert_eq!(frame.pixel(0, 1), None);

        assert!(matches!(
            RgbaFrame::new(0, 1, vec![]),
            Err(RendererError::InvalidFrame(_))
        ));
        assert!(matches!(
            RgbaFrame::new(2, 2, vec![0; 15]),
            Err(RendererError::InvalidFrame(_))
        ));
    }

    #[test]
    fn png_capture_round_trips_through_decoder() {
        let pixels: Vec<u8> = (0..4 * 3 * 4).map(|value| (value * 3) as u8).collect();
        let frame = RgbaFrame::new(4, 3, pixels.clone()).expect("frame");
        let path = temp_path("round_trip");
        frame.save_png(&path).expect("save png");

        let on_disk = fs::read(&path).expect("read png file");
        assert_eq!(
            &on_disk[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );

        let decoder = png::Decoder::new(BufReader::new(File::open(&path).expect("open png")));
        let mut reader = decoder.read_info().expect("png header");
        let mut decoded = vec![0u8; reader.output_buffer_size().expect("png output size")];
        let info = reader.next_frame(&mut decoded).expect("png frame");
        assert_eq!((info.width, info.height), (4, 3));
        assert_eq!(&decoded[..info.buffer_size()], pixels.as_slice());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn png_save_reports_io_errors() {
        let dir = std::env::temp_dir().join(format!(
            "opensoulbringer_renderer_unit_tests_dir_{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        let frame = RgbaFrame::new(1, 1, vec![0, 0, 0, 255]).expect("frame");
        let err = frame.save_png(&dir).expect_err("directory path must fail");
        assert!(matches!(err, RendererError::Io { .. }));
        let _ = fs::remove_dir_all(&dir);
    }
}
