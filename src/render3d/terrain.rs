//! Terrain mesh construction and headless rendering for a loaded map.

use std::collections::BTreeMap;

use crate::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, FilterMode, RenderConfig, Renderer,
    RgbaFrame, TriangleBatch, Vertex,
};
use crate::world::{SptRecord, WorldMap};

use super::Render3dError;
use super::camera::{
    Camera, FADE_END, FADE_START, Projection, ScreenMapping, VISIBLE_TILE_RADIUS, Z_SCALE,
};
use super::pages::TextureCache;

/// Aliased renderer vertex used by terrain batches.
pub type TerrainVertex = Vertex;

/// Shading and distance-fade controls for calibration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadeOptions {
    /// Apply the shade ramp and vertex color.
    pub enabled: bool,
    /// Apply the distance fade around the camera target.
    pub fade: bool,
    /// Use the measured `MODULATE2X`-style path (`min(255, 2 * ramp)`), which
    /// maps the neutral `0x80` diffuse to full texture brightness.
    pub double_modulate: bool,
}

impl ShadeOptions {
    /// Retail defaults: shade enabled, fade enabled, 2x vertex modulation.
    pub const fn retail() -> Self {
        Self {
            enabled: true,
            fade: true,
            double_modulate: true,
        }
    }

    /// Shade ramp without distance fade.
    pub const fn no_fade() -> Self {
        Self {
            enabled: true,
            fade: false,
            double_modulate: true,
        }
    }

    /// Disable both distance fade and shade modulation (white vertex color).
    pub const fn disabled() -> Self {
        Self {
            enabled: false,
            fade: false,
            double_modulate: true,
        }
    }
}

impl Default for ShadeOptions {
    fn default() -> Self {
        Self::retail()
    }
}

/// Options for one terrain render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainRenderOptions {
    pub width: u32,
    pub height: u32,
    pub shade: ShadeOptions,
    /// Keep raw `.bin` rows top-down so D3D7 `v = 0` samples file row 0
    /// directly. The flag exists for calibration probes.
    pub flip_page_v: bool,
    /// Apply the original screen-space triangle winding cull.
    pub winding_cull: bool,
    /// Optional page remap for calibration (`material -> tpage file`).
    pub page_remap: BTreeMap<u8, u8>,
    /// Emulate the original 16-bit RGB565 output target on the final frame.
    pub rgb565_output: bool,
}

impl Default for TerrainRenderOptions {
    fn default() -> Self {
        Self {
            width: 640,
            height: 480,
            shade: ShadeOptions::retail(),
            flip_page_v: false,
            winding_cull: true,
            page_remap: BTreeMap::new(),
            rgb565_output: true,
        }
    }
}

/// Inclusive visible tile bounds around the camera target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleBounds {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
}

impl VisibleBounds {
    /// Number of tiles in the bounded rectangle.
    pub fn tile_count(&self) -> usize {
        let w = (self.max_x - self.min_x + 1).max(0) as usize;
        let h = (self.max_y - self.min_y + 1).max(0) as usize;
        w * h
    }
}

/// Tangent-space projection table entry for one grid corner (stride `0x18`
/// in the original `0x02f33f4c` table).
#[derive(Debug, Clone, Copy, PartialEq)]
struct CornerEntry {
    projected: super::camera::ProjectedPoint,
    signed_shade: i32,
}

/// One batch of triangles sharing a texture page.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainBatch {
    pub page: u8,
    pub filter: FilterMode,
    pub vertices: Vec<TerrainVertex>,
}

/// CPU terrain mesh ready for upload into the Phase 3 renderer.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainMesh {
    pub batches: Vec<TerrainBatch>,
    pub stats: TerrainRenderStats,
}

/// Coverage counters for one terrain build.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerrainRenderStats {
    pub cells_considered: usize,
    pub normal_cells: usize,
    /// Cells skipped because byte `0x2f` is nonzero or `cell_flags` bit
    /// `0x08` hides the cell.
    pub cells_skipped_flag: usize,
    pub cells_skipped_border: usize,
    pub triangles_emitted: usize,
    pub triangles_culled: usize,
    /// `.spt` top polygons emitted: types 0/9 use `refs[4]`; types 1..4 use
    /// `refs[4]`; L-shaped types 5..8 use `refs[6]` and `refs[7]`.
    pub special_top_quads: usize,
    /// `.spt` wall/cliff polygons emitted: types 0..4 use `refs[0..4]` with
    /// bits 0..3 of `has_spt`; types 5..8 add inner cliff quads and use
    /// `refs[0..6]` with bits 0..5.
    pub special_walls: usize,
    /// Unsupported `.spt` shape types that were not reconstructed.
    pub special_types_skipped: usize,
    pub pages: Vec<u8>,
    pub visible_bounds: Option<VisibleBounds>,
}

/// Alias used by callers that want the coverage counters separately.
pub type TerrainCoverage = TerrainRenderStats;

