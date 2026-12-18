//! World rendering bridge for the Phase 3 [`Renderer`].
//!
//! The renderer never reads map files. Callers load [`WorldTilePages`] from a
//! level folder, upload them with [`WorldRenderResources::upload`], and pass a
//! [`WorldSnapshot`] plus the resources to [`draw_world_snapshot`].
//!
//! Projection is orthographic top-down fitted to the output frame. Textured
//! cells use the map cell UVs and the level `b16s.b16` page selected by the
//! cell `tpage`. Missing or out-of-range pages and missing resources fall back
//! to deterministic color-coded cells derived from `tpage`, room byte, height,
//! lighting, and `.spt` presence. Cells with `cell_flags` bit `0x08` are
//! hidden and skipped. NWOBJ placements, `.dat` object placements, area
//! outlines, and the player start are drawn as simple markers.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::data::b16::{RawPage, parse_container};
use crate::renderer::{
    Color, FilterMode, Renderer, RendererError, TextureId, TriangleBatch, Vertex,
};

use super::error::WorldError;
use super::hed::find_file_ci;
use super::map::{SnapshotCell, WorldMap, WorldSnapshot};

/// Decoded texture pages for one level, concatenated across sibling `b16s.b16`
/// containers in sorted folder-name order.
#[derive(Debug, Clone)]
pub struct WorldTilePages {
    pub level_dir: PathBuf,
    pub sources: Vec<PathBuf>,
    pub pages: Vec<RawPage>,
}

impl WorldTilePages {
    /// No pages; rendering uses the deterministic color-coded tile style.
    pub fn empty(level_dir: impl Into<PathBuf>) -> Self {
        Self {
            level_dir: level_dir.into(),
            sources: Vec::new(),
            pages: Vec::new(),
        }
    }

    /// Build from already-decoded pages.
    pub fn from_pages(level_dir: impl Into<PathBuf>, pages: Vec<RawPage>) -> Self {
        Self {
            level_dir: level_dir.into(),
            sources: Vec::new(),
            pages,
        }
    }

    /// Load the pages for a loaded world's level folder.
    pub fn load_for_world(world: &WorldMap) -> Result<Self, WorldError> {
        Self::load_level_dir(world.level_dir())
    }

    /// Load `b16s.b16` containers from immediate subfolders of `level_dir`
    /// (and from `level_dir` itself when present). Folders are processed in
    /// case-insensitive name order.
    pub fn load_level_dir(level_dir: &Path) -> Result<Self, WorldError> {
        let mut containers: Vec<PathBuf> = Vec::new();
        if let Some(own) = find_file_ci(level_dir, "b16s.b16") {
            containers.push(own);
        }
        let entries = match fs::read_dir(level_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(WorldError::missing(level_dir));
            }
            Err(err) => {
                return Err(WorldError::io(
                    level_dir,
                    format!("cannot read level directory: {err}"),
                ));
            }
        };
        let mut subdirs: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_dir())
            .collect();
        subdirs.sort_by(|a, b| {
            let a_name = a
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let b_name = b
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            a_name.cmp(&b_name).then_with(|| a.cmp(b))
        });
        for subdir in subdirs {
            if let Some(path) = find_file_ci(&subdir, "b16s.b16") {
                containers.push(path);
            }
        }

        let mut pages = Vec::new();
        let mut sources = Vec::new();
        for path in containers {
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                Err(err) => {
                    return Err(WorldError::io(
                        &path,
                        format!("cannot read b16 container: {err}"),
                    ));
                }
            };
            let view = parse_container(&bytes).map_err(|message| WorldError::InvalidTexture {
                path: path.clone(),
                message,
            })?;
            for index in 0..view.page_count() {
                let page =
                    view.decode_page(index)
                        .map_err(|message| WorldError::InvalidTexture {
                            path: path.clone(),
                            message: format!("page {index}: {message}"),
                        })?;
                pages.push(page);
            }
            sources.push(path);
        }
        Ok(Self {
            level_dir: level_dir.to_path_buf(),
            sources,
            pages,
        })
    }

    /// Number of decoded pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }
}

/// Uploaded GPU textures for [`WorldTilePages`].
pub struct WorldRenderResources {
    page_textures: Vec<TextureId>,
}

impl WorldRenderResources {
    /// Upload every page. On failure, already-created textures are released.
    pub fn upload(renderer: &mut Renderer, pages: &WorldTilePages) -> Result<Self, RendererError> {
        let mut page_textures = Vec::with_capacity(pages.pages.len());
        for page in &pages.pages {
            match renderer.upload_b16_page(page) {
                Ok(id) => page_textures.push(id),
                Err(err) => {
                    for id in page_textures {
                        let _ = renderer.release_texture(id);
                    }
                    return Err(err);
                }
            }
        }
        Ok(Self { page_textures })
    }

    /// Number of uploaded page textures.
    pub fn page_count(&self) -> usize {
        self.page_textures.len()
    }

    /// Release all uploaded page textures.
    pub fn release(&mut self, renderer: &mut Renderer) {
        for id in self.page_textures.drain(..) {
            let _ = renderer.release_texture(id);
        }
    }
}

