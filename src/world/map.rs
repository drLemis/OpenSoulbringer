//! Loaded world map model, spatial queries, and stable snapshots.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::data::nwobj::NwObjFile;

use super::assets::{
    Area, InvisOverride, SpgRecord, SptRecord, parse_areas, parse_hcoll, parse_invis, parse_rom,
    parse_spg, parse_spt,
};
use super::cells::{HIDDEN_CELL_FLAG, MapCell, parse_map_cells};
use super::col::{ObjectCollider, load_model_col};
use super::error::WorldError;
use super::hed::{MapHeader, find_file_ci, resolve_level_dir, select_header};
use super::height::{WORLD_CELL_SIZE, sample_height, uv_to_float};
use super::maps::{MapEntry, MapsTable};
use super::objects::{
    DatFile, NamedPoint, ObjectPlacement, Placement, TextData, parse_dat_file, placements_for_map,
};

/// Alias kept for callers that use the shorter name.
pub type World = WorldMap;

/// Maximum upward height change in one actor move step or cell transition.
///
/// World heights use 1/256-tile units. A cell is 256 units, and ordinary
/// stairs/curbs/ramps stay below this limit; roof and wall jumps (typically
/// 400+ units) are rejected.
pub const MAX_ACTOR_STEP_HEIGHT: i32 = 256;

/// One diagnostic for a non-fatal reference discrepancy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceIssue {
    pub cell: Option<(u32, u32)>,
    pub message: String,
}

/// Summary of one `.rom` room byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomSummary {
    pub room: u8,
    pub cell_count: usize,
    pub walkable_count: usize,
}

/// AI surface category and parameters for one cell.
///
/// Derived from `invis.dat`, `hcoll.dat`, and the cell `.spt` plane record as
/// passed to the AI world interface in `FUN_0058f810`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceInfo {
    /// Category clamped to `0..=9`.
    pub category: u8,
    /// Parameter A (`>= 2`).
    pub param_a: u16,
    /// Parameter B (`>= 2`).
    pub param_b: u16,
}

/// Source of a player-start marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartSource {
    Tele,
    Spos,
}

/// Player start derived from `maps.dat` entry name and `tele.dat`/`spos.dat`.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerStart {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub angle: f32,
    pub size_a: u16,
    pub size_b: u16,
    pub linked_id: Option<String>,
    pub source: StartSource,
}

/// One cell in a [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotCell {
    pub x: u32,
    pub y: u32,
    pub us: [u32; 4],
    pub vs: [u32; 4],
    pub tpage: u8,
    pub height: i32,
    pub lighting: u8,
    pub flags: u8,
    pub has_spt: bool,
    pub spt_id: u16,
    pub spt_type: Option<u8>,
    pub room: u8,
    pub hcoll: u8,
    pub walkable: bool,
    pub object_head: i32,
    pub cell_flags: i32,
}

/// Stable read-only snapshot of a loaded map, consumable by the renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldSnapshot {
    /// Resolved map id (level name).
    pub map_id: String,
    pub code: String,
    pub level: String,
    pub map_file: String,
    pub entry_point: String,
    pub header_version: u32,
    pub width: u32,
    pub height: u32,
    pub cell_count: usize,
    /// Number of distinct room bytes in the grid.
    pub room_count: usize,
    pub walkable_count: usize,
    pub blocked_count: usize,
    pub special_cell_count: usize,
    pub placement_count: usize,
    pub object_placement_count: usize,
    pub model_count: usize,
    pub area_count: usize,
    pub invisible_override_count: usize,
    /// Full row-major grid (`width * height` cells).
    pub cells: Vec<SnapshotCell>,
    /// Deterministic sample of up to eight cells.
    pub sample_cells: Vec<SnapshotCell>,
    /// Full NWOBJ placement list for the active map.
    pub placements: Vec<Placement>,
    /// Deterministic sample of up to eight NWOBJ placements.
    pub sample_placements: Vec<Placement>,
    /// Full `<code>.dat` object placement list.
    pub object_placements: Vec<ObjectPlacement>,
    pub rooms: Vec<RoomSummary>,
    pub areas: Vec<Area>,
    /// Best available player start: `spos.dat` `pP_START` when present,
    /// otherwise the `maps.dat` entry point resolved through `tele.dat`/`spos.dat`.
    pub player_start: Option<PlayerStart>,
    /// `maps.dat` entry point resolved through `tele.dat`/`spos.dat`, if found.
    pub entry_start: Option<PlayerStart>,
    pub reference_issues: Vec<String>,
}

impl SnapshotCell {
    /// True when `cell_flags` bit `0x08` hides this cell from terrain
    /// rendering. Height and collision fields remain populated.
    pub fn is_hidden(&self) -> bool {
        self.cell_flags & HIDDEN_CELL_FLAG != 0
    }

