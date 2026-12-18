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
//! Profile assembly (exact part offsets, per-part scaling, and animation pose
//! selection in `0x004f98xx`) is not fully traced in the research notes. This
//! module implements the evidenced parts: profile directory loading,
//! `proportions.dat`/`scaling.dat` parsing, nearest `(rotation, elevation)`
//! frame selection, and a documented upright part-stack layout so a visible
//! character billboard can be composed and tested. Remaining work: exact
//! skeleton transforms, actor animation frame state, and per-part shading.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::renderer::{
    AlphaTest, Color, CompareFunction, DrawState, FilterMode, Quad, Rect, Renderer, TextureId,
    UvRect,
};

use super::Render3dError;
use super::pages::decode_b16_page_rgba;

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
}

impl Ty7Record {
    /// Page-normalized bounding-box UV rectangle of the record's sprite
    /// (`pixel / 256`; the original high-word `1/256` conversion).
    pub fn uv_rect(&self) -> UvRect {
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
        UvRect::new(clamp(min_u), clamp(min_v), clamp(max_u), clamp(max_v))
    }

    /// Projected source aspect ratio (`width / height`) from the UV bbox.
    pub fn source_aspect(&self) -> f32 {
        let rect = self.uv_rect();
        let w = (rect.u1 - rect.u0) * 256.0;
        let h = (rect.v1 - rect.v0) * 256.0;
        if h <= 0.0 { 1.0 } else { w / h }
    }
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
                    records.push(Ty7Record {
                        rotation: completed.rotation,
                        elevation: completed.elevation,
                        tpage: completed.tpage,
                        uv_corners: completed
                            .uv_corners
                            .ok_or_else(|| "record is missing u,v".to_owned())?,
                        original_corners: completed.original_corners.unwrap_or([[0.0; 2]; 4]),
                        ratio: completed.ratio,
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

/// One screen-space textured sprite quad from a selected `.ty7` record.
///
/// `dest` is authored in 640x480 virtual canvas units; the renderer scales it
/// to the output frame through [`Renderer::draw_ui_quad_with_state`].
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteQuad {
    pub part: String,
    pub page_slot: u8,
    pub uv: [[f32; 2]; 4],
    pub dest: Rect,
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

/// Default upright part-stack layout fractions `(x_center, y_top, width, height)`
/// relative to the character's screen anchor (feet at `anchor`, total `height`).
/// These are documented approximations pending the exact `0x004f98xx` part
/// transforms.
fn default_part_layout(part: &str) -> Option<(f32, f32, f32, f32)> {
    match part {
        "foot" => Some((0.44, 0.90, 0.12, 0.10)),
        "rfoot" => Some((0.56, 0.90, 0.12, 0.10)),
        "lleg" | "uleg" => Some((0.44, 0.52, 0.13, 0.40)),
        "rlleg" | "ruleg" | "rleg" => Some((0.56, 0.52, 0.13, 0.40)),
        "body" => Some((0.50, 0.24, 0.34, 0.44)),
        "larm" | "rlarm" => Some((0.31, 0.34, 0.11, 0.34)),
        "ruarm" | "uarm" => Some((0.69, 0.34, 0.11, 0.34)),
        "head" => Some((0.50, 0.00, 0.26, 0.30)),
        "sword" => Some((0.78, 0.30, 0.14, 0.45)),
        _ => None,
    }
}

/// Animation-driven pose inputs for one character billboard.
///
/// The `.ty7` format stores pre-rendered `(rotation, elevation)` views, not
/// per-clip frame indices. This pose carries the P8.1.1 animation snapshot
/// values that select the profile view (`rotation`, `elevation`) and drive a
/// deterministic part-layout offset for the active clip/frame/pose.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterAnimationPose {
    /// Actor rotation in radians (`.ty7` `rotation=` lookup).
    pub rotation: f32,
    /// View elevation in radians (`.ty7` `elevation=` lookup).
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

/// Compose an upright billboard part stack for `profile` at a screen anchor.
///
/// `anchor` is the screen position of the character's feet (center bottom) in
/// 640x480 virtual canvas units; `height_px` is the full character height in
/// those units. The part stack is an approximation (see module docs). Parts
/// missing from `profile` or without a frame for `(rotation, elevation)` are
/// skipped.
pub fn compose_character_sprites(
    profile: &CharacterProfile,
    rotation: f32,
    elevation: f32,
    anchor: [f32; 2],
    height_px: f32,
) -> Vec<SpriteQuad> {
    compose_character_sprites_layout(profile, rotation, elevation, anchor, height_px, None)
}

/// Compose an animated character billboard for `profile`.
///
/// `pose.rotation` and `pose.elevation` select the nearest `.ty7` record for
/// each part. The animation clip kind, frame index, frame count, and capture
/// pose name apply a deterministic part-layout offset documented as an
/// approximation until exact `0x004f98xx` skeleton transforms are traced.
pub fn compose_character_sprites_animated(
    profile: &CharacterProfile,
    pose: &CharacterAnimationPose,
    anchor: [f32; 2],
    height_px: f32,
) -> Vec<SpriteQuad> {
    compose_character_sprites_layout(
        profile,
        pose.rotation,
        pose.elevation,
        anchor,
        height_px,
        Some(pose),
    )
}

fn pose_part_offset(part: &str, pose: &CharacterAnimationPose) -> (f32, f32) {
    use crate::animation::AnimationClipKind;
    let frame_count = pose.frame_count.max(1);
    let frame = pose.frame_index % frame_count;
    let parity = if frame % 2 == 0 { 1.0 } else { -1.0 };
    let left_leg = matches!(part, "foot" | "lleg" | "uleg");
    let right_leg = matches!(part, "rfoot" | "rlleg" | "ruleg" | "rleg");
    let left_arm = matches!(part, "larm" | "rlarm");
    let right_arm = matches!(part, "ruarm" | "uarm" | "sword");
    let torso = matches!(part, "body" | "head");
    match pose.clip_kind {
        AnimationClipKind::Idle => {
            let bob = if frame % 4 == 2 { -0.008 } else { 0.0 };
            (0.0, bob)
        }
        AnimationClipKind::Walk | AnimationClipKind::Run => {
            let amp = if pose.clip_kind == AnimationClipKind::Run {
                0.05
            } else {
                0.032
            };
            let bob = if frame % 2 == 0 { 0.0 } else { -0.02 };
            if left_leg {
                (parity * amp, 0.0)
            } else if right_leg {
                (-parity * amp, 0.0)
            } else if left_arm {
                (-parity * amp * 0.8, 0.0)
            } else if right_arm {
                (parity * amp * 0.8, 0.0)
            } else if torso {
                (0.0, bob)
            } else {
                (0.0, bob)
            }
        }
        AnimationClipKind::Attack => {
            let progress = if frame_count > 1 {
                frame as f32 / (frame_count - 1) as f32
            } else {
                0.0
            };
            if right_arm {
                (0.03 + progress * 0.10, -progress * 0.03)
            } else if left_arm {
                (-progress * 0.04, 0.0)
            } else if torso {
                (progress * 0.015, -progress * 0.01)
            } else {
                (0.0, 0.0)
            }
        }
        AnimationClipKind::Hurt => {
            let lean = if frame % 2 == 0 { -0.05 } else { 0.035 };
            if torso || left_arm || right_arm {
                (lean, 0.01)
            } else {
                (0.0, 0.0)
            }
        }
        AnimationClipKind::Capture => {
            let base = pose.pose.as_deref().map_or(0.0, |name| {
                let hash = name.bytes().fold(2_166_136_261u32, |hash, byte| {
                    (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
                });
                ((hash % 7) as f32 - 3.0) * 0.012
            });
            let frame_shift = (frame % 4) as f32 * 0.008;
            if left_arm {
                (base - frame_shift, -0.02)
            } else if right_arm {
                (base + frame_shift, -0.02)
            } else if torso {
                (base * 0.5, 0.0)
            } else {
                (0.0, 0.0)
            }
        }
        AnimationClipKind::Death => {
            let sink = (frame + 1) as f32 / frame_count as f32;
            (0.0, sink * 0.10)
        }
    }
}

fn compose_character_sprites_layout(
    profile: &CharacterProfile,
    rotation: f32,
    elevation: f32,
    anchor: [f32; 2],
    height_px: f32,
    pose: Option<&CharacterAnimationPose>,
) -> Vec<SpriteQuad> {
    if height_px <= 0.0 {
        return Vec::new();
    }
    let mut quads = Vec::new();
    let frames = select_profile_frames(profile, rotation, elevation);
    let order = [
        "foot", "rfoot", "lleg", "rlleg", "uleg", "ruleg", "body", "larm", "rlarm", "ruarm",
        "uarm", "head", "sword",
    ];
    for part_name in order {
        let Some(selected) = frames.get(part_name) else {
            continue;
        };
        let Some((cx, y_frac, w_frac, h_frac)) = default_part_layout(part_name) else {
            continue;
        };
        let record = selected.record;
        let rect = record.uv_rect();
        if (rect.u1 - rect.u0) <= 0.0 || (rect.v1 - rect.v0) <= 0.0 {
            continue;
        }
        let (dx, dy) = pose
            .map(|pose| pose_part_offset(part_name, pose))
            .unwrap_or((0.0, 0.0));
        let dest = Rect::new(
            anchor[0] - w_frac * height_px * 0.5 + (cx - 0.5 + dx) * height_px,
            anchor[1] - height_px + (y_frac + dy) * height_px,
            w_frac * height_px,
            h_frac * height_px,
        );
        quads.push(SpriteQuad {
            part: part_name.to_owned(),
            page_slot: record.tpage.min(255) as u8,
            uv: [
                [rect.u0, rect.v0],
                [rect.u1, rect.v0],
                [rect.u1, rect.v1],
                [rect.u0, rect.v1],
            ],
            dest,
        });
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

    /// Draw one sprite quad with alpha-test cutout and straight-alpha blending.
    pub fn draw_quad(
        &mut self,
        renderer: &mut Renderer,
        quad: &SpriteQuad,
    ) -> Result<bool, Render3dError> {
        let Some(texture) = self.upload_slot(renderer, quad.page_slot)? else {
            return Ok(false);
        };
        let (min_u, min_v, max_u, max_v) = quad.uv.iter().fold(
            (
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ),
            |(min_u, min_v, max_u, max_v), uv| {
                (
                    min_u.min(uv[0]),
                    min_v.min(uv[1]),
                    max_u.max(uv[0]),
                    max_v.max(uv[1]),
                )
            },
        );
        let texture_quad = Quad::textured(texture, quad.dest)
            .with_uv(UvRect::new(min_u, min_v, max_u, max_v))
            .with_color(Color::rgb(200, 185, 170))
            .with_filter(FilterMode::Nearest);
        let state = DrawState::new(
            crate::renderer::BlendState::STRAIGHT_ALPHA,
            CompareFunction::Always,
            false,
            AlphaTest::GREATER_ZERO,
        );
        // Sprite quads are authored in the 640x480 screen canvas, so draw them
        // through the UI path to scale with the output frame.
        renderer.draw_ui_quad_with_state(&texture_quad, state)?;
        Ok(true)
    }

    /// Draw all sprite quads in order.
    pub fn draw_quads(
        &mut self,
        renderer: &mut Renderer,
        quads: &[SpriteQuad],
    ) -> Result<usize, Render3dError> {
        let mut drawn = 0usize;
        for quad in quads {
            if self.draw_quad(renderer, quad)? {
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

/// Helper used by tests and callers that need a single selected part quad
/// placed in a destination rectangle.
pub fn sprite_quad_for_part(
    part_name: &str,
    part: &Ty7Part,
    rotation: f32,
    elevation: f32,
    dest: Rect,
) -> Option<SpriteQuad> {
    let (_, record) = part.select_frame(rotation, elevation)?;
    let rect = record.uv_rect();
    Some(SpriteQuad {
        part: part_name.to_owned(),
        page_slot: record.tpage.min(255) as u8,
        uv: [
            [rect.u0, rect.v0],
            [rect.u1, rect.v0],
            [rect.u1, rect.v1],
            [rect.u0, rect.v1],
        ],
        dest,
    })
}

/// Unused marker to keep `Color` available for future tint options.
#[allow(dead_code)]
const _SPRITE_WHITE: Color = Color::WHITE;
/// Unused marker for `UvRect` construction helper documentation.
#[allow(dead_code)]
const _FULL_UV: UvRect = UvRect::FULL;
