//! `.ty7` character sprite parts, profile loading, frame selection, and
//! billboard rendering.
//!
//! The `.ty7` text format (`0x00595b00` / `0x00595f20`) is:
//!
//! ```text
//! renders=<count>
//! flags=<hex>
//! repeated <count> times:
//!   rotation=<f32>
//!   elevation=<f32>
//!   tpage=<slot>
//!   u,v=<u0,v0,u1,v1,u2,v2,u3,v3>
//!   originalu,originalv=<8 ints>
//!   ratio=<f32>
//! ```
//!
//! Each record is one pre-rendered billboard view of one body part at a
//! discrete `(rotation, elevation)` pair. The page texel region is the
//! bounding box of the four `u,v` corners (`pixel / 256` normalized, matching
//! the original high-word `1/256` rule). Character page slots are the
//! `ER1`/`ER2` `b16s.b16` container pages (`34..=50` for `ER1`).
//!
//! Profile assembly follows the verified `.ty7` pipeline in
//! `docs/notes/character-rendering-research.md`: profile directory loading,
//! `proportions.dat`/`scaling.dat` parsing, world-space skeleton endpoints,
//! nearest `(rotation, elevation)` frame selection, and depth-tested part
//! quads. `.ty7` files contain view sprites, not clips, so animation comes
//! from the deterministic skeleton pose model driven by the session
//! `ActorAnimationSnapshot` (idle, walk, run, attack, hurt, death, capture).
//! Remaining work: `.ty9` skirt/wing meshes and exact AI point-buffer decode.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, FilterMode, Rect, Renderer,
    TextureId, TriangleBatch, Vertex,
};

use super::Render3dError;
use super::camera::{Camera, NEAR_W, Projection, Z_SCALE};
use super::pages::decode_b16_page_rgba;
use super::terrain::clamp_depth;

/// Original `.ty7` frame-selection constant `PI_CONST` (`0x03676df0`).
pub const PI_CONST: f32 = 3.1412598;
/// Default sprite tint retained from the wave-2 placeholder path.
pub const CHARACTER_SPRITE_TINT: Color = Color::rgb(200, 185, 170);
/// Required world draw state for character triangles: depth-tested and
/// depth-writing with straight-alpha blending and 1-bit alpha cutout.
pub const CHARACTER_SPRITE_DRAW_STATE: DrawState = DrawState::new(
    BlendState::STRAIGHT_ALPHA,
    CompareFunction::LessEqual,
    true,
    AlphaTest::GREATER_ZERO,
);

/// One parsed `.ty7` render record.
#[derive(Debug, Clone, PartialEq)]
pub struct Ty7Record {
    pub rotation: f32,
    pub elevation: f32,
    /// Texture slot (`tpage=`).
    pub tpage: u32,
    /// Four UV corners in page pixels (`[u, v]` pairs from `u,v=`).
    pub uv_corners: [[f32; 2]; 4],
    /// Original pre-scaled corner pixels (`originalu,originalv=`).
    pub original_corners: [[f32; 2]; 4],
    /// Scale ratio (`ratio=`).
    pub ratio: f32,
    /// Local part-space quad corners `(cx, cy)` from `FUN_005952640`. Values
    /// are multipliers of the part bone length `|D|`.
    pub local_corners: [[f32; 2]; 4],
}

impl Ty7Record {
    /// Page-normalized bounding-box UV rectangle of the record's sprite
    /// (`pixel / 256`; the original high-word `1/256` conversion).
    pub fn uv_rect(&self) -> crate::renderer::UvRect {
        let mut min_u = f32::INFINITY;
        let mut min_v = f32::INFINITY;
        let mut max_u = f32::NEG_INFINITY;
        let mut max_v = f32::NEG_INFINITY;
        for [u, v] in self.uv_corners {
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        let clamp = |value: f32| value.clamp(0.0, 256.0) / 256.0;
        crate::renderer::UvRect::new(clamp(min_u), clamp(min_v), clamp(max_u), clamp(max_v))
    }

    /// Four normalized `(u, v)` texture corners paired with the record's local
    /// corners (`pixel / 256`; do not stretch trimmed rects).
    pub fn normalized_uv_corners(&self) -> [[f32; 2]; 4] {
        let mut uv = [[0.0f32; 2]; 4];
        for (index, corner) in self.uv_corners.iter().enumerate() {
            uv[index] = [corner[0] / 256.0, corner[1] / 256.0];
        }
        uv
    }

    /// Projected source aspect ratio (`width / height`) from the UV bbox.
    pub fn source_aspect(&self) -> f32 {
        let rect = self.uv_rect();
        let w = (rect.u1 - rect.u0) * 256.0;
        let h = (rect.v1 - rect.v0) * 256.0;
        if h <= 0.0 { 1.0 } else { w / h }
    }
}

/// Compute `.ty7` local quad corners from the record's page UV corners, the
/// original virtual-square corners, and `ratio`.
///
/// Implements the section 2.4 affine formula from
/// `docs/notes/character-rendering-research.md`:
///
/// ```text
/// P = O0 + a * (O1 - O0) + b * (O3 - O0)
/// cx = ratio * (0.99 * a - 0.495)
/// cy = ratio * (0.495 - 0.99 * b)
/// ```
pub fn compute_local_corners(
    uv_corners: [[f32; 2]; 4],
    original_corners: [[f32; 2]; 4],
    ratio: f32,
) -> [[f32; 2]; 4] {
    let mut out = [[0.0f32; 2]; 4];
    if !ratio.is_finite() {
        return out;
    }
    let o0 = original_corners[0];
    let e1 = [
        original_corners[1][0] - o0[0],
        original_corners[1][1] - o0[1],
    ];
    let e2 = [
        original_corners[3][0] - o0[0],
        original_corners[3][1] - o0[1],
    ];
    let det = e1[0] * e2[1] - e1[1] * e2[0];
    for (index, uv) in uv_corners.iter().enumerate() {
        let dx = uv[0] - o0[0];
        let dy = uv[1] - o0[1];
        let (a, b) = if det.abs() > 1e-8 {
            (
                (dx * e2[1] - dy * e2[0]) / det,
                (e1[0] * dy - e1[1] * dx) / det,
            )
        } else {
            // Degenerate original square: use its bounding extent so parsing
            // still yields deterministic local corners.
            let span_x = original_corners
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[0]), hi.max(p[0]))
                });
            let span_y = original_corners
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[1]), hi.max(p[1]))
                });
            let sx = span_x.1 - span_x.0;
            let sy = span_y.1 - span_y.0;
            (
                if sx.abs() > 1e-8 {
                    (uv[0] - span_x.0) / sx
                } else {
                    0.5
                },
                if sy.abs() > 1e-8 {
                    (uv[1] - span_y.0) / sy
                } else {
                    0.5
                },
            )
        };
        let cx = ratio * (0.99 * a - 0.495);
        let cy = ratio * (0.495 - 0.99 * b);
        out[index] = [
            if cx.is_finite() { cx } else { 0.0 },
            if cy.is_finite() { cy } else { 0.0 },
        ];
    }
    out
}

/// One parsed `.ty7` part file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ty7Part {
    pub path: PathBuf,
    pub declared_renders: usize,
    pub flags: u32,
    pub records: Vec<Ty7Record>,
}

