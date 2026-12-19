//! Navigation grid, surface attachment, and fallback pathfinding.
//!
//! The original AI map receives one surface category and two parameters per
//! cell from `FUN_0058f810` (derived from `hcoll.dat`, `invis.dat`, and `.spt`
//! records), then optionally loads `pathfind.tyy`/`pathfind.tyz`. The exact
//! pathfinding algorithm and the meaning of the surface categories `0..9` are
//! open in `ghidra/notes/ai-combat.md`.
//!
//! This module provides:
//!
//! - [`AiMapSource`], a small trait implemented by the session adapter for
//!   `WorldMap`-like inputs (`surface_at` + `walkable`).
//! - [`NavGrid`], an owned per-cell surface and passability grid.
//! - [`PathProvider`], the navigation abstraction used by controllers.
//! - Deterministic A* and BFS over the 256-unit cell grid (4-connected,
//!   persistent neighbor order north/east/south/west).
//! - [`PathError`] with explicit unreachable/blocked/out-of-bounds errors.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, VecDeque};
use std::fmt;

use super::geometry::angle_to;
use super::geometry::{GridCoord, WORLD_UNITS_PER_CELL, WorldPoint, normalize_angle};

/// Original `AI+0x24` surface-category remap table at `0x1007c0e0`
/// (`[9, 1, 2, 3, 4, 8, 5, 6, 7, 0]`).
///
/// `FUN_10003cc0` indexes this table by the incoming raw category `0..=9` and
/// stores the mapped value at `map+0x60[cell]`; values `>= 10` map to `0`.
pub const AI_SURFACE_CATEGORY_REMAP: [u8; 10] = [9, 1, 2, 3, 4, 8, 5, 6, 7, 0];

/// Inverse of [`AI_SURFACE_CATEGORY_REMAP`], mapping a stored category back to
/// the raw loader category passed by the EXE.
pub const AI_SURFACE_RAW_CATEGORY: [u8; 10] = [9, 1, 2, 3, 4, 6, 7, 8, 5, 0];

/// Apply the confirmed `0x10003cc0` category remap (`>= 10` maps to `0`).
pub const fn remap_surface_category(raw: u8) -> u8 {
    if (raw as usize) < AI_SURFACE_CATEGORY_REMAP.len() {
        AI_SURFACE_CATEGORY_REMAP[raw as usize]
    } else {
        0
    }
}

/// Surface category and two parameters passed to the original AI map
/// (`AI+0x24(map, x, y, category, paramA, paramB)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AiSurface {
    /// Stored category (`map+0x60[cell]`): the raw loader category remapped by
    /// [`AI_SURFACE_CATEGORY_REMAP`] (`0..=9`).
    pub category: u8,
    /// Parameter A (`map+0x68[cell]`), at least `2` in the EXE loader.
    pub param_a: u16,
    /// Parameter B (`map+0x64[cell]`), at least `2` in the EXE loader.
    pub param_b: u16,
}

impl AiSurface {
    /// Build a surface from the raw loader values passed to `AI+0x24`.
    ///
    /// `FUN_10003cc0` remaps `category` through `0x1007c0e0` and stores the raw
    /// parameters; the EXE loader (`0x0058f810`) already clamps both parameters
    /// to at least `2`, which this constructor also enforces for standalone
    /// callers.
    pub const fn new(category: u8, param_a: u16, param_b: u16) -> Self {
        Self {
            category: remap_surface_category(category),
            param_a: if param_a < 2 { 2 } else { param_a },
            param_b: if param_b < 2 { 2 } else { param_b },
        }
    }

    /// Raw loader category that maps to [`AiSurface::category`].
    pub const fn raw_category(self) -> u8 {
        if self.category < 10 {
            AI_SURFACE_RAW_CATEGORY[self.category as usize]
        } else {
            self.category
        }
    }

    /// Build a surface from an already-remapped stored category (for example
    /// from a parsed `.tyy` header/grid value). Values `>= 10` are kept out of
    /// range by mapping to stored category `0`.
    pub const fn from_stored_category(category: u8, param_a: u16, param_b: u16) -> Self {
        Self {
            category: if category < 10 { category } else { 0 },
            param_a: if param_a < 2 { 2 } else { param_a },
            param_b: if param_b < 2 { 2 } else { param_b },
        }
    }

    /// Flat passable surface (`hcoll == 0` flat cell in the EXE loader passes
    /// raw category `9`, stored as mapped category `0`).
    pub const PASSABLE_FLAT: Self = Self::new(9, 2, 2);

    /// Flat hard-collision surface (`hcoll != 0` flat cell passes raw category
    /// `0`, stored as mapped category `9`).
    pub const HARD_COLLISION_FLAT: Self = Self::new(0, 2, 2);
}

impl Default for AiSurface {
    fn default() -> Self {
        Self::PASSABLE_FLAT
    }
}

