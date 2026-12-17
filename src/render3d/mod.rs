//! Phase 6 P6.3 wave 1: original camera projection and terrain rendering.
//!
//! This module implements the confirmed parts of the original world render
//! path for `eriv` terrain:
//!
//! - [`camera::Camera`] with the screen mapping from `0x004dc540` and the
//!   projection matrix from `0x0067c920` / `0x0050f710`.
//! - Default new-level camera (`0x004547d0`), `cam.dat` presets, and the
//!   `CAM` section of a save (`s_main.sav`).
//! - `data/tpageNN.bin` pages decoded through `data/RPG.PAL` (6-bit palette
//!   expanded to A1R5G5B5). The raw `.bin` pages are stored bottom-up, so the
//!   decoder flips rows so that `v = 0` samples the same texels as the
//!   original D3D7 canvas.
//! - Terrain mesh building from a loaded [`crate::world::WorldMap`]: normal
//!   cells use the four neighbor cell heights, the fixed `0-2` diagonal, UVs
//!   `(us >> 16) / 256`, per-corner distance fade and shade ramp, and special
//!   `.spt` type `0` / `9` full quads from `.spg` records.
//! - Headless 640x480 rendering through the existing Phase 3 [`Renderer`].
//!
//! See `docs/notes/render3d-implementation.md` for the formulas implemented,
//! measured parity deltas, and the open wave 2 work.

pub mod camera;
pub mod pages;
pub mod terrain;

pub use camera::{
    Camera, ProjectedPoint, Projection, SCREEN_HEIGHT, SCREEN_WIDTH, ScreenMapping, cam_dat_camera,
    cam_dat_cameras, camera_from_save, default_camera, save_camera_from_file,
    save_camera_from_slot,
};
pub use pages::{Palette, TextureCache, TexturePage};
pub use terrain::{
    ShadeOptions, TerrainCoverage, TerrainMesh, TerrainRenderOptions, TerrainRenderStats,
    TerrainVertex, VisibleBounds, build_terrain, render_terrain, render_terrain_frame,
    terrain_triangles,
};

use std::fmt;
use std::path::PathBuf;

use crate::renderer::RendererError;

/// Errors produced by camera, texture, or terrain rendering operations.
#[derive(Debug)]
pub enum Render3dError {
    Io { path: PathBuf, message: String },
    InvalidData { path: PathBuf, message: String },
    Renderer(RendererError),
}

impl fmt::Display for Render3dError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => {
                write!(f, "cannot read {}: {message}", path.display())
            }
            Self::InvalidData { path, message } => {
                write!(f, "invalid data in {}: {message}", path.display())
            }
            Self::Renderer(err) => write!(f, "renderer error: {err}"),
        }
    }
}

impl std::error::Error for Render3dError {}

impl From<RendererError> for Render3dError {
    fn from(value: RendererError) -> Self {
        Self::Renderer(value)
    }
}
