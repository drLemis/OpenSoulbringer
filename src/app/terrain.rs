//! Phase 6 P6.3 terrain view integration for the game loop and replays.
//!
//! The app keeps one [`TerrainView`] per loaded map. It owns the decoded
//! `RPG.PAL`/`tpageNN.bin` texture cache and the built terrain mesh for the
//! selected camera and renderer output size. Rendering reuses the caller's
//! [`Renderer`] so HUD/dialogue/menu overlays draw on top of the terrain in
//! the same frame.
//!
//! Camera selection is deterministic:
//! - a loaded save `CAM` section supplies eye/target/roll when usable;
//! - otherwise the verified default new-level camera (`default_camera`) is
//!   used, including when an explicit save camera was requested but no usable
//!   save `CAM` is loaded.
//!
//! Camera follow/cut/pan scripts are not wired in P6.1, so the selected pose is
//! fixed for the lifetime of the loaded map.

use std::path::Path;

use crate::render3d::{
    Camera, TerrainMesh, TerrainRenderOptions, TerrainRenderStats, TextureCache, build_terrain,
    default_camera,
};
use crate::renderer::{Renderer, TriangleBatch};
use crate::save::CameraSection;
use crate::world::WorldMap;

/// CLI camera preference (`--camera save|default`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraPreference {
    /// Use the loaded save `CAM` when present and usable, otherwise the
    /// default new-level camera. This is the default when `--camera` is absent.
    #[default]
    Auto,
    /// Prefer the loaded save `CAM`. Falls back to the default new-level
    /// camera when no usable save `CAM` is loaded.
    Save,
    /// Always use the default new-level camera, even when a save is loaded.
    Default,
}

impl CameraPreference {
    /// Parse a CLI `--camera` value (`save` or `default`).
    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "save" => Some(Self::Save),
            "default" => Some(Self::Default),
            _ => None,
        }
    }
}

/// Where the active camera came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraSource {
    /// Camera built from the loaded save `CAM` section.
    Save,
    /// Verified default new-level camera (`default_camera`).
    Default,
    /// Explicit `--camera save` fallback because no usable `CAM` is loaded.
    DefaultNoSaveCamera,
}

/// Result of camera selection for one map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraDecision {
    /// Selected camera pose.
    pub camera: Camera,
    /// Source of the selected pose.
    pub source: CameraSource,
}

/// Build a usable camera from a save `CAM` section.
///
/// Returns `None` for non-finite/degenerate poses, including the all-zero
/// default section written by minimal synthetic saves.
pub fn camera_from_save_section(section: &CameraSection) -> Option<Camera> {
    let camera = Camera::from_camera_section(section);
    if !camera.is_valid() {
        return None;
    }
    let dx = camera.target[0] - camera.eye[0];
    let dy = camera.target[1] - camera.eye[1];
    let dz = camera.target[2] - camera.eye[2];
    if dx * dx + dy * dy + dz * dz <= 1e-8 {
        return None;
    }
    Some(camera)
}

/// Select the camera pose for `world` from the preference and optional save
/// `CAM` section. Pure and deterministic for tests.
pub fn select_camera(
    world: &WorldMap,
    save_camera: Option<&CameraSection>,
    preference: CameraPreference,
) -> CameraDecision {
    let saved = save_camera.and_then(camera_from_save_section);
    match preference {
        CameraPreference::Default => CameraDecision {
            camera: default_camera(world),
            source: CameraSource::Default,
        },
        CameraPreference::Auto => match saved {
            Some(camera) => CameraDecision {
                camera,
                source: CameraSource::Save,
            },
            None => CameraDecision {
                camera: default_camera(world),
                source: CameraSource::Default,
            },
        },
        CameraPreference::Save => match saved {
            Some(camera) => CameraDecision {
                camera,
                source: CameraSource::Save,
            },
            None => CameraDecision {
                camera: default_camera(world),
                source: CameraSource::DefaultNoSaveCamera,
            },
        },
    }
}

/// Per-map terrain resources built from the active [`WorldMap`] and data root.
///
/// Reuses the app's [`Renderer`] and retains uploaded page textures for every
/// frame until [`TerrainView::release`] is called or the map changes.
pub struct TerrainView {
    camera: Camera,
    camera_source: CameraSource,
    size: (u32, u32),
    mesh: TerrainMesh,
    cache: TextureCache,
}

impl TerrainView {
    /// Build/load terrain resources for `world` into `renderer`'s current
    /// output size. Any failure (missing palette, unreadable/invalid page,
    /// renderer upload error) returns a clear message and releases partial
    /// uploads so callers can fall back to the old world preview.
    pub fn prepare(
        renderer: &mut Renderer,
        data_root: &Path,
        world: &WorldMap,
        save_camera: Option<&CameraSection>,
        preference: CameraPreference,
    ) -> Result<Self, String> {
        let decision = select_camera(world, save_camera, preference);
        let (width, height) = renderer.output_size();
        if width == 0 || height == 0 {
            return Err(format!("invalid terrain output size {width}x{height}"));
        }
        let options = TerrainRenderOptions {
            width,
            height,
            ..TerrainRenderOptions::default()
        };
        let mesh = build_terrain(world, decision.camera, (width, height), &options);
        let mut cache = TextureCache::new(data_root, options.flip_page_v)
            .map_err(|error| format!("cannot load terrain palette: {error}"))?;
        for batch in &mesh.batches {
            if let Err(error) = cache.upload_page(renderer, data_root, batch.page) {
                cache.release(renderer);
                return Err(format!(
                    "cannot load terrain texture page {}: {error}",
                    batch.page
                ));
            }
        }
        Ok(Self {
            camera: decision.camera,
            camera_source: decision.source,
            size: (width, height),
            mesh,
            cache,
        })
    }

    /// Active terrain camera.
    pub fn camera(&self) -> Camera {
        self.camera
    }

    /// Where the active camera came from.
    pub fn camera_source(&self) -> CameraSource {
        self.camera_source
    }

    /// Renderer output size the mesh was built for.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Terrain mesh coverage statistics.
    pub fn stats(&self) -> &TerrainRenderStats {
        &self.mesh.stats
    }

    /// Draw all terrain batches into the current renderer frame.
    pub fn draw(&self, renderer: &mut Renderer) -> Result<(), String> {
        let size = renderer.output_size();
        if size != self.size {
            return Err(format!(
                "terrain view was built for {}x{}, renderer output is {}x{}",
                self.size.0, self.size.1, size.0, size.1
            ));
        }
        for batch in &self.mesh.batches {
            if batch.vertices.is_empty() {
                continue;
            }
            let Some(texture) = self.cache.texture(batch.page) else {
                return Err(format!(
                    "terrain texture page {} was not uploaded",
                    batch.page
                ));
            };
            let triangles =
                TriangleBatch::new(Some(texture), batch.vertices.clone()).with_filter(batch.filter);
            renderer
                .draw_world_triangles(&triangles)
                .map_err(|error| format!("terrain draw failed: {error}"))?;
        }
        Ok(())
    }

    /// Release uploaded terrain page textures. Safe to call more than once.
    pub fn release(&mut self, renderer: &mut Renderer) {
        self.cache.release(renderer);
    }
}
