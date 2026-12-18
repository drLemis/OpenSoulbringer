//! Public value types for the renderer draw stream.

use super::config::{RendererError, UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH};

/// Straight-alpha RGBA8 color.
///
/// Blending uses non-premultiplied source alpha:
/// `dst = src.rgb * src.a + dst.rgb * (1 - src.a)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const RED: Self = Self::rgb(255, 0, 0);
    pub const GREEN: Self = Self::rgb(0, 255, 0);
    pub const BLUE: Self = Self::rgb(0, 0, 255);

    /// Opaque color from RGB components.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Color from RGBA components.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Build a color from an `[r, g, b, a]` array.
    pub const fn from_rgba(rgba: [u8; 4]) -> Self {
        Self::rgba(rgba[0], rgba[1], rgba[2], rgba[3])
    }

    /// Return `[r, g, b, a]`.
    pub const fn to_rgba(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// Replace the alpha component.
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Normalized RGBA float components in `0.0..=1.0`.
    pub(crate) fn to_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

/// Axis-aligned rectangle in pixels or in 640x480 UI canvas units.
///
/// `width` and `height` must be finite and non-negative for drawing and
/// clipping operations. A zero width or height rectangle is empty.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// Construct from the top-left corner and size.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Construct from top-left and bottom-right corners.
    pub const fn from_min_max(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self {
            x: x0,
            y: y0,
            width: x1 - x0,
            height: y1 - y0,
        }
    }

    /// Right edge (`x + width`).
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    /// Bottom edge (`y + height`).
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Return true when the rectangle has no area.
    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    /// Return true when the point lies inside the half-open rectangle.
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// Return the overlapping area, or an empty rectangle when disjoint.
    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Self::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    /// Reject non-finite, negative-size rectangles.
    pub(crate) fn validate(self, context: &str) -> Result<(), RendererError> {
        if !self.x.is_finite() || !self.y.is_finite() {
            return Err(RendererError::InvalidDraw(format!(
                "{context} position ({}, {}) must be finite",
                self.x, self.y
            )));
        }
        if !self.width.is_finite() || !self.height.is_finite() {
            return Err(RendererError::InvalidDraw(format!(
                "{context} size ({}, {}) must be finite",
                self.width, self.height
            )));
        }
        if self.width < 0.0 || self.height < 0.0 {
            return Err(RendererError::InvalidDraw(format!(
                "{context} size ({}, {}) must not be negative",
                self.width, self.height
            )));
        }
        Ok(())
    }
}

/// Normalized texture coordinates for a source rectangle.
///
/// `(0, 0)` is the top-left texel of the texture and `(1, 1)` is its
/// bottom-right corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UvRect {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl UvRect {
    /// The whole texture.
    pub const FULL: Self = Self {
        u0: 0.0,
        v0: 0.0,
        u1: 1.0,
        v1: 1.0,
    };

    /// Construct from explicit coordinates.
    pub const fn new(u0: f32, v0: f32, u1: f32, v1: f32) -> Self {
        Self { u0, v0, u1, v1 }
    }

    /// Convert a source pixel rectangle `(x, y, width, height)` in a texture of
    /// `texture_width` x `texture_height` pixels to normalized coordinates.
    pub fn from_pixels(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        texture_width: u32,
        texture_height: u32,
    ) -> Self {
        let tw = texture_width as f32;
        let th = texture_height as f32;
        Self {
            u0: x / tw,
            v0: y / th,
            u1: (x + width) / tw,
            v1: (y + height) / th,
        }
    }

    pub(crate) fn validate(self) -> Result<(), RendererError> {
        if !self.u0.is_finite()
            || !self.v0.is_finite()
            || !self.u1.is_finite()
            || !self.v1.is_finite()
        {
            return Err(RendererError::InvalidDraw(format!(
                "UV rectangle ({}, {}, {}, {}) must be finite",
                self.u0, self.v0, self.u1, self.v1
            )));
        }
        Ok(())
    }
}