/// Build the terrain mesh for `world` and `camera`.
pub fn build_terrain(
    world: &WorldMap,
    camera: Camera,
    output_size: (u32, u32),
    options: &TerrainRenderOptions,
) -> TerrainMesh {
    let camera = camera.rotated();
    let mapping = ScreenMapping::for_size(output_size.0, output_size.1);
    let projection = Projection::new(camera, mapping);
    let bounds = visible_bounds(world.width(), world.height(), camera);
    let mut stats = TerrainRenderStats {
        visible_bounds: Some(bounds),
        ..TerrainRenderStats::default()
    };
    let mut batches: BTreeMap<u8, Vec<TerrainVertex>> = BTreeMap::new();

    if bounds.min_x > bounds.max_x || bounds.min_y > bounds.max_y {
        return TerrainMesh {
            batches: Vec::new(),
            stats,
        };
    }

    let width = world.width();
    let height = world.height();
    let spt = world.spt();
    let mut corner_cache: BTreeMap<(u32, u32), Option<CornerEntry>> = BTreeMap::new();
    let mut corner_entry = |x: u32, y: u32, world: &WorldMap| -> Option<CornerEntry> {
        *corner_cache.entry((x, y)).or_insert_with(|| {
            if x >= width || y >= height {
                return None;
            }
            let cell = world.cell(x, y)?;
            let world_x = x as f32 * 256.0;
            let world_y = y as f32 * 256.0;
            let projected = projection.project(world_x, world_y, cell.height as f32)?;
            let signed_shade = signed_faded_shade(
                cell.lighting,
                fade_distance(camera, world_x, world_y),
                options.shade.enabled && options.shade.fade,
            );
            Some(CornerEntry {
                projected,
                signed_shade,
            })
        })
    };

    for y in bounds.min_y..=bounds.max_y {
        for x in bounds.min_x..=bounds.max_x {
            let (xu, yu) = (x as u32, y as u32);
            let Some(cell) = world.cell(xu, yu) else {
                continue;
            };
            stats.cells_considered += 1;
            // Byte 0x2f (high byte of unknown_u16) skips normal terrain.
            // `cell_flags` bit 0x08 (`invistile` hidden tile) skips both the
            // normal quad and `.spt` geometry. Height and collision queries
            // in `WorldMap` still use hidden cells.
            if (cell.unknown_u16 >> 8) != 0 || cell.is_hidden() {
                stats.cells_skipped_flag += 1;
                continue;
            }
            let corners = [
                corner_entry(xu, yu, world),
                corner_entry(xu + 1, yu, world),
                corner_entry(xu + 1, yu + 1, world),
                corner_entry(xu, yu + 1, world),
            ];
            let special = if cell.has_spt != 0 {
                spt.get(cell.spt_id as usize)
            } else {
                None
            };
            let shape_type = special.map(|record| record.shape_type);

            // Normal quad: skipped only when the plane type is 0.
            if shape_type != Some(0) {
                if corners.iter().all(Option::is_some) {
                    let uv = normalized_uv(cell.us, cell.vs);
                    let vertices: Vec<(TerrainVertex, [f32; 2])> = corners
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| {
                            let entry = entry.expect("all corners checked");
                            let color = shade_color(entry.signed_shade, options.shade);
                            let vertex = TerrainVertex::new(
                                entry.projected.sx,
                                entry.projected.sy,
                                clamp_depth(entry.projected.w * Z_SCALE),
                                uv[index][0],
                                uv[index][1],
                                color,
                            );
                            (vertex, [entry.projected.sx, entry.projected.sy_up])
                        })
                        .collect();
                    let mut emitted = false;
                    for (a, b, c) in [(0usize, 1usize, 2usize), (0, 2, 3)] {
                        if options.winding_cull
                            && winding_culled(vertices[a].1, vertices[b].1, vertices[c].1)
                        {
                            stats.triangles_culled += 1;
                            continue;
                        }
                        let page = remap_page(cell.tpage, options);
                        let batch = batches.entry(page).or_default();
                        batch.push(vertices[a].0);
                        batch.push(vertices[b].0);
                        batch.push(vertices[c].0);
                        stats.triangles_emitted += 1;
                        emitted = true;
                    }
                    if emitted {
                        stats.normal_cells += 1;
                    }
                } else {
                    stats.cells_skipped_border += 1;
                }
            }

            // Special `.spt` geometry. Types 0 and 9 are full-cell boxes and
            // full top quads. Types 1..4 are clipped strips with one clipped
            // top quad and clipped walls; types 5..8 are L-shaped corner
            // regions with two top quads, four clipped outer walls, and two
            // inner cliff walls. The normal quad above remains the base
            // terrain for types 1..9 (only type 0 removes it).
            if let (Some(record), Some(shape)) = (special, shape_type) {
                if shape <= 9 {
                    if xu + 1 < width && yu + 1 < height {
                        let base_entries = [
                            corners[0].map(|entry| entry.projected),
                            corners[1].map(|entry| entry.projected),
                            corners[2].map(|entry| entry.projected),
                            corners[3].map(|entry| entry.projected),
                        ];
                        let corner_shades = [
                            corners[0].map(|entry| entry.signed_shade),
                            corners[1].map(|entry| entry.signed_shade),
                            corners[2].map(|entry| entry.signed_shade),
                            corners[3].map(|entry| entry.signed_shade),
                        ];
                        let polygons = build_special_polygons(
                            world,
                            camera,
                            &projection,
                            xu,
                            yu,
                            cell,
                            record,
                            shape,
                            base_entries,
                            corner_shades,
                            options,
                            &mut stats,
                        );
                        for (polygon, page_id) in polygons {
                            let page = remap_page(page_id, options);
                            let batch = batches.entry(page).or_default();
                            batch.extend(polygon);
                        }
                    } else {
                        stats.cells_skipped_border += 1;
                    }
                }
            }
        }
    }

    let batch_list: Vec<TerrainBatch> = batches
        .into_iter()
        .map(|(page, vertices)| TerrainBatch {
            page,
            filter: FilterMode::Nearest,
            vertices,
        })
        .collect();
    stats.pages = batch_list.iter().map(|batch| batch.page).collect();
    TerrainMesh {
        batches: batch_list,
        stats,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_special_polygons(
    world: &WorldMap,
    camera: Camera,
    projection: &Projection,
    x: u32,
    y: u32,
    cell: &crate::world::MapCell,
    record: &SptRecord,
    shape_type: u8,
    base_entries: [Option<super::camera::ProjectedPoint>; 4],
    corner_shades: [Option<i32>; 4],
    options: &TerrainRenderOptions,
    stats: &mut TerrainRenderStats,
) -> Vec<(Vec<TerrainVertex>, u8)> {
    if (1..=8).contains(&shape_type) {
        return build_clipped_special_polygons(
            world,
            camera,
            projection,
            x,
            y,
            cell,
            record,
            shape_type,
            base_entries,
            corner_shades,
            options,
            stats,
        );
    }
    let spg_records = world.spg();
    let corners_world = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
    let mut top_entries: [Option<(super::camera::ProjectedPoint, i32)>; 4] = [None; 4];
    let fade = options.shade.enabled && options.shade.fade;
    for (index, (cx, cy)) in corners_world.into_iter().enumerate() {
        let world_x = cx as f32 * 256.0;
        let world_y = cy as f32 * 256.0;
        let corner_height = cell.height + record.corner_dy[index] as i32;
        let Some(projected) = projection.project(world_x, world_y, corner_height as f32) else {
            continue;
        };
        let signed_shade = corner_shades[index].unwrap_or_else(|| {
            signed_faded_shade(cell.lighting, fade_distance(camera, world_x, world_y), fade)
        });
        top_entries[index] = Some((projected, signed_shade));
    }

    let mut out = Vec::new();

    // Top quad: `.spg[refs[4]]`, corners 0=(x,y) 1=(x+1,y) 2=(x+1,y+1)
    // 3=(x,y+1), heights `cell.height + corner_dy[i]`.
    if let Some((vertices, page)) =
        build_quad_polygon(top_entries, spg_records, record.refs[4], options, stats)
    {
        stats.special_top_quads += 1;
        out.push((vertices, page));
    }

    // Type 0 draws side walls selected by bits 0..3 of the has_spt byte:
    // bit 0 north, bit 1 east, bit 2 south, bit 3 west, using `refs[0..4]`
    // in that order. Type 9 never draws walls.
    if shape_type == 0 {
        let wall_specs: [(u8, u16, [usize; 4]); 4] = [
            // north wall: top NE, top NW, base NW, base NE
            (0x01, record.refs[0], [1, 0, 4, 5]),
            // east wall: top SE, top NE, base NE, base SE
            (0x02, record.refs[1], [2, 1, 5, 6]),
            // south wall: top SW, top SE, base SE, base SW
            (0x04, record.refs[2], [3, 2, 6, 7]),
            // west wall: top NW, top SW, base SW, base NW
            (0x08, record.refs[3], [0, 3, 7, 4]),
        ];
        for (bit, spg_index, layout) in wall_specs {
            if cell.has_spt & bit == 0 {
                continue;
            }
            let mut spec = [None; 4];
            let mut valid = true;
            for (slot, &token) in layout.iter().enumerate() {
                let entry = if token < 4 {
                    top_entries[token]
                } else {
                    let corner = token - 4;
                    base_entries[corner].map(|projected| {
                        let shade = corner_shades[corner].unwrap_or(0);
                        (projected, shade)
                    })
                };
                if entry.is_none() {
                    valid = false;
                    break;
                }
                spec[slot] = entry;
            }
            if !valid {
                continue;
            }
            if let Some((vertices, page)) =
                build_quad_polygon(spec, spg_records, spg_index, options, stats)
            {
                stats.special_walls += 1;
                out.push((vertices, page));
            }
        }
    }
    out
}

/// One unprojected top/boundary vertex of a clipped `.spt` shape.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SpecialPoint {
    world_x: f32,
    world_y: f32,
    height: f32,
}