/// One cell in a [`NavGrid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavCell {
    pub surface: AiSurface,
    pub passable: bool,
}

/// World-map-like input used to build the fallback navigation grid.
///
/// The session adapter for `WorldMap` maps:
///
/// - `width` / `height` to `WorldMap::width` / `WorldMap::height`.
/// - `surface_at` to `WorldMap::surface_at`, converting `SurfaceInfo` fields.
/// - `passable_at` to `WorldMap::walkable`, where `WorldMap` already encodes
///   the `hcoll == 0` hard-collision rule. `invis.dat` overrides feed the
///   surface category/parameters through `surface_at`.
pub trait AiMapSource {
    /// Grid width in cells.
    fn width(&self) -> u32;
    /// Grid height in cells.
    fn height(&self) -> u32;
    /// Surface category and parameters for `(x, y)`.
    fn surface_at(&self, x: u32, y: u32) -> Option<AiSurface>;
    /// Passability for `(x, y)`.
    fn passable_at(&self, x: u32, y: u32) -> bool;
    /// Representative actor surface height for `(x, y)`, when the source has
    /// terrain heights. `None` disables vertical step checks for a source.
    fn height_at(&self, _x: u32, _y: u32) -> Option<i32> {
        None
    }
}

/// Owned navigation grid with per-cell surfaces and passability.
///
/// The grid is row-major: cell `(x, y)` is at `y * width + x`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavGrid {
    width: u32,
    height: u32,
    cells: Vec<NavCell>,
    heights: Option<Vec<i32>>,
}

impl NavGrid {
    /// Build a grid from one [`NavCell`] per cell in row-major order.
    pub fn from_cells(width: u32, height: u32, cells: Vec<NavCell>) -> Result<Self, PathError> {
        let expected = cell_count(width, height)?;
        if cells.len() != expected {
            return Err(PathError::InvalidGrid {
                message: format!(
                    "grid {width}x{height} needs {expected} cells, got {}",
                    cells.len()
                ),
            });
        }
        Ok(Self {
            width,
            height,
            cells,
            heights: None,
        })
    }

    /// Build a grid from a passability list; passable cells get the flat
    /// passable surface, blocked cells get the flat hard-collision surface.
    pub fn from_walkable(
        width: u32,
        height: u32,
        walkable: impl IntoIterator<Item = bool>,
    ) -> Result<Self, PathError> {
        let expected = cell_count(width, height)?;
        let mut cells = Vec::with_capacity(expected);
        for passable in walkable {
            cells.push(NavCell {
                surface: if passable {
                    AiSurface::PASSABLE_FLAT
                } else {
                    AiSurface::HARD_COLLISION_FLAT
                },
                passable,
            });
        }
        if cells.len() != expected {
            return Err(PathError::InvalidGrid {
                message: format!(
                    "grid {width}x{height} needs {expected} walkable cells, got {}",
                    cells.len()
                ),
            });
        }
        Ok(Self {
            width,
            height,
            cells,
            heights: None,
        })
    }

    /// Build a grid from a closed-form passability function. Useful for
    /// tests and simple procedural levels.
    pub fn from_walkable_fn(
        width: u32,
        height: u32,
        mut walkable: impl FnMut(u32, u32) -> bool,
    ) -> Result<Self, PathError> {
        let mut cells = Vec::with_capacity(cell_count(width, height)?);
        for y in 0..height {
            for x in 0..width {
                let passable = walkable(x, y);
                cells.push(NavCell {
                    surface: if passable {
                        AiSurface::PASSABLE_FLAT
                    } else {
                        AiSurface::HARD_COLLISION_FLAT
                    },
                    passable,
                });
            }
        }
        Ok(Self {
            width,
            height,
            cells,
            heights: None,
        })
    }

    /// Build the fallback grid from a `WorldMap`-like source.
    pub fn from_map_source(source: &dyn AiMapSource) -> Result<Self, PathError> {
        let width = source.width();
        let height = source.height();
        let expected = cell_count(width, height)?;
        let mut cells = Vec::with_capacity(expected);
        let mut heights = Vec::with_capacity(expected);
        let mut all_heights = true;
        for y in 0..height {
            for x in 0..width {
                let Some(surface) = source.surface_at(x, y) else {
                    return Err(PathError::InvalidGrid {
                        message: format!(
                            "map source returned no surface for in-bounds cell ({x}, {y})"
                        ),
                    });
                };
                cells.push(NavCell {
                    surface,
                    passable: source.passable_at(x, y),
                });
                if let Some(height) = source.height_at(x, y) {
                    heights.push(height);
                } else {
                    all_heights = false;
                }
            }
        }
        Ok(Self {
            width,
            height,
            cells,
            heights: all_heights.then_some(heights),
        })
    }