impl Ty7Part {
    /// Parse `.ty7` text.
    pub fn parse_text(path: &Path, text: &str) -> Result<Self, String> {
        let mut declared_renders = None;
        let mut flags = 0u32;
        let mut records: Vec<Ty7Record> = Vec::new();
        let mut current: Option<PartialRecord> = None;
        for (line_number, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("line {}: expected key=value", line_number + 1));
            };
            let key = key.trim();
            let value = value.trim();
            match key {
                "renders" => {
                    declared_renders = Some(
                        value
                            .parse::<usize>()
                            .map_err(|_| format!("invalid renders value '{value}'"))?,
                    );
                }
                "flags" => {
                    flags = u32::from_str_radix(value, 16)
                        .map_err(|_| format!("invalid flags value '{value}'"))?;
                }
                "rotation" => {
                    current = Some(PartialRecord {
                        rotation: parse_f32(value, "rotation")?,
                        ..PartialRecord::default()
                    });
                }
                "elevation" => {
                    current.get_or_insert_with(PartialRecord::default).elevation =
                        parse_f32(value, "elevation")?;
                }
                "tpage" => {
                    current.get_or_insert_with(PartialRecord::default).tpage = value
                        .parse::<u32>()
                        .map_err(|_| format!("invalid tpage value '{value}'"))?;
                }
                "u,v" => {
                    let values = parse_f32_list(value, 8, "u,v")?;
                    let mut corners = [[0.0f32; 2]; 4];
                    for (index, corner) in corners.iter_mut().enumerate() {
                        corner[0] = values[index * 2];
                        corner[1] = values[index * 2 + 1];
                    }
                    current
                        .get_or_insert_with(PartialRecord::default)
                        .uv_corners = Some(corners);
                }
                "originalu,originalv" => {
                    let values = parse_f32_list(value, 8, "originalu,originalv")?;
                    let mut corners = [[0.0f32; 2]; 4];
                    for (index, corner) in corners.iter_mut().enumerate() {
                        corner[0] = values[index * 2];
                        corner[1] = values[index * 2 + 1];
                    }
                    current
                        .get_or_insert_with(PartialRecord::default)
                        .original_corners = Some(corners);
                }
                "ratio" => {
                    let part = current.get_or_insert_with(PartialRecord::default);
                    part.ratio = parse_f32(value, "ratio")?;
                    let completed = part.clone();
                    let uv_corners = completed
                        .uv_corners
                        .ok_or_else(|| "record is missing u,v".to_owned())?;
                    let original_corners = completed.original_corners.unwrap_or([[0.0; 2]; 4]);
                    let local_corners =
                        compute_local_corners(uv_corners, original_corners, completed.ratio);
                    records.push(Ty7Record {
                        rotation: completed.rotation,
                        elevation: completed.elevation,
                        tpage: completed.tpage,
                        uv_corners,
                        original_corners,
                        ratio: completed.ratio,
                        local_corners,
                    });
                    current = None;
                }
                _ => {
                    // Unknown keys are ignored for forward compatibility.
                }
            }
        }
        if let Some(part) = current {
            return Err(format!(
                "incomplete record at end of file (rotation={})",
                part.rotation
            ));
        }
        let declared = declared_renders.unwrap_or(records.len());
        if declared != records.len() {
            return Err(format!(
                "renders declares {declared} records but {} were parsed",
                records.len()
            ));
        }
        Ok(Self {
            path: path.to_path_buf(),
            declared_renders: declared,
            flags,
            records,
        })
    }

    /// Load a `.ty7` file from disk.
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

    /// Pick the record whose `(rotation, elevation)` is nearest to the
    /// requested angles. Rotation wraps modulo `2 * PI`; elevation is compared
    /// directly. Returns `None` for an empty part.
    pub fn select_frame(&self, rotation: f32, elevation: f32) -> Option<(usize, &Ty7Record)> {
        let two_pi = std::f32::consts::TAU;
        let mut best: Option<(usize, f32)> = None;
        for (index, record) in self.records.iter().enumerate() {
            let mut dr = (record.rotation - rotation).rem_euclid(two_pi);
            if dr > std::f32::consts::PI {
                dr = two_pi - dr;
            }
            let de = record.elevation - elevation;
            let distance = dr * dr + de * de;
            if best.map_or(true, |(_, best_distance)| distance < best_distance) {
                best = Some((index, distance));
            }
        }
        best.map(|(index, _)| (index, &self.records[index]))
    }
}

#[derive(Debug, Clone, Default)]
struct PartialRecord {
    rotation: f32,
    elevation: f32,
    tpage: u32,
    uv_corners: Option<[[f32; 2]; 4]>,
    original_corners: Option<[[f32; 2]; 4]>,
    ratio: f32,
}

fn parse_f32(value: &str, field: &str) -> Result<f32, String> {
    let parsed = value
        .parse::<f32>()
        .map_err(|_| format!("invalid {field} value '{value}'"))?;
    if !parsed.is_finite() {
        return Err(format!("non-finite {field} value '{value}'"));
    }
    Ok(parsed)
}

fn parse_f32_list(value: &str, count: usize, field: &str) -> Result<Vec<f32>, String> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.len() != count {
        return Err(format!(
            "{field} expects {count} values, found {}",
            parts.len()
        ));
    }
    parts
        .into_iter()
        .map(|part| parse_f32(part, field))
        .collect()
}

/// One proportion/scaling table entry (`<value> <name>` or `<a> <b> <name>`).
#[derive(Debug, Clone, PartialEq)]
pub struct PartParameter {
    pub name: String,
    pub values: Vec<f32>,
}

/// Parsed character profile directory.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CharacterProfile {
    pub dir: PathBuf,
    pub parts: BTreeMap<String, Ty7Part>,
    pub proportions: Vec<PartParameter>,
    pub scaling: Vec<PartParameter>,
}

impl CharacterProfile {
    /// Load a profile directory (`HEAD.ty7`, `BODY.ty7`, arm/leg parts,
    /// `proportions.dat`, `scaling.dat`). Part file lookup is
    /// case-insensitive on case-sensitive file systems.
    pub fn load(dir: &Path) -> Result<Self, Render3dError> {
        let mut parts = BTreeMap::new();
        let read = fs::read_dir(dir).map_err(|err| Render3dError::Io {
            path: dir.to_path_buf(),
            message: err.to_string(),
        })?;
        for entry in read.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ty7"))
            {
                let stem = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                parts.insert(stem, Ty7Part::load(&path)?);
            }
        }
        let proportions = load_parameter_file(&dir.join("proportions.dat"))?;
        let scaling = load_parameter_file(&dir.join("scaling.dat"))?;
        Ok(Self {
            dir: dir.to_path_buf(),
            parts,
            proportions,
            scaling,
        })
    }

    /// Look up a part by case-insensitive name (`head`, `body`, `larm`, ...).
    pub fn part(&self, name: &str) -> Option<&Ty7Part> {
        self.parts.get(&name.to_ascii_lowercase())
    }

    /// Look up one parameter's first value.
    pub fn parameter(&self, table: &[PartParameter], name: &str) -> Option<f32> {
        table
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
            .and_then(|entry| entry.values.first().copied())
    }

    /// Per-part `(length_scale, anchor_fraction)` from `scaling.dat`.
    ///
    /// The original loader stores the first float at `part+0x2c` (bone length
    /// scale) and the second float at `part+0x28` (anchor fraction along
    /// `P3 -> P2`). Defaults are `(1.0, 0.5)`. Non-finite or missing values
    /// fall back independently.
    pub fn part_scaling(&self, part_name: &str) -> (f32, f32) {
        let entry = self
            .scaling
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(part_name));
        let scale = entry
            .and_then(|entry| entry.values.first().copied())
            .filter(|value| value.is_finite())
            .unwrap_or(1.0);
        let anchor = entry
            .and_then(|entry| entry.values.get(1).copied())
            .filter(|value| value.is_finite())
            .unwrap_or(0.5);
        (scale, anchor)
    }
}

