//! `.ob` ASCII model loader (`SJLOBFILEV1.0`) and level object rendering.
//!
//! Format facts from `docs/notes/render-parity.md` section 3.1:
//!
//! - File header `SJLOBFILEV1.0` followed by `VTXS <n>`, `OBJS <n>`,
//!   `POLY4 <n>`, `POLY3 <n>`, `FACE4 <n>`.
//! - `VTXS` stores `x,y,z` with `z` as world height (`(x, z, y)` in the
//!   original internal float pool).
//! - `OBJS` lines hold eight integers: vertex count, polygon count, vertex
//!   offset, then reserved fields. The shipped single-object files use
//!   `<vertex_count>,<poly_count>,<vertex_offset>,...`.
//! - `POLY3` / `POLY4` blocks hold four lines per face: vertex indices, planar
//!   UV pixels `u0..un-1,v0..vn-1`, texture page, and a flags byte. The
//!   original `0x006865e0` shifts UVs left by 16 bits and the renderer reads
//!   `high16 * 1/256`, so normalized UV is `pixel / 256`.
//!
//! Transform (`0x0067d120`) for file vertex `(x, y, z)` and placement
//! `(X, Y, H, RX, SX, SY, SZ)`:
//!
//! ```text
//! worldX = X + y * SZ * sin(RX) + x * SX * cos(RX)
//! worldY = Y + y * SZ * cos(RX) - x * SX * sin(RX)
//! worldZ = H + z * SY
//! ```
//!
//! `H` is used directly as the object's world height base. In `eriv` the
//! shipped placements already store the terrain/base height in `H` (for
//! example `hamrof.ob` at `H=298` plus local `z=518..939` sits on the hut top
//! at `z=816..1237`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, FilterMode, Renderer, TriangleBatch,
    Vertex,
};
use crate::world::{ObjectPlacement, WorldMap};

use super::Render3dError;
use super::camera::{Camera, Projection, ScreenMapping, Z_SCALE};
use super::pages::TextureCache;
use super::terrain::{
    ShadeOptions, clamp_depth, fade_distance, shade_color, signed_faded_shade, winding_culled,
};

/// One `.ob` file vertex in file order `(x, y, z)` where `z` is height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObVertex {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// One parsed triangular or quad `.ob` face.
#[derive(Debug, Clone, PartialEq)]
pub struct ObFace {
    /// Vertex indices (3 for `POLY3`, 4 for `POLY4`).
    pub indices: Vec<u16>,
    /// Interleaved UVs in original pixel units (`0..=255`), converted to
    /// normalized `pixel / 256` when building vertices.
    pub uvs: Vec<[f32; 2]>,
    /// Texture page (`tpage` byte).
    pub tpage: u8,
    /// Flags byte following the texture page.
    pub flags: u8,
}

/// One `OBJS` object definition line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObObjectDef {
    /// Declared vertex count (`def+2` byte in the original).
    pub vertex_count: u32,
    /// Declared polygon count (`def+3` byte in the original).
    pub poly_count: u32,
    /// Vertex offset (`u16` at `def+0`).
    pub vertex_offset: u32,
    /// Remaining reserved integers from the line.
    pub fields: [u32; 5],
}

/// Parsed `SJLOBFILEV1.0` model.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ObModel {
    pub path: PathBuf,
    pub vertices: Vec<ObVertex>,
    pub objects: Vec<ObObjectDef>,
    /// `POLY3` faces in file order.
    pub poly3: Vec<ObFace>,
    /// `POLY4` faces in file order.
    pub poly4: Vec<ObFace>,
    /// Number of `FACE4` records declared in the header (not rendered).
    pub face4_count: usize,
    /// Declared `VTXS`, `OBJS`, `POLY4`, `POLY3`, `FACE4` header counts.
    pub declared: ObHeaderCounts,
}

/// Header count line values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ObHeaderCounts {
    pub vtxs: usize,
    pub objs: usize,
    pub poly4: usize,
    pub poly3: usize,
    pub face4: usize,
}