    /// Simplified fallback grid directly from `hcoll.dat` and optional
    /// `invis.dat` bytes, without `.spt` slope types.
    ///
    /// Mapping follows the EXE loader for flat cells: an active `invis`
    /// record overrides category (clamped to 9) and parameters (at least 2);
    /// otherwise `hcoll != 0` gives category 0 and `hcoll == 0` gives
    /// category 9. Passability is `hcoll == 0`, matching the world loader's
    /// hard-collision rule. The session adapter should use
    /// [`NavGrid::from_map_source`] when full `.spt` surface data is needed.
    pub fn from_hcoll_invis(
        width: u32,
        height: u32,
        hcoll: &[u8],
        invis: Option<&[[u8; 4]]>,
    ) -> Result<Self, PathError> {
        let expected = cell_count(width, height)?;
        if hcoll.len() < expected {
            return Err(PathError::InvalidGrid {
                message: format!(
                    "hcoll grid needs at least {expected} bytes, got {}",
                    hcoll.len()
                ),
            });
        }
        if let Some(invis_cells) = invis {
            if invis_cells.len() < expected {
                return Err(PathError::InvalidGrid {
                    message: format!(
                        "invis grid needs at least {expected} cells, got {}",
                        invis_cells.len()
                    ),
                });
            }
        }
        let mut cells = Vec::with_capacity(expected);
        for index in 0..expected {
            let blocked = hcoll[index] != 0;
            let surface = match invis {
                Some(invis_cells) if invis_cells[index][0] != 0 => {
                    let record = invis_cells[index];
                    AiSurface::new(record[1], record[2] as u16, record[3] as u16)
                }
                _ => {
                    if blocked {
                        AiSurface::HARD_COLLISION_FLAT
                    } else {
                        AiSurface::PASSABLE_FLAT
                    }
                }
            };
            cells.push(NavCell {
                surface,
                passable: !blocked,
            });
        }
        Ok(Self {
            width,
            height,
            cells,
            heights: None,
        })
    }

    #[inline]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[inline]
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    #[inline]
    pub fn in_bounds(&self, x: u32, y: u32) -> bool {
        x < self.width && y < self.height
    }

    #[inline]
    fn index(&self, x: u32, y: u32) -> Option<usize> {
        if self.in_bounds(x, y) {
            Some(y as usize * self.width as usize + x as usize)
        } else {
            None
        }
    }

    /// Cell at `(x, y)`.
    pub fn cell(&self, x: u32, y: u32) -> Option<&NavCell> {
        self.index(x, y).map(|index| &self.cells[index])
    }

    /// Cell at a [`GridCoord`].
    pub fn cell_at(&self, coord: GridCoord) -> Option<&NavCell> {
        self.cell(coord.x, coord.y)
    }

    /// Surface category and parameters at `(x, y)`.
    pub fn surface_at(&self, x: u32, y: u32) -> Option<AiSurface> {
        self.cell(x, y).map(|cell| cell.surface)
    }

    /// Representative terrain height at `(x, y)`, when the source provided
    /// heights.
    pub fn height_at(&self, x: u32, y: u32) -> Option<i32> {
        self.index(x, y).and_then(|index| {
            self.heights
                .as_ref()
                .and_then(|heights| heights.get(index).copied())
        })
    }

    /// True when the height change from `from` to `to` is within the actor
    /// step limit. Grids without heights always allow the transition.
    pub fn step_allowed(&self, from: GridCoord, to: GridCoord) -> bool {
        let (Some(from_h), Some(to_h)) =
            (self.height_at(from.x, from.y), self.height_at(to.x, to.y))
        else {
            return true;
        };
        to_h.saturating_sub(from_h) <= crate::world::MAX_ACTOR_STEP_HEIGHT
    }

    /// Surface at a [`GridCoord`].
    pub fn surface_at_coord(&self, coord: GridCoord) -> Option<AiSurface> {
        self.surface_at(coord.x, coord.y)
    }

    /// True when `(x, y)` is in bounds and passable.
    pub fn walkable(&self, x: u32, y: u32) -> bool {
        self.cell(x, y).is_some_and(|cell| cell.passable)
    }

    /// True when `coord` is in bounds and passable.
    pub fn walkable_coord(&self, coord: GridCoord) -> bool {
        self.walkable(coord.x, coord.y)
    }

    /// Current frame-independent walkable cell count.
    pub fn walkable_count(&self) -> usize {
        self.cells.iter().filter(|cell| cell.passable).count()
    }