fn load_parameter_file(path: &Path) -> Result<Vec<PartParameter>, Render3dError> {
    match fs::read(path) {
        Ok(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            Ok(parse_parameter_text(&text))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(Render3dError::Io {
            path: path.to_path_buf(),
            message: err.to_string(),
        }),
    }
}

/// Parse `proportions.dat` / `scaling.dat` whitespace-separated lines.
pub fn parse_parameter_text(text: &str) -> Vec<PartParameter> {
    let mut out = Vec::new();
    for line in text.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() < 2 {
            continue;
        }
        let value_count = tokens.len() - 1;
        let Some(values) = tokens[..value_count]
            .iter()
            .map(|token| token.parse::<f32>().ok().filter(|value| value.is_finite()))
            .collect::<Option<Vec<f32>>>()
        else {
            continue;
        };
        out.push(PartParameter {
            name: tokens[value_count].to_ascii_lowercase(),
            values,
        });
    }
    out
}

/// One character page set decoded from a `b16s.b16` container.
#[derive(Debug, Clone)]
pub struct CharacterPages {
    /// Slot -> decoded RGBA8 pixels (`256 x 256`).
    pub pages: BTreeMap<u8, Vec<u8>>,
}

impl CharacterPages {
    /// Parse a `b16s.b16` container and decode slots `34..=50` (or all slots
    /// present in the header). Each page is decoded to RGB565-expanded RGBA.
    pub fn parse_container(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 129 {
            return Err(format!("b16 container is {} bytes", bytes.len()));
        }
        if (bytes.len() - 129) % 131_072 != 0 {
            return Err("b16 container payload is not a multiple of 131072".to_owned());
        }
        let page_count = (bytes.len() - 129) / 131_072;
        let mut pages = BTreeMap::new();
        for slot in 0..128usize {
            let page_index = bytes[1 + slot];
            if page_index == 0xFF {
                continue;
            }
            if page_index as usize >= page_count {
                return Err(format!(
                    "slot {slot} references page {page_index} of {page_count}"
                ));
            }
            let start = 129 + page_index as usize * 131_072;
            let rgba = decode_b16_page_rgba(&bytes[start..start + 131_072])?;
            pages.insert(slot as u8, rgba);
        }
        Ok(Self { pages })
    }

    /// Load `levels/<level>/<code>/b16s.b16`.
    pub fn load_from_level(level_dir: &Path, code: &str) -> Result<Self, Render3dError> {
        let path = level_dir.join(code).join("b16s.b16");
        let bytes = fs::read(&path).map_err(|err| Render3dError::Io {
            path: path.clone(),
            message: err.to_string(),
        })?;
        Self::parse_container(&bytes)
            .map_err(|message| Render3dError::InvalidData { path, message })
    }

    /// Load the page set that belongs to a profile directory.
    ///
    /// Level profiles (`levels/<level>/<code>/<profile>`) use the sibling
    /// `<code>/b16s.b16` container. Global player models
    /// (`data/PCStageN/PCStageN`) use the sibling raw `tpageNN.b16` pages, where
    /// `NN` is the `.ty7` `tpage=` slot number.
    pub fn load_for_profile(profile_dir: &Path) -> Result<Self, Render3dError> {
        let parent = profile_dir
            .parent()
            .ok_or_else(|| Render3dError::InvalidData {
                path: profile_dir.to_path_buf(),
                message: "profile directory has no parent pages directory".to_owned(),
            })?;
        if let Some(path) = find_child_ci(parent, "b16s.b16") {
            let bytes = fs::read(&path).map_err(|err| Render3dError::Io {
                path: path.clone(),
                message: err.to_string(),
            })?;
            return Self::parse_container(&bytes)
                .map_err(|message| Render3dError::InvalidData { path, message });
        }
        let mut pages = BTreeMap::new();
        let read = fs::read_dir(parent).map_err(|err| Render3dError::Io {
            path: parent.to_path_buf(),
            message: err.to_string(),
        })?;
        for entry in read.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            let Some(slot_text) = lower
                .strip_prefix("tpage")
                .and_then(|rest| rest.strip_suffix(".b16"))
            else {
                continue;
            };
            let Ok(slot) = slot_text.parse::<u8>() else {
                continue;
            };
            let bytes = fs::read(&path).map_err(|err| Render3dError::Io {
                path: path.clone(),
                message: err.to_string(),
            })?;
            let rgba = decode_b16_page_rgba(&bytes)
                .map_err(|message| Render3dError::InvalidData { path, message })?;
            pages.insert(slot, rgba);
        }
        if pages.is_empty() {
            return Err(Render3dError::InvalidData {
                path: profile_dir.to_path_buf(),
                message: format!(
                    "no sibling b16s.b16 container or tpageNN.b16 pages in {}",
                    parent.display()
                ),
            });
        }
        Ok(Self { pages })
    }

    /// Decoded RGBA bytes for a slot.
    pub fn page(&self, slot: u8) -> Option<&[u8]> {
        self.pages.get(&slot).map(Vec::as_slice)
    }
}

fn find_child_ci(dir: &Path, target: &str) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name();
        let name = name.to_str()?;
        name.eq_ignore_ascii_case(target).then(|| entry.path())
    })
}

/// One world-space textured sprite part quad from a selected `.ty7` record.
///
/// `corners` are world-space `(X, Y, Zheight)` endpoints assembled from the
/// character skeleton and `.ty7` local corners. `screen` and `z` are the
/// projected output-pixel corners and clamped depths produced by
/// [`compose_character_quads`]. `depth` is the average view depth `w` used for
/// back-to-front sorting.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteQuad {
    pub part: String,
    pub page_slot: u8,
    /// Four normalized texture corners paired with `corners` / `screen`.
    pub uv: [[f32; 2]; 4],
    /// Four world-space corners `(X, Y, Zheight)`.
    pub corners: [[f32; 3]; 4],
    /// Four projected screen corners `[sx, sy]` in output pixels.
    pub screen: [[f32; 2]; 4],
    /// Per-vertex clamped depth `clamp(w * Z_SCALE)`.
    pub z: [f32; 4],
    /// Average view depth `w` (`0.25 * sum(w)`), used for sorting.
    pub depth: f32,
}

impl SpriteQuad {
    /// Projected screen-space bounding rectangle in output pixels.
    pub fn screen_bounds(&self) -> Rect {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for [x, y] in self.screen {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }
}

/// Result of selecting a frame for one profile part.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectedPart<'a> {
    pub part: String,
    pub record_index: usize,
    pub record: &'a Ty7Record,
}

/// Select the nearest frame from every part of `profile`.
pub fn select_profile_frames<'a>(
    profile: &'a CharacterProfile,
    rotation: f32,
    elevation: f32,
) -> BTreeMap<String, SelectedPart<'a>> {
    let mut selected = BTreeMap::new();
    for (name, part) in &profile.parts {
        if let Some((record_index, record)) = part.select_frame(rotation, elevation) {
            selected.insert(
                name.clone(),
                SelectedPart {
                    part: name.clone(),
                    record_index,
                    record,
                },
            );
        }
    }
    selected
}

