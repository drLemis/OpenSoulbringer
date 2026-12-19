//! Configuration, backend selection types, and errors for the renderer.

use std::fmt;

/// Width of the game's virtual UI canvas in canvas units.
pub const UI_CANVAS_WIDTH: u32 = 640;
/// Height of the game's virtual UI canvas in canvas units.
pub const UI_CANVAS_HEIGHT: u32 = 480;
/// Largest accepted output or texture dimension in pixels.
pub const MAX_DIMENSION: u32 = 8192;

/// Backend preference passed to [`Renderer::new`](crate::renderer::Renderer::new).
///
/// [`BackendPreference::Auto`] is the default. It tries Direct3D 12 first on
/// Windows and falls back to Vulkan, uses Metal on macOS, and uses Vulkan on
/// Linux. The explicit variants require that backend and return
/// [`RendererError::NoAdapter`] when it cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BackendPreference {
    /// Try the native default backend: Direct3D 12 then Vulkan on Windows,
    /// Metal on macOS, and Vulkan on Linux.
    #[default]
    Auto,
    /// Require the Direct3D 12 backend.
    D3D12,
    /// Require the Vulkan backend.
    Vulkan,
    /// Require the Metal backend.
    Metal,
}

impl BackendPreference {
    /// Short lowercase name used in diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::D3D12 => "d3d12",
            Self::Vulkan => "vulkan",
            Self::Metal => "metal",
        }
    }
}

impl fmt::Display for BackendPreference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Backend that the renderer actually selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackendKind {
    /// Direct3D 12.
    D3D12,
    /// Vulkan.
    Vulkan,
    /// Metal.
    Metal,
}

impl BackendKind {
    /// Short lowercase name used in diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::D3D12 => "d3d12",
            Self::Vulkan => "vulkan",
            Self::Metal => "metal",
        }
    }
}

impl fmt::Display for BackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How the renderer is intended to be used.
///
/// Both modes render into an offscreen RGBA8 target and return an
/// [`RgbaFrame`](crate::renderer::RgbaFrame) from `end_frame`. `Windowed`
/// marks a configuration used with
/// [`run_windowed`](crate::renderer::run_windowed), which owns the window and
/// presents the offscreen frame. A `Windowed` renderer created directly with
/// `Renderer::new` still renders headless and opens no window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OutputMode {
    /// Offscreen rendering with CPU readback only.
    #[default]
    Headless,
    /// Offscreen rendering plus optional presentation through a window.
    Windowed,
}

/// Complete renderer configuration.
///
/// The virtual UI canvas is fixed at [`UI_CANVAS_WIDTH`] x
/// [`UI_CANVAS_HEIGHT`] (640x480). `width` and `height` are the output frame
/// dimensions in pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderConfig {
    /// Backend preference. Defaults to [`BackendPreference::Auto`].
    pub backend: BackendPreference,
    /// Output mode. Defaults to [`OutputMode::Headless`].
    pub output: OutputMode,
    /// Output frame width in pixels.
    pub width: u32,
    /// Output frame height in pixels.
    pub height: u32,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            backend: BackendPreference::Auto,
            output: OutputMode::Headless,
            width: UI_CANVAS_WIDTH,
            height: UI_CANVAS_HEIGHT,
        }
    }
}

impl RenderConfig {
    /// Headless configuration with the default `Auto` backend preference.
    pub fn headless(width: u32, height: u32) -> Self {
        Self {
            backend: BackendPreference::Auto,
            output: OutputMode::Headless,
            width,
            height,
        }
    }

    /// Windowed configuration with the default `Auto` backend preference.
    pub fn windowed(width: u32, height: u32) -> Self {
        Self {
            backend: BackendPreference::Auto,
            output: OutputMode::Windowed,
            width,
            height,
        }
    }

    /// Return this configuration with a different backend preference.
    pub fn with_backend(mut self, backend: BackendPreference) -> Self {
        self.backend = backend;
        self
    }

    /// Check the output dimensions and reject zero or oversized values.
    pub fn validate(&self) -> Result<(), RendererError> {
        validate_output_size(self.width, self.height)
    }
}

/// Validate an output width and height pair.
pub(crate) fn validate_output_size(width: u32, height: u32) -> Result<(), RendererError> {
    validate_dimension("width", width)?;
    validate_dimension("height", height)
}

fn validate_dimension(name: &str, value: u32) -> Result<(), RendererError> {
    if value == 0 {
        return Err(RendererError::InvalidConfig(format!(
            "output {name} must be greater than 0"
        )));
    }
    if value > MAX_DIMENSION {
        return Err(RendererError::InvalidConfig(format!(
            "output {name} {value} exceeds the maximum supported dimension {MAX_DIMENSION}"
        )));
    }
    Ok(())
}