/// Fitted orthographic top-down view of a map snapshot in frame pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldView {
    pub origin_x: f32,
    pub origin_y: f32,
    /// Pixels per map cell.
    pub scale: f32,
}

impl WorldView {
    /// Fit `snapshot` into a `frame_width x frame_height` frame.
    pub fn fit(snapshot: &WorldSnapshot, frame_width: f32, frame_height: f32) -> Self {
        let map_w = snapshot.width.max(1) as f32;
        let map_h = snapshot.height.max(1) as f32;
        let scale = (frame_width / map_w).min(frame_height / map_h);
        let origin_x = (frame_width - map_w * scale) * 0.5;
        let origin_y = (frame_height - map_h * scale) * 0.5;
        Self {
            origin_x,
            origin_y,
            scale,
        }
    }

    /// Convert world units into frame pixels.
    pub fn world_to_frame(&self, world_x: f32, world_y: f32) -> (f32, f32) {
        (
            self.origin_x + (world_x / 256.0) * self.scale,
            self.origin_y + (world_y / 256.0) * self.scale,
        )
    }
}

/// Draw a world snapshot using world-space triangles and simple markers.
pub fn draw_world_snapshot(
    renderer: &mut Renderer,
    snapshot: &WorldSnapshot,
    resources: Option<&WorldRenderResources>,
) -> Result<(), RendererError> {
    let (frame_width, frame_height) = renderer.output_size();
    let view = WorldView::fit(snapshot, frame_width as f32, frame_height as f32);
    draw_world_snapshot_view(renderer, snapshot, resources, view)
}

/// Draw a world snapshot with an explicit camera view. The view maps 24.8
/// world units to output-frame pixels and lets callers follow a player.
pub fn draw_world_snapshot_view(
    renderer: &mut Renderer,
    snapshot: &WorldSnapshot,
    resources: Option<&WorldRenderResources>,
    view: WorldView,
) -> Result<(), RendererError> {
    let has_textures = resources.is_some_and(|res| res.page_count() > 0);

    let (min_height, max_height) = snapshot
        .cells
        .iter()
        .filter(|cell| !cell.is_hidden())
        .fold((i32::MAX, i32::MIN), |(lo, hi), cell| {
            (lo.min(cell.height), hi.max(cell.height))
        });
    let (min_height, max_height) = if min_height == i32::MAX {
        (0, 0)
    } else {
        (min_height, max_height)
    };

    let mut textured_batches: BTreeMap<u8, Vec<Vertex>> = BTreeMap::new();
    let mut solid_cells: Vec<Vertex> = Vec::new();

    for cell in &snapshot.cells {
        if cell.is_hidden() {
            continue;
        }
        let x0 = view.origin_x + cell.x as f32 * view.scale;
        let y0 = view.origin_y + cell.y as f32 * view.scale;
        let x1 = x0 + view.scale;
        let y1 = y0 + view.scale;
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];

        let page_texture = if has_textures {
            resources.and_then(|res| res.page_textures.get(cell.tpage as usize).copied())
        } else {
            None
        };

        if page_texture.is_some() {
            let uv = cell.corner_uv();
            let color = cell_tint(cell);
            let batch = textured_batches.entry(cell.tpage).or_default();
            for &(a, b, c) in &[(0usize, 1usize, 2usize), (0, 2, 3)] {
                for &corner in &[a, b, c] {
                    batch.push(Vertex::new(
                        corners[corner].0,
                        corners[corner].1,
                        0.5,
                        uv[corner][0],
                        uv[corner][1],
                        color,
                    ));
                }
            }
        } else {
            let color = fallback_cell_color(cell, min_height, max_height);
            for &(a, b, c) in &[(0usize, 1usize, 2usize), (0, 2, 3)] {
                for &corner in &[a, b, c] {
                    solid_cells.push(Vertex::new(
                        corners[corner].0,
                        corners[corner].1,
                        0.5,
                        0.0,
                        0.0,
                        color,
                    ));
                }
            }
        }
    }

    if has_textures {
        if let Some(resources) = resources {
            for (tpage, vertices) in textured_batches {
                if let Some(texture) = resources.page_textures.get(tpage as usize).copied() {
                    renderer.draw_world_triangles(
                        &TriangleBatch::new(Some(texture), vertices)
                            .with_filter(FilterMode::Nearest),
                    )?;
                }
            }
        }
    }
    if !solid_cells.is_empty() {
        renderer.draw_world_triangles(&TriangleBatch::new(None, solid_cells))?;
    }

    let markers = build_markers(snapshot, &view);
    if !markers.is_empty() {
        renderer.draw_world_triangles(&TriangleBatch::new(None, markers))?;
    }
    Ok(())
}

fn cell_tint(cell: &SnapshotCell) -> Color {
    let [r, g, b] = room_palette(cell.room);
    let light = 0.65 + 0.35 * (cell.lighting as f32 / 248.0);
    let mut shade = light;
    if cell.has_spt {
        shade = (shade + 0.05).min(1.0);
    }
    Color::rgb(
        (r as f32 * shade) as u8,
        (g as f32 * shade) as u8,
        (b as f32 * shade) as u8,
    )
}

