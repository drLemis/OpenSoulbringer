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
//! Profile assembly follows the verified `.ty7`/`mcap` pipeline in
//! `docs/notes/character-rendering-research.md`: profile directory loading,
//! `proportions.dat`/`scaling.dat` parsing, source-accurate `.cc0`/`.mpb`
//! skeleton captures (`SET.TY8` limb mapping), world-space skeleton
//! endpoints, nearest `(rotation, elevation)` frame selection, and
//! depth-tested part quads. `.ty7` files contain view sprites, not clips;
//! animation comes from the original `mcap` captures driven by the session
//! `ActorAnimationSnapshot` (idle, walk, run, attack, hurt, death, capture).
//! `.ty9` skirt/wing procedural meshes remain out of scope and are documented
//! in the research note.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::renderer::{
    AlphaTest, BlendState, CompareFunction, DrawState, FilterMode, Rect, Renderer, TextureId,
    TriangleBatch, Vertex,
};

use super::Render3dError;
use super::camera::{Camera, NEAR_W, Projection, Z_SCALE};
use super::pages::decode_b16_page_rgba;
use super::skeleton::{
    CharacterMotion, HUMAN_POINT_COUNT, Proportions, SkeletonRig,
    apply_breath as apply_breath_modifier, breath_factor, compute_local_corners_exact,
    transform_capture_point,
};
use super::terrain::{ShadeOptions, clamp_depth, shade_color};

pub use super::skeleton::{
    Cc0Capture, Cc0Record, HUMAN_LIMBS, LEFT_ARM_POINTS, MpbCapture, RIGHT_ARM_POINTS, RftCapture,
    TrkCapture, UPPER_BODY_POINTS,
};

/// Original `.ty7` frame-selection constant `PI_CONST` (`0x03676df0`).
pub const PI_CONST: f32 = 3.1412598;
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

/// Compute `.ty7` local quad corners with the exact seam-adjusted algorithm
/// from `0x00552640`, `0x005528dc`, and `0x00552960`.
///
/// The original subtracts `255/256 = 0.99609375` on an axis when a UV corner
/// is not less than both adjacent corners in that axis, centers the corners on
/// the truncated integer center of the original square, and projects them on
/// two basis vectors whose length is `min(original side) / ratio`. Retail
/// records are all 99x99, where this reduces exactly to the validated corner
/// formula (including the half-texel seam).
pub fn compute_local_corners(
    uv_corners: [[f32; 2]; 4],
    original_corners: [[f32; 2]; 4],
    ratio: f32,
) -> [[f32; 2]; 4] {
    compute_local_corners_exact(uv_corners, original_corners, ratio)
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
    /// Source motion metadata/captures discovered under the game's `mcap`
    /// tree. `None` for synthetic fixture profiles without `mcap` assets, in
    /// which case [`CharacterSkeleton::rest`] (the captured upright standing
    /// pose) is used as the static fallback pose.
    pub motion: Option<CharacterMotion>,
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
        let motion = CharacterMotion::load_for_profile(dir);
        Ok(Self {
            dir: dir.to_path_buf(),
            parts,
            proportions,
            scaling,
            motion,
        })
    }

    /// Source proportion values from `proportions.dat`.
    pub fn proportions(&self) -> Proportions {
        let value = |name: &str, default: f32| {
            self.parameter(&self.proportions, name)
                .filter(|value| value.is_finite())
                .unwrap_or(default)
        };
        Proportions {
            upper_body: value("upperbody", 1.0),
            left_arm: value("leftarm", 1.0),
            right_arm: value("rightarm", 1.0),
            shoulder_width_offset: value("shoulderwidthoffset", 0.0),
            scale: value("scale", 1.0),
        }
    }

    /// Ctype index from `type.dat` (defaults to 0 = male).
    pub fn ctype(&self) -> u8 {
        self.motion.as_ref().map_or(0, |motion| motion.ctype)
    }

    /// Skeleton limb mapping (`SET.TY8` when real `mcap` data is present,
    /// otherwise the retail humanoid mapping).
    pub fn rig(&self) -> SkeletonRig {
        self.motion
            .as_ref()
            .map(|motion| motion.rig.clone())
            .unwrap_or_else(SkeletonRig::humanoid)
    }

    /// Sample the source-accurate local skeleton for `pose`, applying
    /// `proportions.dat` modifiers and the source idle breathing modifier.
    pub fn sample_skeleton(&self, pose: &CharacterAnimationPose) -> CharacterSkeleton {
        let mut points = self
            .motion
            .as_ref()
            .and_then(|motion| motion.sample_points(pose))
            .unwrap_or_else(|| CharacterSkeleton::rest().points);
        let proportions = self.proportions();
        proportions.apply(&mut points, self.ctype());
        if pose.clip_kind == crate::animation::AnimationClipKind::Idle && pose.frame_count > 1 {
            let progress = pose.frame_index as f32 / pose.frame_count.max(1) as f32;
            apply_breath_modifier(&mut points, breath_factor(progress * 360.0));
        }
        CharacterSkeleton { points }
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
    /// Signed shade byte `clamp(world_light + char+0xa9, -128..=127)`.
    /// Mapped through the original `0x034fa31c` ramp at draw time.
    pub shade: i32,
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
    /// Signed shade byte from `clamp(world_light + char+0xa9, -128..=127)`.
    /// `0` is neutral white through the retail ramp (`0x034fa31c`).
    pub shade: i32,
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
            shade: 0,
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
            shade: 0,
        }
    }
}