impl ObModel {
    /// Parse `.ob` text.
    pub fn parse_text(path: &Path, text: &str) -> Result<Self, String> {
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let first = lines
            .iter()
            .position(|line| !line.is_empty())
            .ok_or_else(|| "empty .ob file".to_owned())?;
        if lines[first] != "SJLOBFILEV1.0" {
            return Err(format!(
                "expected 'SJLOBFILEV1.0', found '{}'",
                lines[first]
            ));
        }
        let mut declared = ObHeaderCounts::default();
        let mut saw_counts = [false; 5];
        for line in &lines[first + 1..] {
            if *line == "VTXS" {
                break;
            }
            if let Some(rest) = line.strip_prefix("VTXS ") {
                declared.vtxs = parse_usize(rest, "VTXS")?;
                saw_counts[0] = true;
            } else if let Some(rest) = line.strip_prefix("OBJS ") {
                declared.objs = parse_usize(rest, "OBJS")?;
                saw_counts[1] = true;
            } else if let Some(rest) = line.strip_prefix("POLY4 ") {
                declared.poly4 = parse_usize(rest, "POLY4")?;
                saw_counts[2] = true;
            } else if let Some(rest) = line.strip_prefix("POLY3 ") {
                declared.poly3 = parse_usize(rest, "POLY3")?;
                saw_counts[3] = true;
            } else if let Some(rest) = line.strip_prefix("FACE4 ") {
                declared.face4 = parse_usize(rest, "FACE4")?;
                saw_counts[4] = true;
            } else if !line.is_empty() {
                return Err(format!("unrecognized .ob header line '{line}'"));
            }
        }
        if !saw_counts.iter().all(|seen| *seen) {
            return Err("missing one of VTXS/OBJS/POLY4/POLY3/FACE4 headers".to_owned());
        }
        let section = |name: &str| -> Option<usize> {
            lines
                .iter()
                .enumerate()
                .skip(first + 1)
                .find(|(_, line)| **line == name)
                .map(|(index, _)| index)
        };
        let vtxs_at = section("VTXS").ok_or_else(|| "missing VTXS section".to_owned())?;
        let objs_at = section("OBJS").ok_or_else(|| "missing OBJS section".to_owned())?;
        let poly4_at = section("POLY4");
        let poly3_at = section("POLY3");
        let face4_at = section("FACE4");
        let all_sections = [Some(vtxs_at), Some(objs_at), poly4_at, poly3_at, face4_at];
        let next_section = |at: usize| -> usize {
            all_sections
                .iter()
                .flatten()
                .copied()
                .filter(|index| *index > at)
                .min()
                .unwrap_or(lines.len())
        };

        let mut vertices = Vec::new();
        for line in &lines[vtxs_at + 1..next_section(vtxs_at)] {
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if parts.len() != 3 {
                return Err(format!("VTXS line '{line}' must have 3 values"));
            }
            vertices.push(ObVertex {
                x: parse_f32(parts[0], "VTXS x")?,
                y: parse_f32(parts[1], "VTXS y")?,
                z: parse_f32(parts[2], "VTXS z")?,
            });
        }
        if vertices.len() != declared.vtxs {
            return Err(format!(
                "VTXS declares {} vertices but {} were found",
                declared.vtxs,
                vertices.len()
            ));
        }

        let mut objects = Vec::new();
        for line in &lines[objs_at + 1..next_section(objs_at)] {
            if line.is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if parts.len() < 3 {
                return Err(format!("OBJS line '{line}' must have at least 3 values"));
            }
            let mut fields = [0u32; 5];
            for (slot, part) in parts.iter().skip(3).take(5).enumerate() {
                fields[slot] = part
                    .parse::<u32>()
                    .map_err(|_| format!("invalid OBJS value '{part}'"))?;
            }
            objects.push(ObObjectDef {
                vertex_count: parse_u32(parts[0], "OBJS vertex_count")?,
                poly_count: parse_u32(parts[1], "OBJS poly_count")?,
                vertex_offset: parse_u32(parts[2], "OBJS vertex_offset")?,
                fields,
            });
        }
        if objects.len() != declared.objs {
            return Err(format!(
                "OBJS declares {} objects but {} were found",
                declared.objs,
                objects.len()
            ));
        }

        let parse_faces = |kind: &str,
                           at: Option<usize>,
                           width: usize,
                           count: usize|
         -> Result<Vec<ObFace>, String> {
            let Some(at) = at else {
                if count == 0 {
                    return Ok(Vec::new());
                }
                return Err(format!("missing {kind} section"));
            };
            let mut faces = Vec::new();
            let mut block: Vec<&str> = lines[at + 1..next_section(at)]
                .iter()
                .copied()
                .filter(|line| !line.is_empty())
                .collect();
            let stride = 4;
            let mut index = 0usize;
            while index < block.len() {
                if index + stride > block.len() {
                    return Err(format!("{kind} face block is truncated"));
                }
                let indices_line = block[index];
                let uv_line = block[index + 1];
                let tpage_line = block[index + 2];
                let flags_line = block[index + 3];
                let indices: Vec<u16> = indices_line
                    .split(',')
                    .map(str::trim)
                    .map(|value| parse_u32(value, "face index").map(|v| v as u16))
                    .collect::<Result<_, _>>()?;
                let raw_uvs: Vec<f32> = uv_line
                    .split(',')
                    .map(str::trim)
                    .map(|value| parse_f32(value, "face uv"))
                    .collect::<Result<_, _>>()?;
                if indices.len() != width || raw_uvs.len() != width * 2 {
                    return Err(format!(
                        "{kind} face needs {width} indices and {} UV values, found {} and {}",
                        width * 2,
                        indices.len(),
                        raw_uvs.len()
                    ));
                }
                let tpage = parse_u32(tpage_line, "face tpage")? as u8;
                let flags = parse_u32(flags_line, "face flags")? as u8;
                // Planar UV layout `u0..un-1, v0..vn-1`.
                let mut uvs = Vec::with_capacity(width);
                for slot in 0..width {
                    uvs.push([raw_uvs[slot], raw_uvs[width + slot]]);
                }
                for &vertex in &indices {
                    if vertex as usize >= vertices.len() {
                        return Err(format!(
                            "{kind} face references vertex {vertex} out of {} vertices",
                            vertices.len()
                        ));
                    }
                }
                faces.push(ObFace {
                    indices,
                    uvs,
                    tpage,
                    flags,
                });
                index += stride;
            }
            if faces.len() != count {
                return Err(format!(
                    "{kind} declares {count} faces but {} were parsed",
                    faces.len()
                ));
            }
            block.clear();
            Ok(faces)
        };
        let poly4 = parse_faces("POLY4", poly4_at, 4, declared.poly4)?;
        let poly3 = parse_faces("POLY3", poly3_at, 3, declared.poly3)?;

        Ok(Self {
            path: path.to_path_buf(),
            vertices,
            objects,
            poly3,
            poly4,
            face4_count: declared.face4,
            declared,
        })
    }