    /// Nearest walkable cell to `coord` by squared grid distance, breaking
    /// ties by row-major index (deterministic).
    pub fn nearest_walkable(&self, coord: GridCoord) -> Option<GridCoord> {
        if self.walkable_coord(coord) {
            return Some(coord);
        }
        let mut best: Option<(u64, u64, GridCoord)> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if !self.walkable(x, y) {
                    continue;
                }
                let dx = x as i64 - coord.x as i64;
                let dy = y as i64 - coord.y as i64;
                let dist_sq = (dx * dx + dy * dy) as u64;
                let index = y as u64 * self.width as u64 + x as u64;
                let candidate = (dist_sq, index, GridCoord::new(x, y));
                if best.as_ref().is_none_or(|current| {
                    (candidate.0, candidate.1, candidate.2) < (current.0, current.1, current.2)
                }) {
                    best = Some(candidate);
                }
            }
        }
        best.map(|(_, _, coord)| coord)
    }

    /// Find a path from world point `from` to world point `to` using
    /// deterministic A* (4-connected, Manhattan heuristic).
    pub fn find_path_astar(&self, from: WorldPoint, to: WorldPoint) -> Result<Path, PathError> {
        let start = self.resolve_endpoint(from, PathEnd::Start)?;
        let goal = self.resolve_endpoint(to, PathEnd::Goal)?;
        let cells = self.search_astar(start, goal)?;
        Ok(self.build_path(cells))
    }

    /// Find a path from `from` to `to` using deterministic A* restricted to a
    /// clamped search window.
    ///
    /// The window is derived from the goal cell using [`NavGrid::path_search_window`],
    /// matching the window-clamp shape of `FUN_10062030`. The start cell must
    /// also lie inside the window, otherwise the query returns
    /// [`PathError::Unreachable`].
    pub fn find_path_astar_in_window(
        &self,
        from: WorldPoint,
        to: WorldPoint,
        margin_cells: u32,
    ) -> Result<Path, PathError> {
        let start = self.resolve_endpoint(from, PathEnd::Start)?;
        let goal = self.resolve_endpoint(to, PathEnd::Goal)?;
        let window = self.path_search_window(goal, margin_cells);
        if !window.contains(start) {
            return Err(PathError::Unreachable {
                from: start,
                to: goal,
            });
        }
        let cells = self.search_astar_windowed(start, goal, Some(window))?;
        Ok(self.build_path(cells))
    }

    /// Clamped inclusive cell window around `target`, mirroring the
    /// `FUN_10062030` pre-clamp:
    /// lower bound `max(0, target - margin)`, upper bound
    /// `min(extent - 1, target + margin)`.
    ///
    /// The original computes these bounds in its internal coordinate units
    /// (`target >> 6`, with the `100.0` margin passed by Engage/Wander path
    /// requests); this helper takes the equivalent cell margin.
    pub fn path_search_window(&self, target: GridCoord, margin_cells: u32) -> GridSearchWindow {
        let tx = target.x.min(self.width.saturating_sub(1));
        let ty = target.y.min(self.height.saturating_sub(1));
        GridSearchWindow {
            min_x: tx.saturating_sub(margin_cells),
            min_y: ty.saturating_sub(margin_cells),
            max_x: tx.saturating_add(margin_cells).min(self.width - 1),
            max_y: ty.saturating_add(margin_cells).min(self.height - 1),
        }
    }

    /// Direct-segment test (`FUN_1001b1b0` analogue) over grid cell walkability.
    ///
    /// Returns the deterministic supercover cell sequence from `from` to `to`
    /// when every touched cell is in bounds and passable. This replaces the
    /// original collision-proxy sweep where no collision world is attached;
    /// callers with proxies can use [`super::collision::direct_segment_hit`].
    pub fn direct_segment_cells(&self, from: WorldPoint, to: WorldPoint) -> Option<Vec<GridCoord>> {
        if !from.is_finite() || !to.is_finite() {
            return None;
        }
        let (fx, fy) = from.cell_f64()?;
        let (tx, ty) = to.cell_f64()?;
        if fx < 0.0 || fy < 0.0 || tx < 0.0 || ty < 0.0 {
            return None;
        }
        if fx >= self.width as f64
            || fy >= self.height as f64
            || tx >= self.width as f64
            || ty >= self.height as f64
        {
            return None;
        }
        let start = GridCoord::new(fx as u32, fy as u32);
        let goal = GridCoord::new(tx as u32, ty as u32);
        if !self.walkable_coord(start) || !self.walkable_coord(goal) {
            return None;
        }
        let cells = supercover_cells(from, to, start, goal)?;
        if cells.iter().all(|cell| self.walkable_coord(*cell))
            && cells
                .windows(2)
                .all(|pair| self.step_allowed(pair[0], pair[1]))
        {
            Some(cells)
        } else {
            None
        }
    }

    /// True when a direct segment from `from` to `to` only touches walkable
    /// cells.
    pub fn direct_segment_clear(&self, from: WorldPoint, to: WorldPoint) -> bool {
        self.direct_segment_cells(from, to).is_some()
    }

    /// Find a path using deterministic breadth-first search.
    pub fn find_path_bfs(&self, from: WorldPoint, to: WorldPoint) -> Result<Path, PathError> {
        let start = self.resolve_endpoint(from, PathEnd::Start)?;
        let goal = self.resolve_endpoint(to, PathEnd::Goal)?;
        let cells = self.search_bfs(start, goal)?;
        Ok(self.build_path(cells))
    }

    fn resolve_endpoint(&self, point: WorldPoint, end: PathEnd) -> Result<GridCoord, PathError> {
        if !point.is_finite() {
            return Err(PathError::InvalidCoordinate { end, point });
        }
        let (cx_f, cy_f) = point
            .cell_f64()
            .ok_or(PathError::InvalidCoordinate { end, point })?;
        if cx_f < 0.0 || cy_f < 0.0 || cx_f >= self.width as f64 || cy_f >= self.height as f64 {
            return Err(PathError::OutOfBounds {
                end,
                cell: (cx_f as i64, cy_f as i64),
            });
        }
        let cell = GridCoord::new(cx_f as u32, cy_f as u32);
        if !self.walkable_coord(cell) {
            return Err(PathError::BlockedCell { end, cell });
        }
        Ok(cell)
    }

    fn build_path(&self, cells: Vec<GridCoord>) -> Path {
        let waypoints = cells
            .iter()
            .skip(1)
            .map(|cell| cell.center_world())
            .collect();
        Path { cells, waypoints }
    }

    fn search_astar(&self, start: GridCoord, goal: GridCoord) -> Result<Vec<GridCoord>, PathError> {
        self.search_astar_windowed(start, goal, None)
    }

    fn search_astar_windowed(
        &self,
        start: GridCoord,
        goal: GridCoord,
        window: Option<GridSearchWindow>,
    ) -> Result<Vec<GridCoord>, PathError> {
        if start == goal {
            return Ok(vec![start]);
        }
        let total = self.cells.len();
        let width = self.width as i64;
        let height = self.height as i64;
        let start_index = start.y as usize * self.width as usize + start.x as usize;
        let goal_index = goal.y as usize * self.width as usize + goal.x as usize;
        let heuristic = |index: usize| -> u32 {
            let x = (index % self.width as usize) as i64;
            let y = (index / self.width as usize) as i64;
            (x - goal.x as i64).unsigned_abs() as u32 + (y - goal.y as i64).unsigned_abs() as u32
        };
        let mut g_score = vec![u32::MAX; total];
        let mut came_from = vec![None::<u32>; total];
        let mut closed = vec![false; total];
        let mut open = BinaryHeap::new();
        g_score[start_index] = 0;
        open.push(Reverse((
            heuristic(start_index),
            heuristic(start_index),
            start_index as u32,
        )));
        while let Some(Reverse((_f, _h, current_u32))) = open.pop() {
            let current = current_u32 as usize;
            if closed[current] {
                continue;
            }
            closed[current] = true;
            if current == goal_index {
                return Ok(self.reconstruct(start_index, goal_index, &came_from));
            }
            let cx = (current % self.width as usize) as i64;
            let cy = (current / self.width as usize) as i64;
            for (dx, dy) in NEIGHBOR_ORDER {
                let nx = cx + dx;
                let ny = cy + dy;
                if nx < 0 || ny < 0 || nx >= width || ny >= height {
                    continue;
                }
                let nx_u = nx as u32;
                let ny_u = ny as u32;
                if let Some(window) = window {
                    if !window.contains(GridCoord::new(nx_u, ny_u)) {
                        continue;
                    }
                }
                if !self.walkable(nx_u, ny_u) {
                    continue;
                }
                if !self.step_allowed(
                    GridCoord::new(cx as u32, cy as u32),
                    GridCoord::new(nx_u, ny_u),
                ) {
                    continue;
                }
                let next = ny as usize * self.width as usize + nx as usize;
                if closed[next] {
                    continue;
                }
                let tentative = g_score[current].saturating_add(1);
                if tentative < g_score[next] {
                    g_score[next] = tentative;
                    came_from[next] = Some(current as u32);
                    let h = heuristic(next);
                    open.push(Reverse((tentative.saturating_add(h), h, next as u32)));
                }
            }
        }
        Err(PathError::Unreachable {
            from: start,
            to: goal,
        })
    }

    fn search_bfs(&self, start: GridCoord, goal: GridCoord) -> Result<Vec<GridCoord>, PathError> {
        if start == goal {
            return Ok(vec![start]);
        }
        let total = self.cells.len();
        let width = self.width as i64;
        let height = self.height as i64;
        let start_index = start.y as usize * self.width as usize + start.x as usize;
        let goal_index = goal.y as usize * self.width as usize + goal.x as usize;
        let mut came_from = vec![None::<u32>; total];
        let mut seen = vec![false; total];
        let mut queue = VecDeque::new();
        seen[start_index] = true;
        queue.push_back(start_index);
        while let Some(current) = queue.pop_front() {
            if current == goal_index {
                return Ok(self.reconstruct(start_index, goal_index, &came_from));
            }
            let cx = (current % self.width as usize) as i64;
            let cy = (current / self.width as usize) as i64;
            for (dx, dy) in NEIGHBOR_ORDER {
                let nx = cx + dx;
                let ny = cy + dy;
                if nx < 0 || ny < 0 || nx >= width || ny >= height {
                    continue;
                }
                let nx_u = nx as u32;
                let ny_u = ny as u32;
                if !self.walkable(nx_u, ny_u) {
                    continue;
                }
                if !self.step_allowed(
                    GridCoord::new(cx as u32, cy as u32),
                    GridCoord::new(nx_u, ny_u),
                ) {
                    continue;
                }
                let next = ny as usize * self.width as usize + nx as usize;
                if seen[next] {
                    continue;
                }
                seen[next] = true;
                came_from[next] = Some(current as u32);
                queue.push_back(next);
            }
        }
        Err(PathError::Unreachable {
            from: start,
            to: goal,
        })
    }

    fn reconstruct(
        &self,
        start_index: usize,
        goal_index: usize,
        came_from: &[Option<u32>],
    ) -> Vec<GridCoord> {
        let mut indices = Vec::new();
        let mut current = goal_index;
        indices.push(current);
        while current != start_index {
            let Some(previous) = came_from[current] else {
                break;
            };
            current = previous as usize;
            indices.push(current);
        }
        indices.reverse();
        indices
            .into_iter()
            .map(|index| {
                GridCoord::new(
                    (index % self.width as usize) as u32,
                    (index / self.width as usize) as u32,
                )
            })
            .collect()
    }
}