/// Source-captured rest pose from `mcap/SPECIAL/MS2Ka1.cc0` frame 0
/// (campaign humanoid `SET.TY8` point order, capture-local coordinates
/// `(forward, up, right)`): the neutral upright standing stance with vertical
/// torso/head and flat feet. This constant is used only as the static
/// fallback for synthetic profiles without an `mcap` tree; real profiles load
/// captures from disk.
pub const SOURCE_REST_POINTS: [[f32; 3]; HUMAN_POINT_COUNT] = [
    [1.03, 285.51, -3.22],
    [102.74, 248.70, 20.39],
    [18.62, 282.03, -0.45],
    [-0.08, 247.58, -4.42],
    [-0.00, 141.90, 0.00],
    [-12.42, 228.14, 24.50],
    [1.96, 224.68, -34.94],
    [-12.95, 176.02, 35.24],
    [5.09, 176.83, -41.78],
    [-0.67, 140.21, 43.54],
    [18.20, 136.87, -38.98],
    [-9.55, 79.41, 14.61],
    [-0.00, 144.05, 20.87],
    [0.00, 139.75, -20.87],
    [-0.02, 76.74, -18.59],
    [-9.55, 79.41, 14.61],
    [-0.02, 76.74, -18.59],
    [-16.07, 4.65, 18.01],
    [-11.14, 5.92, -22.09],
    [15.21, 0.12, 29.34],
    [19.34, 0.22, -31.97],
    [-0.67, 140.21, 43.54],
    [18.20, 136.87, -38.98],
    [-12.42, 228.14, 24.50],
    [1.96, 224.68, -34.94],
    [64.91, 134.36, 21.87],
    [63.05, 139.73, -20.86],
    [15.21, 0.12, 29.34],
    [19.34, 0.22, -31.97],
    [27.13, 59.12, 62.34],
    [1.79, 133.04, 45.21],
    [57.48, 139.78, -11.83],
    [45.71, 53.03, -33.10],
    [20.82, 128.87, -38.42],
    [53.46, 152.49, 30.70],
];

/// One character pose in capture-local coordinates `(forward, up, right)`.
///
/// Use [`CharacterProfile::sample_skeleton`] to obtain a posed skeleton with
/// proportions/breathing applied; [`CharacterSkeleton::rest`] is the captured
/// static fallback pose for synthetic profiles without `mcap` assets.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterSkeleton {
    pub points: [[f32; 3]; HUMAN_POINT_COUNT],
}

impl Default for CharacterSkeleton {
    fn default() -> Self {
        Self::rest()
    }
}

impl CharacterSkeleton {
    /// Construct from capture-local skeleton points.
    pub fn from_points(points: [[f32; 3]; HUMAN_POINT_COUNT]) -> Self {
        Self { points }
    }

    /// Captured static rest pose (`mcap/SPECIAL/MS2Ka1.cc0` frame 0).
    pub fn rest() -> Self {
        Self {
            points: SOURCE_REST_POINTS,
        }
    }

    /// Access one skeleton point.
    pub fn point(&self, index: usize) -> Option<[f32; 3]> {
        self.points.get(index).copied()
    }

    /// Local `(P3, P2)` bone endpoints for a profile part using the retail
    /// humanoid `SET.TY8` mapping.
    ///
    /// `P3 = points[b]`, `P2 = points[a]` matches the renderer call in
    /// `0x004f9de4` -> `0x0040f2b0` (`P = P3 + (P2 - P3) * anchor`).
    pub fn part_bone(&self, part: &str) -> Option<([f32; 3], [f32; 3])> {
        self.part_bone_with_rig(&SkeletonRig::humanoid(), part)
    }