/// Handle to a GPU texture created by the renderer.
///
/// A handle becomes invalid when passed to
/// [`release_texture`](crate::renderer::Renderer::release_texture). Reusing
/// the texture slot later produces a new handle; the old handle stays invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureId {
    pub(crate) index: u32,
    pub(crate) generation: u32,
}

/// Sampler filter mode for one draw operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FilterMode {
    /// Point sampling. The default, used for pixel-exact tests and font pages.
    #[default]
    Nearest,
    /// Bilinear sampling with clamp-to-edge addressing.
    Linear,
}

/// Comparison function shared by depth tests and alpha tests.
///
/// The numbering matches the D3D7 `D3DCMP_*` order shifted by one:
/// `Never = 0`, `Less = 1`, ..., `Always = 7`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompareFunction {
    Never,
    Less,
    Equal,
    LessEqual,
    Greater,
    NotEqual,
    GreaterEqual,
    Always,
}

impl CompareFunction {
    pub(crate) fn to_wgpu(self) -> wgpu::CompareFunction {
        match self {
            Self::Never => wgpu::CompareFunction::Never,
            Self::Less => wgpu::CompareFunction::Less,
            Self::Equal => wgpu::CompareFunction::Equal,
            Self::LessEqual => wgpu::CompareFunction::LessEqual,
            Self::Greater => wgpu::CompareFunction::Greater,
            Self::NotEqual => wgpu::CompareFunction::NotEqual,
            Self::GreaterEqual => wgpu::CompareFunction::GreaterEqual,
            Self::Always => wgpu::CompareFunction::Always,
        }
    }

    pub(crate) fn shader_code(self) -> f32 {
        match self {
            Self::Never => 0.0,
            Self::Less => 1.0,
            Self::Equal => 2.0,
            Self::LessEqual => 3.0,
            Self::Greater => 4.0,
            Self::NotEqual => 5.0,
            Self::GreaterEqual => 6.0,
            Self::Always => 7.0,
        }
    }
}

/// Blend factor for a per-draw [`BlendState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    OneMinusSrcColor,
    SrcAlpha,
    OneMinusSrcAlpha,
    DstColor,
    OneMinusDstColor,
    DstAlpha,
    OneMinusDstAlpha,
    SrcAlphaSaturated,
}

impl BlendFactor {
    pub(crate) fn to_wgpu(self) -> wgpu::BlendFactor {
        match self {
            Self::Zero => wgpu::BlendFactor::Zero,
            Self::One => wgpu::BlendFactor::One,
            Self::SrcColor => wgpu::BlendFactor::Src,
            Self::OneMinusSrcColor => wgpu::BlendFactor::OneMinusSrc,
            Self::SrcAlpha => wgpu::BlendFactor::SrcAlpha,
            Self::OneMinusSrcAlpha => wgpu::BlendFactor::OneMinusSrcAlpha,
            Self::DstColor => wgpu::BlendFactor::Dst,
            Self::OneMinusDstColor => wgpu::BlendFactor::OneMinusDst,
            Self::DstAlpha => wgpu::BlendFactor::DstAlpha,
            Self::OneMinusDstAlpha => wgpu::BlendFactor::OneMinusDstAlpha,
            Self::SrcAlphaSaturated => wgpu::BlendFactor::SrcAlphaSaturated,
        }
    }
}

/// Per-draw color/alpha blend configuration.
///
/// [`BlendState::STRAIGHT_ALPHA`] is the Phase 3.2 default. It uses
/// `SrcAlpha / OneMinusSrcAlpha` for color and `One / OneMinusSrcAlpha` for
/// alpha, which preserves the opaque target alpha expected by existing tests.
/// [`BlendState::ADDITIVE`] implements `ONE / ONE` for both color and alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlendState {
    pub enabled: bool,
    pub color_src: BlendFactor,
    pub color_dst: BlendFactor,
    pub alpha_src: BlendFactor,
    pub alpha_dst: BlendFactor,
}

impl BlendState {
    /// Blending disabled; source replaces destination.
    pub const NONE: Self = Self {
        enabled: false,
        color_src: BlendFactor::One,
        color_dst: BlendFactor::Zero,
        alpha_src: BlendFactor::One,
        alpha_dst: BlendFactor::Zero,
    };