/// Read the signed height offset fields of a 40-byte `.spt` record.
///
/// Offsets 0x10..0x1f hold eight signed `i16` offsets in order, and offset
/// `0x20` holds the ninth. Types 0..4 use offsets 0..5; types 5..8 use all
/// nine for their six top/boundary heights and three base heights.
fn spt_height_offset(record: &SptRecord, index: usize) -> i32 {
    match index {
        0..=3 => record.corner_dy[index] as i32,
        4 => record.extra_heights[0] as i16 as i32,
        5 => record.extra_heights[1] as i16 as i32,
        6 => (record.reserved & 0xffff) as u16 as i16 as i32,
        7 => (record.reserved >> 16) as u16 as i16 as i32,
        8 => record.secondary_height as i16 as i32,
        _ => 0,
    }
}

/// Compute the P0..P(n-1) vertex positions for `.spt` shape types 1..8.
///
/// Coordinates and thresholds follow the original `0x004fb4fc` branches:
/// shape 1 clips a north strip (`y < A`), 2 an east strip (`x > 256 - B`),
/// 3 a south strip (`y > 256 - A`), 4 a west strip (`x < B`), and shapes
/// 5..8 are corner L-regions formed by the matching pairs of threshold edges.
fn special_top_points(
    shape_type: u8,
    x: u32,
    y: u32,
    cell_height: i32,
    record: &SptRecord,
) -> [SpecialPoint; 9] {
    let x0 = x as f32 * 256.0;
    let x1 = x0 + 256.0;
    let y0 = y as f32 * 256.0;
    let y1 = y0 + 256.0;
    let a = record.bound_a as f32;
    let b = record.bound_b as f32;
    let mut points = [SpecialPoint {
        world_x: 0.0,
        world_y: 0.0,
        height: 0.0,
    }; 9];
    let mut set = |index: usize, world_x: f32, world_y: f32, offset_index: usize| {
        points[index] = SpecialPoint {
            world_x,
            world_y,
            height: (cell_height + spt_height_offset(record, offset_index)) as f32,
        };
    };
    match shape_type {
        1 => {
            let ya = y0 + a;
            set(0, x0, y0, 0);
            set(1, x1, y0, 1);
            set(2, x1, ya, 2);
            set(3, x0, ya, 3);
            set(4, x1, ya, 4);
            set(5, x0, ya, 5);
        }
        2 => {
            let xb = x1 - b;
            set(0, xb, y0, 0);
            set(1, x1, y0, 1);
            set(2, x1, y1, 2);
            set(3, xb, y1, 3);
            set(4, xb, y0, 4);
            set(5, xb, y1, 5);
        }
        3 => {
            let ya = y1 - a;
            set(0, x0, ya, 0);
            set(1, x1, ya, 1);
            set(2, x1, y1, 2);
            set(3, x0, y1, 3);
            set(4, x0, ya, 4);
            set(5, x1, ya, 5);
        }
        4 => {
            let xb = x0 + b;
            set(0, x0, y0, 0);
            set(1, xb, y0, 1);
            set(2, xb, y1, 2);
            set(3, x0, y1, 3);
            set(4, xb, y0, 4);
            set(5, xb, y1, 5);
        }
        5 => {
            let ya = y0 + a;
            let xb = x0 + b;
            set(0, x0, y0, 0);
            set(1, x1, y0, 1);
            set(2, x1, ya, 2);
            set(3, xb, ya, 3);
            set(4, xb, y1, 4);
            set(5, x0, y1, 5);
            set(6, x1, ya, 6);
            set(7, xb, ya, 7);
            set(8, xb, y1, 8);
        }
        6 => {
            let ya = y0 + a;
            let xb = x1 - b;
            set(0, x0, y0, 0);
            set(1, x1, y0, 1);
            set(2, x1, y1, 2);
            set(3, xb, y1, 3);
            set(4, xb, ya, 4);
            set(5, x0, ya, 5);
            set(6, xb, y1, 6);
            set(7, xb, ya, 7);
            set(8, x0, ya, 8);
        }
        7 => {
            let ya = y1 - a;
            let xb = x1 - b;
            set(0, xb, y0, 0);
            set(1, x1, y0, 1);
            set(2, x1, y1, 2);
            set(3, x0, y1, 3);
            set(4, x0, ya, 4);
            set(5, xb, ya, 5);
            set(6, xb, y0, 6);
            set(7, xb, ya, 7);
            set(8, x0, ya, 8);
        }
        8 => {
            let ya = y1 - a;
            let xb = x0 + b;
            set(0, x0, y0, 0);
            set(1, xb, y0, 1);
            set(2, xb, ya, 2);
            set(3, x1, ya, 3);
            set(4, x1, y1, 4);
            set(5, x0, y1, 5);
            set(6, xb, y0, 6);
            set(7, xb, ya, 7);
            set(8, x1, ya, 8);
        }
        _ => {}
    }
    points
}

