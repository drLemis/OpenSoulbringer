//! Original world-space liquid/water surface reconstruction (issue #94).
//!
//! `SetLiquid <area> <level> <depth> <anim>` marks a per-cell water grid from
//! raw tile base heights. Each marked cell becomes a world-space quad at
//! height `level + depth * cos(cell_phase + record_phase)`, textured with the
//! 4x4 64x64 animation atlas in texture slot `0x56` (level `bins.bin`
//! override, else global `data/tpage86.bin`). The draw uses bucket-4
//! translucent state: linear sampling, straight alpha, `LESSEQUAL` depth test,
//! depth write off, and vertex diffuse alpha 128 (`0x80808080`).
//!
//! Water animation and wave phase derive from deterministic session ticks
//! (`100 ms` per tick), not wall time. Missing texture pages fall back to
//! fixed vertex colors on the same world geometry; no screen-space band is
//! drawn.

use std::collections::BTreeMap;

use crate::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, FilterMode, Vertex,
};
use crate::session::{LiquidState, PresentationState};
use crate::world::{AreaRect, WorldMap};

use super::camera::{Camera, Projection, Z_SCALE};
use super::terrain::clamp_depth;

/// Texture/material slot used by all water animation frames.
pub const WATER_PAGE: u8 = 0x56;
/// Number of frames in the 4x4 animation atlas.
pub const WATER_FRAME_COUNT: usize = 16;
/// Wave phase wrap (`6.2825196` radians).
pub const WATER_PHASE_WRAP: f32 = 6.2825196;
/// Global water animation frame wrap (`16.0` frames).
pub const WATER_FRAME_WRAP: f32 = 16.0;
/// Session tick length in seconds.
pub const WATER_TICK_SECONDS: f32 = 0.1;
/// Default water animation rate in frames per second (`_DAT_006b86e0 = 0.5`).
pub const WATER_DEFAULT_ANIM_RATE: f32 = 0.5;

/// Vertex diffuse for textured water (`0x80808080`: RGB 128, alpha 128).
///
/// The terrain path maps the neutral `0x80` diffuse through its 2x shade ramp,
/// so the textured water pass keeps white RGB and alpha 128 to match that
/// convention.
pub const WATER_TEXTURED_COLOR: Color = Color::rgba(255, 255, 255, 128);
/// Deterministic fallback color when texture page `0x56` is unavailable.
pub const WATER_FALLBACK_COLOR: Color = Color::rgba(42, 112, 196, 128);
/// Deterministic lava fallback color (`SetWaterType 2` or `lava` area name).
pub const WATER_LAVA_FALLBACK_COLOR: Color = Color::rgba(220, 84, 28, 128);

/// Bucket-4 translucent water draw state: `SRCALPHA/INVSRCALPHA` blend,
/// `LESSEQUAL` depth test, no depth write, default alpha test.
pub const WATER_DRAW_STATE: DrawState = DrawState::new(
    BlendState::STRAIGHT_ALPHA,
    CompareFunction::LessEqual,
    false,
    AlphaTest::GREATER_ZERO,
);

/// Filter mode for the water animation atlas.
pub const WATER_FILTER: FilterMode = FilterMode::Linear;

/// Per-cell liquid grid (`flags` byte and spatial wave `phase` per cell).
#[derive(Debug, Clone, PartialEq)]
pub struct WaterGrid {
    pub width: u32,
    pub height: u32,
    /// Bit mask per cell: bit `1` base-marked, bit `8` wave, bit `2` wave
    /// edge, bit `4` interior.
    pub flags: Vec<u8>,
    /// Spatial phase `(x & 7) * 0.125 * 6.2825196`.
    pub phase: Vec<f32>,
}

impl WaterGrid {
    /// Allocate an empty grid with the original spatial phase pattern.
    pub fn new(width: u32, height: u32) -> Self {
        let len = (width as usize).saturating_mul(height as usize);
        let mut flags = vec![0u8; len];
        flags.shrink_to_fit();
        let mut phase = Vec::with_capacity(len);
        for _y in 0..height {
            for x in 0..width {
                phase.push(water_spatial_phase(x));
            }
        }
        Self {
            width,
            height,
            flags,
            phase,
        }
    }

    /// Cell index for `(x, y)`, when in bounds.
    pub fn index(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(y as usize * self.width as usize + x as usize)
    }

    /// True when any flag bit is set on cell `(x, y)`.
    pub fn is_marked(&self, x: u32, y: u32) -> bool {
        self.index(x, y).is_some_and(|index| self.flags[index] != 0)
    }