fn fallback_cell_color(cell: &SnapshotCell, min_height: i32, max_height: i32) -> Color {
    const PALETTE: [[u8; 3]; 12] = [
        [96, 132, 96],
        [124, 112, 82],
        [92, 112, 132],
        [118, 126, 94],
        [134, 104, 88],
        [106, 116, 120],
        [110, 128, 78],
        [128, 118, 106],
        [82, 118, 112],
        [122, 100, 122],
        [112, 132, 110],
        [96, 104, 88],
    ];
    let base = PALETTE[(cell.tpage as usize) % PALETTE.len()];
    let room = room_palette(cell.room);
    let height_factor = if max_height > min_height {
        0.55 + 0.45 * ((cell.height - min_height) as f32 / (max_height - min_height) as f32)
    } else {
        0.8
    };
    let light_factor = 0.65 + 0.35 * (cell.lighting as f32 / 248.0);
    let spt_factor = if cell.has_spt { 1.12 } else { 1.0 };
    let factor = height_factor * light_factor * spt_factor;
    let mix = |a: u8, b: u8| -> u8 {
        (((a as f32 * 0.5 + b as f32 * 0.5) * factor).clamp(0.0, 255.0)) as u8
    };
    Color::rgb(
        mix(base[0], room[0]),
        mix(base[1], room[1]),
        mix(base[2], room[2]),
    )
}

fn room_palette(room: u8) -> [u8; 3] {
    match room {
        0 => [255, 255, 255],
        1 => [205, 222, 255],
        2 => [220, 255, 220],
        3 => [255, 236, 210],
        4 => [236, 220, 255],
        5 => [220, 246, 255],
        _ => [240, 240, 240],
    }
}

fn build_markers(snapshot: &WorldSnapshot, view: &WorldView) -> Vec<Vertex> {
    let mut vertices = Vec::new();

    // Faint area outlines.
    for area in &snapshot.areas {
        for rect in &area.rectangles {
            if rect.x2 <= rect.x1 || rect.y2 <= rect.y1 {
                continue;
            }
            let (x0, y0) = view.world_to_frame(rect.x1 as f32, rect.y1 as f32);
            let (x1, y1) = view.world_to_frame(rect.x2 as f32, rect.y2 as f32);
            let color = Color::rgba(80, 220, 255, 110);
            let thickness = 0.75f32;
            push_rect(&mut vertices, x0, y0, x1, y0 + thickness, 0.2, color);
            push_rect(&mut vertices, x0, y1 - thickness, x1, y1, 0.2, color);
            push_rect(&mut vertices, x0, y0, x0 + thickness, y1, 0.2, color);
            push_rect(&mut vertices, x1 - thickness, y0, x1, y1, 0.2, color);
        }
    }

    // `.dat` object placements as green markers.
    let object_half = (view.scale * 0.22).clamp(1.0, 2.5);
    for object in &snapshot.object_placements {
        let (cx, cy) = view.world_to_frame(object.x as f32, object.y as f32);
        push_square(
            &mut vertices,
            cx,
            cy,
            object_half,
            0.15,
            Color::rgba(70, 230, 140, 220),
        );
    }

    // NWOBJ placements as bright markers: gold waits for Reveal, red spawns
    // at level script load.
    let placement_half = (view.scale * 0.32).clamp(1.5, 4.0);
    for placement in &snapshot.placements {
        let (cx, cy) = view.world_to_frame(placement.x as f32, placement.y as f32);
        let color = if placement.initial_reveal {
            Color::rgba(255, 90, 70, 255)
        } else {
            Color::rgba(255, 215, 40, 255)
        };
        push_square(&mut vertices, cx, cy, placement_half, 0.1, color);
    }

    // Player start as a white cross.
    if let Some(start) = &snapshot.player_start {
        let (cx, cy) = view.world_to_frame(start.x as f32, start.y as f32);
        let half = (view.scale * 0.7).clamp(3.0, 7.0);
        let color = Color::WHITE;
        push_square(&mut vertices, cx, cy, half, 0.05, color);
        push_square(
            &mut vertices,
            cx,
            cy,
            half * 2.0,
            0.06,
            Color::rgba(20, 20, 20, 160),
        );
        push_square(&mut vertices, cx, cy, half, 0.04, color);
    }

    vertices
}

fn push_square(vertices: &mut Vec<Vertex>, cx: f32, cy: f32, half: f32, z: f32, color: Color) {
    push_rect(
        vertices,
        cx - half,
        cy - half,
        cx + half,
        cy + half,
        z,
        color,
    );
}

fn push_rect(vertices: &mut Vec<Vertex>, x0: f32, y0: f32, x1: f32, y1: f32, z: f32, color: Color) {
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    for &(a, b, c) in &[(0usize, 1usize, 2usize), (0, 2, 3)] {
        for &corner in &[a, b, c] {
            vertices.push(Vertex::new(
                corners[corner].0,
                corners[corner].1,
                z,
                0.0,
                0.0,
                color,
            ));
        }
    }
}