    /// Straight-alpha source-over blending.
    pub const STRAIGHT_ALPHA: Self = Self {
        enabled: true,
        color_src: BlendFactor::SrcAlpha,
        color_dst: BlendFactor::OneMinusSrcAlpha,
        alpha_src: BlendFactor::One,
        alpha_dst: BlendFactor::OneMinusSrcAlpha,
    };

    /// Additive `ONE / ONE` blending.
    pub const ADDITIVE: Self = Self {
        enabled: true,
        color_src: BlendFactor::One,
        color_dst: BlendFactor::One,
        alpha_src: BlendFactor::One,
        alpha_dst: BlendFactor::One,
    };

    /// Construct an explicit blend state.
    pub const fn new(
        enabled: bool,
        color_src: BlendFactor,
        color_dst: BlendFactor,
        alpha_src: BlendFactor,
        alpha_dst: BlendFactor,
    ) -> Self {
        Self {
            enabled,
            color_src,
            color_dst,
            alpha_src,
            alpha_dst,
        }
    }

    pub(crate) fn to_wgpu(self) -> wgpu::BlendState {
        if !self.enabled {
            return wgpu::BlendState::REPLACE;
        }
        wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: self.color_src.to_wgpu(),
                dst_factor: self.color_dst.to_wgpu(),
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: self.alpha_src.to_wgpu(),
                dst_factor: self.alpha_dst.to_wgpu(),
                operation: wgpu::BlendOperation::Add,
            },
        }
    }
}

impl Default for BlendState {
    fn default() -> Self {
        Self::STRAIGHT_ALPHA
    }
}

/// Per-draw alpha-test configuration (shader discard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AlphaTest {
    pub enabled: bool,
    pub compare: CompareFunction,
    pub reference: u8,
}

impl AlphaTest {
    /// Disabled: every fragment passes.
    pub const DISABLED: Self = Self {
        enabled: false,
        compare: CompareFunction::Always,
        reference: 0,
    };

    /// D3D7 default: enabled, `GREATER`, reference 0 (1-bit cutout at alpha > 0).
    pub const GREATER_ZERO: Self = Self {
        enabled: true,
        compare: CompareFunction::Greater,
        reference: 0,
    };

    pub const fn new(enabled: bool, compare: CompareFunction, reference: u8) -> Self {
        Self {
            enabled,
            compare,
            reference,
        }
    }
}

impl Default for AlphaTest {
    fn default() -> Self {
        Self::DISABLED
    }
}

/// Per-draw depth, blend, and alpha-test state.
///
/// Existing Phase 3.2 methods keep their fixed behavior by using
/// [`DrawState::WORLD`] or [`DrawState::FLAT`]. The extended `*_with_state`
/// methods accept an explicit state for adapter and replay use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DrawState {
    pub blend: BlendState,
    pub depth_compare: CompareFunction,
    pub depth_write: bool,
    pub alpha_test: AlphaTest,
}

impl DrawState {
    /// Depth-tested world draw: `LessEqual`, depth write on, straight alpha.
    pub const WORLD: Self = Self {
        blend: BlendState::STRAIGHT_ALPHA,
        depth_compare: CompareFunction::LessEqual,
        depth_write: true,
        alpha_test: AlphaTest::DISABLED,
    };

    /// Flat UI/screen draw: `Always`, depth write off, straight alpha.
    pub const FLAT: Self = Self {
        blend: BlendState::STRAIGHT_ALPHA,
        depth_compare: CompareFunction::Always,
        depth_write: false,
        alpha_test: AlphaTest::DISABLED,
    };

    pub const fn new(
        blend: BlendState,
        depth_compare: CompareFunction,
        depth_write: bool,
        alpha_test: AlphaTest,
    ) -> Self {
        Self {
            blend,
            depth_compare,
            depth_write,
            alpha_test,
        }
    }
}

impl Default for DrawState {
    fn default() -> Self {
        Self::WORLD
    }
}