    /// True when the cell carries the base water mark (bit `1`).
    pub fn is_base_marked(&self, x: u32, y: u32) -> bool {
        self.index(x, y)
            .is_some_and(|index| self.flags[index] & 1 != 0)
    }

    /// Number of base-marked cells (bit `1` set).
    pub fn base_marked_count(&self) -> usize {
        self.flags.iter().filter(|&&flags| flags & 1 != 0).count()
    }

    /// Number of cells with any water flag set.
    pub fn marked_count(&self) -> usize {
        self.flags.iter().filter(|&&flags| flags != 0).count()
    }

    /// Apply one `SetLiquid` rectangle marking pass over raw tile base heights.
    ///
    /// Endpoints convert to tile indices with `>> 8` and clamp to
    /// `[1, width - 2]` / `[1, height - 2]`. The loop is exclusive at the upper
    /// bound. Pass 1 marks cells whose four raw base corners are at or below
    /// `level + depth`; pass 2 adds the wave/edge bits; pass 3 marks interior
    /// cells whose nine-cell neighborhood has the edge bit.
    pub fn mark_rect(&mut self, rect: AreaRect, heights: &[i32], level: i32, depth: i32) {
        if self.width < 3 || self.height < 3 {
            return;
        }
        let expected = self.width as usize * self.height as usize;
        if heights.len() < expected || self.flags.len() < expected {
            return;
        }
        let width = self.width as i32;
        let height = self.height as i32;
        let x1 = ((rect.x1 as i32) >> 8).clamp(1, width - 2);
        let y1 = ((rect.y1 as i32) >> 8).clamp(1, height - 2);
        let x2 = ((rect.x2 as i32) >> 8).clamp(1, width - 2);
        let y2 = ((rect.y2 as i32) >> 8).clamp(1, height - 2);
        if x1 >= x2 || y1 >= y2 {
            return;
        }
        let width = width as usize;
        let max_height = i64::from(level) + i64::from(depth);
        let below = |value: i32| i64::from(value) <= max_height;

        // Pass 1: base mark from the four raw tile base heights of the cell.
        for y in y1..y2 {
            for x in x1..x2 {
                let c = y as usize * width + x as usize;
                if below(heights[c])
                    || below(heights[c + 1])
                    || below(heights[c + width])
                    || below(heights[c + width + 1])
                {
                    self.flags[c] = 1;
                }
            }
        }

        // Pass 2: wave/edge mark. Walk reverse so the left/up neighbor reads
        // see pass-1 state instead of cascading through the rectangle.
        for y in (y1..y2).rev() {
            for x in (x1..x2).rev() {
                let c = y as usize * width + x as usize;
                let left = self.flags[c - 1];
                let up = self.flags[c - width];
                let up_left = self.flags[c - width - 1];
                let current = self.flags[c];
                if current != 0 || left != 0 || up != 0 || up_left != 0 {
                    self.flags[c] |= 8;
                    if left != 0 && up != 0 && up_left != 0 {
                        self.flags[c] |= 2;
                    }
                }
            }
        }

        // Pass 3: interior mark when all nine cells have bit 2 set.
        for y in y1..y2 {
            for x in x1..x2 {
                let c = y as usize * width + x as usize;
                let mut all = true;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let n = (y + dy) as usize * width + (x + dx) as usize;
                        if self.flags[n] & 2 == 0 {
                            all = false;
                            break;
                        }
                    }
                    if !all {
                        break;
                    }
                }
                if all {
                    self.flags[c] |= 4;
                }
            }
        }
    }
}

/// One batch of water triangles sharing texture page `0x56`.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterBatch {
    pub page: u8,
    pub filter: FilterMode,
    pub vertices: Vec<Vertex>,
}

/// Coverage counters for one water mesh build.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WaterRenderStats {
    pub grid_width: u32,
    pub grid_height: u32,
    pub grid_cells: usize,
    /// Cells with the base mark (bit `1`).
    pub base_marked_cells: usize,
    /// Cells with any water flag set.
    pub marked_cells: usize,
    pub cells_considered: usize,
    pub cells_skipped_below_terrain: usize,
    pub cells_skipped_behind_camera: usize,
    pub triangles_emitted: usize,
    pub pages: Vec<u8>,
}

/// CPU water surface mesh ready for upload into the Phase 3 renderer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WaterMesh {
    pub batches: Vec<WaterBatch>,
    pub stats: WaterRenderStats,
}

