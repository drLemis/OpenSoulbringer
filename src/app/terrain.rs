//! Phase 6 P6.3 render3d scene integration for the game loop and replays.
//!
//! The app keeps one [`TerrainView`] per loaded map. It owns the level-aware
//! texture cache, terrain and `.ob` object meshes, cached character sprites,
//! loaded render3d HUD assets, and the selected camera for the renderer output
//! size. Rendering reuses the caller's [`Renderer`] so text UI overlays draw
//! on top of the full wave-2 scene in the same frame.
//!
//! Camera selection is deterministic:
//! - `--camera capture` selects `render3d::capture_camera()` for parity work;
//! - a loaded save `CAM` section supplies eye/target/roll when usable;
//! - otherwise the verified default new-level camera (`default_camera`) is
//!   used, including when an explicit save camera was requested but no usable
//!   save `CAM` is loaded.
//!
//! Camera follow/cut/pan scripts are not wired in P6.1, so the selected pose is
//! fixed for the lifetime of the loaded map.

use std::fs;
use std::path::{Path, PathBuf};

use crate::render3d::{
    Camera, CharacterPages, CharacterProfile, HudAssets, HudState, ObjectMesh, ObjectRenderOptions,
    SnowOptions, SpriteCache, SpriteQuad, TerrainMesh, TerrainRenderOptions, TerrainRenderStats,
    TextureCache, build_objects, build_terrain, capture_camera, default_camera, draw_hud,
    draw_object_mesh, snow_particles,
};
use crate::renderer::{Color, Rect, Renderer, TriangleBatch};
use crate::save::CameraSection;
use crate::session::GameSession;
use crate::world::WorldMap;

use super::common::hud_view_from_session;

/// CLI camera preference (`--camera save|default|capture`).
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
    /// Use the calibrated wave-2 capture camera for parity checkpoints.
    Capture,
}