    /// Load and parse one `.ob` file from disk.
    pub fn load(path: &Path) -> Result<Self, Render3dError> {
        let bytes = fs::read(path).map_err(|err| Render3dError::Io {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;
        let text = String::from_utf8_lossy(&bytes);
        Self::parse_text(path, &text).map_err(|message| Render3dError::InvalidData {
            path: path.to_path_buf(),
            message,
        })
    }

    /// Total number of renderable faces (`POLY3 + POLY4`).
    pub fn face_count(&self) -> usize {
        self.poly3.len() + self.poly4.len()
    }

    /// Triangle count after fan triangulation of all quads.
    pub fn triangle_count(&self) -> usize {
        self.poly3.len() + self.poly4.len() * 2
    }
}

fn parse_usize(value: &str, field: &str) -> Result<usize, String> {
    value
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("invalid {field} value '{value}'"))
}

fn parse_u32(value: &str, field: &str) -> Result<u32, String> {
    value
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid {field} value '{value}'"))
}

fn parse_f32(value: &str, field: &str) -> Result<f32, String> {
    let parsed = value
        .trim()
        .parse::<f32>()
        .map_err(|_| format!("invalid {field} value '{value}'"))?;
    if !parsed.is_finite() {
        return Err(format!("non-finite {field} value '{value}'"));
    }
    Ok(parsed)
}

/// Convert one `.ob` UV pixel coordinate (`0..=255`) to page-normalized UV
/// (`pixel / 256`, the original high-word `1/256` rule).
pub fn ob_uv_to_normalized(uv: [f32; 2]) -> [f32; 2] {
    [uv[0] / 256.0, uv[1] / 256.0]
}

/// Transform one local `.ob` vertex into world `(X, Y, Zheight)`.
pub fn transform_ob_vertex(vertex: ObVertex, placement: &ObjectPlacement) -> [f32; 3] {
    let (sin, cos) = placement.rotation.sin_cos();
    let x = vertex.x * placement.scale_x;
    let y = vertex.y * placement.scale_z;
    let z = vertex.z * placement.scale_y;
    [
        placement.x as f32 + y * sin + x * cos,
        placement.y as f32 + y * cos - x * sin,
        placement.height as f32 + z,
    ]
}

/// Options for building the level object pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectRenderOptions {
    pub width: u32,
    pub height: u32,
    pub shade: ShadeOptions,
    /// Keep only faces whose screen-space winding faces the camera. The
    /// shipped D3D7 state uses cull mode `NONE`, so this defaults to `false`.
    pub cull_backfaces: bool,
    /// Optional `model name -> .ob path` override (used by tests).
    pub model_paths: BTreeMap<String, PathBuf>,
}