/// Spatial phase for tile column `x`: `(x & 7) * 0.125 * 6.2825196`.
pub fn water_spatial_phase(x: u32) -> f32 {
    ((x & 7) as f32 * 0.125) * WATER_PHASE_WRAP
}

/// Water animation rate in frames per second.
///
/// `water_anim_speed` stores the raw `SetWaterAnimSpeed` argument; `None`
/// keeps the original level-load default `0.5`.
pub fn water_anim_rate(water_anim_speed: Option<i32>) -> f32 {
    water_anim_speed
        .map(|value| value as f32 * 0.01)
        .unwrap_or(WATER_DEFAULT_ANIM_RATE)
}

/// Deterministic global water animation time in frames (`0.0..16.0`).
pub fn water_time_at(tick: u64, water_started_tick: u64, water_anim_speed: Option<i32>) -> f32 {
    let elapsed_seconds = tick.saturating_sub(water_started_tick) as f32 * WATER_TICK_SECONDS;
    (elapsed_seconds * water_anim_rate(water_anim_speed)).rem_euclid(WATER_FRAME_WRAP)
}

/// Animation atlas frame index `0..16` at a deterministic session tick.
pub fn water_frame_at(tick: u64, water_started_tick: u64, water_anim_speed: Option<i32>) -> usize {
    let time = water_time_at(tick, water_started_tick, water_anim_speed);
    (time.floor() as usize) % WATER_FRAME_COUNT
}

/// Per-record wave phase `(elapsed_seconds * anim * 0.01) mod 6.2825196`.
pub fn liquid_record_phase(liquid: &LiquidState, tick: u64) -> f32 {
    let elapsed_seconds = tick.saturating_sub(liquid.started_tick) as f32 * WATER_TICK_SECONDS;
    let rate = liquid.anim as f32 * 0.01;
    (elapsed_seconds * rate).rem_euclid(WATER_PHASE_WRAP)
}

/// Water corner height for one cell corner.
///
/// Corners without the wave bit (`flags & 8`) sit flat at `level`.
pub fn water_corner_height(
    level: i32,
    depth: i32,
    corner_phase: f32,
    record_phase: f32,
    wave: bool,
) -> f32 {
    if wave {
        level as f32 + depth as f32 * (corner_phase + record_phase).cos()
    } else {
        level as f32
    }
}

/// Normalized UV corners of one 4x4 atlas frame in cell corner order
/// `0=(u0,v0), 1=(u1,v0), 2=(u1,v1), 3=(u0,v1)`.
pub fn water_frame_uvs(frame: usize) -> [[f32; 2]; 4] {
    let frame = frame % WATER_FRAME_COUNT;
    let col = (frame & 3) as f32;
    let row = (frame >> 2) as f32;
    let step = 0.25f32;
    let u0 = col * step;
    let u1 = (col + 1.0) * step;
    let v0 = row * step;
    let v1 = (row + 1.0) * step;
    [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]
}

/// Vertex diffuse color for one liquid record.
pub fn water_vertex_color(textured: bool, surface: &str, water_type: Option<i32>) -> Color {
    if textured {
        return WATER_TEXTURED_COLOR;
    }
    if water_type == Some(2) || surface.to_ascii_lowercase().contains("lava") {
        WATER_LAVA_FALLBACK_COLOR
    } else {
        WATER_FALLBACK_COLOR
    }
}

/// Full-map synthetic `ALL` rectangle (`0..width*256-1`, `0..height*256-1`).
pub fn synthetic_all_rect(world: &WorldMap) -> AreaRect {
    let max_x = world
        .width()
        .saturating_mul(256)
        .saturating_sub(1)
        .min(u32::from(u16::MAX));
    let max_y = world
        .height()
        .saturating_mul(256)
        .saturating_sub(1)
        .min(u32::from(u16::MAX));
    AreaRect {
        x1: 0,
        y1: 0,
        x2: max_x as u16,
        y2: max_y as u16,
    }
}

/// Resolve a `SetLiquid` area token to rectangles.
///
/// The exact case-insensitive `areas.dat` name wins. Unknown names and the
/// synthetic `ALL` fall back to the full-map rectangle so deterministic world
/// water still draws on incomplete fixtures.
pub fn resolve_liquid_rectangles(world: &WorldMap, surface: &str) -> Vec<AreaRect> {
    if let Some(area) = world
        .areas()
        .iter()
        .find(|area| area.name.eq_ignore_ascii_case(surface))
    {
        return area.rectangles.clone();
    }
    vec![synthetic_all_rect(world)]
}

