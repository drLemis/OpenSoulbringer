//! Phase 6 P6.3 render parity: original camera projection, terrain, objects,
//! character sprites, snow, HUD, and full-frame composition.
//!
//! Wave 1 covered camera mapping/projection, `RPG.PAL`/`tpageNN.bin` decode,
//! terrain cells, `.spt` type `0`/`9` geometry, and headless rendering. Wave 2
//! adds level page overrides (`levels/<level>/bins.bin`), `.ob` loading and
//! rendering, `.ty7` sprite parsing/profile frame selection, HUD/cursor/snow
//! composition, RGB565 output emulation, and full-frame rendering.
//!
//! See `docs/notes/render3d-implementation.md` and
//! `docs/notes/render3d-wave2.md` for formulas, measured diffs, and gaps.

pub mod camera;
pub mod compose;
pub mod hud;
pub mod objects;
pub mod pages;
pub mod skeleton;
pub mod sprites;
pub mod terrain;
pub mod water;

pub use camera::{
    CAPTURE_CAMERA_EYE, CAPTURE_CAMERA_TARGET, Camera, ProjectedPoint, Projection, SCREEN_HEIGHT,
    SCREEN_WIDTH, ScreenMapping, cam_dat_camera, cam_dat_cameras, camera_from_save, capture_camera,
    default_camera, save_camera_from_file, save_camera_from_slot,
};
pub use compose::{
    CharacterPose, FullFrameOptions, FullFrameStats, SNOW_PARTICLE_ALPHA, SnowOptions,
    SnowParticle, draw_snow_overlay, render_full_frame, snow_particles,
};
pub use hud::{
    CLICK_SPARKLE_CELL_SIZE, CLICK_SPARKLE_DEST_SIZE, CLICK_SPARKLE_FIRST_ROW,
    CLICK_SPARKLE_FRAME_COUNT, CLICK_SPARKLE_PAGE, COMPASS_DEST, COMPASS_SOURCE_PIXELS,
    CURSOR_DEST, CURSOR_SOURCE_PIXELS, HUD_B16_PAGES, HUD_COMBO_EDITOR_PANEL, HUD_SIDEBAR_PANEL,
    HudAssets, HudClickAction, HudClickSparkle, HudComboButton, HudComboEditor,
    HudComboEditorAction, HudHit, HudMessageState, HudSidebar, HudSidebarAction, HudState,
    HudTileSpec, HudWeapon, HudWeaponKind, MAX_VISIBLE_HUD_MESSAGES, MESSAGE_BOX_BOTTOM,
    MESSAGE_BOX_MAX_WIDTH, SLOT_DOT_COLOR, SLOT_DOT_POSITIONS, click_sparkle_source_pixels,
    draw_hud, hud_coarse_contains, hud_combo_button_rects, hud_combo_editor_action_row_rect,
    hud_combo_editor_loop_rect, hud_combo_editor_name_rect, hud_combo_editor_names_rect,
    hud_hit_test, hud_sidebar_action_row_rect, standard_hud_tiles,
};
pub use objects::{
    ObFace, ObHeaderCounts, ObModel, ObObjectDef, ObVertex, ObjectBatch, ObjectMesh,
    ObjectRenderOptions, ObjectRenderStats, build_objects, build_objects_with_models,
    build_objects_with_placements, draw_object_mesh, face_screen_area, load_models,
    ob_uv_to_normalized, transform_ob_vertex,
};
pub use pages::{
    LevelPageTable, Palette, TextureCache, TexturePage, decode_b16_page_rgba,
    quantize_rgb565_buffer,
};
pub use skeleton::{
    CaptureSource, Cc0Capture, Cc0Record, CharacterMotion, HUMAN_POINT_COUNT, MpbCapture,
    Proportions, RftCapture, SkeletonLimb, SkeletonRig, TrkCapture, compute_local_corners_exact,
    transform_capture_point,
};
pub use sprites::{
    CHARACTER_SPRITE_DRAW_STATE, CharacterAnimationPose, CharacterPages, CharacterProfile,
    CharacterSkeleton, PartParameter, PartViewGeometry, SelectedPart, SpriteCache, SpriteQuad,
    Ty7Part, Ty7Record, compose_character_quads, compose_character_sprites,
    compose_character_sprites_animated, compute_local_corners, compute_part_view,
    parse_parameter_text, part_anchor_point, part_world_corners, project_part_quad,
    select_profile_frames, sort_sprite_quads, sprite_quad_for_part, view_selection_rotation,
};
pub use terrain::{
    ShadeOptions, TerrainCoverage, TerrainMesh, TerrainRenderOptions, TerrainRenderStats,
    TerrainVertex, VisibleBounds, build_terrain, render_terrain, render_terrain_frame,
    terrain_triangles,
};
pub use water::{
    WATER_DRAW_STATE, WATER_FALLBACK_COLOR, WATER_FILTER, WATER_FRAME_COUNT,
    WATER_LAVA_FALLBACK_COLOR, WATER_PAGE, WATER_PHASE_WRAP, WATER_TEXTURED_COLOR, WaterBatch,
    WaterGrid, WaterMesh, WaterRenderStats, build_water_grid, build_water_mesh,
    liquid_record_phase, resolve_liquid_rectangles, synthetic_all_rect, water_anim_rate,
    water_corner_height, water_frame_at, water_frame_uvs, water_spatial_phase, water_time_at,
    water_vertex_color,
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