// Symbolic vertex ids used by the clipped-shape polygon tables.
const P0: u8 = 0;
const P1: u8 = 1;
const P2: u8 = 2;
const P3: u8 = 3;
const P4: u8 = 4;
const P5: u8 = 5;
const P6: u8 = 6;
const P7: u8 = 7;
const P8: u8 = 8;
const BASE_NW: u8 = 9;
const BASE_NE: u8 = 10;
const BASE_SE: u8 = 11;
const BASE_SW: u8 = 12;

/// One clipped `.spt` polygon: `has_spt` bit, `refs` slot, vertex ids, and
/// per-vertex shade-corner indices (0=NW, 1=NE, 2=SE, 3=SW).
#[derive(Debug, Clone, Copy)]
struct SpecialPolygon {
    bit: u8,
    ref_slot: u8,
    is_top: bool,
    points: [u8; 4],
    shades: [u8; 4],
}

const fn wall(bit: u8, ref_slot: u8, points: [u8; 4], shades: [u8; 4]) -> SpecialPolygon {
    SpecialPolygon {
        bit,
        ref_slot,
        is_top: false,
        points,
        shades,
    }
}

const fn top(bit: u8, ref_slot: u8, points: [u8; 4], shades: [u8; 4]) -> SpecialPolygon {
    SpecialPolygon {
        bit,
        ref_slot,
        is_top: true,
        points,
        shades,
    }
}

static SHAPE1_POLYGONS: [SpecialPolygon; 5] = [
    wall(0x01, 0, [P1, P0, BASE_NW, BASE_NE], [1, 0, 0, 1]),
    wall(0x02, 1, [P2, P1, BASE_NE, P4], [1, 1, 1, 1]),
    wall(0x04, 2, [P3, P2, P4, P5], [0, 1, 1, 0]),
    wall(0x08, 3, [P0, P3, P5, BASE_NW], [0, 0, 0, 0]),
    top(0x10, 4, [P0, P1, P2, P3], [0, 1, 1, 0]),
];

static SHAPE2_POLYGONS: [SpecialPolygon; 5] = [
    wall(0x01, 0, [P1, P0, P4, BASE_NE], [1, 1, 1, 1]),
    wall(0x02, 1, [P2, P1, BASE_NE, BASE_SE], [2, 1, 1, 2]),
    wall(0x04, 2, [P3, P2, BASE_SE, P5], [2, 2, 2, 2]),
    wall(0x08, 3, [P0, P3, P5, P4], [1, 2, 2, 1]),
    top(0x10, 4, [P0, P1, P2, P3], [1, 1, 2, 2]),
];

static SHAPE3_POLYGONS: [SpecialPolygon; 5] = [
    wall(0x01, 0, [P1, P0, P4, P5], [2, 3, 3, 2]),
    wall(0x02, 1, [P2, P1, P5, BASE_SE], [2, 2, 2, 2]),
    wall(0x04, 2, [P3, P2, BASE_SE, BASE_SW], [3, 2, 2, 3]),
    wall(0x08, 3, [P0, P3, BASE_SW, P4], [3, 3, 3, 3]),
    top(0x10, 4, [P0, P1, P2, P3], [3, 2, 2, 3]),
];

static SHAPE4_POLYGONS: [SpecialPolygon; 5] = [
    wall(0x01, 0, [P1, P0, BASE_NW, P4], [0, 0, 0, 0]),
    wall(0x02, 1, [P2, P1, P4, P5], [3, 0, 0, 3]),
    wall(0x04, 2, [P3, P2, P5, BASE_SW], [3, 3, 3, 3]),
    wall(0x08, 3, [P0, P3, BASE_SW, BASE_NW], [0, 3, 3, 0]),
    top(0x10, 4, [P0, P1, P2, P3], [0, 0, 3, 3]),
];

static SHAPE5_POLYGONS: [SpecialPolygon; 8] = [
    wall(0x01, 0, [P1, P0, BASE_NW, BASE_NE], [1, 0, 0, 1]),
    wall(0x02, 1, [P2, P1, BASE_NE, P6], [1, 1, 1, 1]),
    wall(0x04, 2, [P3, P2, P6, P7], [0, 1, 1, 0]),
    wall(0x08, 3, [P4, P3, P7, P8], [3, 0, 0, 3]),
    wall(0x10, 4, [P5, P4, P8, BASE_SW], [3, 3, 3, 3]),
    wall(0x20, 5, [P0, P5, BASE_SW, BASE_NW], [0, 3, 3, 0]),
    top(0x40, 6, [P0, P1, P2, P3], [0, 1, 1, 0]),
    top(0x80, 7, [P0, P3, P4, P5], [0, 0, 3, 3]),
];