/// Raw tile base heights in row-major cell order.
fn raw_base_heights(world: &WorldMap) -> Vec<i32> {
    world.cells().iter().map(|cell| cell.height).collect()
}

/// Build the per-cell water grid from session liquid records and raw heights.
pub fn build_water_grid(world: &WorldMap, presentation: &PresentationState) -> WaterGrid {
    let mut grid = WaterGrid::new(world.width(), world.height());
    let heights = raw_base_heights(world);
    for liquid in presentation.liquids.values() {
        for rect in resolve_liquid_rectangles(world, &liquid.surface) {
            grid.mark_rect(rect, &heights, liquid.level, liquid.depth);
        }
    }
    grid
}

/// Decide whether a cell can draw any water above terrain.
///
/// Matches the original three-way test: draw when no corner has `H < T` or
/// when corners exist on both sides; draw nothing when some `H < T` exists and
/// no `T < H` exists.
pub fn water_cell_drawable(water: [f32; 4], terrain: [f32; 4]) -> bool {
    let has_water_below_terrain = (0..4).any(|i| water[i] < terrain[i]);
    if !has_water_below_terrain {
        return true;
    }
    (0..4).any(|i| terrain[i] < water[i])
}

/// Build the world-space water mesh for the active camera and session tick.
///
/// `textured` selects the textured vertex color (`white/alpha 128`) or the
/// deterministic fallback color used when page `0x56` is unavailable.
pub fn build_water_mesh(
    world: &WorldMap,
    presentation: &PresentationState,
    camera: Camera,
    output_size: (u32, u32),
    tick: u64,
    textured: bool,
) -> WaterMesh {
    if presentation.liquids.is_empty()
        || output_size.0 == 0
        || output_size.1 == 0
        || !camera.is_valid()
    {
        return WaterMesh::default();
    }
    let grid = build_water_grid(world, presentation);
    let mut stats = WaterRenderStats {
        grid_width: grid.width,
        grid_height: grid.height,
        grid_cells: grid.flags.len(),
        base_marked_cells: grid.base_marked_count(),
        marked_cells: grid.marked_count(),
        ..WaterRenderStats::default()
    };
    if grid.width < 2 || grid.height < 2 {
        return WaterMesh {
            batches: Vec::new(),
            stats,
        };
    }
    let projection = Projection::for_output(camera.rotated(), output_size.0, output_size.1);
    let frame = water_frame_at(
        tick,
        presentation.water_started_tick,
        presentation.water_anim_speed,
    );
    let uvs = water_frame_uvs(frame);
    let heights = raw_base_heights(world);
    let width = world.width() as usize;
    let height = world.height() as usize;
    let water_type = presentation.water_type;
    let mut vertices = Vec::new();

    for liquid in presentation.liquids.values() {
        let record_phase = liquid_record_phase(liquid, tick);
        let color = water_vertex_color(textured, &liquid.surface, water_type);
        for c in 0..grid.flags.len() {
            if grid.flags[c] == 0 {
                continue;
            }
            stats.cells_considered += 1;
            let x = c % width;
            let y = c / width;
            if x + 1 >= width || y + 1 >= height {
                stats.cells_skipped_behind_camera += 1;
                continue;
            }
            let index = [c, c + 1, c + width + 1, c + width];
            let terrain = [
                heights[index[0]] as f32,
                heights[index[1]] as f32,
                heights[index[2]] as f32,
                heights[index[3]] as f32,
            ];
            let mut water = [0.0f32; 4];
            for corner in 0..4 {
                let cell = index[corner];
                water[corner] = water_corner_height(
                    liquid.level,
                    liquid.depth,
                    grid.phase[cell],
                    record_phase,
                    grid.flags[cell] & 8 != 0,
                );
            }
            if !water_cell_drawable(water, terrain) {
                stats.cells_skipped_below_terrain += 1;
                continue;
            }
            let world_positions = [
                (x as f32 * 256.0, y as f32 * 256.0),
                ((x + 1) as f32 * 256.0, y as f32 * 256.0),
                ((x + 1) as f32 * 256.0, (y + 1) as f32 * 256.0),
                (x as f32 * 256.0, (y + 1) as f32 * 256.0),
            ];
            let mut projected = [None; 4];
            for corner in 0..4 {
                projected[corner] = projection.project(
                    world_positions[corner].0,
                    world_positions[corner].1,
                    water[corner],
                );
            }
            let mut emitted = false;
            for triangle in [[0usize, 1usize, 2usize], [0, 2, 3]] {
                let Some(points) = triangle
                    .iter()
                    .map(|&corner| projected[corner])
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                for (slot, point) in triangle.into_iter().zip(points) {
                    vertices.push(Vertex::new(
                        point.sx,
                        point.sy,
                        clamp_depth(point.w * Z_SCALE),
                        uvs[slot][0],
                        uvs[slot][1],
                        color,
                    ));
                }
                stats.triangles_emitted += 1;
                emitted = true;
            }
            if !emitted {
                stats.cells_skipped_behind_camera += 1;
            }
        }
    }

    let batches = if vertices.is_empty() {
        Vec::new()
    } else {
        stats.pages.push(WATER_PAGE);
        vec![WaterBatch {
            page: WATER_PAGE,
            filter: WATER_FILTER,
            vertices,
        }]
    };
    WaterMesh { batches, stats }
}