/// Inclusive clamped grid window for a path search (`FUN_10062030`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSearchWindow {
    pub min_x: u32,
    pub min_y: u32,
    pub max_x: u32,
    pub max_y: u32,
}

impl GridSearchWindow {
    #[inline]
    pub fn contains(&self, cell: GridCoord) -> bool {
        cell.x >= self.min_x && cell.x <= self.max_x && cell.y >= self.min_y && cell.y <= self.max_y
    }
}

/// Fixed neighbor order used by both A* and BFS for deterministic paths.
const NEIGHBOR_ORDER: [(i64, i64); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// Deterministic supercover cell traversal for a line segment between two
/// world points. Both cells must be in the same non-negative grid space.
fn supercover_cells(
    from: WorldPoint,
    to: WorldPoint,
    start: GridCoord,
    goal: GridCoord,
) -> Option<Vec<GridCoord>> {
    let mut cells = vec![start];
    if start == goal {
        return Some(cells);
    }
    let cell_size = WORLD_UNITS_PER_CELL as f64;
    let dx = to.x as f64 - from.x as f64;
    let dy = to.y as f64 - from.y as f64;
    let mut cx = start.x as i64;
    let mut cy = start.y as i64;
    let gx = goal.x as i64;
    let gy = goal.y as i64;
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
        ((cx + 1) as f64 * cell_size - from.x as f64) / dx
    } else if step_x < 0 {
        (cx as f64 * cell_size - from.x as f64) / dx
    } else {
        f64::INFINITY
    };
    let mut t_max_y = if step_y > 0 {
        ((cy + 1) as f64 * cell_size - from.y as f64) / dy
    } else if step_y < 0 {
        (cy as f64 * cell_size - from.y as f64) / dy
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
    let max_steps = (gx - start.x as i64).unsigned_abs() + (gy - start.y as i64).unsigned_abs() + 4;
    for _ in 0..max_steps {
        if cx == gx && cy == gy {
            return Some(cells);
        }
        if (t_max_x - t_max_y).abs() <= f64::EPSILON {
            // Exact corner crossing: include both side cells plus the diagonal
            // cell so a diagonal gap cannot cut a blocked corner.
            let nx = cx + step_x;
            let ny = cy + step_y;
            if step_x != 0 {
                cells.push(GridCoord::new(nx as u32, cy as u32));
            }
            if step_y != 0 {
                cells.push(GridCoord::new(cx as u32, ny as u32));
            }
            cells.push(GridCoord::new(nx as u32, ny as u32));
            cx = nx;
            cy = ny;
            t_max_x += t_delta_x;
            t_max_y += t_delta_y;
        } else if t_max_x < t_max_y {
            cx += step_x;
            cells.push(GridCoord::new(cx as u32, cy as u32));
            t_max_x += t_delta_x;
        } else {
            cy += step_y;
            cells.push(GridCoord::new(cx as u32, cy as u32));
            t_max_y += t_delta_y;
        }
        if cx < 0 || cy < 0 {
            return None;
        }
    }
    None
}

fn cell_count(width: u32, height: u32) -> Result<usize, PathError> {
    if width == 0 || height == 0 {
        return Err(PathError::InvalidGrid {
            message: format!("grid dimensions must be non-zero, got {width}x{height}"),
        });
    }
    (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| PathError::InvalidGrid {
            message: format!("grid dimensions overflow: {width}x{height}"),
        })
}

impl PathProvider for NavGrid {
    fn find_path(&self, from: WorldPoint, to: WorldPoint) -> Result<Path, PathError> {
        self.find_path_astar(from, to)
    }

    fn find_direct_path(&self, from: WorldPoint, to: WorldPoint) -> Option<Path> {
        let cells = self.direct_segment_cells(from, to)?;
        let waypoints = if from.distance_sq(to) > 1.0e-12 {
            vec![to]
        } else {
            Vec::new()
        };
        Some(Path { cells, waypoints })
    }

    fn direct_segment_clear(&self, from: WorldPoint, to: WorldPoint) -> bool {
        NavGrid::direct_segment_clear(self, from, to)
    }

    fn step_allowed(&self, from: WorldPoint, to: WorldPoint) -> bool {
        if self.heights.is_none() {
            return true;
        }
        if !from.is_finite() || !to.is_finite() {
            return false;
        }
        let (Some(start), Some(goal)) = (from.to_cell(), to.to_cell()) else {
            return false;
        };
        if !self.in_bounds(start.x, start.y) || !self.in_bounds(goal.x, goal.y) {
            return false;
        }
        if start == goal {
            return true;
        }
        let Some(cells) = supercover_cells(from, to, start, goal) else {
            return false;
        };
        cells
            .windows(2)
            .all(|pair| self.step_allowed(pair[0], pair[1]))
    }

    fn is_walkable_cell(&self, cell: GridCoord) -> bool {
        self.walkable_coord(cell)
    }

    fn nearest_walkable_cell(&self, cell: GridCoord) -> Option<GridCoord> {
        self.nearest_walkable(cell)
    }

    fn grid_bounds(&self) -> Option<(u32, u32)> {
        Some((self.width, self.height))
    }

    fn find_path_ignoring_steps(
        &self,
        from: WorldPoint,
        to: WorldPoint,
    ) -> Result<Path, PathError> {
        let mut grid = self.clone();
        grid.heights = None;
        grid.find_path(from, to)
    }

    fn find_direct_path_ignoring_steps(&self, from: WorldPoint, to: WorldPoint) -> Option<Path> {
        let mut grid = self.clone();
        grid.heights = None;
        grid.find_direct_path(from, to)
    }
}

/// Endpoint label for path errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathEnd {
    Start,
    Goal,
}