/// One textured or solid-color quad in screen pixels or UI canvas units.
///
/// For world draws and screen draws, `dest` is in output-frame pixels. For UI
/// draws, `dest` is in 640x480 virtual canvas units and is scaled to the output
/// frame by the renderer. `z` is the depth value in `0.0..=1.0` (0 is nearest)
/// for depth-tested world draws and is ignored by flat UI/screen draws.
#[derive(Debug, Clone, PartialEq)]
pub struct Quad {
    /// Source texture, or `None` for a solid-color quad.
    pub texture: Option<TextureId>,
    /// Destination rectangle.
    pub dest: Rect,
    /// Source texture rectangle.
    pub uv: UvRect,
    /// Vertex color. The sampled texel is multiplied by this color.
    pub color: Color,
    /// Depth for depth-tested world drawing.
    pub z: f32,
    /// Sampler filter for this draw.
    pub filter: FilterMode,
}

impl Quad {
    /// Opaque-free solid-color quad with full white color, z = 0, nearest filter.
    pub fn solid(dest: Rect, color: Color) -> Self {
        Self {
            texture: None,
            dest,
            uv: UvRect::FULL,
            color,
            z: 0.0,
            filter: FilterMode::Nearest,
        }
    }

    /// Textured quad covering the whole texture, tinted white, z = 0, nearest filter.
    pub fn textured(texture: TextureId, dest: Rect) -> Self {
        Self {
            texture: Some(texture),
            dest,
            uv: UvRect::FULL,
            color: Color::WHITE,
            z: 0.0,
            filter: FilterMode::Nearest,
        }
    }

    /// Replace the source UV rectangle.
    pub fn with_uv(mut self, uv: UvRect) -> Self {
        self.uv = uv;
        self
    }

    /// Replace the tint color.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Replace the depth value.
    pub fn with_z(mut self, z: f32) -> Self {
        self.z = z;
        self
    }

    /// Replace the filter mode.
    pub fn with_filter(mut self, filter: FilterMode) -> Self {
        self.filter = filter;
        self
    }
}

/// One triangle-list vertex in screen pixels.
///
/// `x` and `y` are output-frame pixels with the origin at the top-left. `z` is
/// the depth in `0.0..=1.0` (0 is nearest). `(u, v)` is the texture coordinate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub u: f32,
    pub v: f32,
    pub color: Color,
}

impl Vertex {
    /// Construct a screen-space vertex.
    pub const fn new(x: f32, y: f32, z: f32, u: f32, v: f32, color: Color) -> Self {
        Self {
            x,
            y,
            z,
            u,
            v,
            color,
        }
    }
}

/// A triangle-list draw with an optional texture.
///
/// `vertices.len()` must be a multiple of 3. Coordinates are output-frame
/// pixels and depth is tested per pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct TriangleBatch {
    /// Source texture, or `None` for vertex-colored triangles.
    pub texture: Option<TextureId>,
    /// Triangle-list vertices.
    pub vertices: Vec<Vertex>,
    /// Sampler filter for this batch.
    pub filter: FilterMode,
}

impl TriangleBatch {
    /// Construct a batch with nearest filtering.
    pub fn new(texture: Option<TextureId>, vertices: Vec<Vertex>) -> Self {
        Self {
            texture,
            vertices,
            filter: FilterMode::Nearest,
        }
    }

    /// Replace the filter mode.
    pub fn with_filter(mut self, filter: FilterMode) -> Self {
        self.filter = filter;
        self
    }
}

/// One depth-tested world draw item for [`Renderer::draw_world`](crate::renderer::Renderer::draw_world).
#[derive(Debug, Clone, PartialEq)]
pub enum WorldDraw {
    /// A depth-tested textured or solid quad.
    Quad(Quad),
    /// A depth-tested triangle list.
    Triangles(TriangleBatch),
}

/// Integer scissor rectangle clamped to the output frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScissorRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Convert output pixel coordinates to normalized device coordinates.
///
/// `(0, 0)` maps to clip `(-1, 1)` and `(width, height)` maps to `(1, -1)`.
pub(crate) fn pixel_to_ndc(x: f32, y: f32, width: u32, height: u32) -> [f32; 2] {
    let w = width as f32;
    let h = height as f32;
    [x / w * 2.0 - 1.0, 1.0 - y / h * 2.0]
}