/// Convenience helper for tests and callers that only have a liquid map: one
/// `SetLiquid` record keyed by area name.
pub fn single_liquid_presentation(
    area: &str,
    level: i32,
    depth: i32,
    anim: i32,
) -> PresentationState {
    let mut presentation = PresentationState::default();
    let mut liquids = BTreeMap::new();
    liquids.insert(
        area.to_ascii_lowercase(),
        LiquidState {
            surface: area.to_owned(),
            level,
            depth,
            anim,
            started_tick: 0,
        },
    );
    presentation.liquids = liquids;
    presentation
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_phase_and_mark_bits_match_research_formula() {
        let mut grid = WaterGrid::new(10, 10);
        assert_eq!(grid.phase[0], 0.0);
        let expected_phase = 0.125 * WATER_PHASE_WRAP;
        assert!((grid.phase[1] - expected_phase).abs() < 1e-6);
        assert!((grid.phase[9] - expected_phase).abs() < 1e-6);
        assert_eq!(grid.phase[8], 0.0);

        // Low block x/y <= 4; everything else high. Marking clamps the
        // rectangle to [1, width-2] so border cells stay untouched.
        let mut heights = vec![1000i32; 100];
        for y in 0..=4 {
            for x in 0..=4 {
                heights[y * 10 + x] = 0;
            }
        }
        let rect = AreaRect {
            x1: 0,
            y1: 0,
            x2: 10 * 256 - 1,
            y2: 10 * 256 - 1,
        };
        grid.mark_rect(rect, &heights, 10, 2);
        assert_eq!(grid.base_marked_count(), 16);
        assert!(grid.is_base_marked(1, 1));
        assert!(grid.is_base_marked(4, 4));
        assert!(!grid.is_base_marked(0, 0));
        assert!(!grid.is_base_marked(5, 1));
        assert!(!grid.is_base_marked(1, 5));
        assert!(!grid.is_base_marked(8, 8));
        // Clamped borders are not touched at all.
        assert_eq!(grid.flags[0], 0);
        assert_eq!(grid.flags[9], 0);
        // Base-marked cells get the wave bit; interior gets edge/interior.
        assert_ne!(grid.flags[1 * 10 + 1] & 8, 0);
        assert_eq!(grid.flags[1 * 10 + 1] & 2, 0);
        assert_ne!(grid.flags[3 * 10 + 3] & 2, 0);
        assert_ne!(grid.flags[3 * 10 + 3] & 4, 0);
        // Wave edge extends one cell right/down but does not cascade.
        assert_eq!(grid.flags[1 * 10 + 5] & 1, 0);
        assert_ne!(grid.flags[1 * 10 + 5] & 8, 0);
        assert_eq!(grid.flags[7 * 10 + 7], 0);
    }

    #[test]
    fn wave_height_uses_level_depth_phase_and_wave_bit() {
        assert_eq!(water_corner_height(80, 20, 1.0, 2.0, false), 80.0);
        let phase = 0.125 * WATER_PHASE_WRAP;
        let expected = 80.0 + 20.0 * phase.cos();
        assert!((water_corner_height(80, 20, phase, 0.0, true) - expected).abs() < 1e-5);
        assert!((water_corner_height(80, 20, 0.0, 0.0, true) - 100.0).abs() < 1e-5);
        assert!((water_corner_height(80, 20, std::f32::consts::PI, 0.0, true) - 60.0).abs() < 1e-4);
    }

    #[test]
    fn water_time_frame_atlas_and_record_phase_use_session_ticks() {
        assert_eq!(water_anim_rate(None), 0.5);
        assert_eq!(water_anim_rate(Some(0)), 0.0);
        assert!((water_anim_rate(Some(5)) - 0.05).abs() < 1e-6);
        assert_eq!(water_frame_at(0, 0, None), 0);
        assert_eq!(water_frame_at(20, 0, None), 1);
        assert_eq!(water_frame_at(100, 0, None), 5);
        assert_eq!(water_frame_at(100, 0, Some(0)), 0);
        assert!((water_time_at(100, 0, None) - 5.0).abs() < 1e-5);
        // Map-load clock reset: the same tick after a later map load is frame 0.
        assert_eq!(water_frame_at(100, 100, None), 0);
        assert_eq!(water_frame_at(120, 100, None), 1);

        let uvs = water_frame_uvs(0);
        assert_eq!(uvs, [[0.0, 0.0], [0.25, 0.0], [0.25, 0.25], [0.0, 0.25]]);
        let uvs = water_frame_uvs(5);
        assert_eq!(uvs, [[0.25, 0.25], [0.5, 0.25], [0.5, 0.5], [0.25, 0.5]]);
        let uvs = water_frame_uvs(15);
        assert_eq!(uvs, [[0.75, 0.75], [1.0, 0.75], [1.0, 1.0], [0.75, 1.0]]);
        for frame in 0..WATER_FRAME_COUNT {
            let uvs = water_frame_uvs(frame);
            assert!((uvs[1][0] - uvs[0][0] - 0.25).abs() < 1e-6);
            assert!((uvs[3][1] - uvs[0][1] - 0.25).abs() < 1e-6);
        }

        let liquid = LiquidState {
            surface: "ALL".to_owned(),
            level: 80,
            depth: 20,
            anim: 5,
            started_tick: 0,
        };
        assert_eq!(liquid_record_phase(&liquid, 0), 0.0);
        assert!((liquid_record_phase(&liquid, 100) - 0.5).abs() < 1e-5);
        let later = LiquidState {
            started_tick: 20,
            ..liquid
        };
        assert_eq!(liquid_record_phase(&later, 20), 0.0);
        assert!((liquid_record_phase(&later, 100) - 0.4).abs() < 1e-5);
    }

    #[test]
    fn draw_state_is_bucket4_translucent_world_state() {
        assert_eq!(WATER_DRAW_STATE.blend, BlendState::STRAIGHT_ALPHA);
        assert!(WATER_DRAW_STATE.blend.enabled);
        assert_eq!(
            WATER_DRAW_STATE.blend.color_src,
            crate::renderer::BlendFactor::SrcAlpha
        );
        assert_eq!(
            WATER_DRAW_STATE.blend.color_dst,
            crate::renderer::BlendFactor::OneMinusSrcAlpha
        );
        assert_eq!(WATER_DRAW_STATE.depth_compare, CompareFunction::LessEqual);
        assert!(!WATER_DRAW_STATE.depth_write);
        assert_eq!(WATER_DRAW_STATE.alpha_test, AlphaTest::GREATER_ZERO);
        assert_eq!(WATER_PAGE, 86);
        assert_eq!(WATER_FILTER, FilterMode::Linear);
        assert_eq!(
            water_vertex_color(true, "all", Some(0)),
            Color::rgba(255, 255, 255, 128)
        );
        assert_eq!(
            water_vertex_color(false, "all", Some(0)),
            Color::rgba(42, 112, 196, 128)
        );
        assert_eq!(
            water_vertex_color(false, "all", Some(2)),
            Color::rgba(220, 84, 28, 128)
        );
        assert_eq!(
            water_vertex_color(false, "newlava", Some(0)),
            Color::rgba(220, 84, 28, 128)
        );
    }

    #[test]
    fn drawable_decision_matches_three_way_original_test() {
        assert!(water_cell_drawable(
            [100.0; 4],
            [100.0, 100.0, 100.0, 100.0]
        ));
        assert!(water_cell_drawable(
            [60.0, 100.0, 100.0, 60.0],
            [80.0, 80.0, 80.0, 80.0]
        ));
        assert!(!water_cell_drawable(
            [60.0, 60.0, 60.0, 60.0],
            [80.0, 80.0, 80.0, 80.0]
        ));
        // Partial cell with one corner equal and others below still skips.
        assert!(!water_cell_drawable(
            [80.0, 60.0, 60.0, 60.0],
            [80.0, 80.0, 80.0, 80.0]
        ));
    }
}