impl Default for ObjectRenderOptions {
    fn default() -> Self {
        Self {
            width: 640,
            height: 480,
            shade: ShadeOptions::retail(),
            cull_backfaces: false,
            model_paths: BTreeMap::new(),
        }
    }
}

/// One batch of object triangles sharing a texture page.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectBatch {
    pub page: u8,
    pub filter: FilterMode,
    pub vertices: Vec<Vertex>,
}

/// Built object mesh ready for upload.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ObjectMesh {
    pub batches: Vec<ObjectBatch>,
    pub stats: ObjectRenderStats,
}

/// Object pass counters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ObjectRenderStats {
    pub models_loaded: usize,
    pub placements: usize,
    pub faces_considered: usize,
    pub triangles_emitted: usize,
    pub triangles_culled: usize,
    pub faces_skipped_clipped: usize,
    pub pages: Vec<u8>,
}

/// Load all models referenced by `placements`, using `level_dir` for files.
pub fn load_models(
    level_dir: &Path,
    placements: &[ObjectPlacement],
    overrides: &BTreeMap<String, PathBuf>,
) -> Result<BTreeMap<String, ObModel>, Render3dError> {
    let mut cache = BTreeMap::new();
    for placement in placements {
        if cache.contains_key(&placement.model) {
            continue;
        }
        let path = overrides
            .get(&placement.model)
            .cloned()
            .unwrap_or_else(|| level_dir.join(&placement.model));
        let model = ObModel::load(&path)?;
        cache.insert(placement.model.clone(), model);
    }
    Ok(cache)
}

/// Signed screen-space winding test (positive = back-facing when culling).
pub fn face_screen_area(v0: [f32; 2], v1: [f32; 2], v2: [f32; 2]) -> f32 {
    (v1[0] - v0[0]) * (v2[1] - v0[1]) - (v2[0] - v0[0]) * (v1[1] - v0[1])
}

/// Build the object triangle batches for all `world.objects()` placements.
pub fn build_objects(
    world: &WorldMap,
    camera: Camera,
    options: &ObjectRenderOptions,
) -> Result<ObjectMesh, Render3dError> {
    let placements = world.objects();
    let models = load_models(world.level_dir(), placements, &options.model_paths)?;
    Ok(build_objects_with_models(world, camera, &models, options))
}

/// Build the object pass with an explicit model cache.
pub fn build_objects_with_models(
    world: &WorldMap,
    camera: Camera,
    models: &BTreeMap<String, ObModel>,
    options: &ObjectRenderOptions,
) -> ObjectMesh {
    build_objects_with_placements(world, camera, models, world.objects(), options)
}