/// Error returned by renderer initialization, drawing, texture operations,
/// frame capture, and windowed presentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RendererError {
    /// Invalid configuration, resize size, or clip rectangle.
    InvalidConfig(String),
    /// Invalid texture data, invalid texture dimensions, or unknown/released texture handle.
    InvalidTexture(String),
    /// Invalid draw parameters such as a non-finite coordinate or bad depth.
    InvalidDraw(String),
    /// A frame lifecycle or clip stack method was called out of order.
    FrameState(String),
    /// No usable adapter exists for the requested backend.
    NoAdapter {
        /// Backend preference that was requested.
        requested: BackendPreference,
        /// Per-backend failure details.
        reason: String,
    },
    /// An adapter reported a backend that this renderer does not support.
    UnsupportedBackend(String),
    /// A GPU device, queue, or readback operation failed.
    Device(String),
    /// A window or presentation surface operation failed.
    Surface(String),
    /// A captured frame buffer has invalid size or data length.
    InvalidFrame(String),
    /// No frame has been rendered yet.
    NoFrameAvailable,
    /// PNG capture file creation or encoding failed.
    Io {
        /// Target path.
        path: String,
        /// Failure detail.
        message: String,
    },
}

impl fmt::Display for RendererError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(message) => write!(f, "invalid renderer config: {message}"),
            Self::InvalidTexture(message) => write!(f, "invalid texture: {message}"),
            Self::InvalidDraw(message) => write!(f, "invalid draw: {message}"),
            Self::FrameState(message) => write!(f, "invalid frame state: {message}"),
            Self::NoAdapter { requested, reason } => write!(
                f,
                "no usable renderer adapter for backend '{requested}': {reason}"
            ),
            Self::UnsupportedBackend(message) => write!(f, "unsupported backend: {message}"),
            Self::Device(message) => write!(f, "renderer device error: {message}"),
            Self::Surface(message) => write!(f, "renderer surface error: {message}"),
            Self::InvalidFrame(message) => write!(f, "invalid frame buffer: {message}"),
            Self::NoFrameAvailable => write!(f, "no rendered frame is available yet"),
            Self::Io { path, message } => write!(f, "capture I/O error for {path}: {message}"),
        }
    }
}

impl std::error::Error for RendererError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_headless_640x480_with_auto_backend() {
        let config = RenderConfig::default();
        assert_eq!(config.backend, BackendPreference::Auto);
        assert_eq!(config.output, OutputMode::Headless);
        assert_eq!((config.width, config.height), (640, 480));
        assert_eq!((UI_CANVAS_WIDTH, UI_CANVAS_HEIGHT), (640, 480));
        assert!(config.validate().is_ok());
    }

    #[test]
    fn config_constructors_and_builder_set_fields() {
        let headless = RenderConfig::headless(320, 180).with_backend(BackendPreference::Vulkan);
        assert_eq!(headless.output, OutputMode::Headless);
        assert_eq!(headless.backend, BackendPreference::Vulkan);
        assert_eq!((headless.width, headless.height), (320, 180));

        let windowed = RenderConfig::windowed(64, 64);
        assert_eq!(windowed.output, OutputMode::Windowed);
        assert_eq!(windowed.backend, BackendPreference::Auto);
    }

    #[test]
    fn config_validation_rejects_zero_and_oversized_output() {
        let err = RenderConfig::headless(0, 64).validate().unwrap_err();
        assert!(matches!(err, RendererError::InvalidConfig(_)));
        assert!(err.to_string().contains("width"));

        let err = RenderConfig::headless(64, 0).validate().unwrap_err();
        assert!(err.to_string().contains("height"));

        let err = RenderConfig::headless(MAX_DIMENSION + 1, 64)
            .validate()
            .unwrap_err();
        assert!(err.to_string().contains("maximum"));

        assert!(
            RenderConfig::headless(MAX_DIMENSION, MAX_DIMENSION)
                .validate()
                .is_ok()
        );
        assert!(RenderConfig::headless(1, 1).validate().is_ok());
    }

    #[test]
    fn backend_names_are_stable() {
        assert_eq!(BackendPreference::default().as_str(), "auto");
        assert_eq!(BackendPreference::D3D12.to_string(), "d3d12");
        assert_eq!(BackendPreference::Vulkan.to_string(), "vulkan");
        assert_eq!(BackendPreference::Metal.to_string(), "metal");
        assert_eq!(BackendKind::D3D12.as_str(), "d3d12");
        assert_eq!(BackendKind::Vulkan.to_string(), "vulkan");
        assert_eq!(BackendKind::Metal.to_string(), "metal");
    }
}