impl CameraPreference {
    /// Parse a CLI `--camera` value (`save`, `default`, or `capture`).
    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "save" => Some(Self::Save),
            "default" => Some(Self::Default),
            "capture" => Some(Self::Capture),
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
    /// Calibrated `render3d::capture_camera()` parity pose.
    Capture,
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
        CameraPreference::Capture => CameraDecision {
            camera: capture_camera(),
            source: CameraSource::Capture,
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

/// Build the render3d HUD state from the live session.
///
/// Health and mana come from the player character. The enemy bar is suppressed
/// because the arrival reference frame has no enemy bar and the exact
/// original enemy-bar selection rule is still open. Other HUD overlays match
/// `HudState::reference_arrival()`; `cursor` selects the software cursor
/// position (replay parity uses `CURSOR_DEST`).
pub fn hud_state_from_session(session: &GameSession, cursor: Option<[f32; 2]>) -> HudState {
    let view = hud_view_from_session(session);
    HudState {
        health: view.health,
        mana: view.mana,
        enemy_health: None,
        labels: true,
        slot_dots: true,
        weapon_sword: true,
        cursor,
        compass: true,
    }
}

struct CharacterSetup {
    code: String,
    profile_dir: PathBuf,
    rotation: f32,
    elevation: f32,
    anchor: [f32; 2],
    height_px: f32,
}

/// Pick the level code/profile used by the wave-2 scene example for the
/// visible character placeholder. Returns `None` when the level has no
/// `Brigand1` profile directory (for example synthetic fixtures).
fn default_character_setup(world: &WorldMap) -> Option<CharacterSetup> {
    let level_dir = world.level_dir();
    let mut subdirs: Vec<PathBuf> = fs::read_dir(level_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    subdirs.sort();
    for subdir in subdirs {
        let profile_dir = subdir.join("Brigand1");
        if !profile_dir.is_dir() {
            continue;
        }
        let Some(code) = subdir.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        return Some(CharacterSetup {
            code: code.to_owned(),
            profile_dir,
            rotation: 0.0,
            elevation: 1.9635,
            anchor: [267.0, 293.0],
            height_px: 64.0,
        });
    }
    None
}

/// Per-map wave-2 scene resources built from the active [`WorldMap`] and data
/// root.
///
/// Reuses the app's [`Renderer`] and retains uploaded page, sprite, and HUD
/// textures for every frame until [`TerrainView::release`] is called or the
/// map changes. Terrain failure is reported as `Err` for the caller's
/// fallback. Object, sprite, and HUD failures degrade to terrain-only or
/// text-HUD behavior and are listed by [`TerrainView::warnings`].
pub struct TerrainView {
    data_root: PathBuf,
    camera: Camera,
    camera_source: CameraSource,
    size: (u32, u32),
    terrain_mesh: TerrainMesh,
    object_mesh: ObjectMesh,
    cache: TextureCache,
    character_cache: Option<SpriteCache>,
    character_quads: Vec<SpriteQuad>,
    hud_assets: Option<HudAssets>,
    warnings: Vec<String>,
}

impl TerrainView {
    /// Build/load wave-2 scene resources for `world` into `renderer`'s current
    /// output size. Terrain failures (missing palette, unreadable/invalid
    /// level or global page, renderer upload error) return a clear message and
    /// release partial uploads so callers can fall back to the old world
    /// preview.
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
        let terrain_options = TerrainRenderOptions {
            width,
            height,
            rgb565_output: false,
            ..TerrainRenderOptions::default()
        };
        let terrain_mesh = build_terrain(world, decision.camera, (width, height), &terrain_options);
        let mut cache = TextureCache::for_level(data_root, world.level_dir(), false)
            .map_err(|error| format!("cannot load terrain palette or level pages: {error}"))?;
        for batch in &terrain_mesh.batches {
            if let Err(error) = cache.upload_page(renderer, data_root, batch.page) {
                cache.release(renderer);
                return Err(format!(
                    "cannot load terrain texture page {}: {error}",
                    batch.page
                ));
            }
        }

        let mut warnings = Vec::new();

        // Wave-2 `.ob` object pass (best effort: a missing model keeps the
        // terrain view playable and reports one warning).
        let object_options = ObjectRenderOptions {
            width,
            height,
            shade: terrain_options.shade,
            ..ObjectRenderOptions::default()
        };
        let object_mesh = match build_objects(world, decision.camera, &object_options) {
            Ok(mesh) => {
                let mut pages_ok = true;
                for batch in &mesh.batches {
                    if let Err(error) = cache.upload_page(renderer, data_root, batch.page) {
                        warnings.push(format!(
                            "render3d object texture page {} unavailable: {error}; objects skipped",
                            batch.page
                        ));
                        pages_ok = false;
                        break;
                    }
                }
                if pages_ok {
                    mesh
                } else {
                    ObjectMesh::default()
                }
            }
            Err(error) => {
                warnings.push(format!(
                    "render3d objects unavailable: {error}; objects skipped"
                ));
                ObjectMesh::default()
            }
        };

        // Wave-2 character sprites (the documented Brigand1 placeholder when
        // the level provides a profile directory).
        let mut character_cache = None;
        let mut character_quads = Vec::new();
        if let Some(setup) = default_character_setup(world) {
            match CharacterProfile::load(&setup.profile_dir) {
                Ok(profile) => {
                    let quads = crate::render3d::compose_character_sprites(
                        &profile,
                        setup.rotation,
                        setup.elevation,
                        setup.anchor,
                        setup.height_px,
                    );
                    if !quads.is_empty() {
                        match CharacterPages::load_from_level(world.level_dir(), &setup.code) {
                            Ok(pages) => {
                                character_quads = quads;
                                character_cache = Some(SpriteCache::from_pages(pages));
                            }
                            Err(error) => warnings.push(format!(
                                "render3d character pages unavailable: {error}; character sprites skipped"
                            )),
                        }
                    }
                }
                Err(error) => warnings.push(format!(
                    "render3d character profile unavailable: {error}; character sprites skipped"
                )),
            }
        }

        // Wave-2 HUD/cursor. When unavailable, callers draw the existing text
        // HUD overlay instead so the screen does not double-draw.
        let hud_assets = match HudAssets::load(renderer, data_root) {
            Ok(assets) => Some(assets),
            Err(error) => {
                warnings.push(format!(
                    "render3d HUD assets unavailable: {error}; using text HUD overlay"
                ));
                None
            }
        };

        Ok(Self {
            data_root: data_root.to_path_buf(),
            camera: decision.camera,
            camera_source: decision.source,
            size: (width, height),
            terrain_mesh,
            object_mesh,
            cache,
            character_cache,
            character_quads,
            hud_assets,
            warnings,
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

    /// Renderer output size the scene was built for.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Terrain mesh coverage statistics.
    pub fn stats(&self) -> &TerrainRenderStats {
        &self.terrain_mesh.stats
    }

    /// True when render3d HUD assets loaded and the scene draws the original
    /// HUD/cursor composition.
    pub fn render3d_hud_enabled(&self) -> bool {
        self.hud_assets.is_some()
    }

    /// Non-fatal degradation warnings collected during preparation.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Draw the wave-2 scene (terrain, objects, character sprites, snow, and
    /// render3d HUD/cursor when available) into the current renderer frame.
    ///
    /// Snow uses the session tick for deterministic variation; replay capture
    /// at tick 100 matches the reference `SnowOptions::default()` tick.
    pub fn draw_scene(
        &mut self,
        renderer: &mut Renderer,
        session: &GameSession,
        cursor: Option<[f32; 2]>,
    ) -> Result<(), String> {
        let size = renderer.output_size();
        if size != self.size {
            return Err(format!(
                "terrain view was built for {}x{}, renderer output is {}x{}",
                self.size.0, self.size.1, size.0, size.1
            ));
        }

        // Terrain batches.
        for batch in &self.terrain_mesh.batches {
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

        // `.ob` object pass.
        if !self.object_mesh.batches.is_empty() {
            draw_object_mesh(
                renderer,
                &self.data_root,
                &self.object_mesh,
                &mut self.cache,
            )
            .map_err(|error| format!("object draw failed: {error}"))?;
        }

        // Character sprite billboards.
        if let Some(cache) = self.character_cache.as_mut() {
            cache
                .draw_quads(renderer, &self.character_quads)
                .map_err(|error| format!("character sprite draw failed: {error}"))?;
        }

        // Deterministic snow overlay.
        let snow = SnowOptions {
            tick: session.tick_count(),
            ..SnowOptions::default()
        };
        if snow.enabled && snow.count > 0 {
            let particles = snow_particles(
                self.size.0.min(536).max(1),
                self.size.1.min(420).max(1),
                snow.seed,
                snow.tick,
                snow.count,
            );
            for particle in particles {
                // Must match the snow alpha in render3d::render_full_frame so
                // the app scene and full-frame composer stay pixel-identical.
                let color = Color::rgba(
                    particle.brightness,
                    particle.brightness,
                    particle.brightness,
                    225,
                );
                renderer
                    .draw_screen_rect(
                        Rect::new(
                            particle.x as f32,
                            particle.y as f32,
                            particle.size as f32,
                            particle.size as f32,
                        ),
                        color,
                    )
                    .map_err(|error| format!("snow draw failed: {error}"))?;
            }
        }

        // HUD and cursor.
        if let Some(assets) = self.hud_assets.as_ref() {
            let state = hud_state_from_session(session, cursor);
            draw_hud(renderer, assets, &state)
                .map_err(|error| format!("HUD draw failed: {error}"))?;
        }
        Ok(())
    }

    /// Release uploaded terrain, object, sprite, and HUD textures. Safe to
    /// call more than once.
    pub fn release(&mut self, renderer: &mut Renderer) {
        self.cache.release(renderer);
        if let Some(mut cache) = self.character_cache.take() {
            cache.release(renderer);
        }
        if let Some(assets) = self.hud_assets.take() {
            assets.release(renderer);
        }
    }
}