/// Pathfinding error with explicit causes.
#[derive(Debug, Clone, PartialEq)]
pub enum PathError {
    /// A grid or source description is structurally invalid.
    InvalidGrid { message: String },
    /// A world point was not finite.
    InvalidCoordinate { end: PathEnd, point: WorldPoint },
    /// A world point mapped to a cell outside the grid.
    OutOfBounds { end: PathEnd, cell: (i64, i64) },
    /// The start or goal cell is not passable.
    BlockedCell { end: PathEnd, cell: GridCoord },
    /// No walkable route connects the start and goal cells.
    Unreachable { from: GridCoord, to: GridCoord },
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGrid { message } => write!(f, "invalid navigation grid: {message}"),
            Self::InvalidCoordinate { end, point } => {
                write!(
                    f,
                    "non-finite {} coordinate: ({}, {})",
                    end_label(*end),
                    point.x,
                    point.y
                )
            }
            Self::OutOfBounds { end, cell } => {
                write!(
                    f,
                    "{} cell ({}, {}) is outside the navigation grid",
                    end_label(*end),
                    cell.0,
                    cell.1
                )
            }
            Self::BlockedCell { end, cell } => {
                write!(
                    f,
                    "{} cell ({}, {}) is blocked",
                    end_label(*end),
                    cell.x,
                    cell.y
                )
            }
            Self::Unreachable { from, to } => {
                write!(
                    f,
                    "no path from ({}, {}) to ({}, {})",
                    from.x, from.y, to.x, to.y
                )
            }
        }
    }
}