    /// Local `(P3, P2)` endpoints for `part` using `rig`.
    pub fn part_bone_with_rig(
        &self,
        rig: &SkeletonRig,
        part: &str,
    ) -> Option<([f32; 3], [f32; 3])> {
        let limb = rig.limb(part)?;
        let a = *self.points.get(limb.points[0])?;
        let b = *self.points.get(limb.points[1])?;
        Some((b, a))
    }

    /// World-space `(P3, P2)` endpoints using the retail humanoid mapping.
    pub fn world_part_bone(
        &self,
        part: &str,
        position: [f32; 3],
        facing: f32,
    ) -> Option<([f32; 3], [f32; 3])> {
        self.world_part_bone_with_rig(&SkeletonRig::humanoid(), part, position, facing)
    }

    /// World-space `(P3, P2)` endpoints using `rig`.
    pub fn world_part_bone_with_rig(
        &self,
        rig: &SkeletonRig,
        part: &str,
        position: [f32; 3],
        facing: f32,
    ) -> Option<([f32; 3], [f32; 3])> {
        let (p3, p2) = self.part_bone_with_rig(rig, part)?;
        Some((
            transform_capture_point(position, facing, p3),
            transform_capture_point(position, facing, p2),
        ))
    }

    /// Compatibility helper: without a profile motion source this returns
    /// the captured rest pose; use [`CharacterProfile::sample_skeleton`] for
    /// animated captures.
    pub fn for_animation_pose(_pose: &CharacterAnimationPose) -> Self {
        Self::rest()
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
        shade: 0,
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

/// Yaw angle of the `.ty7` record that shows a character at `position` facing
/// `facing` to a camera at `eye`.
///
/// `.ty7` record `rotation=0` is the front view (the character faces the
/// camera). Increasing rotation turns the character's face toward screen
/// right: `+PI/2` is the screen-right profile, `PI` is the back view, and
/// `-PI/2` (`3*PI/2`) is the screen-left profile. The camera bearing from the
/// character to the eye is therefore subtracted from the actor facing yaw.
/// [`Ty7Part::select_frame`] wraps the nearest-record search modulo `2*PI`.
pub fn view_selection_rotation(facing: f32, position: [f32; 3], eye: [f32; 3]) -> f32 {
    if !facing.is_finite()
        || !position.iter().all(|value| value.is_finite())
        || !eye.iter().all(|value| value.is_finite())
    {
        return 0.0;
    }
    let to_eye_yaw = (eye[1] - position[1]).atan2(eye[0] - position[0]);
    if !to_eye_yaw.is_finite() {
        return 0.0;
    }
    facing - to_eye_yaw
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
    let selection_rotation = view_selection_rotation(facing, world_position, eye);
    let rig = profile.rig();
    let mut quads = Vec::new();
    for (part_name, part) in &profile.parts {
        let Some((p3, p2)) =
            skeleton.world_part_bone_with_rig(&rig, part_name, world_position, facing)
        else {
            continue;
        };
        let (scale, anchor) = profile.part_scaling(part_name);
        let Some(view) = compute_part_view(p3, p2, scale, anchor, eye) else {
            continue;
        };
        let Some((_, record)) = part.select_frame(selection_rotation, view.elevation) else {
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
/// The source capture selected for `pose.clip_kind` (and capture pose name for
/// scripted captures) is sampled at the frame derived from the snapshot's
/// normalized progress, then transformed by `proportions.dat` and the source
/// breathing modifier. Each `.ty7` part is sized from its world-space bone
/// length and projected through `camera` into `output_size`; parts behind the
/// near clip are rejected as a whole. A shade byte of `-128` suppresses the
/// whole character, matching `0x004f9de4`.
pub fn compose_character_sprites_animated(
    profile: &CharacterProfile,
    pose: &CharacterAnimationPose,
    world_position: [f32; 3],
    camera: Camera,
    output_size: (u32, u32),
) -> Vec<SpriteQuad> {
    if pose.shade == -128 {
        return Vec::new();
    }
    let skeleton = profile.sample_skeleton(pose);
    let facing = if pose.rotation.is_finite() {
        pose.rotation
    } else {
        0.0
    };
    let mut quads = compose_character_quads(
        profile,
        &skeleton,
        world_position,
        facing,
        camera,
        output_size,
    );
    for quad in &mut quads {
        quad.shade = pose.shade;
    }
    quads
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
        let color = shade_color(quad.shade, ShadeOptions::retail());
        let mut vertices = Vec::with_capacity(6);
        let mut corner_vertices = [Vertex::new(0.0, 0.0, 0.0, 0.0, 0.0, color); 4];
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
            corner_vertices[index] = Vertex::new(sx, sy, z.clamp(0.0, 1.0), u, v, color);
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
    let select_yaw = view_selection_rotation(rotation, view.anchor, rotated.eye);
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
