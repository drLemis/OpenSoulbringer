//! World and map loading (Phase 4.1).
//!
//! This module loads `data/maps.dat`, selects the matching `.hed`/`.map` for
//! a level, decodes the 56-byte map cell grid, and reads the per-level support
//! files (`<code>.rom`, `hcoll.dat`, optional `invis.dat`, `areas.dat`,
//! `<code>.spg`, `<code>.spt`, `<code>.dat`, and optional text files).
//! [`WorldMap`] provides world queries and produces a stable
//! [`WorldSnapshot`]. [`render`] converts a snapshot into Phase 3 renderer
//! draw calls without the renderer reading map files.
//!
//! Coordinate rule: world coordinates are the raw integer map units. Cell
//! lookup uses `cell_x = X >> 8` and `cell_y = Y >> 8`, so each cell covers
//! 256 x 256 world units. NWOBJ `x`/`y` values are already in these units.
//!
//! See `docs/notes/world-implementation.md`.

pub mod assets;
pub mod cells;
pub mod col;
pub mod error;
pub mod hed;
pub mod height;
pub mod map;
pub mod maps;
pub mod objects;
pub mod render;

pub use assets::{Area, AreaRect, InvisOverride, SpgRecord, SptRecord};
pub use cells::{CELL_RECORD_BYTES, FIXED_POINT_ONE, HIDDEN_CELL_FLAG, MapCell};
pub use col::{
    ColAxisRect, ColCircle, ColFile, ColPolygon, ColShape, ObjectCollider, parse_col_text,
};
pub use error::WorldError;
pub use hed::{MapHeader, select_header};
pub use height::{
    WORLD_CELL_SHIFT, WORLD_CELL_SIZE, sample_height, spt_region_contains, uv_to_float,
};
pub use map::{
    MAX_ACTOR_STEP_HEIGHT, PlayerStart, ReferenceIssue, RoomSummary, SnapshotCell, StartSource,
    SurfaceInfo, World, WorldMap, WorldSnapshot, area_contains, cell_coords, fixed_uv,
    is_walkable_surface, within_distance_tiles,
};
pub use maps::{MapEntry, MapsTable};
pub use objects::{
    CamSpot, DatFile, Door, DoorEntry, NamedPoint, ObjectPlacement, Placement, PlacementItem,
    TextData, parse_dat_file, parse_dat_text, parse_doors_text, parse_points_text,
    placements_for_map,
};
pub use render::{
    WorldRenderResources, WorldTilePages, WorldView, draw_world_snapshot, draw_world_snapshot_view,
};