impl std::error::Error for PathError {}

fn end_label(end: PathEnd) -> &'static str {
    match end {
        PathEnd::Start => "start",
        PathEnd::Goal => "goal",
    }
}

/// A computed path.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// Cell sequence from start cell to goal cell, inclusive.
    pub cells: Vec<GridCoord>,
    /// Cell-center waypoints for `cells[1..]` (the start cell is omitted so
    /// an actor standing at a cell edge does not walk back to the center).
    pub waypoints: Vec<WorldPoint>,
}

impl Path {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }
}

/// Navigation abstraction consumed by controllers.
///
/// Implementations only need to provide [`PathProvider::find_path`]. The
/// optional helpers default to an unbounded open grid.
pub trait PathProvider {
    /// Compute a path from `from` to `to` in world coordinates.
    fn find_path(&self, from: WorldPoint, to: WorldPoint) -> Result<Path, PathError>;

    /// Try the direct-segment query first (`FUN_1001b1b0` analogue).
    ///
    /// Returning `Some(path)` tells controllers to use the direct segment
    /// without a graph/A* fallback. The default returns `None`, preserving
    /// existing provider behavior.
    fn find_direct_path(&self, _from: WorldPoint, _to: WorldPoint) -> Option<Path> {
        None
    }

    /// Whether a direct segment is clear of obstructions on this provider.
    /// The default is `true` for providers without collision data; `NavGrid`
    /// overrides it with a supercover cell traversal.
    fn direct_segment_clear(&self, _from: WorldPoint, _to: WorldPoint) -> bool {
        true
    }