static SHAPE6_POLYGONS: [SpecialPolygon; 8] = [
    wall(0x01, 0, [P1, P0, BASE_NW, BASE_NE], [1, 0, 0, 1]),
    wall(0x02, 1, [P2, P1, BASE_NE, BASE_SE], [2, 1, 1, 2]),
    wall(0x04, 2, [P3, P2, BASE_SE, P6], [2, 2, 2, 2]),
    wall(0x08, 3, [P4, P3, P6, P7], [1, 2, 2, 1]),
    wall(0x10, 4, [P5, P4, P7, P8], [0, 1, 1, 0]),
    wall(0x20, 5, [P0, P5, P8, BASE_NW], [0, 0, 0, 0]),
    top(0x40, 6, [P0, P1, P4, P5], [0, 1, 1, 0]),
    top(0x80, 7, [P4, P1, P2, P3], [1, 1, 2, 2]),
];

static SHAPE7_POLYGONS: [SpecialPolygon; 8] = [
    wall(0x01, 0, [P1, P0, P6, BASE_NE], [1, 1, 1, 1]),
    wall(0x02, 1, [P2, P1, BASE_NE, BASE_SE], [2, 1, 1, 2]),
    wall(0x04, 2, [P3, P2, BASE_SE, BASE_SW], [3, 2, 2, 3]),
    wall(0x08, 3, [P4, P3, BASE_SW, P8], [3, 3, 3, 3]),
    wall(0x10, 4, [P5, P4, P8, P7], [2, 3, 3, 3]),
    wall(0x20, 5, [P0, P5, P7, P6], [1, 2, 2, 1]),
    top(0x40, 6, [P0, P1, P2, P5], [1, 1, 2, 2]),
    top(0x80, 7, [P4, P5, P2, P3], [3, 2, 2, 3]),
];

static SHAPE8_POLYGONS: [SpecialPolygon; 8] = [
    wall(0x01, 0, [P1, P0, BASE_NW, P6], [0, 0, 0, 0]),
    wall(0x02, 1, [P2, P1, P6, P7], [3, 0, 0, 3]),
    wall(0x04, 2, [P3, P2, P7, P8], [2, 3, 3, 2]),
    wall(0x08, 3, [P4, P3, P8, BASE_SE], [2, 2, 2, 2]),
    wall(0x10, 4, [P5, P4, BASE_SE, BASE_SW], [3, 2, 2, 3]),
    wall(0x20, 5, [P0, P5, BASE_SW, BASE_NW], [0, 3, 3, 0]),
    top(0x40, 6, [P0, P1, P2, P5], [0, 0, 3, 3]),
    top(0x80, 7, [P2, P3, P4, P5], [3, 2, 2, 3]),
];

fn special_polygons(shape_type: u8) -> &'static [SpecialPolygon] {
    match shape_type {
        1 => &SHAPE1_POLYGONS,
        2 => &SHAPE2_POLYGONS,
        3 => &SHAPE3_POLYGONS,
        4 => &SHAPE4_POLYGONS,
        5 => &SHAPE5_POLYGONS,
        6 => &SHAPE6_POLYGONS,
        7 => &SHAPE7_POLYGONS,
        8 => &SHAPE8_POLYGONS,
        _ => &[],
    }
}

#[allow(clippy::too_many_arguments)]
fn build_clipped_special_polygons(
    world: &WorldMap,
    camera: Camera,
    projection: &Projection,
    x: u32,
    y: u32,
    cell: &crate::world::MapCell,
    record: &SptRecord,
    shape_type: u8,
    base_entries: [Option<super::camera::ProjectedPoint>; 4],
    corner_shades: [Option<i32>; 4],
    options: &TerrainRenderOptions,
    stats: &mut TerrainRenderStats,
) -> Vec<(Vec<TerrainVertex>, u8)> {
    let spg_records = world.spg();
    let top_points = special_top_points(shape_type, x, y, cell.height, record);
    let mut top_entries: [Option<super::camera::ProjectedPoint>; 9] = [None; 9];
    for (index, point) in top_points.iter().enumerate() {
        top_entries[index] = projection.project(point.world_x, point.world_y, point.height);
    }
    let fade = options.shade.enabled && options.shade.fade;
    let mut out = Vec::new();
    for polygon in special_polygons(shape_type) {
        if cell.has_spt & polygon.bit == 0 {
            continue;
        }
        let mut spec = [None; 4];
        let mut valid = true;
        for slot in 0..4 {
            let point_id = polygon.points[slot];
            let shade_id = polygon.shades[slot] as usize;
            let entry = if (point_id as usize) < top_points.len() {
                let point = top_points[point_id as usize];
                top_entries[point_id as usize].map(|projected| {
                    let shade = corner_shades[shade_id].unwrap_or_else(|| {
                        signed_faded_shade(
                            cell.lighting,
                            fade_distance(camera, point.world_x, point.world_y),
                            fade,
                        )
                    });
                    (projected, shade)
                })
            } else {
                let corner = (point_id - BASE_NW) as usize;
                base_entries
                    .get(corner)
                    .copied()
                    .flatten()
                    .map(|projected| (projected, corner_shades[shade_id].unwrap_or(0)))
            };
            if entry.is_none() {
                valid = false;
                break;
            }
            spec[slot] = entry;
        }
        if !valid {
            continue;
        }
        if let Some((vertices, page)) = build_quad_polygon(
            spec,
            spg_records,
            record.refs[polygon.ref_slot as usize],
            options,
            stats,
        ) {
            if polygon.is_top {
                stats.special_top_quads += 1;
            } else {
                stats.special_walls += 1;
            }
            out.push((vertices, page));
        }
    }
    out
}

fn build_quad_polygon(
    spec: [Option<(super::camera::ProjectedPoint, i32)>; 4],
    spg_records: &[crate::world::SpgRecord],
    spg_index: u16,
    options: &TerrainRenderOptions,
    stats: &mut TerrainRenderStats,
) -> Option<(Vec<TerrainVertex>, u8)> {
    let spg_record = spg_records.get(spg_index as usize)?;
    let uv = normalized_uv(spg_record.us, spg_record.vs);
    let mut entries: Vec<(TerrainVertex, [f32; 2])> = Vec::with_capacity(4);
    for (index, entry) in spec.into_iter().enumerate() {
        let (projected, signed_shade) = entry?;
        let color = shade_color(signed_shade, options.shade);
        let vertex = TerrainVertex::new(
            projected.sx,
            projected.sy,
            clamp_depth(projected.w * Z_SCALE),
            uv[index][0],
            uv[index][1],
            color,
        );
        entries.push((vertex, [projected.sx, projected.sy_up]));
    }
    let mut vertices = Vec::with_capacity(6);
    for (a, b, c) in [(0usize, 1usize, 2usize), (0, 2, 3)] {
        if options.winding_cull && winding_culled(entries[a].1, entries[b].1, entries[c].1) {
            stats.triangles_culled += 1;
            continue;
        }
        vertices.push(entries[a].0);
        vertices.push(entries[b].0);
        vertices.push(entries[c].0);
        stats.triangles_emitted += 1;
    }
    if vertices.is_empty() {
        None
    } else {
        Some((vertices, spg_record.tpage as u8))
    }
}