/// Convert virtual canvas coordinates to output pixels.
///
/// This matches the original game mapping `x * W / 640`, `y * H / 480`.
pub(crate) fn ui_to_output_point(x: f32, y: f32, width: u32, height: u32) -> (f32, f32) {
    (
        x * width as f32 / UI_CANVAS_WIDTH as f32,
        y * height as f32 / UI_CANVAS_HEIGHT as f32,
    )
}

/// Convert output-frame pixel coordinates to 640x480 virtual canvas units.
///
/// This is the inverse of the [`Renderer::draw_ui_quad`] destination mapping:
/// canvas origin and axes match the output frame, and `x = W` maps to 640,
/// `y = H` maps to 480. Returns `(0, 0)` for a zero output dimension.
pub fn output_to_ui_point(x: f32, y: f32, width: u32, height: u32) -> (f32, f32) {
    if width == 0 || height == 0 {
        return (0.0, 0.0);
    }
    (
        x * UI_CANVAS_WIDTH as f32 / width as f32,
        y * UI_CANVAS_HEIGHT as f32 / height as f32,
    )
}

/// Convert a clip rectangle in output pixels to a clamped integer scissor.
/// Returns `None` when the rectangle does not cover any pixel.
pub(crate) fn scissor_rect(clip: Rect, width: u32, height: u32) -> Option<ScissorRect> {
    let w = width as f32;
    let h = height as f32;
    let x0 = clip.x.clamp(0.0, w).floor();
    let y0 = clip.y.clamp(0.0, h).floor();
    let x1 = (clip.x + clip.width).clamp(0.0, w).ceil();
    let y1 = (clip.y + clip.height).clamp(0.0, h).ceil();
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(ScissorRect {
        x: x0 as u32,
        y: y0 as u32,
        width: (x1 - x0) as u32,
        height: (y1 - y0) as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_helpers_round_trip() {
        let color = Color::rgba(1, 2, 3, 4);
        assert_eq!(color.to_rgba(), [1, 2, 3, 4]);
        assert_eq!(Color::from_rgba([1, 2, 3, 4]), color);
        assert_eq!(color.with_alpha(200), Color::rgba(1, 2, 3, 200));
        assert_eq!(Color::rgb(9, 8, 7), Color::rgba(9, 8, 7, 255));
        assert_eq!(Color::WHITE.to_f32(), [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(Color::BLACK.to_f32(), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(Color::TRANSPARENT.to_f32(), [0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn rect_math_and_validation_behave() {
        let rect = Rect::from_min_max(10.0, 20.0, 30.0, 50.0);
        assert_eq!(rect, Rect::new(10.0, 20.0, 20.0, 30.0));
        assert_eq!((rect.right(), rect.bottom()), (30.0, 50.0));
        assert!(rect.contains(10.0, 20.0));
        assert!(!rect.contains(30.0, 20.0));
        assert!(!rect.is_empty());

        let overlap = rect.intersect(Rect::new(25.0, 40.0, 20.0, 20.0));
        assert_eq!(overlap, Rect::new(25.0, 40.0, 5.0, 10.0));
        assert!(rect.intersect(Rect::new(100.0, 100.0, 5.0, 5.0)).is_empty());

        assert!(Rect::new(0.0, 0.0, 1.0, 1.0).validate("test").is_ok());
        assert!(Rect::new(0.0, 0.0, -1.0, 1.0).validate("test").is_err());
        assert!(Rect::new(f32::NAN, 0.0, 1.0, 1.0).validate("test").is_err());
        assert!(
            Rect::new(0.0, 0.0, f32::INFINITY, 1.0)
                .validate("test")
                .is_err()
        );
    }

    #[test]
    fn uv_rect_converts_from_pixel_rectangles() {
        assert_eq!(UvRect::FULL, UvRect::new(0.0, 0.0, 1.0, 1.0));
        let uv = UvRect::from_pixels(64.0, 32.99, 32.0, 16.0, 256, 256);
        assert!((uv.u0 - 0.25).abs() < 1e-6);
        assert!((uv.u1 - 0.375).abs() < 1e-6);
        assert!((uv.v1 - (48.99 / 256.0)).abs() < 1e-4);
        assert!(uv.validate().is_ok());
        assert!(UvRect::new(f32::NAN, 0.0, 1.0, 1.0).validate().is_err());
    }

    #[test]
    fn quad_builders_set_fields() {
        let quad = Quad::solid(Rect::new(0.0, 0.0, 8.0, 8.0), Color::RED)
            .with_z(0.25)
            .with_filter(FilterMode::Linear);
        assert_eq!(quad.texture, None);
        assert_eq!(quad.uv, UvRect::FULL);
        assert_eq!(quad.z, 0.25);
        assert_eq!(quad.filter, FilterMode::Linear);

        let textured = Quad::textured(
            TextureId {
                index: 1,
                generation: 2,
            },
            Rect::new(1.0, 2.0, 3.0, 4.0),
        )
        .with_color(Color::GREEN)
        .with_uv(UvRect::new(0.0, 0.0, 0.5, 0.5));
        assert!(textured.texture.is_some());
        assert_eq!(textured.color, Color::GREEN);
        assert_eq!(textured.uv, UvRect::new(0.0, 0.0, 0.5, 0.5));
    }

    #[test]
    fn pixel_to_ndc_maps_frame_corners() {
        assert_eq!(pixel_to_ndc(0.0, 0.0, 320, 180), [-1.0, 1.0]);
        assert_eq!(pixel_to_ndc(320.0, 180.0, 320, 180), [1.0, -1.0]);
        assert_eq!(pixel_to_ndc(160.0, 90.0, 320, 180), [0.0, 0.0]);
    }

    #[test]
    fn ui_canvas_mapping_matches_original_scale() {
        assert_eq!(ui_to_output_point(0.0, 0.0, 320, 240), (0.0, 0.0));
        assert_eq!(ui_to_output_point(640.0, 480.0, 320, 240), (320.0, 240.0));
        assert_eq!(ui_to_output_point(640.0, 480.0, 320, 180), (320.0, 180.0));
        assert_eq!(ui_to_output_point(320.0, 240.0, 320, 180), (160.0, 90.0));
        assert_eq!(output_to_ui_point(0.0, 0.0, 320, 240), (0.0, 0.0));
        assert_eq!(output_to_ui_point(320.0, 240.0, 320, 240), (640.0, 480.0));
        assert_eq!(output_to_ui_point(320.0, 180.0, 320, 180), (640.0, 480.0));
        assert_eq!(output_to_ui_point(160.0, 90.0, 320, 180), (320.0, 240.0));
        assert_eq!(output_to_ui_point(10.0, 10.0, 0, 480), (0.0, 0.0));
        let size = (1024, 600);
        let output = ui_to_output_point(123.5, 345.25, size.0, size.1);
        let back = output_to_ui_point(output.0, output.1, size.0, size.1);
        assert!((back.0 - 123.5).abs() < 1e-4);
        assert!((back.1 - 345.25).abs() < 1e-4);
    }

    #[test]
    fn scissor_clamps_to_frame_and_skips_empty_rects() {
        let full = scissor_rect(Rect::new(0.0, 0.0, 64.0, 64.0), 64, 64);
        assert_eq!(
            full,
            Some(ScissorRect {
                x: 0,
                y: 0,
                width: 64,
                height: 64
            })
        );

        let clamped = scissor_rect(Rect::new(-10.0, 20.0, 30.0, 100.0), 64, 64);
        assert_eq!(
            clamped,
            Some(ScissorRect {
                x: 0,
                y: 20,
                width: 20,
                height: 44
            })
        );

        assert_eq!(scissor_rect(Rect::new(70.0, 0.0, 10.0, 10.0), 64, 64), None);
        assert_eq!(scissor_rect(Rect::new(0.0, 0.0, 0.0, 10.0), 64, 64), None);
    }
}