    /// Whether a grid cell is walkable; default assumes all cells are walkable.
    fn is_walkable_cell(&self, _cell: GridCoord) -> bool {
        true
    }

    /// Nearest walkable cell to `cell`; default returns `cell` unchanged.
    fn nearest_walkable_cell(&self, cell: GridCoord) -> Option<GridCoord> {
        Some(cell)
    }

    /// Grid dimensions when the provider has finite bounds.
    fn grid_bounds(&self) -> Option<(u32, u32)> {
        None
    }

    /// True when moving from `from` to `to` respects the provider's vertical
    /// step limits. Providers without height data allow all steps.
    fn step_allowed(&self, _from: WorldPoint, _to: WorldPoint) -> bool {
        true
    }

    /// Path request variant used by scripted `MoveC`/`MoveCDir` controllers
    /// that preserves cutscene traversal across terrain steps.
    fn find_path_ignoring_steps(
        &self,
        from: WorldPoint,
        to: WorldPoint,
    ) -> Result<Path, PathError> {
        self.find_path(from, to)
    }

    /// Direct-segment path variant used by scripted cutscene movement.
    fn find_direct_path_ignoring_steps(&self, from: WorldPoint, to: WorldPoint) -> Option<Path> {
        self.find_direct_path(from, to)
    }
}

/// Open-grid provider for tests that do not care about obstacles.
///
/// It returns a start/goal cell pair and the goal cell center as the only
/// waypoint. This exists only as a small helper for controller tests; it is
/// not a replacement for [`NavGrid`] in engine code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DirectPathProvider;

impl PathProvider for DirectPathProvider {
    fn find_path(&self, from: WorldPoint, to: WorldPoint) -> Result<Path, PathError> {
        let cells = match (from.to_cell(), to.to_cell()) {
            (Some(start), Some(goal)) => vec![start, goal],
            _ => Vec::new(),
        };
        let waypoints = if cells.len() > 1 {
            vec![cells[1].center_world()]
        } else {
            Vec::new()
        };
        Ok(Path { cells, waypoints })
    }

    fn find_direct_path(&self, from: WorldPoint, to: WorldPoint) -> Option<Path> {
        let cells = match (from.to_cell(), to.to_cell()) {
            (Some(start), Some(goal)) => vec![start, goal],
            _ => Vec::new(),
        };
        Some(Path {
            cells,
            waypoints: vec![to],
        })
    }
}

/// Line-of-sight approximation helper over a navigation grid using sampled
/// cells along the segment. Original LOS rules are open, so this helper is
/// only used by tests/tools that need a deterministic obstruction check.
pub fn line_of_sight_clear(grid: &NavGrid, from: WorldPoint, to: WorldPoint) -> bool {
    if !from.is_finite() || !to.is_finite() {
        return false;
    }
    let Some(start) = from.to_cell() else {
        return false;
    };
    let Some(goal) = to.to_cell() else {
        return false;
    };
    if !grid.walkable_coord(start) || !grid.walkable_coord(goal) {
        return false;
    }
    let distance = from.distance(to);
    let steps = (distance / (WORLD_UNITS_PER_CELL * 0.5)).ceil().max(1.0) as u32;
    let mut visited = BTreeSet::new();
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let point = WorldPoint::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        let Some(cell) = point.to_cell() else {
            return false;
        };
        if visited.insert(cell) && !grid.walkable_coord(cell) {
            return false;
        }
    }
    true
}

/// Facing angle helper used by look-at controllers in docs/tests.
pub fn facing_toward(from: WorldPoint, to: WorldPoint) -> f32 {
    angle_to(from, to)
}

/// Normalize a facing angle to `[-PI, PI)`.
pub fn normalized_facing(radians: f32) -> f32 {
    normalize_angle(radians)
}