/// Visible tile bounds: target tile +/- 16 clamped to the map (`0x00510110`).
pub fn visible_bounds(width: u32, height: u32, camera: Camera) -> VisibleBounds {
    let tile_x = (camera.target[0] as i32) >> 8;
    let tile_y = (camera.target[1] as i32) >> 8;
    let last_x = width.saturating_sub(1) as i32;
    let last_y = height.saturating_sub(1) as i32;
    VisibleBounds {
        min_x: (tile_x - VISIBLE_TILE_RADIUS).max(0).min(last_x),
        min_y: (tile_y - VISIBLE_TILE_RADIUS).max(0).min(last_y),
        max_x: (tile_x + VISIBLE_TILE_RADIUS).min(last_x).max(0),
        max_y: (tile_y + VISIBLE_TILE_RADIUS).min(last_y).max(0),
    }
}

/// Normalize one fixed-point corner UV (`0x1000000` = full page) the same
/// way as `0x0050ecf0`: high 16 bits times `1/256`.
pub fn normalized_uv(us: [u32; 4], vs: [u32; 4]) -> [[f32; 2]; 4] {
    let mut uv = [[0.0f32; 2]; 4];
    for i in 0..4 {
        let u_high = ((us[i] >> 16) & 0xffff) as f32;
        let v_high = ((vs[i] >> 16) & 0xffff) as f32;
        uv[i] = [u_high / 256.0, v_high / 256.0];
    }
    uv
}

/// Distance in world units from the camera target to a world XY point.
pub fn fade_distance(camera: Camera, world_x: f32, world_y: f32) -> f32 {
    (world_x - camera.target[0]).hypot(world_y - camera.target[1])
}

/// Signed shade byte for one corner after distance fade.
///
/// - `dist < 3328`: signed `lighting`
/// - `dist > 3840`: `-128`
/// - otherwise: `signed - round((signed + 128) * (dist - 3328) / 512)`,
///   truncated to a signed 8-bit value.
pub fn signed_faded_shade(raw_lighting: u8, distance: f32, fade: bool) -> i32 {
    let base = raw_lighting as i8 as i32;
    if !fade || distance < FADE_START {
        return base;
    }
    if distance > FADE_END {
        return -128;
    }
    let term =
        ((base + 128) as f32 * (distance - FADE_START) / (FADE_END - FADE_START)).round() as i32;
    let faded = base - term;
    (((faded + 128) & 0xff) - 128) as i32
}

/// The 256-entry ramp at `0x034fa31c`: entries `0..=128` map to gray `idx`,
/// entries `129..=255` map to `min(255, int(idx * 1.5))`.
pub fn shade_ramp(signed_shade: i32) -> u8 {
    let index = ((signed_shade + 128) & 0xff) as i32;
    let value = if index <= 128 {
        index
    } else {
        (index * 3 / 2).min(255)
    };
    value as u8
}

/// Vertex color for a signed shade byte.
pub fn shade_color(signed_shade: i32, options: ShadeOptions) -> Color {
    if !options.enabled {
        return Color::WHITE;
    }
    let ramp = shade_ramp(signed_shade);
    let value = if options.double_modulate {
        (ramp as u16 * 2).min(255) as u8
    } else {
        ramp
    };
    Color::rgb(value, value, value)
}

/// Original screen-space winding cull using `sy_up` coordinates:
/// skip when `(v0.x-v2.x)*(v0.y-v1.y) < (v0.x-v1.x)*(v0.y-v2.y)`.
pub fn winding_culled(v0: [f32; 2], v1: [f32; 2], v2: [f32; 2]) -> bool {
    (v0[0] - v2[0]) * (v0[1] - v1[1]) < (v0[0] - v1[0]) * (v0[1] - v2[1])
}