/// Animation-driven pose inputs for one character.
///
/// The `.ty7` format stores pre-rendered `(rotation, elevation)` views, not
/// per-clip frame indices. This type carries the existing session animation
/// snapshot fields and drives the deterministic skeleton pose. `rotation` is
/// the actor facing yaw. `elevation` is retained for interface compatibility;
/// world-space frame selection derives elevation from the part bone direction
/// and camera eye.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterAnimationPose {
    /// Actor facing rotation in radians.
    pub rotation: f32,
    /// Legacy view elevation input retained for interface compatibility.
    pub elevation: f32,
    /// Active animation clip kind from the session animation runtime.
    pub clip_kind: crate::animation::AnimationClipKind,
    /// Zero-based frame index inside the active clip.
    pub frame_index: u32,
    /// Frame count of the active clip.
    pub frame_count: u32,
    /// Scripted capture pose name, when one is active.
    pub pose: Option<String>,
}

impl CharacterAnimationPose {
    /// Idle pose for a character without an animation snapshot yet.
    pub fn idle(rotation: f32, elevation: f32) -> Self {
        Self {
            rotation: if rotation.is_finite() { rotation } else { 0.0 },
            elevation,
            clip_kind: crate::animation::AnimationClipKind::Idle,
            frame_index: 0,
            frame_count: 1,
            pose: None,
        }
    }

    /// Build a pose from an actor animation snapshot. Non-finite snapshot
    /// facing falls back to `fallback_rotation`.
    pub fn from_snapshot(
        snapshot: &crate::animation::ActorAnimationSnapshot,
        fallback_rotation: f32,
        elevation: f32,
    ) -> Self {
        let rotation = if snapshot.facing.is_finite() {
            snapshot.facing
        } else if fallback_rotation.is_finite() {
            fallback_rotation
        } else {
            0.0
        };
        Self {
            rotation,
            elevation,
            clip_kind: snapshot.kind,
            frame_index: snapshot.frame_index,
            frame_count: snapshot.frame_count.max(1),
            pose: snapshot.pose.clone(),
        }
    }
}

/// Hammer rest skeleton in character-local world units (`x` lateral right,
/// `y` forward, `z` up from ground) from
/// `docs/notes/character-rendering-research.md` section 3.4.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterSkeleton {
    pub ground: [f32; 3],
    pub ground_left: [f32; 3],
    pub ground_right: [f32; 3],
    pub pelvis: [f32; 3],
    pub chest: [f32; 3],
    pub neck: [f32; 3],
    pub head_top: [f32; 3],
    pub hip_left: [f32; 3],
    pub hip_right: [f32; 3],
    pub knee_left: [f32; 3],
    pub knee_right: [f32; 3],
    pub ankle_left: [f32; 3],
    pub ankle_right: [f32; 3],
    pub toe_left: [f32; 3],
    pub toe_right: [f32; 3],
    pub shoulder_left: [f32; 3],
    pub shoulder_right: [f32; 3],
    pub elbow_left: [f32; 3],
    pub elbow_right: [f32; 3],
    pub hand_left: [f32; 3],
    pub hand_right: [f32; 3],
}

impl CharacterSkeleton {
    /// Rest skeleton used for Hammer and shared humanoid profiles.
    pub fn rest() -> Self {
        Self {
            ground: [0.0, 0.0, 0.0],
            ground_left: [28.0, 0.0, 0.0],
            ground_right: [-28.0, 0.0, 0.0],
            pelvis: [0.0, 0.0, 165.0],
            chest: [0.0, 0.0, 300.0],
            neck: [0.0, 0.0, 300.0],
            head_top: [0.0, 0.0, 360.0],
            hip_left: [28.0, 0.0, 160.0],
            hip_right: [-28.0, 0.0, 160.0],
            knee_left: [28.0, 0.0, 78.0],
            knee_right: [-28.0, 0.0, 78.0],
            ankle_left: [28.0, 0.0, 14.0],
            ankle_right: [-28.0, 0.0, 14.0],
            toe_left: [28.0, 22.0, 8.0],
            toe_right: [-28.0, 22.0, 8.0],
            shoulder_left: [34.0, 0.0, 286.0],
            shoulder_right: [-34.0, 0.0, 286.0],
            elbow_left: [37.0, 0.0, 218.0],
            elbow_right: [-37.0, 0.0, 218.0],
            hand_left: [38.0, 0.0, 145.0],
            hand_right: [-38.0, 0.0, 145.0],
        }
    }

    /// Build the posed skeleton for one animation pose input.
    pub fn for_animation_pose(pose: &CharacterAnimationPose) -> Self {
        let mut skeleton = Self::rest();
        skeleton.apply_pose(pose);
        skeleton
    }

    /// Local `(P3, P2)` bone endpoints for a profile part name.
    pub fn part_bone(&self, part: &str) -> Option<([f32; 3], [f32; 3])> {
        let pair = match part.to_ascii_lowercase().as_str() {
            "body" => (self.pelvis, self.chest),
            "head" => (self.neck, self.head_top),
            "uleg" => (self.hip_left, self.knee_left),
            "lleg" => (self.knee_left, self.ankle_left),
            "foot" => (self.ankle_left, self.ground_left),
            "uarm" => (self.shoulder_left, self.elbow_left),
            "larm" => (self.elbow_left, self.hand_left),
            "ruleg" | "rleg" => (self.hip_right, self.knee_right),
            "rlleg" => (self.knee_right, self.ankle_right),
            "rfoot" => (self.ankle_right, self.ground_right),
            "ruarm" | "rarm" => (self.shoulder_right, self.elbow_right),
            "rlarm" => (self.elbow_right, self.hand_right),
            _ => return None,
        };
        Some(pair)
    }

    /// Transform a character-local point into world `(X, Y, Zheight)`.
    pub fn transform_point(position: [f32; 3], facing: f32, point: [f32; 3]) -> [f32; 3] {
        let (sin, cos) = facing.sin_cos();
        // Facing 0 points along +X; right is (-sin, cos) in map XY.
        let right = [-sin, cos];
        let forward = [cos, sin];
        [
            position[0] + right[0] * point[0] + forward[0] * point[1],
            position[1] + right[1] * point[0] + forward[1] * point[1],
            position[2] + point[2],
        ]
    }

    /// World-space `(P3, P2)` part endpoints for `position` and `facing`.
    pub fn world_part_bone(
        &self,
        part: &str,
        position: [f32; 3],
        facing: f32,
    ) -> Option<([f32; 3], [f32; 3])> {
        let (p3, p2) = self.part_bone(part)?;
        Some((
            Self::transform_point(position, facing, p3),
            Self::transform_point(position, facing, p2),
        ))
    }

