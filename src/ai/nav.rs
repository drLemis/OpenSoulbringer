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

/// Surface category and two parameters passed to the original AI map
/// (`AI+0x24(map, x, y, category, paramA, paramB)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AiSurface {
    /// Category clamped to `0..=9`.
    pub category: u8,
    /// Parameter A, at least `2` in the original loader.
    pub param_a: u16,
    /// Parameter B, at least `2` in the original loader.
    pub param_b: u16,
}

impl AiSurface {
    /// Build a normalized surface value: category clamped to `0..=9`, both
    /// parameters clamped to at least `2`.
    pub const fn new(category: u8, param_a: u16, param_b: u16) -> Self {
        Self {
            category: if category > 9 { 9 } else { category },
            param_a: if param_a < 2 { 2 } else { param_a },
            param_b: if param_b < 2 { 2 } else { param_b },
        }
    }

    /// Flat passable surface (`hcoll == 0` flat cell in the EXE loader).
    pub const PASSABLE_FLAT: Self = Self {
        category: 9,
        param_a: 2,
        param_b: 2,
    };

    /// Flat hard-collision surface (`hcoll != 0` flat cell in the EXE loader).
    pub const HARD_COLLISION_FLAT: Self = Self {
        category: 0,
        param_a: 2,
        param_b: 2,
    };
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
}

/// Owned navigation grid with per-cell surfaces and passability.
///
/// The grid is row-major: cell `(x, y)` is at `y * width + x`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavGrid {
    width: u32,
    height: u32,
    cells: Vec<NavCell>,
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
        })
    }

    /// Build the fallback grid from a `WorldMap`-like source.
    pub fn from_map_source(source: &dyn AiMapSource) -> Result<Self, PathError> {
        let width = source.width();
        let height = source.height();
        let mut cells = Vec::with_capacity(cell_count(width, height)?);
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
            }
        }
        Ok(Self {
            width,
            height,
            cells,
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
                if !self.walkable(nx_u, ny_u) {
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

/// Fixed neighbor order used by both A* and BFS for deterministic paths.
const NEIGHBOR_ORDER: [(i64, i64); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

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

    fn is_walkable_cell(&self, cell: GridCoord) -> bool {
        self.walkable_coord(cell)
    }

    fn nearest_walkable_cell(&self, cell: GridCoord) -> Option<GridCoord> {
        self.nearest_walkable(cell)
    }

    fn grid_bounds(&self) -> Option<(u32, u32)> {
        Some((self.width, self.height))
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