pub(crate) fn clamp_depth(z: f32) -> f32 {
    if z.is_finite() {
        z.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn remap_page(page: u8, options: &TerrainRenderOptions) -> u8 {
    options.page_remap.get(&page).copied().unwrap_or(page)
}

/// Draw a built terrain mesh through the existing renderer and texture cache.
pub fn draw_terrain_mesh(
    renderer: &mut Renderer,
    data_root: &std::path::Path,
    mesh: &TerrainMesh,
    cache: &mut TextureCache,
) -> Result<(), Render3dError> {
    for batch in &mesh.batches {
        let texture = cache.upload_page(renderer, data_root, batch.page)?;
        if batch.vertices.is_empty() {
            continue;
        }
        let triangles =
            TriangleBatch::new(Some(texture), batch.vertices.clone()).with_filter(batch.filter);
        // Palette index 0 is transparent (cutout) on terrain and object pages.
        let state = DrawState::new(
            BlendState::STRAIGHT_ALPHA,
            CompareFunction::LessEqual,
            true,
            AlphaTest::GREATER_ZERO,
        );
        renderer.draw_world_triangles_with_state(&triangles, state)?;
    }
    Ok(())
}

/// Render a terrain-only frame headlessly.
pub fn render_terrain(
    data_root: &std::path::Path,
    world: &WorldMap,
    camera: Camera,
    options: &TerrainRenderOptions,
) -> Result<(RgbaFrame, TerrainRenderStats), Render3dError> {
    if options.width == 0 || options.height == 0 {
        return Err(Render3dError::InvalidData {
            path: std::path::PathBuf::new(),
            message: format!("invalid output size {}x{}", options.width, options.height),
        });
    }
    if !camera.is_valid() {
        return Err(Render3dError::InvalidData {
            path: std::path::PathBuf::new(),
            message: "camera contains non-finite or invalid values".to_owned(),
        });
    }
    let mesh = build_terrain(world, camera, (options.width, options.height), options);
    let config = RenderConfig::headless(options.width, options.height);
    let mut renderer = Renderer::new(&config)?;
    let mut cache = TextureCache::for_level(data_root, world.level_dir(), options.flip_page_v)?;
    renderer.begin_frame()?;
    renderer.clear(Color::BLACK)?;
    draw_terrain_mesh(&mut renderer, data_root, &mesh, &mut cache)?;
    let frame = renderer.end_frame()?;
    cache.release(&mut renderer);
    if options.rgb565_output {
        let pixels = super::pages::quantize_rgb565_buffer(frame.pixels());
        return Ok((
            crate::renderer::RgbaFrame::new(frame.width(), frame.height(), pixels)?,
            mesh.stats,
        ));
    }
    Ok((frame, mesh.stats))
}

/// Convenience wrapper returning the frame and statistics as a tuple.
pub fn render_terrain_frame(
    data_root: &std::path::Path,
    world: &WorldMap,
    camera: Camera,
    options: &TerrainRenderOptions,
) -> Result<(RgbaFrame, TerrainRenderStats), Render3dError> {
    render_terrain(data_root, world, camera, options)
}

/// Total triangle count in a mesh (vertices / 3).
pub fn terrain_triangles(mesh: &TerrainMesh) -> usize {
    mesh.batches
        .iter()
        .map(|batch| batch.vertices.len() / 3)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_and_ramp_match_research_formula() {
        // Raw 8 -> signed 8 -> ramp index 136 -> 204.
        assert_eq!(signed_faded_shade(8, 0.0, true), 8);
        assert_eq!(shade_ramp(8), 204);
        // Raw 224 -> signed -32 -> index 96 -> 96.
        assert_eq!(signed_faded_shade(224, 0.0, true), -32);
        assert_eq!(shade_ramp(-32), 96);
        // Beyond fade end is -128 -> ramp 0.
        assert_eq!(signed_faded_shade(0, 4000.0, true), -128);
        assert_eq!(shade_ramp(-128), 0);
        // Mid fade: raw 8, dist 3584 (halfway) -> 8 - round(136/2) = -60.
        assert_eq!(signed_faded_shade(8, 3584.0, true), -60);
        assert_eq!(shade_ramp(-60), 68);
        // Fade disabled returns the raw signed value.
        assert_eq!(signed_faded_shade(8, 4000.0, false), 8);
    }

    #[test]
    fn shade_table_matches_1_5x_tail_and_2x_color() {
        assert_eq!(shade_ramp(-128), 0);
        assert_eq!(shade_ramp(0), 128);
        assert_eq!(shade_ramp(127), 255);
        assert_eq!(shade_ramp(-1), 127);
        assert_eq!(shade_ramp(-127), 1);
        let color = shade_color(0, ShadeOptions::retail());
        // 0x80 -> 2x -> 255.
        assert_eq!(color, Color::rgb(255, 255, 255));
        let color = shade_color(-32, ShadeOptions::retail());
        // ramp 96 -> 2x -> 192.
        assert_eq!(color, Color::rgb(192, 192, 192));
        let flat = shade_color(-32, ShadeOptions::disabled());
        assert_eq!(flat, Color::WHITE);
        let plain = shade_color(
            -32,
            ShadeOptions {
                double_modulate: false,
                ..ShadeOptions::retail()
            },
        );
        assert_eq!(plain, Color::rgb(96, 96, 96));
    }

    #[test]
    fn uv_conversion_uses_high_word() {
        let us = [0x0040_0000, 0x0080_0000, 0x00ff_0000, 0];
        let vs = [0, 0, 0x0040_0000, 0x00c0_0000];
        let uv = normalized_uv(us, vs);
        assert!((uv[0][0] - 0.25).abs() < 1e-6);
        assert!((uv[1][0] - 0.5).abs() < 1e-6);
        assert!((uv[2][0] - 255.0 / 256.0).abs() < 1e-6);
        assert!((uv[2][1] - 0.25).abs() < 1e-6);
        assert!((uv[3][1] - 0.75).abs() < 1e-6);
    }

    #[test]
    fn visible_bounds_are_target_plus_minus_16() {
        let camera = Camera::new([0.0; 3], [78.0 * 256.0 + 3.0, 17.0 * 256.0, 0.0]);
        let bounds = visible_bounds(128, 128, camera);
        assert_eq!(bounds.min_x, 62);
        assert_eq!(bounds.max_x, 94);
        assert_eq!(bounds.min_y, 1);
        assert_eq!(bounds.max_y, 33);
        assert_eq!(bounds.tile_count(), 33 * 33);
        let corner = Camera::new([0.0; 3], [0.0, 0.0, 0.0]);
        let bounds = visible_bounds(128, 128, corner);
        assert_eq!(bounds.min_x, 0);
        assert_eq!(bounds.min_y, 0);
        assert_eq!(bounds.max_x, 16);
        assert_eq!(bounds.max_y, 16);
    }

    #[test]
    fn winding_test_matches_original_formula() {
        // Points with sy_up increasing downward in screen space: clockwise
        // winding is rejected by the strict test.
        let v0 = [10.0, 10.0];
        let v1 = [50.0, 10.0];
        let v2 = [50.0, 40.0];
        // (10-50)*(10-10)=0 < (10-50)*(10-40)=1200 -> culled.
        assert!(winding_culled(v0, v1, v2));
        // Reversed winding passes.
        assert!(!winding_culled(v0, v2, v1));
    }

    fn shape_test_record(shape_type: u8) -> SptRecord {
        SptRecord {
            refs: [0, 1, 2, 3, 4, 5, 6, 7],
            corner_dy: [10, 20, 30, 40],
            extra_heights: [50, 60],
            reserved: 70 | (80 << 16),
            secondary_height: 90,
            shape_type,
            reserved2: 0,
            bound_a: 64,
            bound_b: 32,
        }
    }

    fn assert_point(point: SpecialPoint, x: f32, y: f32, height: f32) {
        assert_eq!((point.world_x, point.world_y, point.height), (x, y, height));
    }

    #[test]
    fn clipped_shape_top_points_match_exe_thresholds_and_heights() {
        // Cell (10, 20): X0=2560, X1=2816, Y0=5120, Y1=5376; H=1000.
        // Shape offsets: P0..P8 use 1000 + [10,20,30,40,50,60,70,80,90].
        let (x0, x1, y0, y1) = (2560.0, 2816.0, 5120.0, 5376.0);
        let hs = |offset: f32| 1000.0 + offset;

        let p = special_top_points(1, 10, 20, 1000, &shape_test_record(1));
        let ya = y0 + 64.0;
        assert_point(p[0], x0, y0, hs(10.0));
        assert_point(p[1], x1, y0, hs(20.0));
        assert_point(p[2], x1, ya, hs(30.0));
        assert_point(p[3], x0, ya, hs(40.0));
        assert_point(p[4], x1, ya, hs(50.0));
        assert_point(p[5], x0, ya, hs(60.0));

        let p = special_top_points(2, 10, 20, 1000, &shape_test_record(2));
        let xb = x1 - 32.0;
        assert_point(p[0], xb, y0, hs(10.0));
        assert_point(p[1], x1, y0, hs(20.0));
        assert_point(p[2], x1, y1, hs(30.0));
        assert_point(p[3], xb, y1, hs(40.0));
        assert_point(p[4], xb, y0, hs(50.0));
        assert_point(p[5], xb, y1, hs(60.0));

        let p = special_top_points(3, 10, 20, 1000, &shape_test_record(3));
        let ya = y1 - 64.0;
        assert_point(p[0], x0, ya, hs(10.0));
        assert_point(p[1], x1, ya, hs(20.0));
        assert_point(p[2], x1, y1, hs(30.0));
        assert_point(p[3], x0, y1, hs(40.0));
        assert_point(p[4], x0, ya, hs(50.0));
        assert_point(p[5], x1, ya, hs(60.0));

        let p = special_top_points(4, 10, 20, 1000, &shape_test_record(4));
        let xb = x0 + 32.0;
        assert_point(p[0], x0, y0, hs(10.0));
        assert_point(p[1], xb, y0, hs(20.0));
        assert_point(p[2], xb, y1, hs(30.0));
        assert_point(p[3], x0, y1, hs(40.0));
        assert_point(p[4], xb, y0, hs(50.0));
        assert_point(p[5], xb, y1, hs(60.0));

        let p = special_top_points(5, 10, 20, 1000, &shape_test_record(5));
        let (ya, xb) = (y0 + 64.0, x0 + 32.0);
        assert_point(p[0], x0, y0, hs(10.0));
        assert_point(p[1], x1, y0, hs(20.0));
        assert_point(p[2], x1, ya, hs(30.0));
        assert_point(p[3], xb, ya, hs(40.0));
        assert_point(p[4], xb, y1, hs(50.0));
        assert_point(p[5], x0, y1, hs(60.0));
        assert_point(p[6], x1, ya, hs(70.0));
        assert_point(p[7], xb, ya, hs(80.0));
        assert_point(p[8], xb, y1, hs(90.0));

        let p = special_top_points(6, 10, 20, 1000, &shape_test_record(6));
        let (ya, xb) = (y0 + 64.0, x1 - 32.0);
        assert_point(p[0], x0, y0, hs(10.0));
        assert_point(p[1], x1, y0, hs(20.0));
        assert_point(p[2], x1, y1, hs(30.0));
        assert_point(p[3], xb, y1, hs(40.0));
        assert_point(p[4], xb, ya, hs(50.0));
        assert_point(p[5], x0, ya, hs(60.0));
        assert_point(p[6], xb, y1, hs(70.0));
        assert_point(p[7], xb, ya, hs(80.0));
        assert_point(p[8], x0, ya, hs(90.0));

        // Shapes 7 and 8 follow the EXE branches: 7 clips the east/south
        // thresholds (`x > 256-B || y > 256-A`), 8 the west/south thresholds.
        let p = special_top_points(7, 10, 20, 1000, &shape_test_record(7));
        let (ya, xb) = (y1 - 64.0, x1 - 32.0);
        assert_point(p[0], xb, y0, hs(10.0));
        assert_point(p[1], x1, y0, hs(20.0));
        assert_point(p[2], x1, y1, hs(30.0));
        assert_point(p[3], x0, y1, hs(40.0));
        assert_point(p[4], x0, ya, hs(50.0));
        assert_point(p[5], xb, ya, hs(60.0));
        assert_point(p[6], xb, y0, hs(70.0));
        assert_point(p[7], xb, ya, hs(80.0));
        assert_point(p[8], x0, ya, hs(90.0));

        let p = special_top_points(8, 10, 20, 1000, &shape_test_record(8));
        let (ya, xb) = (y1 - 64.0, x0 + 32.0);
        assert_point(p[0], x0, y0, hs(10.0));
        assert_point(p[1], xb, y0, hs(20.0));
        assert_point(p[2], xb, ya, hs(30.0));
        assert_point(p[3], x1, ya, hs(40.0));
        assert_point(p[4], x1, y1, hs(50.0));
        assert_point(p[5], x0, y1, hs(60.0));
        assert_point(p[6], xb, y0, hs(70.0));
        assert_point(p[7], xb, ya, hs(80.0));
        assert_point(p[8], x1, ya, hs(90.0));
    }

    #[test]
    fn clipped_shape_polygon_tables_cover_all_has_spt_bits() {
        for shape in 1..=4u8 {
            let polys = special_polygons(shape);
            assert_eq!(polys.len(), 5, "shape {shape} polygon count");
            for (index, polygon) in polys.iter().enumerate() {
                assert_eq!(polygon.bit, 1 << index);
                assert_eq!(polygon.ref_slot as usize, index);
                assert_eq!(polygon.is_top, index == 4);
            }
        }
        for shape in 5..=8u8 {
            let polys = special_polygons(shape);
            assert_eq!(polys.len(), 8, "shape {shape} polygon count");
            for (index, polygon) in polys.iter().enumerate() {
                assert_eq!(polygon.bit, 1 << index);
                assert_eq!(polygon.ref_slot as usize, index);
                assert_eq!(polygon.is_top, index >= 6);
            }
        }
    }
}