    fn apply_pose(&mut self, pose: &CharacterAnimationPose) {
        use crate::animation::AnimationClipKind;
        let frame_count = pose.frame_count.max(1);
        let frame = pose.frame_index % frame_count;
        let phase = frame as f32 / frame_count as f32 * std::f32::consts::TAU;
        // One-shot clips start at progress 0 and finish at progress 1.
        let progress = if frame_count > 1 {
            frame as f32 / (frame_count - 1) as f32
        } else {
            0.5
        };
        match pose.clip_kind {
            AnimationClipKind::Idle => {
                // Single-frame static idle is the rest skeleton used by the
                // parity capture path. Animated idle loops breathing bob and
                // lateral chest sway with feet planted.
                if frame_count > 1 {
                    let breath = phase.sin() * 1.4;
                    let sway = phase.cos() * 0.45;
                    for point in [
                        &mut self.pelvis,
                        &mut self.chest,
                        &mut self.neck,
                        &mut self.head_top,
                        &mut self.shoulder_left,
                        &mut self.shoulder_right,
                        &mut self.elbow_left,
                        &mut self.elbow_right,
                        &mut self.hand_left,
                        &mut self.hand_right,
                    ] {
                        point[2] += breath;
                    }
                    for point in [
                        &mut self.chest,
                        &mut self.neck,
                        &mut self.head_top,
                        &mut self.shoulder_left,
                        &mut self.shoulder_right,
                        &mut self.elbow_left,
                        &mut self.elbow_right,
                        &mut self.hand_left,
                        &mut self.hand_right,
                    ] {
                        point[0] += sway;
                    }
                }
            }
            AnimationClipKind::Walk | AnimationClipKind::Run => {
                let run = pose.clip_kind == AnimationClipKind::Run;
                let amp = if run { 0.85 } else { 0.55 };
                let swing = phase.cos() * amp;
                let arm_amplitude = if run { 0.80 } else { 0.45 };
                let arm_swing = phase.cos() * arm_amplitude;
                let knee_bend = if run { 0.75 } else { 0.42 };
                // Positive rotation swings the thigh forward (+y). Knee
                // flexion folds the lower leg backward (-y) on the swing leg.
                self.pose_leg_left(swing, -(-phase.sin()).max(0.0) * knee_bend);
                self.pose_leg_right(-swing, -phase.sin().max(0.0) * knee_bend);
                let elbow = if run { 0.70 } else { 0.28 };
                self.pose_arm_left(-arm_swing, elbow);
                self.pose_arm_right(arm_swing, elbow);
                let bob = 2.0 * phase.sin().abs() * if run { 2.0 } else { 1.2 };
                // Negative torso X rotation leans the chest forward (+y).
                let lean = if run { -0.14 } else { -0.06 };
                self.rotate_torso_about_pelvis(lean, bob);
            }
            AnimationClipKind::Attack => {
                // Keyframes: rest -> backswing windup -> forward strike ->
                // return. Progress comes from session clip timing.
                let shoulder_right = keyframe(
                    progress,
                    &[(0.0, 0.0), (0.30, -0.55), (0.62, 1.85), (1.0, 0.0)],
                );
                let elbow_right = keyframe(
                    progress,
                    &[(0.0, 0.0), (0.30, 1.15), (0.62, 0.08), (1.0, 0.0)],
                );
                let shoulder_left = keyframe(
                    progress,
                    &[(0.0, 0.0), (0.30, 0.25), (0.62, -0.45), (1.0, 0.0)],
                );
                let elbow_left = keyframe(
                    progress,
                    &[(0.0, 0.0), (0.30, 0.30), (0.62, 0.45), (1.0, 0.0)],
                );
                let twist = keyframe(
                    progress,
                    &[(0.0, 0.0), (0.30, 0.30), (0.62, -0.35), (1.0, 0.0)],
                );
                let lean = keyframe(
                    progress,
                    &[(0.0, 0.0), (0.30, 0.12), (0.62, -0.22), (1.0, 0.0)],
                );
                let bob = keyframe(
                    progress,
                    &[(0.0, 0.0), (0.30, 2.0), (0.62, -3.0), (1.0, 0.0)],
                );
                self.pose_arm_right(shoulder_right, elbow_right);
                self.pose_arm_left(shoulder_left, elbow_left);
                self.rotate_torso_yaw_about_pelvis(twist);
                self.rotate_torso_about_pelvis(lean, bob);
            }
            AnimationClipKind::Hurt => {
                // Hit reaction ramps from a partial recoil on the first frame
                // to full backward lean and knee buckle. The default 2-frame
                // clip therefore changes pose across both of its ticks.
                let amount = if frame_count > 1 {
                    0.55 + 0.45 * progress
                } else {
                    1.0
                };
                let lean = 0.32 * amount;
                let bend = 0.30 * amount;
                self.pose_leg_left(-0.12 * amount, -bend);
                self.pose_leg_right(-0.12 * amount, -bend);
                self.pose_arm_left(-0.20 * amount, 0.25 * amount);
                self.pose_arm_right(-0.20 * amount, 0.25 * amount);
                self.rotate_torso_about_pelvis(lean, -2.5 * amount);
            }
            AnimationClipKind::Death => {
                // Frame 0 already starts the fall; the final frame lies on the
                // ground around the feet instead of sinking through it.
                let t = if frame_count > 1 {
                    ((frame + 1) as f32 / frame_count as f32).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                self.pose_arm_left(-0.35 * t, 0.25 * t);
                self.pose_arm_right(-0.35 * t, 0.25 * t);
                self.rotate_torso_about_pelvis(-0.20 * t, 0.0);
                self.rotate_all_about_ground(1.45 * t);
            }
            AnimationClipKind::Capture => {
                // Named capture gesture table, scaled by a deterministic
                // keyframe blend over the capture clip duration.
                let blend = if frame_count <= 1 {
                    1.0
                } else {
                    keyframe(
                        progress,
                        &[(0.0, 0.40), (0.45, 1.0), (0.75, 0.85), (1.0, 0.65)],
                    )
                };
                let gesture = capture_gesture(pose.pose.as_deref());
                self.rotate_torso_about_pelvis(gesture.torso_lean * blend, gesture.bob * blend);
                self.pose_arm_right(gesture.right_shoulder * blend, gesture.right_elbow * blend);
                self.pose_arm_left(gesture.left_shoulder * blend, gesture.left_elbow * blend);
            }
        }
    }

    fn pose_leg_left(&mut self, hip_angle: f32, knee_angle: f32) {
        let hip = self.hip_left;
        let knee = rotate_x(self.knee_left, hip, hip_angle);
        let mut ankle = rotate_x(self.ankle_left, hip, hip_angle);
        let mut toe = rotate_x(self.toe_left, hip, hip_angle);
        let mut ground = rotate_x(self.ground_left, hip, hip_angle);
        ankle = rotate_x(ankle, knee, knee_angle);
        toe = rotate_x(toe, knee, knee_angle);
        ground = rotate_x(ground, knee, knee_angle);
        self.knee_left = knee;
        self.ankle_left = ankle;
        self.toe_left = toe;
        self.ground_left = ground;
    }

    fn pose_leg_right(&mut self, hip_angle: f32, knee_angle: f32) {
        let hip = self.hip_right;
        let knee = rotate_x(self.knee_right, hip, hip_angle);
        let mut ankle = rotate_x(self.ankle_right, hip, hip_angle);
        let mut toe = rotate_x(self.toe_right, hip, hip_angle);
        let mut ground = rotate_x(self.ground_right, hip, hip_angle);
        ankle = rotate_x(ankle, knee, knee_angle);
        toe = rotate_x(toe, knee, knee_angle);
        ground = rotate_x(ground, knee, knee_angle);
        self.knee_right = knee;
        self.ankle_right = ankle;
        self.toe_right = toe;
        self.ground_right = ground;
    }

    fn pose_arm_left(&mut self, shoulder_angle: f32, elbow_angle: f32) {
        let shoulder = self.shoulder_left;
        let elbow = rotate_x(self.elbow_left, shoulder, shoulder_angle);
        let hand = rotate_x(
            rotate_x(self.hand_left, shoulder, shoulder_angle),
            elbow,
            elbow_angle,
        );
        self.elbow_left = elbow;
        self.hand_left = hand;
    }

    fn pose_arm_right(&mut self, shoulder_angle: f32, elbow_angle: f32) {
        let shoulder = self.shoulder_right;
        let elbow = rotate_x(self.elbow_right, shoulder, shoulder_angle);
        let hand = rotate_x(
            rotate_x(self.hand_right, shoulder, shoulder_angle),
            elbow,
            elbow_angle,
        );
        self.elbow_right = elbow;
        self.hand_right = hand;
    }

    fn rotate_torso_about_pelvis(&mut self, angle: f32, bob: f32) {
        if angle != 0.0 {
            let pivot = self.pelvis;
            for point in [
                &mut self.chest,
                &mut self.neck,
                &mut self.head_top,
                &mut self.shoulder_left,
                &mut self.shoulder_right,
                &mut self.elbow_left,
                &mut self.elbow_right,
                &mut self.hand_left,
                &mut self.hand_right,
            ] {
                *point = rotate_x(*point, pivot, angle);
            }
        }
        if bob != 0.0 {
            for point in [
                &mut self.pelvis,
                &mut self.chest,
                &mut self.neck,
                &mut self.head_top,
                &mut self.shoulder_left,
                &mut self.shoulder_right,
                &mut self.elbow_left,
                &mut self.elbow_right,
                &mut self.hand_left,
                &mut self.hand_right,
            ] {
                point[2] += bob;
            }
        }
    }

    fn rotate_torso_yaw_about_pelvis(&mut self, angle: f32) {
        if angle == 0.0 || !angle.is_finite() {
            return;
        }
        let pivot = self.pelvis;
        for point in [
            &mut self.chest,
            &mut self.neck,
            &mut self.head_top,
            &mut self.shoulder_left,
            &mut self.shoulder_right,
            &mut self.elbow_left,
            &mut self.elbow_right,
            &mut self.hand_left,
            &mut self.hand_right,
        ] {
            *point = rotate_z(*point, pivot, angle);
        }
    }

    fn rotate_all_about_ground(&mut self, angle: f32) {
        if angle == 0.0 || !angle.is_finite() {
            return;
        }
        let pivot = self.ground;
        for point in [
            &mut self.ground_left,
            &mut self.ground_right,
            &mut self.pelvis,
            &mut self.chest,
            &mut self.neck,
            &mut self.head_top,
            &mut self.hip_left,
            &mut self.hip_right,
            &mut self.knee_left,
            &mut self.knee_right,
            &mut self.ankle_left,
            &mut self.ankle_right,
            &mut self.toe_left,
            &mut self.toe_right,
            &mut self.shoulder_left,
            &mut self.shoulder_right,
            &mut self.elbow_left,
            &mut self.elbow_right,
            &mut self.hand_left,
            &mut self.hand_right,
        ] {
            *point = rotate_x(*point, pivot, angle);
        }
    }
}

fn rotate_x(point: [f32; 3], pivot: [f32; 3], angle: f32) -> [f32; 3] {
    if angle == 0.0 || !angle.is_finite() {
        return point;
    }
    let (sin, cos) = angle.sin_cos();
    let dy = point[1] - pivot[1];
    let dz = point[2] - pivot[2];
    [
        point[0],
        pivot[1] + dy * cos - dz * sin,
        pivot[2] + dy * sin + dz * cos,
    ]
}

fn rotate_z(point: [f32; 3], pivot: [f32; 3], angle: f32) -> [f32; 3] {
    if angle == 0.0 || !angle.is_finite() {
        return point;
    }
    let (sin, cos) = angle.sin_cos();
    let dx = point[0] - pivot[0];
    let dy = point[1] - pivot[1];
    [
        pivot[0] + dx * cos - dy * sin,
        pivot[1] + dx * sin + dy * cos,
        point[2],
    ]
}

/// Deterministic piecewise-linear pose keyframe evaluation. Keys are
/// `(progress, value)` sorted by ascending progress in `0.0..=1.0`.
fn keyframe(progress: f32, keys: &[(f32, f32)]) -> f32 {
    let progress = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let Some(&(first_progress, first_value)) = keys.first() else {
        return 0.0;
    };
    if progress <= first_progress {
        return first_value;
    }
    for pair in keys.windows(2) {
        let (p0, v0) = pair[0];
        let (p1, v1) = pair[1];
        if progress <= p1 {
            let span = p1 - p0;
            let t = if span.abs() > 1e-6 {
                ((progress - p0) / span).clamp(0.0, 1.0)
            } else {
                1.0
            };
            return v0 + (v1 - v0) * t;
        }
    }
    keys[keys.len() - 1].1
}

/// Named capture gesture parameters. Unknown capture names use the documented
/// neutral fallback gesture below instead of a string hash.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CaptureGesture {
    right_shoulder: f32,
    right_elbow: f32,
    left_shoulder: f32,
    left_elbow: f32,
    torso_lean: f32,
    bob: f32,
}