/// Build the object pass with an explicit model cache and placement list.
///
/// This is the additive form used by presentation state (doors, carts, and
/// swaps) to move or replace object placements without changing the default
/// `world.objects()` pass.
pub fn build_objects_with_placements(
    world: &WorldMap,
    camera: Camera,
    models: &BTreeMap<String, ObModel>,
    placements: &[ObjectPlacement],
    options: &ObjectRenderOptions,
) -> ObjectMesh {
    let camera = camera.rotated();
    let projection = Projection::new(
        camera,
        ScreenMapping::for_size(options.width, options.height),
    );
    let mut stats = ObjectRenderStats {
        models_loaded: models.len(),
        ..ObjectRenderStats::default()
    };
    // Collect triangles per page with their sort depth (average w).
    let mut by_page: BTreeMap<u8, Vec<(f32, [Vertex; 3])>> = BTreeMap::new();
    let fade = options.shade.enabled && options.shade.fade;

    for placement in placements {
        let Some(model) = models.get(&placement.model) else {
            continue;
        };
        stats.placements += 1;
        let world_vertices: Vec<Option<([f32; 3], super::camera::ProjectedPoint)>> = model
            .vertices
            .iter()
            .map(|vertex| {
                let world = transform_ob_vertex(*vertex, placement);
                projection
                    .project(world[0], world[1], world[2])
                    .map(|point| (world, point))
            })
            .collect();
        for face in model.poly3.iter().chain(model.poly4.iter()) {
            stats.faces_considered += 1;
            let triangle_indices: Vec<[usize; 3]> = if face.indices.len() == 3 {
                vec![[0, 1, 2]]
            } else {
                vec![[0, 1, 2], [0, 2, 3]]
            };
            for tri in triangle_indices {
                let mut projected = [None; 3];
                let mut clip_miss = false;
                for (slot, &local) in tri.iter().enumerate() {
                    let index = face.indices[local] as usize;
                    match world_vertices.get(index).copied().flatten() {
                        Some(value) => projected[slot] = Some(value),
                        None => {
                            clip_miss = true;
                            break;
                        }
                    }
                }
                if clip_miss {
                    stats.faces_skipped_clipped += 1;
                    continue;
                }
                let p = [
                    projected[0].expect("checked").1,
                    projected[1].expect("checked").1,
                    projected[2].expect("checked").1,
                ];
                if options.cull_backfaces
                    && face_screen_area([p[0].sx, p[0].sy], [p[1].sx, p[1].sy], [p[2].sx, p[2].sy])
                        >= 0.0
                {
                    stats.triangles_culled += 1;
                    continue;
                }
                let avg_w = (p[0].w + p[1].w + p[2].w) / 3.0;
                let mut vertices = [Vertex::new(0.0, 0.0, 0.0, 0.0, 0.0, Color::WHITE); 3];
                for (slot, &local) in tri.iter().enumerate() {
                    let (world_pos, point) = projected[slot].expect("checked");
                    let uv = ob_uv_to_normalized(face.uvs[local]);
                    // Object shade: cell lighting at the placement cell with
                    // distance fade from the camera target.
                    let cell = world.cell_at(placement.x, placement.y);
                    let raw = cell.map_or(0u8, |cell| cell.lighting);
                    let dist = fade_distance(camera, world_pos[0], world_pos[1]);
                    let signed = signed_faded_shade(raw, dist, fade);
                    let color = shade_color(signed, options.shade);
                    vertices[slot] = Vertex::new(
                        point.sx,
                        point.sy,
                        clamp_depth(point.w * Z_SCALE),
                        uv[0],
                        uv[1],
                        color,
                    );
                }
                by_page
                    .entry(face.tpage)
                    .or_default()
                    .push((avg_w, vertices));
                stats.triangles_emitted += 1;
            }
        }
    }

    // Bucket-2 order table sorts by depth; with a z-buffer we still emit far
    // triangles first (descending average w) for deterministic blending.
    let mut batches = Vec::with_capacity(by_page.len());
    for (page, mut tris) in by_page {
        tris.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut vertices = Vec::with_capacity(tris.len() * 3);
        for (_, tri) in tris {
            vertices.extend_from_slice(&tri);
        }
        batches.push(ObjectBatch {
            page,
            // Reference `.ob` crops match nearest sampling more closely than
            // the nominal bucket-2 linear state; exposed for calibration.
            filter: FilterMode::Nearest,
            vertices,
        });
    }
    stats.pages = batches.iter().map(|batch| batch.page).collect();
    ObjectMesh { batches, stats }
}

/// Draw a built object mesh through the renderer and texture cache.
pub fn draw_object_mesh(
    renderer: &mut Renderer,
    data_root: &Path,
    mesh: &ObjectMesh,
    cache: &mut TextureCache,
) -> Result<(), Render3dError> {
    for batch in &mesh.batches {
        let texture = cache.upload_page(renderer, data_root, batch.page)?;
        if batch.vertices.is_empty() {
            continue;
        }
        let triangles =
            TriangleBatch::new(Some(texture), batch.vertices.clone()).with_filter(batch.filter);
        // Palette index 0 is transparent on object/sprite pages such as
        // chain fences, trees, and building cutouts.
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

/// Convenience: winding helper re-exported for symmetry with terrain culling.
pub fn face_winding_culled(v0: [f32; 2], v1: [f32; 2], v2: [f32; 2]) -> bool {
    winding_culled(v0, v1, v2)
}