    /// Normalized texture-page U/V coordinates for corners `0..4`.
    pub fn corner_uv(&self) -> [[f32; 2]; 4] {
        // One fixed-point unit (0x400000) is one quarter of the 256-pixel
        // page, so divide by 4 * 0x400000 to get page-normalized UVs.
        let scale = 4.0 * 4_194_304.0;
        let mut uv = [[0.0f32; 2]; 4];
        for index in 0..4 {
            uv[index] = [
                (self.us[index] as f32 / scale).clamp(0.0, 1.0),
                (self.vs[index] as f32 / scale).clamp(0.0, 1.0),
            ];
        }
        uv
    }
}

/// Loaded map with cells and all decoded per-level files.
#[derive(Debug)]
pub struct WorldMap {
    entry: MapEntry,
    header: MapHeader,
    level_dir: PathBuf,
    map_path: PathBuf,
    cells: Vec<MapCell>,
    rooms: Vec<u8>,
    hcoll: Vec<u8>,
    invis: Option<Vec<InvisOverride>>,
    areas: Vec<Area>,
    spg: Vec<SpgRecord>,
    spt: Vec<SptRecord>,
    dat: DatFile,
    objects: Vec<ObjectPlacement>,
    colliders: Vec<ObjectCollider>,
    placements: Vec<Placement>,
    text: TextData,
    room_summaries: Vec<RoomSummary>,
    player_start: Option<PlayerStart>,
    entry_start: Option<PlayerStart>,
    reference_issues: Vec<ReferenceIssue>,
}