const CAPTURE_FALLBACK_GESTURE: CaptureGesture = CaptureGesture {
    right_shoulder: 0.55,
    right_elbow: 0.35,
    left_shoulder: 0.25,
    left_elbow: 0.25,
    torso_lean: 0.05,
    bob: 0.0,
};

fn capture_gesture(name: Option<&str>) -> CaptureGesture {
    let Some(name) = name else {
        return CAPTURE_FALLBACK_GESTURE;
    };
    match name.to_ascii_lowercase().as_str() {
        "cm_direct" | "cm_test" => CaptureGesture {
            right_shoulder: 0.85,
            right_elbow: 0.45,
            left_shoulder: 0.25,
            left_elbow: 0.30,
            torso_lean: 0.10,
            bob: 1.0,
        },
        "cm_point" => CaptureGesture {
            right_shoulder: 1.25,
            right_elbow: 0.10,
            left_shoulder: 0.10,
            left_elbow: 0.15,
            torso_lean: 0.08,
            bob: 0.0,
        },
        "cm_ring_bell" | "cm_ring_bell2" => CaptureGesture {
            right_shoulder: 1.85,
            right_elbow: 0.50,
            left_shoulder: 0.20,
            left_elbow: 0.20,
            torso_lean: -0.06,
            bob: 1.5,
        },
        "cm_talk_agree1" | "cm_talk_agree2" => CaptureGesture {
            right_shoulder: 0.65,
            right_elbow: 0.55,
            left_shoulder: 0.15,
            left_elbow: 0.20,
            torso_lean: 0.08,
            bob: 0.5,
        },
        "cm_v1_stride_jetty3_jump" => CaptureGesture {
            right_shoulder: 0.45,
            right_elbow: 0.25,
            left_shoulder: -0.35,
            left_elbow: 0.30,
            torso_lean: 0.18,
            bob: 6.0,
        },
        _ => CAPTURE_FALLBACK_GESTURE,
    }
}

/// World-space part view frame computed from skeleton endpoints and the
/// camera eye (`FUN_0040f2b0` section 3.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartViewGeometry {
    /// Sprite anchor `P = P3 + (P2 - P3) * anchor`.
    pub anchor: [f32; 3],
    /// Scaled bone vector `D = (P2 - P3) * scale`.
    pub direction: [f32; 3],
    /// `|D|` world length scaling both local quad axes.
    pub bone_length: f32,
    /// Camera-facing lateral unit vector.
    pub lateral: [f32; 3],
    /// Projected bone up unit vector.
    pub up: [f32; 3],
    /// Frame elevation `pi - acos(dot(normalize(D), normalize(C - P)))`.
    pub elevation: f32,
    /// View vector `C - P`.
    pub view: [f32; 3],
}

/// Anchor point `P = P3 + (P2 - P3) * anchor`.
pub fn part_anchor_point(p3: [f32; 3], p2: [f32; 3], anchor: f32) -> [f32; 3] {
    [
        p3[0] + (p2[0] - p3[0]) * anchor,
        p3[1] + (p2[1] - p3[1]) * anchor,
        p3[2] + (p2[2] - p3[2]) * anchor,
    ]
}

/// Compute the original world-space part frame for endpoints `p3 -> p2`,
/// `scaling.dat` length scale, anchor fraction, and camera eye `eye`.
///
/// Returns `None` for non-finite input or degenerate bone/view geometry.
pub fn compute_part_view(
    p3: [f32; 3],
    p2: [f32; 3],
    scale: f32,
    anchor: f32,
    eye: [f32; 3],
) -> Option<PartViewGeometry> {
    if !p3.iter().all(|value| value.is_finite())
        || !p2.iter().all(|value| value.is_finite())
        || !eye.iter().all(|value| value.is_finite())
        || !scale.is_finite()
        || !anchor.is_finite()
    {
        return None;
    }
    let point = part_anchor_point(p3, p2, anchor);
    let direction = [
        (p2[0] - p3[0]) * scale,
        (p2[1] - p3[1]) * scale,
        (p2[2] - p3[2]) * scale,
    ];
    let bone_length = vector_len(direction);
    if !bone_length.is_finite() || bone_length <= 1e-6 {
        return None;
    }
    let view = [eye[0] - point[0], eye[1] - point[1], eye[2] - point[2]];
    let view_len_sq = dot(view, view);
    let view_len = view_len_sq.sqrt();
    if !view_len.is_finite() || view_len <= 1e-6 {
        return None;
    }
    let d_par = scale_vec(view, dot(direction, view) / view_len_sq);
    let d_perp = sub(direction, d_par);
    let d_perp_len = vector_len(d_perp);
    if !d_perp_len.is_finite() || d_perp_len <= 1e-5 {
        return None;
    }
    let lateral_raw = cross(d_perp, view);
    let lateral_len = vector_len(lateral_raw);
    if !lateral_len.is_finite() || lateral_len <= 1e-5 {
        return None;
    }
    let lateral = scale_vec(lateral_raw, 1.0 / lateral_len);
    let up = scale_vec(d_perp, 1.0 / d_perp_len);
    let cosine = (dot(direction, view) / (bone_length * view_len)).clamp(-1.0, 1.0);
    let elevation = PI_CONST - cosine.acos();
    if !elevation.is_finite() {
        return None;
    }
    Some(PartViewGeometry {
        anchor: point,
        direction,
        bone_length,
        lateral,
        up,
        elevation,
        view,
    })
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale_vec(v: [f32; 3], scale: f32) -> [f32; 3] {
    [v[0] * scale, v[1] * scale, v[2] * scale]
}

fn vector_len(v: [f32; 3]) -> f32 {
    dot(v, v).sqrt()
}

/// Build a world-space corner quad for a selected `.ty7` record.
pub fn part_world_corners(record: &Ty7Record, view: &PartViewGeometry) -> [[f32; 3]; 4] {
    let mut corners = [[0.0f32; 3]; 4];
    let scale = view.bone_length;
    for (index, local) in record.local_corners.iter().enumerate() {
        let cx = local[0] * scale;
        let cy = local[1] * scale;
        corners[index] = [
            view.anchor[0] + cx * view.lateral[0] + cy * view.up[0],
            view.anchor[1] + cx * view.lateral[1] + cy * view.up[1],
            view.anchor[2] + cx * view.lateral[2] + cy * view.up[2],
        ];
    }
    corners
}

/// Project four world corners into one depth-tested [`SpriteQuad`]. Returns
/// `None` if any corner is at or behind `NEAR_W` (`w < 10.0`).
pub fn project_part_quad(
    part: &str,
    page_slot: u8,
    uv: [[f32; 2]; 4],
    corners: [[f32; 3]; 4],
    projection: &Projection,
) -> Option<SpriteQuad> {
    let mut screen = [[0.0f32; 2]; 4];
    let mut z = [0.0f32; 4];
    let mut depth = 0.0f32;
    for (index, corner) in corners.iter().enumerate() {
        let projected = projection.project(corner[0], corner[1], corner[2])?;
        if projected.w < NEAR_W
            || !projected.sx.is_finite()
            || !projected.sy.is_finite()
            || !projected.w.is_finite()
        {
            return None;
        }
        screen[index] = [projected.sx, projected.sy];
        z[index] = clamp_depth(projected.w * Z_SCALE);
        depth += projected.w;
    }
    Some(SpriteQuad {
        part: part.to_owned(),
        page_slot,
        uv,
        corners,
        screen,
        z,
        depth: depth * 0.25,
    })
}

/// Sort sprite quads back-to-front by average view depth `w` descending, then
/// page slot, then part name for deterministic ties.
pub fn sort_sprite_quads(quads: &mut [SpriteQuad]) {
    quads.sort_by(compare_sprite_quads);
}

fn compare_sprite_quads(left: &SpriteQuad, right: &SpriteQuad) -> std::cmp::Ordering {
    right
        .depth
        .total_cmp(&left.depth)
        .then_with(|| left.page_slot.cmp(&right.page_slot))
        .then_with(|| left.part.cmp(&right.part))
}

/// Compose world-space part quads for `profile` and a posed `skeleton` at
/// `world_position` and `facing`.
///
/// Each part bone endpoint pair is transformed to world space, sized from its
/// scaled bone length `|D|`, oriented by the camera-facing lateral axis and
/// projected bone up axis, and projected through `camera` into `output_size`.
/// Parts with no skeleton bone, no frame, degenerate geometry, or any corner
/// behind `NEAR_W` are skipped. Results are sorted back-to-front.
pub fn compose_character_quads(
    profile: &CharacterProfile,
    skeleton: &CharacterSkeleton,
    world_position: [f32; 3],
    facing: f32,
    camera: Camera,
    output_size: (u32, u32),
) -> Vec<SpriteQuad> {
    if output_size.0 == 0
        || output_size.1 == 0
        || !camera.is_valid()
        || !world_position.iter().all(|value| value.is_finite())
        || !facing.is_finite()
    {
        return Vec::new();
    }
    let rotated_camera = camera.rotated();
    let eye = rotated_camera.eye;
    let projection = Projection::for_output(rotated_camera, output_size.0, output_size.1);
    let view_yaw = (rotated_camera.target[1] - eye[1]).atan2(rotated_camera.target[0] - eye[0]);
    let view_yaw = if view_yaw.is_finite() { view_yaw } else { 0.0 };
    let relative_yaw = facing - view_yaw;
    let mut quads = Vec::new();
    for (part_name, part) in &profile.parts {
        let Some((p3, p2)) = skeleton.world_part_bone(part_name, world_position, facing) else {
            continue;
        };
        let (scale, anchor) = profile.part_scaling(part_name);
        let Some(view) = compute_part_view(p3, p2, scale, anchor, eye) else {
            continue;
        };
        let Some((_, record)) = part.select_frame(relative_yaw, view.elevation) else {
            continue;
        };
        let corners = part_world_corners(record, &view);
        let uv = record.normalized_uv_corners();
        let page_slot = record.tpage.min(255) as u8;
        if let Some(quad) = project_part_quad(part_name, page_slot, uv, corners, &projection) {
            quads.push(quad);
        }
    }
    sort_sprite_quads(&mut quads);
    quads
}

/// Compose world-space character quads from raw rotation/elevation inputs.
///
/// `rotation` is the actor facing yaw. The `elevation` argument is retained for
/// compatibility with existing callers; world-space frame elevation derives
/// from each part bone and the camera eye.
pub fn compose_character_sprites(
    profile: &CharacterProfile,
    rotation: f32,
    elevation: f32,
    world_position: [f32; 3],
    camera: Camera,
    output_size: (u32, u32),
) -> Vec<SpriteQuad> {
    let pose = CharacterAnimationPose::idle(rotation, elevation);
    compose_character_sprites_animated(profile, &pose, world_position, camera, output_size)
}

/// Compose an animated world-space character from `profile` and `pose`.
///
/// The existing animation pose interface drives a deterministic skeleton pose
/// and facing. Each `.ty7` part is sized from its world-space bone length and
/// projected through `camera` into `output_size`; parts behind the near clip
/// are rejected as a whole.
pub fn compose_character_sprites_animated(
    profile: &CharacterProfile,
    pose: &CharacterAnimationPose,
    world_position: [f32; 3],
    camera: Camera,
    output_size: (u32, u32),
) -> Vec<SpriteQuad> {
    let skeleton = CharacterSkeleton::for_animation_pose(pose);
    let facing = if pose.rotation.is_finite() {
        pose.rotation
    } else {
        0.0
    };
    compose_character_quads(
        profile,
        &skeleton,
        world_position,
        facing,
        camera,
        output_size,
    )
}

/// Sprite upload/draw cache for character pages.
pub struct SpriteCache {
    pages: CharacterPages,
    textures: BTreeMap<u8, TextureId>,
    uploaded: Vec<TextureId>,
}

impl SpriteCache {
    /// Load character pages from a parsed page set.
    pub fn from_pages(pages: CharacterPages) -> Self {
        Self {
            pages,
            textures: BTreeMap::new(),
            uploaded: Vec::new(),
        }
    }

    /// Load `levels/<level>/<code>/b16s.b16`.
    pub fn load_level(level_dir: &Path, code: &str) -> Result<Self, Render3dError> {
        Ok(Self::from_pages(CharacterPages::load_from_level(
            level_dir, code,
        )?))
    }

    /// Upload one slot page on first use.
    pub fn upload_slot(
        &mut self,
        renderer: &mut Renderer,
        slot: u8,
    ) -> Result<Option<TextureId>, Render3dError> {
        if let Some(id) = self.textures.get(&slot) {
            return Ok(Some(*id));
        }
        let Some(pixels) = self.pages.page(slot) else {
            return Ok(None);
        };
        let id = renderer.create_texture_rgba(256, 256, pixels)?;
        self.textures.insert(slot, id);
        self.uploaded.push(id);
        Ok(Some(id))
    }

    /// Draw one world-space sprite quad as two alpha-tested, depth-tested
    /// triangles.
    pub fn draw_quad(
        &mut self,
        renderer: &mut Renderer,
        quad: &SpriteQuad,
    ) -> Result<bool, Render3dError> {
        let Some(texture) = self.upload_slot(renderer, quad.page_slot)? else {
            return Ok(false);
        };
        let mut vertices = Vec::with_capacity(6);
        let mut corner_vertices = [Vertex::new(0.0, 0.0, 0.0, 0.0, 0.0, CHARACTER_SPRITE_TINT); 4];
        for index in 0..4 {
            let [sx, sy] = quad.screen[index];
            let [u, v] = quad.uv[index];
            let z = quad.z[index];
            if !sx.is_finite()
                || !sy.is_finite()
                || !u.is_finite()
                || !v.is_finite()
                || !z.is_finite()
            {
                return Ok(false);
            }
            corner_vertices[index] =
                Vertex::new(sx, sy, z.clamp(0.0, 1.0), u, v, CHARACTER_SPRITE_TINT);
        }
        for index in [0usize, 1, 2, 0, 2, 3] {
            vertices.push(corner_vertices[index]);
        }
        let batch = TriangleBatch::new(Some(texture), vertices).with_filter(FilterMode::Nearest);
        renderer.draw_world_triangles_with_state(&batch, CHARACTER_SPRITE_DRAW_STATE)?;
        Ok(true)
    }

    /// Draw all sprite quads back-to-front by average depth, page slot, and
    /// part name.
    pub fn draw_quads(
        &mut self,
        renderer: &mut Renderer,
        quads: &[SpriteQuad],
    ) -> Result<usize, Render3dError> {
        let mut order: Vec<usize> = (0..quads.len()).collect();
        order.sort_by(|&left, &right| compare_sprite_quads(&quads[left], &quads[right]));
        let mut drawn = 0usize;
        for index in order {
            if self.draw_quad(renderer, &quads[index])? {
                drawn += 1;
            }
        }
        Ok(drawn)
    }

    /// Release uploaded textures.
    pub fn release(&mut self, renderer: &mut Renderer) {
        for id in self.uploaded.drain(..) {
            let _ = renderer.release_texture(id);
        }
        self.textures.clear();
    }
}

/// Helper used by tests and callers that need one world-space part quad from
/// explicit world endpoints and projection parameters.
pub fn sprite_quad_for_part(
    part_name: &str,
    part: &Ty7Part,
    rotation: f32,
    elevation: f32,
    p3: [f32; 3],
    p2: [f32; 3],
    scale: f32,
    anchor: f32,
    camera: Camera,
    output_size: (u32, u32),
) -> Option<SpriteQuad> {
    if output_size.0 == 0 || output_size.1 == 0 || !camera.is_valid() {
        return None;
    }
    let rotated = camera.rotated();
    let projection = Projection::for_output(rotated, output_size.0, output_size.1);
    let view = compute_part_view(p3, p2, scale, anchor, rotated.eye)?;
    let view_yaw = (rotated.target[1] - rotated.eye[1]).atan2(rotated.target[0] - rotated.eye[0]);
    let select_yaw = if rotation.is_finite() {
        rotation - view_yaw
    } else {
        0.0
    };
    let select_elev = if elevation.is_finite() {
        elevation
    } else {
        view.elevation
    };
    let (_, record) = part.select_frame(select_yaw, select_elev)?;
    let corners = part_world_corners(record, &view);
    let uv = record.normalized_uv_corners();
    project_part_quad(
        part_name,
        record.tpage.min(255) as u8,
        uv,
        corners,
        &projection,
    )
}

/// Unused marker for normalized full UV documentation.
#[allow(dead_code)]
const _FULL_UV: crate::renderer::UvRect = crate::renderer::UvRect::FULL;