impl WorldMap {
    /// Load a map by identifier using a pre-parsed `maps.dat` table.
    ///
    /// `nwobj` is optional; when present its placements for the resolved
    /// level are merged case-insensitively.
    pub fn load(
        data_root: &Path,
        maps: &MapsTable,
        identifier: &str,
        nwobj: Option<&NwObjFile>,
    ) -> Result<Self, WorldError> {
        let entry = maps.resolve_required(identifier)?.clone();
        let level_dir = resolve_level_dir(data_root, &entry.level)?;
        let (header, map_path) = select_header(&level_dir, &entry.map_file)?;

        let map_bytes = read_required(&map_path)?;
        let cells = parse_map_cells(&map_path, &map_bytes, header.width, header.height)?;
        let width = header.width;
        let height = header.height;

        let stem = Path::new(&header.map_name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| {
                WorldError::invalid_header(
                    &header.path,
                    format!("map name '{}' has no file stem", header.map_name),
                )
            })?;

        let rom_path = required_asset(&level_dir, &format!("{stem}.rom"))?;
        let rom_contents = read_required(&rom_path)?;
        let rooms = parse_rom(&rom_path, &rom_contents, width, height)?;

        let hcoll_path = required_asset(&level_dir, "hcoll.dat")?;
        let hcoll_contents = read_required(&hcoll_path)?;
        let hcoll = parse_hcoll(&hcoll_path, &hcoll_contents, width, height)?;

        let invis = match find_file_ci(&level_dir, "invis.dat") {
            Some(path) => {
                let bytes = read_required(&path)?;
                Some(parse_invis(&path, &bytes, width, height)?)
            }
            None => None,
        };

        let areas_path = required_asset(&level_dir, "areas.dat")?;
        let areas_bytes = read_required(&areas_path)?;
        let areas = parse_areas(&areas_path, &areas_bytes)?;

        let spg_path = required_asset(&level_dir, &format!("{stem}.spg"))?;
        let spg_bytes = read_required(&spg_path)?;
        let spg = parse_spg(&spg_path, &spg_bytes)?;

        let spt_path = required_asset(&level_dir, &format!("{stem}.spt"))?;
        let spt_bytes = read_required(&spt_path)?;
        let spt = parse_spt(&spt_path, &spt_bytes)?;

        let dat_path = required_asset(&level_dir, &format!("{stem}.dat"))?;
        let dat = parse_dat_file(&dat_path)?;
        for object in &dat.objects {
            if object.cell_x < 0
                || object.cell_y < 0
                || object.cell_x >= width as i32
                || object.cell_y >= height as i32
            {
                return Err(WorldError::PlacementOutOfBounds {
                    path: dat_path.clone(),
                    context: format!(
                        ".dat object {} '{}' (line {})",
                        object.index, object.model, object.line
                    ),
                    cell_x: object.cell_x,
                    cell_y: object.cell_y,
                    width,
                    height,
                });
            }
        }

        let mut reference_issues = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let cell = cells[y as usize * width as usize + x as usize];
                let head = cell.object_head;
                if head == -1 {
                    continue;
                }
                if head < 0 || head as usize >= dat.objects.len() {
                    return Err(WorldError::InvalidReference {
                        path: dat_path.clone(),
                        message: format!(
                            "cell ({x}, {y}) object_head {head} is out of range for {} objects",
                            dat.objects.len()
                        ),
                    });
                }
                let object = &dat.objects[head as usize];
                if object.cell_x != x as i32 || object.cell_y != y as i32 {
                    reference_issues.push(ReferenceIssue {
                        cell: Some((x, y)),
                        message: format!(
                            "cell ({x}, {y}) object_head {head} resolves to cell ({}, {})",
                            object.cell_x, object.cell_y
                        ),
                    });
                }
            }
        }

        let nwobj_path = data_root.join("data").join("nwobj.dat");
        let placements = match nwobj {
            Some(file) => placements_for_map(file, &nwobj_path, &entry.level, width, height)?,
            None => Vec::new(),
        };

        let text = TextData::load(&level_dir)?;
        let entry_start = resolve_entry_start(&entry, &text);
        let player_start = resolve_player_start(&text).or_else(|| entry_start.clone());
        let room_summaries = summarize_rooms(&rooms, &hcoll, width, height);
        let objects = dat.objects.clone();
        let colliders = load_colliders(&level_dir, &objects);

        Ok(Self {
            entry,
            header,
            level_dir,
            map_path,
            cells,
            rooms,
            hcoll,
            invis,
            areas,
            spg,
            spt,
            dat,
            objects,
            colliders,
            placements,
            text,
            room_summaries,
            player_start,
            entry_start,
            reference_issues,
        })
    }

    /// Load a map by identifier, reading `data/maps.dat` from `data_root`.
    pub fn load_identifier(
        data_root: &Path,
        identifier: &str,
        nwobj: Option<&NwObjFile>,
    ) -> Result<Self, WorldError> {
        let maps = MapsTable::load(data_root)?;
        Self::load(data_root, &maps, identifier, nwobj)
    }

    /// The resolved `maps.dat` row.
    pub fn entry(&self) -> &MapEntry {
        &self.entry
    }

    /// The selected `.hed` header.
    pub fn header(&self) -> &MapHeader {
        &self.header
    }

    /// Level folder path.
    pub fn level_dir(&self) -> &Path {
        &self.level_dir
    }

    /// Selected `.map` file path.
    pub fn map_path(&self) -> &Path {
        &self.map_path
    }

    /// Map width in cells.
    pub fn width(&self) -> u32 {
        self.header.width
    }

    /// Map height in cells.
    pub fn height(&self) -> u32 {
        self.header.height
    }

    /// Map dimensions `(width, height)`.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.header.width, self.header.height)
    }

    /// Number of cells.
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// True when `(x, y)` is a valid cell coordinate.
    pub fn in_bounds(&self, x: u32, y: u32) -> bool {
        x < self.header.width && y < self.header.height
    }

    /// Row-major cell slice.
    pub fn cells(&self) -> &[MapCell] {
        &self.cells
    }

    /// Cell by grid coordinates.
    pub fn cell(&self, x: u32, y: u32) -> Option<&MapCell> {
        if !self.in_bounds(x, y) {
            return None;
        }
        let index = (y as usize) * (self.header.width as usize) + (x as usize);
        self.cells.get(index)
    }

    /// Cell index `y * width + x`, when in bounds.
    pub fn cell_index(&self, x: u32, y: u32) -> Option<usize> {
        if !self.in_bounds(x, y) {
            return None;
        }
        Some((y as usize) * (self.header.width as usize) + (x as usize))
    }

    /// Cell containing world position `(world_x, world_y)` using the game rule
    /// `cell_x = X >> 8`, `cell_y = Y >> 8`.
    pub fn cell_at(&self, world_x: i32, world_y: i32) -> Option<&MapCell> {
        let (x, y) = cell_coords(world_x, world_y);
        if x < 0 || y < 0 {
            return None;
        }
        self.cell(x as u32, y as u32)
    }

    /// Room byte for cell `(x, y)`.
    pub fn room_at(&self, x: u32, y: u32) -> Option<u8> {
        self.cell_index(x, y)
            .and_then(|index| self.rooms.get(index).copied())
    }

    /// Hard collision byte for cell `(x, y)`.
    pub fn hcoll_at(&self, x: u32, y: u32) -> Option<u8> {
        self.cell_index(x, y)
            .and_then(|index| self.hcoll.get(index).copied())
    }

    /// Walkable cell check: in bounds and `hcoll == 0`.
    ///
    /// This snapshot/parity rule is unchanged. Player movement uses
    /// [`WorldMap::walkable_for_actor`], which also allows shape-9 special
    /// platform/ramp surfaces.
    pub fn walkable(&self, x: u32, y: u32) -> bool {
        self.hcoll_at(x, y) == Some(0)
    }

    /// Walkable check in world coordinates.
    pub fn walkable_at(&self, world_x: i32, world_y: i32) -> bool {
        let (x, y) = cell_coords(world_x, world_y);
        if x < 0 || y < 0 {
            return false;
        }
        self.walkable(x as u32, y as u32)
    }

    /// Player/actor walkability for cell `(x, y)`: in bounds and either
    /// `hcoll == 0` on a walkable surface, or a `.spt` special cell whose shape
    /// type is `9` (floor/pier platform).
    ///
    /// `ghidra/notes/world-load.md` section 3.1 gives special cells with
    /// `hcoll != 0` AI surface category 9 (floor). On `eriv` the pier ramp
    /// cells are `has_spt != 0`, `shape_type == 9`, and `hcoll == 1`; the old
    /// `hcoll == 0` rule blocked them and trapped the player on the boat.
    /// Flat `.spt` shape type `0` with `hcoll == 0` is solid wall/roof
    /// geometry (the original loader passes raw category `0`, same as hard
    /// collision), so it is not walkable.
    pub fn walkable_for_actor(&self, x: u32, y: u32) -> bool {
        let Some(cell) = self.cell(x, y) else {
            return false;
        };
        let Some(hcoll) = self.hcoll_at(x, y) else {
            return false;
        };
        let shape_type = if cell.has_spt != 0 {
            self.spt_record(cell.spt_id as usize)
                .map(|record| record.shape_type)
        } else {
            None
        };
        is_walkable_surface(hcoll, cell.has_spt, shape_type)
    }

    /// Player/actor walkability in world coordinates.
    pub fn walkable_for_actor_at(&self, world_x: i32, world_y: i32) -> bool {
        let (x, y) = cell_coords(world_x, world_y);
        if x < 0 || y < 0 {
            return false;
        }
        self.walkable_for_actor(x as u32, y as u32)
    }

    /// Representative actor surface height for cell `(x, y)`.
    ///
    /// Normal cells use their base cell height; flat special types `0`/`9`
    /// use `cell.height + corner_dy[0]`; partial special shapes sample the
    /// cell center height.
    pub fn cell_surface_height(&self, x: u32, y: u32) -> Option<i32> {
        let cell = self.cell(x, y)?;
        if cell.has_spt != 0 {
            if let Some(spt) = self.spt_record(cell.spt_id as usize) {
                match spt.shape_type {
                    0 | 9 => return Some(cell.height.saturating_add(i32::from(spt.corner_dy[0]))),
                    1..=8 => {}
                    _ => return Some(cell.height),
                }
            }
        } else {
            return Some(cell.height);
        }
        let center_x = (x as i32)
            .checked_mul(WORLD_CELL_SIZE)?
            .saturating_add(WORLD_CELL_SIZE / 2);
        let center_y = (y as i32)
            .checked_mul(WORLD_CELL_SIZE)?
            .saturating_add(WORLD_CELL_SIZE / 2);
        self.height_at(center_x, center_y)
    }

    /// True when moving from `from` to `to` does not climb more than
    /// [`MAX_ACTOR_STEP_HEIGHT`]. Drops are allowed.
    ///
    /// Normal terrain cells use their cell base height for cell transitions;
    /// local interpolation inside a normal cell is not a step, so natural
    /// slopes stay traversable. Special cells also check the sampled height
    /// at the endpoint to catch clipped `.spt` wall/step regions.
    pub fn step_allowed(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        let (from_x, from_y) = cell_coords(from.0, from.1);
        let (to_x, to_y) = cell_coords(to.0, to.1);
        if from_x < 0
            || from_y < 0
            || to_x < 0
            || to_y < 0
            || to_x >= self.width() as i32
            || to_y >= self.height() as i32
        {
            return false;
        }
        let (from_x, from_y, to_x, to_y) = (from_x as u32, from_y as u32, to_x as u32, to_y as u32);
        let (Some(from_cell), Some(to_cell)) = (self.cell(from_x, from_y), self.cell(to_x, to_y))
        else {
            return false;
        };
        if (from_x, from_y) == (to_x, to_y) {
            if from_cell.has_spt == 0 {
                return true;
            }
            let (Some(from_h), Some(to_h)) = (
                self.height_at(from.0, from.1),
                self.height_at(to.0, to.1),
            ) else {
                return false;
            };
            return to_h.saturating_sub(from_h) <= MAX_ACTOR_STEP_HEIGHT;
        }
        let (Some(from_cell_h), Some(to_cell_h)) = (
            self.cell_surface_height(from_x, from_y),
            self.cell_surface_height(to_x, to_y),
        ) else {
            return false;
        };
        if to_cell_h.saturating_sub(from_cell_h) > MAX_ACTOR_STEP_HEIGHT {
            return false;
        }
        if from_cell.has_spt != 0 || to_cell.has_spt != 0 {
            let (Some(from_h), Some(to_h)) = (
                self.height_at(from.0, from.1),
                self.height_at(to.0, to.1),
            ) else {
                return false;
            };
            if to_h.saturating_sub(from_h) > MAX_ACTOR_STEP_HEIGHT {
                return false;
            }
        }
        true
    }

    /// Walkability and step-height sweep for an actor move segment.
    ///
    /// Every traversed target cell must pass [`WorldMap::walkable_for_actor`]
    /// and every cell-to-cell transition must pass the vertical step rule.
    /// The source cell is not revalidated so a character can always leave a
    /// scripted/edge position; intermediate and destination cells are.
    pub fn walkable_for_actor_segment(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        if !self.step_allowed(from, to) {
            return false;
        }
        let (from_x, from_y) = cell_coords(from.0, from.1);
        let (to_x, to_y) = cell_coords(to.0, to.1);
        if from_x < 0
            || from_y < 0
            || to_x < 0
            || to_y < 0
            || to_x >= self.width() as i32
            || to_y >= self.height() as i32
        {
            return false;
        }
        let cells = segment_cells(from, to, (from_x, from_y), (to_x, to_y));
        let Some(cells) = cells else {
            return false;
        };
        for (index, &(x, y)) in cells.iter().enumerate() {
            if index > 0 && !self.walkable_for_actor(x as u32, y as u32) {
                return false;
            }
            if index > 0 {
                let prev = cells[index - 1];
                if let (Some(prev_h), Some(next_h)) = (
                    self.cell_surface_height(prev.0 as u32, prev.1 as u32),
                    self.cell_surface_height(x as u32, y as u32),
                ) {
                    if next_h.saturating_sub(prev_h) > MAX_ACTOR_STEP_HEIGHT {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Collision resources loaded from sibling `.col` files for `<code>.dat`
    /// object placements.
    pub fn colliders(&self) -> &[ObjectCollider] {
        &self.colliders
    }

    /// Collider attached to one `<code>.dat` object index, if any.
    pub fn collider_for_object(&self, object_index: usize) -> Option<&ObjectCollider> {
        self.colliders
            .iter()
            .find(|collider| collider.object_index == object_index)
    }

    /// Active invisible override for cell `(x, y)`, if any.
    pub fn invis_at(&self, x: u32, y: u32) -> Option<InvisOverride> {
        let index = self.cell_index(x, y)?;
        let overrides = self.invis.as_ref()?;
        let value = *overrides.get(index)?;
        value.active.then_some(value)
    }

    /// Raw invis override (including inactive entries), if the file exists.
    pub fn invis_raw(&self, x: u32, y: u32) -> Option<InvisOverride> {
        let index = self.cell_index(x, y)?;
        self.invis.as_ref()?.get(index).copied()
    }

    /// True when `invis.dat` was present.
    pub fn has_invis(&self) -> bool {
        self.invis.is_some()
    }

    /// `.spg` records.
    pub fn spg(&self) -> &[SpgRecord] {
        &self.spg
    }

    /// `.spt` records.
    pub fn spt(&self) -> &[SptRecord] {
        &self.spt
    }

    /// One `.spt` record by index.
    pub fn spt_record(&self, index: usize) -> Option<&SptRecord> {
        self.spt.get(index)
    }

    /// Interpolated terrain height at world position `(world_x, world_y)`.
    ///
    /// Returns `None` outside the map rectangle. Inside, the EXE clamp to the
    /// last interior cell applies; the result is an integer height in world
    /// units.
    pub fn height_at(&self, world_x: i32, world_y: i32) -> Option<i32> {
        sample_height(
            &self.cells,
            &self.spt,
            self.header.width,
            self.header.height,
            world_x,
            world_y,
        )
    }

    /// AI surface category and parameters for cell `(x, y)` from the PostLoad
    /// level activation logic (`ghidra/notes/world-load.md` section 3.1).
    pub fn surface_at(&self, x: u32, y: u32) -> Option<SurfaceInfo> {
        let cell = self.cell(x, y)?;
        let hcoll = self.hcoll_at(x, y)?;
        if let Some(over) = self.invis_at(x, y) {
            return Some(SurfaceInfo {
                category: over.shape.min(9),
                param_a: (over.bound_a as u16).max(2),
                param_b: (over.bound_b as u16).max(2),
            });
        }
        if cell.has_spt == 0 {
            return Some(SurfaceInfo {
                category: if hcoll != 0 { 0 } else { 9 },
                param_a: 2,
                param_b: 2,
            });
        }
        if hcoll != 0 {
            return Some(SurfaceInfo {
                category: 9,
                param_a: 2,
                param_b: 2,
            });
        }
        if let Some(plane) = self.spt.get(cell.spt_id as usize) {
            return Some(SurfaceInfo {
                category: plane.shape_type.min(9),
                param_a: plane.bound_a.max(2),
                param_b: plane.bound_b.max(2),
            });
        }
        Some(SurfaceInfo {
            category: 9,
            param_a: 2,
            param_b: 2,
        })
    }

    /// Named trigger areas.
    pub fn areas(&self) -> &[Area] {
        &self.areas
    }

    /// Areas whose any rectangle contains world position `(x, y)`.
    pub fn areas_at(&self, world_x: i32, world_y: i32) -> Vec<&Area> {
        self.areas
            .iter()
            .filter(|area| {
                area.rectangles
                    .iter()
                    .any(|rect| rect.contains(world_x, world_y))
            })
            .collect()
    }

    /// First area containing world position `(x, y)`.
    pub fn area_at(&self, world_x: i32, world_y: i32) -> Option<&Area> {
        self.areas
            .iter()
            .find(|area| area_contains(area, world_x, world_y))
    }

    /// Room summaries in ascending room-id order.
    pub fn rooms(&self) -> &[RoomSummary] {
        &self.room_summaries
    }

    /// `<code>.dat` model list.
    pub fn models(&self) -> &[String] {
        &self.dat.models
    }

    /// `<code>.dat` object placements.
    pub fn objects(&self) -> &[ObjectPlacement] {
        &self.objects
    }

    /// One `<code>.dat` object by index.
    pub fn object(&self, index: usize) -> Option<&ObjectPlacement> {
        self.objects.get(index)
    }

    /// Object list for cell `(x, y)`.
    ///
    /// The head stored in the cell record comes first, followed by remaining
    /// `<code>.dat` objects whose coordinates map to the same cell, in file
    /// order. Runtime next-object links are not stored in the files.
    pub fn cell_objects(&self, x: u32, y: u32) -> Vec<&ObjectPlacement> {
        let Some(cell) = self.cell(x, y) else {
            return Vec::new();
        };
        let head = cell.object_head;
        let mut result = Vec::new();
        if head >= 0 {
            if let Some(object) = self.objects.get(head as usize) {
                if object.cell_x == x as i32 && object.cell_y == y as i32 {
                    result.push(object);
                }
            }
        }
        for object in &self.objects {
            if object.index == head as usize {
                continue;
            }
            if object.cell_x == x as i32 && object.cell_y == y as i32 {
                result.push(object);
            }
        }
        result
    }

    /// NWOBJ placements merged for this map.
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }

    /// NWOBJ placements with an exact id match.
    pub fn placements_by_id(&self, id: &str) -> Vec<&Placement> {
        self.placements
            .iter()
            .filter(|placement| placement.id == id)
            .collect()
    }

    /// NWOBJ placements with an exact item-type match.
    pub fn placements_by_type(&self, item_type: &str) -> Vec<&Placement> {
        self.placements
            .iter()
            .filter(|placement| placement.item_type == item_type)
            .collect()
    }

    /// Optional text marker data.
    pub fn text(&self) -> &TextData {
        &self.text
    }

    /// Best available player start (`spos.dat` `pP_START` first, then the
    /// `maps.dat` entry point), if present.
    pub fn player_start(&self) -> Option<&PlayerStart> {
        self.player_start.as_ref()
    }

    /// `maps.dat` entry point resolved through `tele.dat`/`spos.dat`, if found.
    pub fn entry_start(&self) -> Option<&PlayerStart> {
        self.entry_start.as_ref()
    }

    /// Non-fatal reference issues (for example a mismatched object head).
    pub fn reference_issues(&self) -> &[ReferenceIssue] {
        &self.reference_issues
    }

    /// Build a stable read-only snapshot.
    pub fn snapshot(&self) -> WorldSnapshot {
        let width = self.header.width;
        let height = self.header.height;
        let mut sample_cells = Vec::new();
        let cell_count = self.cells.len();
        if cell_count > 0 {
            let wanted = 8usize.min(cell_count);
            for sample_index in 0..wanted {
                let index = if wanted == 1 {
                    0
                } else {
                    sample_index * (cell_count - 1) / (wanted - 1)
                };
                let x = (index % width as usize) as u32;
                let y = (index / width as usize) as u32;
                if let Some(cell) = self.cell(x, y) {
                    sample_cells.push(self.snapshot_cell(x, y, cell));
                }
            }
        }
        let sample_placements = self.placements.iter().take(8).cloned().collect();
        let walkable_count = self.walkable_count();
        let special_cell_count = self.cells.iter().filter(|cell| cell.has_spt != 0).count();
        let invisible_override_count = self
            .invis
            .as_ref()
            .map_or(0, |list| list.iter().filter(|entry| entry.active).count());
        WorldSnapshot {
            map_id: self.entry.level.clone(),
            code: self.entry.code.clone(),
            level: self.entry.level.clone(),
            map_file: self.header.map_name.clone(),
            entry_point: self.entry.entry_point.clone(),
            header_version: self.header.version,
            width,
            height,
            cell_count,
            room_count: self.room_summaries.len(),
            walkable_count,
            blocked_count: cell_count - walkable_count,
            special_cell_count,
            placement_count: self.placements.len(),
            object_placement_count: self.objects.len(),
            model_count: self.dat.models.len(),
            area_count: self.areas.len(),
            invisible_override_count,
            cells: Vec::new(),
            sample_cells,
            placements: self.placements.clone(),
            sample_placements,
            object_placements: self.objects.clone(),
            rooms: self.room_summaries.clone(),
            areas: self.areas.clone(),
            player_start: self.player_start.clone(),
            entry_start: self.entry_start.clone(),
            reference_issues: self
                .reference_issues
                .iter()
                .map(|issue| issue.message.clone())
                .collect(),
        }
        .with_full_cells(self)
    }

    fn snapshot_cell(&self, x: u32, y: u32, cell: &MapCell) -> SnapshotCell {
        let index = (y as usize) * (self.header.width as usize) + (x as usize);
        let spt_type = if cell.has_spt != 0 {
            self.spt.get(cell.spt_id as usize).map(|spt| spt.shape_type)
        } else {
            None
        };
        SnapshotCell {
            x,
            y,
            us: cell.us,
            vs: cell.vs,
            tpage: cell.tpage,
            height: cell.height,
            lighting: cell.lighting,
            flags: cell.flags,
            has_spt: cell.has_spt != 0,
            spt_id: cell.spt_id,
            spt_type,
            room: self.rooms.get(index).copied().unwrap_or(0),
            hcoll: self.hcoll.get(index).copied().unwrap_or(0),
            walkable: self.hcoll.get(index).copied() == Some(0),
            object_head: cell.object_head,
            cell_flags: cell.cell_flags,
        }
    }

    fn walkable_count(&self) -> usize {
        self.hcoll.iter().filter(|&&value| value == 0).count()
    }
}

impl WorldSnapshot {
    fn with_full_cells(mut self, world: &WorldMap) -> Self {
        let mut cells = Vec::with_capacity(world.cells.len());
        for y in 0..world.header.height {
            for x in 0..world.header.width {
                if let Some(cell) = world.cell(x, y) {
                    cells.push(world.snapshot_cell(x, y, cell));
                }
            }
        }
        self.cells = cells;
        self
    }
}

/// Convert world units to cell coordinates (`X >> 8`, `Y >> 8`).
pub fn cell_coords(world_x: i32, world_y: i32) -> (i32, i32) {
    (world_x >> 8, world_y >> 8)
}

/// Pure actor-walkability predicate for one map cell.
///
/// A cell is walkable when `hcoll == 0` except for flat `.spt` shape type `0`
/// solid geometry (wall/roof cells), or when it carries a `.spt` special
/// record (`has_spt != 0`) with `shape_type == 9`. Special cells with
/// `hcoll != 0` get AI surface category 9 (floor) in the original load pass
/// (`ghidra/notes/world-load.md` section 3.1).
pub fn is_walkable_surface(hcoll: u8, has_spt: u8, shape_type: Option<u8>) -> bool {
    if hcoll == 0 {
        !(has_spt != 0 && shape_type == Some(0))
    } else {
        has_spt != 0 && shape_type == Some(9)
    }
}

/// Deterministic supercover cell list from `from` to `to`.
fn segment_cells(
    from: (i32, i32),
    to: (i32, i32),
    start: (i32, i32),
    goal: (i32, i32),
) -> Option<Vec<(i32, i32)>> {
    let mut cells = vec![start];
    if start == goal {
        return Some(cells);
    }
    let cell_size = f64::from(WORLD_CELL_SIZE);
    let dx = f64::from(to.0) - f64::from(from.0);
    let dy = f64::from(to.1) - f64::from(from.1);
    let mut cx = start.0 as i64;
    let mut cy = start.1 as i64;
    let gx = goal.0 as i64;
    let gy = goal.1 as i64;
    let step_x = if dx > 0.0 {
        1
    } else if dx < 0.0 {
        -1
    } else {
        0
    };
    let step_y = if dy > 0.0 {
        1
    } else if dy < 0.0 {
        -1
    } else {
        0
    };
    let mut t_max_x = if step_x > 0 {
        ((cx + 1) as f64 * cell_size - f64::from(from.0)) / dx
    } else if step_x < 0 {
        (cx as f64 * cell_size - f64::from(from.0)) / dx
    } else {
        f64::INFINITY
    };
    let mut t_max_y = if step_y > 0 {
        ((cy + 1) as f64 * cell_size - f64::from(from.1)) / dy
    } else if step_y < 0 {
        (cy as f64 * cell_size - f64::from(from.1)) / dy
    } else {
        f64::INFINITY
    };
    let t_delta_x = if step_x == 0 {
        f64::INFINITY
    } else {
        cell_size / dx.abs()
    };
    let t_delta_y = if step_y == 0 {
        f64::INFINITY
    } else {
        cell_size / dy.abs()
    };
    let max_steps = (gx - start.0 as i64).unsigned_abs() + (gy - start.1 as i64).unsigned_abs() + 4;
    for _ in 0..max_steps {
        if cx == gx && cy == gy {
            return Some(cells);
        }
        if (t_max_x - t_max_y).abs() <= f64::EPSILON {
            let nx = cx + step_x;
            let ny = cy + step_y;
            if step_x != 0 {
                cells.push((nx as i32, cy as i32));
            }
            if step_y != 0 {
                cells.push((cx as i32, ny as i32));
            }
            cells.push((nx as i32, ny as i32));
            cx = nx;
            cy = ny;
            t_max_x += t_delta_x;
            t_max_y += t_delta_y;
        } else if t_max_x < t_max_y {
            cx += step_x;
            cells.push((cx as i32, cy as i32));
            t_max_x += t_delta_x;
        } else {
            cy += step_y;
            cells.push((cx as i32, cy as i32));
            t_max_y += t_delta_y;
        }
        if cx < 0 || cy < 0 {
            return None;
        }
    }
    None
}

/// Build collision resources for all `<code>.dat` placements whose sibling
/// `.col` file has `CAN_COLLIDE` and at least one shape.
fn load_colliders(level_dir: &Path, objects: &[ObjectPlacement]) -> Vec<ObjectCollider> {
    let mut cache: BTreeMap<String, Option<super::col::ColFile>> = BTreeMap::new();
    let mut colliders = Vec::new();
    for object in objects {
        let stem = super::col::model_stem(&object.model).to_ascii_lowercase();
        let col = cache
            .entry(stem.clone())
            .or_insert_with(|| load_model_col(level_dir, &object.model));
        let Some(col) = col.as_ref() else {
            continue;
        };
        if let Some(collider) = ObjectCollider::from_col(
            object.index,
            &object.model,
            object.x,
            object.y,
            object.rotation,
            object.scale_x,
            object.scale_z,
            col,
        ) {
            colliders.push(collider);
        }
    }
    colliders
}

/// True when any rectangle of `area` contains `(x, y)`.
pub fn area_contains(area: &Area, x: i32, y: i32) -> bool {
    area.rectangles.iter().any(|rect| rect.contains(x, y))
}

/// Normalized UV helper re-exported for callers rendering map cells.
pub fn fixed_uv(raw: u32) -> f32 {
    uv_to_float(raw)
}

/// Exact `DISTFROM-` script predicate semantics: Euclidean distance in tiles
/// <= `tiles`, with both positions quantized to 32-world-unit steps.
pub fn within_distance_tiles(ax: i32, ay: i32, bx: i32, by: i32, tiles: i32) -> bool {
    let dx = ((ax >> 5) - (bx >> 5)) as f64;
    let dy = ((ay >> 5) - (by >> 5)) as f64;
    if tiles < 0 {
        return false;
    }
    (dx * dx + dy * dy).sqrt() * 32.0 <= (tiles as f64) * 256.0
}

fn required_asset(level_dir: &Path, name: &str) -> Result<PathBuf, WorldError> {
    find_file_ci(level_dir, name).ok_or_else(|| WorldError::missing(level_dir.join(name)))
}

fn read_required(path: &Path) -> Result<Vec<u8>, WorldError> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Err(WorldError::missing(path)),
        Err(err) => Err(WorldError::io(path, format!("cannot read file: {err}"))),
    }
}

fn player_start_from_point(point: &NamedPoint, source: StartSource) -> PlayerStart {
    PlayerStart {
        name: point.id.clone(),
        x: point.x,
        y: point.y,
        angle: point.angle,
        size_a: point.size_a,
        size_b: point.size_b,
        linked_id: point.linked_id.clone(),
        source,
    }
}

fn resolve_player_start(text: &TextData) -> Option<PlayerStart> {
    // New-game startup runs the level script `PlaceC P pP_START`; use the
    // named spawn point when the level defines it.
    let point = text
        .spos
        .iter()
        .find(|point| point.id.eq_ignore_ascii_case("pP_START"))?;
    Some(player_start_from_point(point, StartSource::Spos))
}

fn resolve_entry_start(entry: &MapEntry, text: &TextData) -> Option<PlayerStart> {
    let wanted = entry.entry_point.trim();
    let matches = |point: &&NamedPoint| {
        point.id.eq_ignore_ascii_case(wanted)
            || point
                .linked_id
                .as_deref()
                .is_some_and(|linked| linked.eq_ignore_ascii_case(wanted))
    };
    if let Some(point) = text.tele.iter().find(matches) {
        return Some(player_start_from_point(point, StartSource::Tele));
    }
    if let Some(point) = text.spos.iter().find(matches) {
        return Some(player_start_from_point(point, StartSource::Spos));
    }
    None
}

fn summarize_rooms(rooms: &[u8], hcoll: &[u8], width: u32, height: u32) -> Vec<RoomSummary> {
    let mut map: BTreeMap<u8, (usize, usize)> = BTreeMap::new();
    let cell_count = (width as usize) * (height as usize);
    for index in 0..cell_count.min(rooms.len()) {
        let entry = map.entry(rooms[index]).or_insert((0, 0));
        entry.0 += 1;
        if hcoll.get(index).copied() == Some(0) {
            entry.1 += 1;
        }
    }
    map.into_iter()
        .map(|(room, (cell_count, walkable_count))| RoomSummary {
            room,
            cell_count,
            walkable_count,
        })
        .collect()
}
