//! Source-accurate character skeleton/motion data.
//!
//! Humanoid NPC poses come from `mcap/<CTYPE>` captures:
//! - `.cc0`: per-point keyframes (u32 duration count, u16 durations, then
//!   `(count+1)` `f32 x,y,z` keys). Record 0 is the root translation track;
//!   records `1..=35` are skeleton points `0..=34`. Idle uses frame 0 of
//!   `SPECIAL/MS2Ka1.cc0` ([`SOURCE_IDLE_CAPTURE`]), a neutral upright
//!   standing capture.
//! - `.mpb` + `.trk`: per-frame flat skeleton points (leading point-count
//!   float per frame) and a 4-float root translation record per frame.
//! - `.rft`: two rows of per-frame floats used by the movement controllers.
//!
//! Limb endpoints come from `mcap/<CTYPE>/SET.TY8`. Proportions follow the
//! point transforms in `data/ai.dll` (`0x1004e240`, `0x1004e2b0`,
//! `0x10049280`, `0x100498c0`). Coordinates in captures use
//! `(forward, up, right)` and are transformed to world `(X, Y, Zheight)` by
//! [`transform_capture_point`].

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::Render3dError;

/// Number of skeleton capture points for humanoids.
pub const HUMAN_POINT_COUNT: usize = 35;

/// Source neutral standing capture used for the idle/standing pose.
///
/// `mcap/SPECIAL/MS2Ka1.cc0` frame 0 is an upright source stance (torso and
/// head vertical, feet flat, arms at the sides). `NORM/startl.cc0` frame 0 is
/// a walk-start transition that leans the torso and neck forward; it remains
/// the documented fallback for synthetic fixtures without SPECIAL captures.
pub const SOURCE_IDLE_CAPTURE: &str = "MS2Ka1.cc0";

/// Humanoid limb mapping from `mcap/MALE/SET.TY8`.
///
/// Each entry is `(limb name, point type, [point a, point b, point c])`.
/// The renderer uses `point a` as `P2` and `point b` as `P3` (the original
/// `0x0040f2b0` call receives endpoints in that order).
pub const HUMAN_LIMBS: [(&str, u8, [usize; 3]); 14] = [
    ("head", 1, [0, 3, 2]),
    ("ruarm", 1, [5, 7, 21]),
    ("rlarm", 1, [7, 9, 23]),
    ("uarm", 1, [6, 8, 22]),
    ("larm", 1, [8, 10, 24]),
    ("ruleg", 1, [12, 15, 25]),
    ("rlleg", 1, [15, 17, 27]),
    ("uleg", 1, [13, 16, 26]),
    ("lleg", 1, [16, 18, 28]),
    ("rfoot", 1, [17, 19, 11]),
    ("foot", 1, [18, 20, 14]),
    ("body", 1, [3, 4, 1]),
    ("sword1", 1, [29, 30, 31]),
    ("sword2", 1, [32, 33, 34]),
];

/// One parsed `SET.TY8` limb.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkeletonLimb {
    pub name: String,
    /// `0` = two points, `1` = three points.
    pub kind: u8,
    pub points: [usize; 3],
}

/// Parsed `SET.TY8` skeleton point mapping.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkeletonRig {
    pub limbs: Vec<SkeletonLimb>,
}

fn value_number(value: &str) -> &str {
    value.trim_matches(|c: char| !c.is_ascii_digit())
}

impl SkeletonRig {
    /// Humanoid mapping from the retail `MALE/FEMALE/GIRL` `SET.TY8`.
    pub fn humanoid() -> Self {
        Self {
            limbs: HUMAN_LIMBS
                .iter()
                .map(|&(name, kind, points)| SkeletonLimb {
                    name: name.to_owned(),
                    kind,
                    points,
                })
                .collect(),
        }
    }

    /// Parse the `.ty8` text mapping (`limbs=`, `limb=`, `type=`, `point=`).
    pub fn parse_ty8(text: &str) -> Result<Self, String> {
        let mut limbs: Vec<SkeletonLimb> = Vec::new();
        let mut expected_limbs: Option<usize> = None;
        let mut current: Option<SkeletonLimb> = None;
        let mut next_point = 0usize;
        for (line_number, raw) in text.lines().enumerate() {
            let line = raw.trim_matches(|c: char| c.is_whitespace() || c.is_control());
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("line {}: expected key=value", line_number + 1));
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            match key.as_str() {
                "limbs" => {
                    expected_limbs = Some(value_number(value).parse::<usize>().map_err(
                        |_| format!("invalid limbs value '{value}'"),
                    )?);
                }
                "limb" => {
                    if let Some(limb) = current.take() {
                        limbs.push(limb);
                    }
                    if value.is_empty() {
                        return Err(format!("line {}: empty limb name", line_number + 1));
                    }
                    current = Some(SkeletonLimb {
                        name: value.to_ascii_lowercase(),
                        kind: 0,
                        points: [0; 3],
                    });
                    next_point = 0;
                }
                "type" => {
                    let limb = current
                        .as_mut()
                        .ok_or_else(|| format!("line {}: type before limb", line_number + 1))?;
                    limb.kind = value_number(value)
                        .parse::<u8>()
                        .map_err(|_| format!("invalid type value '{value}'"))?;
                }
                "point" => {
                    let limb = current
                        .as_mut()
                        .ok_or_else(|| format!("line {}: point before limb", line_number + 1))?;
                    if next_point >= 3 {
                        return Err(format!("line {}: too many points", line_number + 1));
                    }
                    limb.points[next_point] = value_number(value)
                        .parse::<usize>()
                        .map_err(|_| format!("invalid point value '{value}'"))?;
                    next_point += 1;
                }
                _ => {}
            }
        }
        if let Some(limb) = current.take() {
            limbs.push(limb);
        }
        if let Some(expected) = expected_limbs {
            if limbs.len() != expected {
                return Err(format!(
                    "limbs declares {expected} entries but {} were parsed",
                    limbs.len()
                ));
            }
        }
        for limb in &limbs {
            let needed = if limb.kind == 0 { 2 } else { 3 };
            if limb.points[..needed]
                .iter()
                .any(|&point| point >= HUMAN_POINT_COUNT)
            {
                return Err(format!(
                    "limb '{}' references a point outside 0..{HUMAN_POINT_COUNT}",
                    limb.name
                ));
            }
        }
        Ok(Self { limbs })
    }

    /// Load one `SET.TY8` file.
    pub fn load(path: &Path) -> Result<Self, Render3dError> {
        let bytes = fs::read(path).map_err(|err| Render3dError::Io {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;
        let text = String::from_utf8_lossy(&bytes);
        Self::parse_ty8(&text).map_err(|message| Render3dError::InvalidData {
            path: path.to_path_buf(),
            message,
        })
    }

    /// Find a limb by profile part name (case-insensitive).
    pub fn limb(&self, name: &str) -> Option<&SkeletonLimb> {
        self.limbs
            .iter()
            .find(|limb| limb.name.eq_ignore_ascii_case(name))
    }
}

/// One parsed `.cc0` point track.
#[derive(Debug, Clone, PartialEq)]
pub struct Cc0Record {
    pub durations: Vec<u16>,
    pub keys: Vec<[f32; 3]>,
}

/// Parsed `.cc0` keyframe capture.
#[derive(Debug, Clone, PartialEq)]
pub struct Cc0Capture {
    pub frame_count: u32,
    pub records: Vec<Cc0Record>,
}

impl Cc0Record {
    /// Sample this track at `frame` using the original cumulative `u16`
    /// duration interpolation (`0x10044b90`).
    pub fn sample(&self, frame: u32) -> [f32; 3] {
        if self.keys.is_empty() {
            return [0.0; 3];
        }
        if frame == 0 || self.keys.len() == 1 {
            return self.keys[0];
        }
        let mut start = 0u32;
        for (index, &duration) in self.durations.iter().enumerate() {
            let end = start + u32::from(duration);
            if frame == end {
                return self.keys[index + 1];
            }
            if frame < end {
                let span = u32::from(duration).max(1) as f32;
                let factor = (frame - start) as f32 / span;
                let a = self.keys[index];
                let b = self.keys[index + 1];
                return [
                    a[0] + (b[0] - a[0]) * factor,
                    a[1] + (b[1] - a[1]) * factor,
                    a[2] + (b[2] - a[2]) * factor,
                ];
            }
            start = end;
        }
        self.keys[self.keys.len() - 1]
    }
}

impl Cc0Capture {
    /// Parse a retail `.cc0` binary. Validates the header, all 36 humanoid
    /// records, and each record's duration sum.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 4 {
            return Err("cc0 file is shorter than its header".to_owned());
        }
        let header = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let mut offset = 4usize;
        let mut records = Vec::new();
        while offset < bytes.len() {
            if bytes.len() - offset < 4 {
                return Err("truncated record header".to_owned());
            }
            let n = u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]) as usize;
            offset += 4;
            let durations_bytes = n
                .checked_mul(2)
                .ok_or_else(|| "record duration size overflow".to_owned())?;
            let keys_count = n
                .checked_add(1)
                .ok_or_else(|| "record key count overflow".to_owned())?;
            let keys_bytes = keys_count
                .checked_mul(12)
                .ok_or_else(|| "record key size overflow".to_owned())?;
            let record_bytes = durations_bytes
                .checked_add(keys_bytes)
                .ok_or_else(|| "record size overflow".to_owned())?;
            if bytes.len() - offset < record_bytes {
                return Err(format!(
                    "record at offset {} needs {record_bytes} bytes, {} remain",
                    offset - 4,
                    bytes.len() - offset
                ));
            }
            let mut durations = Vec::with_capacity(n);
            for index in 0..n {
                let start = offset + index * 2;
                durations.push(u16::from_le_bytes([bytes[start], bytes[start + 1]]));
            }
            offset += durations_bytes;
            let mut keys = Vec::with_capacity(keys_count);
            for index in 0..keys_count {
                let start = offset + index * 12;
                let read = |at: usize| {
                    f32::from_le_bytes([
                        bytes[at],
                        bytes[at + 1],
                        bytes[at + 2],
                        bytes[at + 3],
                    ])
                };
                let x = read(start);
                let y = read(start + 4);
                let z = read(start + 8);
                if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                    return Err(format!(
                        "record {} key {} contains non-finite values",
                        records.len(),
                        index
                    ));
                }
                keys.push([x, y, z]);
            }
            offset += keys_bytes;
            records.push(Cc0Record { durations, keys });
        }
        if records.len() < HUMAN_POINT_COUNT + 1 {
            return Err(format!(
                "cc0 has {} records, expected at least {}",
                records.len(),
                HUMAN_POINT_COUNT + 1
            ));
        }
        let header_frames = header.max(1);
        if records[0].keys.len() as u32 != header_frames {
            return Err(format!(
                "cc0 header declares {header_frames} frames but root record has {} keys",
                records[0].keys.len()
            ));
        }
        let expected_sum = header_frames.saturating_sub(1);
        for (index, record) in records.iter().enumerate() {
            if record.keys.len() != record.durations.len() + 1 {
                return Err(format!("record {index} has inconsistent key count"));
            }
            let sum: u32 = record.durations.iter().map(|&d| u32::from(d)).sum();
            if sum != expected_sum {
                return Err(format!(
                    "record {index} duration sum {sum} does not match {expected_sum}"
                ));
            }
        }
        Ok(Self {
            frame_count: header_frames,
            records,
        })
    }

    /// Root translation track (record 0).
    pub fn sample_root(&self, frame: u32) -> [f32; 3] {
        let frame = frame.min(self.frame_count.saturating_sub(1));
        self.records[0].sample(frame)
    }

    /// Sample skeleton point `point_index` (`0..35`) at `frame`.
    pub fn sample_point(&self, frame: u32, point_index: usize, out: &mut [f32; 3]) {
        let frame = frame.min(self.frame_count.saturating_sub(1));
        let record = point_index + 1;
        if let Some(record) = self.records.get(record) {
            *out = record.sample(frame);
        }
    }
}

/// Intermediate `.mpb` per-frame skeleton points.
#[derive(Debug, Clone, PartialEq)]
pub struct MpbCapture {
    pub point_count: usize,
    pub frame_count: u32,
    pub points: Vec<Vec<[f32; 3]>>,
}

impl MpbCapture {
    /// Parse `.mpb`: each frame is `f32 point_count` followed by
    /// `point_count` `f32 x,y,z` triples.
    pub fn parse(bytes: &[u8], point_count: usize) -> Result<Self, String> {
        if point_count == 0 {
            return Err("mpb point count cannot be zero".to_owned());
        }
        let stride = point_count
            .checked_mul(12)
            .and_then(|value| value.checked_add(4))
            .ok_or_else(|| "mpb stride overflow".to_owned())?;
        if bytes.is_empty() || bytes.len() % stride != 0 {
            return Err(format!(
                "mpb size {} is not a positive multiple of frame stride {stride}",
                bytes.len()
            ));
        }
        let frame_count = (bytes.len() / stride) as u32;
        let mut frames = Vec::with_capacity(frame_count as usize);
        for frame in 0..frame_count as usize {
            let base = frame * stride;
            let count = f32::from_le_bytes([
                bytes[base],
                bytes[base + 1],
                bytes[base + 2],
                bytes[base + 3],
            ]);
            if !count.is_finite() {
                return Err(format!("mpb frame {frame} has a non-finite header"));
            }
            let mut points = Vec::with_capacity(point_count);
            for point in 0..point_count {
                let start = base + 4 + point * 12;
                let read = |at: usize| {
                    f32::from_le_bytes([
                        bytes[at],
                        bytes[at + 1],
                        bytes[at + 2],
                        bytes[at + 3],
                    ])
                };
                let x = read(start);
                let y = read(start + 4);
                let z = read(start + 8);
                if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                    return Err(format!(
                        "mpb frame {frame} point {point} contains non-finite values"
                    ));
                }
                points.push([x, y, z]);
            }
            frames.push(points);
        }
        Ok(Self {
            point_count,
            frame_count,
            points: frames,
        })
    }

    pub fn sample_point(&self, frame: u32, point_index: usize, out: &mut [f32; 3]) {
        let frame = frame.min(self.frame_count.saturating_sub(1)) as usize;
        if let Some(point) = self
            .points
            .get(frame)
            .and_then(|frame_points| frame_points.get(point_index))
        {
            *out = *point;
        }
    }
}

/// Parsed `.trk` root-translation track (4 floats per frame; the first is a
/// constant `1.0` marker, the other three are `x,y,z`).
#[derive(Debug, Clone, PartialEq)]
pub struct TrkCapture {
    pub frames: Vec<[f32; 4]>,
}

impl TrkCapture {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.is_empty() || bytes.len() % 16 != 0 {
            return Err(format!(
                "trk size {} is not a positive multiple of 16",
                bytes.len()
            ));
        }
        let mut frames = Vec::with_capacity(bytes.len() / 16);
        for chunk in bytes.chunks_exact(16) {
            let mut values = [0.0f32; 4];
            for (index, slot) in values.iter_mut().enumerate() {
                let start = index * 4;
                let value = f32::from_le_bytes([
                    chunk[start],
                    chunk[start + 1],
                    chunk[start + 2],
                    chunk[start + 3],
                ]);
                if !value.is_finite() {
                    return Err("trk contains non-finite values".to_owned());
                }
                *slot = value;
            }
            frames.push(values);
        }
        Ok(Self { frames })
    }

    pub fn sample_root(&self, frame: u32) -> Option<[f32; 3]> {
        let entry = self.frames.get(frame as usize)?;
        Some([entry[1], entry[2], entry[3]])
    }
}

/// Parsed `.rft` two-row controller table.
#[derive(Debug, Clone, PartialEq)]
pub struct RftCapture {
    pub rows: usize,
    pub columns: usize,
    pub values: Vec<f32>,
}

impl RftCapture {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 8 {
            return Err("rft file is shorter than its header".to_owned());
        }
        let rows = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        let columns = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let expected = rows
            .checked_mul(columns)
            .and_then(|value| value.checked_mul(4))
            .and_then(|value| value.checked_add(8))
            .ok_or_else(|| "rft size overflow".to_owned())?;
        if bytes.len() != expected {
            return Err(format!(
                "rft declares {rows}x{columns} floats but file is {} bytes",
                bytes.len()
            ));
        }
        let mut values = Vec::with_capacity(rows * columns);
        for chunk in bytes[8..].chunks_exact(4) {
            let value = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            if !value.is_finite() {
                return Err("rft contains non-finite values".to_owned());
            }
            values.push(value);
        }
        Ok(Self {
            rows,
            columns,
            values,
        })
    }

    pub fn get(&self, row: usize, column: usize) -> Option<f32> {
        if row >= self.rows || column >= self.columns {
            return None;
        }
        self.values.get(row * self.columns + column).copied()
    }
}

/// One loaded capture source: `.cc0` or `.mpb` (+ `.trk`).
#[derive(Debug, Clone)]
pub enum CaptureSource {
    Cc0(Cc0Capture),
    Mpb {
        points: MpbCapture,
        root: Option<TrkCapture>,
    },
}

impl CaptureSource {
    pub fn frame_count(&self) -> u32 {
        match self {
            Self::Cc0(capture) => capture.frame_count,
            Self::Mpb { points, .. } => points.frame_count,
        }
    }

    pub fn sample(&self, frame: u32, out: &mut [[f32; 3]; HUMAN_POINT_COUNT]) {
        match self {
            Self::Cc0(capture) => {
                let frame = frame.min(capture.frame_count.saturating_sub(1));
                for (index, point) in out.iter_mut().enumerate() {
                    capture.sample_point(frame, index, point);
                }
            }
            Self::Mpb { points, .. } => {
                let frame = frame.min(points.frame_count.saturating_sub(1));
                for (index, point) in out.iter_mut().enumerate() {
                    points.sample_point(frame, index, point);
                }
            }
        }
    }
}

/// Proportions parsed from `proportions.dat`.
///
/// Defaults match `0x00616538`: `upperbody/leftarm/rightarm = 1.0`,
/// `shoulderwidthoffset = 0.0`, and global `scale = 1.0` (`+0x18`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Proportions {
    pub upper_body: f32,
    pub left_arm: f32,
    pub right_arm: f32,
    pub shoulder_width_offset: f32,
    pub scale: f32,
}

impl Default for Proportions {
    fn default() -> Self {
        Self {
            upper_body: 1.0,
            left_arm: 1.0,
            right_arm: 1.0,
            shoulder_width_offset: 0.0,
            scale: 1.0,
        }
    }
}

/// Point flags from `0x10084148` (upper-body proportion).
pub const UPPER_BODY_POINTS: [bool; HUMAN_POINT_COUNT] = [
    true, true, true, true, false, true, true, true, true, true, true, false, false, false,
    false, false, false, false, false, false, false, true, true, true, true, false, false, false,
    false, true, true, true, true, true, true,
];
/// Point flags from `0x100841d4` (left-arm proportion).
pub const LEFT_ARM_POINTS: [bool; HUMAN_POINT_COUNT] = [
    false, false, false, false, false, false, false, false, true, false, true, false, false,
    false, false, false, false, false, false, false, false, false, true, false, true, false,
    false, false, false, false, false, false, true, true, true,
];
/// Point flags from `0x10084260` (right-arm proportion).
pub const RIGHT_ARM_POINTS: [bool; HUMAN_POINT_COUNT] = [
    false, false, false, false, false, false, false, true, false, true, false, false, false,
    false, false, false, false, false, false, false, false, true, false, true, false, false,
    false, false, false, true, true, true, false, false, false,
];
/// Shoulder-width branch A points from `0x100493cc` (`-= offset * (P6-P5)`).
pub const SHOULDER_BRANCH_A: [bool; HUMAN_POINT_COUNT] = [
    false, false, false, false, false, true, false, true, false, true, false, false, false,
    false, false, false, false, false, false, false, false, true, false, true, false, false,
    false, false, false, true, true, true, false, false, false,
];
/// Shoulder-width branch B points (`+= offset * (P6-P5)`).
pub const SHOULDER_BRANCH_B: [bool; HUMAN_POINT_COUNT] = [
    false, false, false, false, false, false, true, false, true, false, true, false, false,
    false, false, false, false, false, false, false, false, false, true, false, true, false,
    false, false, false, false, false, false, true, true, true,
];
/// Breathing flag table from `0x100495dc`: `0` = relative to P3-P4,
/// `1` = relative to P5-P4, `2` = relative to P6-P4, `3` = unchanged.
pub const BREATH_POINT_GROUPS: [u8; HUMAN_POINT_COUNT] = [
    0, 0, 0, 0, 3, 1, 2, 1, 2, 1, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 1, 2, 1, 2, 3, 3, 3, 3,
    1, 1, 1, 2, 2, 2,
];

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul(a: [f32; 3], scale: f32) -> [f32; 3] {
    [a[0] * scale, a[1] * scale, a[2] * scale]
}

fn length(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

impl Proportions {
    pub fn is_identity(&self) -> bool {
        (self.upper_body - 1.0).abs() < 1e-8
            && (self.left_arm - 1.0).abs() < 1e-8
            && (self.right_arm - 1.0).abs() < 1e-8
            && self.shoulder_width_offset.abs() < 1e-8
            && (self.scale - 1.0).abs() < 1e-8
    }

    /// Apply the source proportion modifier chain in wrapper order:
    /// scale -> upperbody -> leftarm -> rightarm -> shoulder width ->
    /// girl foot fix (`ctype == 3`). Non-finite fields fall back to identity.
    pub fn apply(&self, points: &mut [[f32; 3]; HUMAN_POINT_COUNT], ctype: u8) {
        let scale = if self.scale.is_finite() { self.scale } else { 1.0 };
        if (scale - 1.0).abs() > 1e-8 {
            for point in points.iter_mut() {
                *point = mul(*point, scale);
            }
        }
        if self.upper_body.is_finite() && (self.upper_body - 1.0).abs() > 1e-8 {
            let factor = self.upper_body;
            let anchor = points[4];
            for (index, point) in points.iter_mut().enumerate() {
                if UPPER_BODY_POINTS[index] {
                    *point = add(mul(*point, factor), mul(anchor, 1.0 - factor));
                }
            }
        }
        if self.left_arm.is_finite() && (self.left_arm - 1.0).abs() > 1e-8 {
            let factor = self.left_arm;
            let anchor = points[6];
            for (index, point) in points.iter_mut().enumerate() {
                if LEFT_ARM_POINTS[index] {
                    *point = add(mul(*point, factor), mul(anchor, 1.0 - factor));
                }
            }
        }
        if self.right_arm.is_finite() && (self.right_arm - 1.0).abs() > 1e-8 {
            let factor = self.right_arm;
            let anchor = points[6];
            for (index, point) in points.iter_mut().enumerate() {
                if RIGHT_ARM_POINTS[index] {
                    *point = add(mul(*point, factor), mul(anchor, 1.0 - factor));
                }
            }
        }
        if self.shoulder_width_offset.is_finite() && self.shoulder_width_offset.abs() > 1e-8 {
            let offset = self.shoulder_width_offset;
            let delta = sub(points[6], points[5]);
            for (index, point) in points.iter_mut().enumerate() {
                if SHOULDER_BRANCH_A[index] {
                    *point = sub(*point, mul(delta, offset));
                } else if SHOULDER_BRANCH_B[index] {
                    *point = add(*point, mul(delta, offset));
                }
            }
        }
        if ctype == 3 {
            apply_girl_foot_fix(points);
        }
    }
}

/// `1007e508` (`<girlfootfix>`) point transform for foot points 17..=20.
fn apply_girl_foot_fix(points: &mut [[f32; 3]; HUMAN_POINT_COUNT]) {
    let source = *points;
    for &index in &[17usize, 18usize] {
        let p = source[index];
        let d = sub(source[index - 2], p);
        let len = length(d);
        if len > 1e-5 {
            points[index] = add(p, mul(d, 8.5 / len));
        }
    }
    for &index in &[19usize, 20usize] {
        let p = source[index];
        let d1 = sub(source[index - 2], p);
        let anchor = if index == 19 { 11 } else { 14 };
        let d2 = sub(source[anchor], p);
        let l1 = length(d1);
        let l2 = length(d2);
        let mut result = p;
        if l1 > 1e-5 {
            result = add(result, mul(d1, 6.0 / l1));
        }
        if l2 > 1e-5 {
            result = add(result, mul(d2, 1.0 / l2));
        }
        points[index] = result;
    }
}

/// Idle breathing factor from `0x10033f40` / `0x100493f0`.
///
/// `tick` is the original 0..480 triangle phase. The source computes
/// `sin(x)^2 * 0.0275 + 0.98625` where `x` ramps over 120 ticks, holds at 1
/// for 120 ticks, ramps back down, and stays at 0 thereafter.
pub fn breath_factor(tick: f32) -> f32 {
    let t = if tick.is_finite() { tick } else { 0.0 };
    let x = if t < 120.0 {
        t * 0.008333_334
    } else if t < 240.0 {
        1.0
    } else if t < 360.0 {
        (360.0 - t) * 0.008333_334
    } else {
        0.0
    };
    let sin = x.sin();
    sin * sin * 0.0275 + 0.98625
}

/// Apply the `1007e338` breathing/group scale transform to points.
pub fn apply_breath(points: &mut [[f32; 3]; HUMAN_POINT_COUNT], factor: f32) {
    if !factor.is_finite() {
        return;
    }
    let delta = factor - 1.0;
    if delta.abs() < 1e-8 {
        return;
    }
    let p4 = points[4];
    let base = [points[3], points[5], points[6]];
    let offsets = [sub(base[0], p4), sub(base[1], p4), sub(base[2], p4)];
    for (index, point) in points.iter_mut().enumerate() {
        let group = BREATH_POINT_GROUPS[index];
        if group < 3 {
            *point = add(*point, mul(offsets[group as usize], delta));
        }
    }
}

/// `0x00552640` exact local corner calculation.
///
/// `uv_corners` are page pixels, `original_corners` are the original virtual
/// square corners (`99x99` in all retail `.ty7` records), and `ratio` converts
/// the local square units into bone-length multiples. The seam adjustment
/// subtracts `255/256 = 0.99609375` from each coordinate whose value is not
/// less than both adjacent corners in that axis.
pub fn compute_local_corners_exact(
    uv_corners: [[f32; 2]; 4],
    original_corners: [[f32; 2]; 4],
    ratio: f32,
) -> [[f32; 2]; 4] {
    let mut out = [[0.0f32; 2]; 4];
    if !ratio.is_finite() {
        return out;
    }
    let o0 = original_corners[0];
    let o1 = original_corners[1];
    let o2 = original_corners[2];
    let o3 = original_corners[3];
    let center_x = ((o0[0] + o1[0] + o2[0] + o3[0]) / 4.0).trunc();
    let center_y = ((o0[1] + o1[1] + o2[1] + o3[1]) / 4.0).trunc();

    let case_a = (o1[0] - o2[0]).abs() < 1e-6;
    let (dim_x, dim_y) = if case_a {
        ((o1[0] - o0[0]).abs(), (o1[1] - o2[1]).abs())
    } else {
        ((o1[0] - o2[0]).abs(), (o1[1] - o0[1]).abs())
    };
    let min_dim = dim_x.min(dim_y);
    let d0 = [o1[0] - o0[0], o1[1] - o0[1]];
    let d1 = [o1[0] - o2[0], o1[1] - o2[1]];
    let len0 = (d0[0] * d0[0] + d0[1] * d0[1]).sqrt();
    let len1 = (d1[0] * d1[0] + d1[1] * d1[1]).sqrt();
    if min_dim <= 1e-6 || len0 <= 1e-6 || len1 <= 1e-6 || ratio.abs() <= 1e-8 {
        return out;
    }
    let target = min_dim / ratio;
    let axis0 = [d0[0] * target / len0, d0[1] * target / len0];
    let axis1 = [d1[0] * target / len1, d1[1] * target / len1];
    let den0 = axis0[0] * axis0[0] + axis0[1] * axis0[1];
    let den1 = axis1[0] * axis1[0] + axis1[1] * axis1[1];
    const SEAM: f32 = 0.99609375;
    for index in 0..4 {
        let prev = uv_corners[(index + 3) % 4];
        let next = uv_corners[(index + 1) % 4];
        let current = uv_corners[index];
        let mut x = current[0];
        let mut y = current[1];
        if !(x < prev[0] || x < next[0]) {
            x -= SEAM;
        }
        if !(y < prev[1] || y < next[1]) {
            y -= SEAM;
        }
        let dx = x - center_x;
        let dy = y - center_y;
        let lcx = (dx * axis0[0] + dy * axis0[1]) / den0;
        let lcy = (dx * axis1[0] + dy * axis1[1]) / den1;
        out[index] = [
            if lcx.is_finite() { lcx } else { 0.0 },
            if lcy.is_finite() { lcy } else { 0.0 },
        ];
    }
    out
}

/// Transform one capture-local point `(forward, up, right)` into world
/// `(X, Y, Zheight)` for a character at `position` facing `facing` radians.
pub fn transform_capture_point(position: [f32; 3], facing: f32, point: [f32; 3]) -> [f32; 3] {
    let (sin, cos) = facing.sin_cos();
    let forward = [cos, sin];
    // Forward x up in capture axes gives the actor's right-hand side.
    let right = [sin, -cos];
    [
        position[0] + forward[0] * point[0] + right[0] * point[2],
        position[1] + forward[1] * point[0] + right[1] * point[2],
        position[2] + point[1],
    ]
}

fn find_game_root(start: &Path) -> Option<PathBuf> {
    start.ancestors().find_map(|ancestor| {
        let mcap = ancestor.join("mcap");
        if mcap.is_dir() {
            Some(ancestor.to_path_buf())
        } else {
            None
        }
    })
}

fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
        {
            return Some(entry.path());
        }
    }
    None
}

fn read_ctype_names(mcap: &Path) -> Vec<String> {
    let Some(path) = child_ci(mcap, "ctypes.txt") else {
        return vec![
            "male".to_owned(),
            "female".to_owned(),
            "spider".to_owned(),
            "girl".to_owned(),
            "kraken".to_owned(),
            "tentacle".to_owned(),
        ];
    };
    fs::read(path)
        .ok()
        .map(|bytes| {
            String::from_utf8_lossy(&bytes)
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(|line| line.to_ascii_lowercase())
                .collect()
        })
        .filter(|names: &Vec<String>| !names.is_empty())
        .unwrap_or_else(|| vec!["male".to_owned()])
}

fn read_vig_capture_map(path: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(bytes) = fs::read(path) else {
        return map;
    };
    let text = String::from_utf8_lossy(&bytes);
    for line in text.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() >= 2 {
            let name = tokens[0].to_ascii_lowercase();
            let code = tokens[tokens.len() - 1];
            if !name.is_empty() && !code.is_empty() {
                map.insert(name, code.to_owned());
            }
        }
    }
    map
}

/// Profile motion source loaded from the game's `mcap` directories.
#[derive(Debug)]
pub struct CharacterMotion {
    pub ctype: u8,
    pub ctype_name: String,
    pub rig: SkeletonRig,
    pub game_root: PathBuf,
    pub mcap_dir: PathBuf,
    vig_captures: BTreeMap<String, String>,
    cache: Mutex<BTreeMap<String, Option<Arc<CaptureSource>>>>,
}

impl Clone for CharacterMotion {
    fn clone(&self) -> Self {
        Self {
            ctype: self.ctype,
            ctype_name: self.ctype_name.clone(),
            rig: self.rig.clone(),
            game_root: self.game_root.clone(),
            mcap_dir: self.mcap_dir.clone(),
            vig_captures: self.vig_captures.clone(),
            cache: Mutex::new(BTreeMap::new()),
        }
    }
}

impl PartialEq for CharacterMotion {
    fn eq(&self, other: &Self) -> bool {
        self.ctype == other.ctype
            && self.rig == other.rig
            && self.game_root == other.game_root
            && self.vig_captures == other.vig_captures
    }
}

impl CharacterMotion {
    /// Discover and load motion metadata for one profile directory.
    /// Returns `None` when no `mcap` tree exists (synthetic fixtures) or the
    /// profile's `SET.TY8`/ctype folder is unavailable.
    pub fn load_for_profile(profile_dir: &Path) -> Option<Self> {
        let game_root = find_game_root(profile_dir)?;
        let ctype = fs::read(profile_dir.join("type.dat"))
            .ok()
            .and_then(|bytes| bytes.first().copied())
            .filter(|&value| value <= 5)
            .unwrap_or(0);
        let mcap_dir = game_root.join("mcap");
        let names = read_ctype_names(&mcap_dir);
        let ctype_name = names
            .get(ctype as usize)
            .cloned()
            .unwrap_or_else(|| "male".to_owned());
        let ctype_dir = child_ci(&mcap_dir, &ctype_name)
            .or_else(|| child_ci(&mcap_dir, &ctype_name.to_ascii_uppercase()))?;
        let rig_path = child_ci(&ctype_dir, "SET.TY8")?;
        let rig = SkeletonRig::load(&rig_path).ok()?;
        let vig_captures = read_vig_capture_map(&game_root.join("data").join("vigmcap.dat"));
        Some(Self {
            ctype,
            ctype_name,
            rig,
            game_root,
            mcap_dir,
            vig_captures,
            cache: Mutex::new(BTreeMap::new()),
        })
    }

    /// Resolve the capture name to its `mcap/SPECIAL/<code>.cc0` path.
    fn capture_path(&self, pose_name: &str) -> Option<PathBuf> {
        let lower = pose_name.to_ascii_lowercase();
        let code = self.vig_captures.get(&lower)?;
        let special = child_ci(&self.mcap_dir, "SPECIAL")?;
        if let Some(path) = child_ci(&special, &format!("{code}.cc0")) {
            return Some(path);
        }
        fs::read_dir(&special).ok()?.flatten().find_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?;
            let ext = path.extension()?.to_str()?;
            (stem.eq_ignore_ascii_case(code) && ext.eq_ignore_ascii_case("cc0")).then_some(path)
        })
    }

    fn mode_dir(&self, mode: &str) -> Option<PathBuf> {
        let type_dir = child_ci(&self.mcap_dir, &self.ctype_name)?;
        child_ci(&type_dir, mode)
    }

    fn read_source(&self, key: &str) -> Option<CaptureSource> {
        match key {
            "idle" => {
                // The source neutral standing pose is the frame-0 stance of
                // SPECIAL/MS2Ka1.cc0. `NORM/startl.cc0` is a walk-start
                // transition whose frame 0 leans forward (about 7 degrees at
                // the torso and 11 degrees at the neck) and is only a
                // fallback for synthetic fixtures without SPECIAL captures.
                if let Some(special) = child_ci(&self.mcap_dir, "SPECIAL") {
                    if let Some(path) = child_ci(&special, SOURCE_IDLE_CAPTURE) {
                        if let Ok(bytes) = fs::read(path) {
                            if let Ok(capture) = Cc0Capture::parse(&bytes) {
                                return Some(CaptureSource::Cc0(capture));
                            }
                        }
                    }
                }
                let norm = self.mode_dir("NORM")?;
                let path = child_ci(&norm, "startl.cc0")
                    .or_else(|| child_ci(&norm, "startr.cc0"))?;
                let bytes = fs::read(path).ok()?;
                Some(CaptureSource::Cc0(Cc0Capture::parse(&bytes).ok()?))
            }
            "walk" => {
                let norm = self.mode_dir("NORM")?;
                if let Some(mpb_path) = child_ci(&norm, "walkl.mpb") {
                    let bytes = fs::read(&mpb_path).ok()?;
                    let points = MpbCapture::parse(&bytes, HUMAN_POINT_COUNT).ok()?;
                    let root = child_ci(&norm, "walkl.trk")
                        .and_then(|path| fs::read(path).ok())
                        .and_then(|bytes| TrkCapture::parse(&bytes).ok());
                    return Some(CaptureSource::Mpb { points, root });
                }
                let path = child_ci(&norm, "walkl.cc0")
                    .or_else(|| child_ci(&norm, "walkr.cc0"))?;
                let bytes = fs::read(path).ok()?;
                Some(CaptureSource::Cc0(Cc0Capture::parse(&bytes).ok()?))
            }
            "run" => {
                if let Some(run) = self.mode_dir("RUN") {
                    if let Some(path) = child_ci(&run, "walkl.cc0") {
                        let bytes = fs::read(path).ok()?;
                        return Some(CaptureSource::Cc0(Cc0Capture::parse(&bytes).ok()?));
                    }
                }
                self.read_source("walk")
            }
            "attack" => {
                for (mode, names) in [
                    ("COMB1", ["AHR2.cc0", "AHR1.cc0"]),
                    ("COMB2", ["AHR1.cc0", "AHR2.cc0"]),
                ] {
                    if let Some(dir) = self.mode_dir(mode) {
                        for name in names {
                            if let Some(path) = child_ci(&dir, name) {
                                if let Ok(bytes) = fs::read(path) {
                                    if let Ok(capture) = Cc0Capture::parse(&bytes) {
                                        return Some(CaptureSource::Cc0(capture));
                                    }
                                }
                            }
                        }
                    }
                }
                let norm = self.mode_dir("NORM")?;
                let path = child_ci(&norm, "comb1.cc0")?;
                let bytes = fs::read(path).ok()?;
                Some(CaptureSource::Cc0(Cc0Capture::parse(&bytes).ok()?))
            }
            "hurt" | "death" => {
                let norm = self.mode_dir("NORM")?;
                let path = child_ci(&norm, "fall1.cc0")
                    .or_else(|| child_ci(&norm, "fall2.cc0"))?;
                let bytes = fs::read(path).ok()?;
                Some(CaptureSource::Cc0(Cc0Capture::parse(&bytes).ok()?))
            }
            other => {
                let pose = other.strip_prefix("capture:")?;
                let path = self.capture_path(pose)?;
                let bytes = fs::read(path).ok()?;
                Some(CaptureSource::Cc0(Cc0Capture::parse(&bytes).ok()?))
            }
        }
    }

    fn load_cached(&self, key: &str) -> Option<Arc<CaptureSource>> {
        {
            let guard = self.cache.lock().ok()?;
            if let Some(entry) = guard.get(key) {
                return entry.clone();
            }
        }
        let source = self.read_source(key).map(Arc::new);
        if let Ok(mut guard) = self.cache.lock() {
            guard.insert(key.to_owned(), source.clone());
        }
        source
    }

    fn clip_for(
        &self,
        kind: crate::animation::AnimationClipKind,
        pose_name: Option<&str>,
    ) -> (Arc<CaptureSource>, bool) {
        use crate::animation::AnimationClipKind as Kind;
        let (key, looped) = match kind {
            Kind::Idle => ("idle".to_owned(), false),
            Kind::Walk => ("walk".to_owned(), true),
            Kind::Run => ("run".to_owned(), true),
            Kind::Attack => ("attack".to_owned(), false),
            Kind::Hurt => ("hurt".to_owned(), false),
            Kind::Death => ("death".to_owned(), false),
            Kind::Capture => {
                let key = pose_name
                    .map(|name| format!("capture:{}", name.to_ascii_lowercase()))
                    .unwrap_or_else(|| "capture:".to_owned());
                (key, false)
            }
        };
        let source = self
            .load_cached(&key)
            .or_else(|| self.load_cached("idle"));
        // If an mcap ctype exists but no capture file can be opened, keep the
        // caller alive with a single zero sample; profiles still load their
        // `.ty7` geometry and fallback marker behavior remains intact.
        let source = source.unwrap_or_else(|| {
            Arc::new(CaptureSource::Cc0(Cc0Capture {
                frame_count: 1,
                records: vec![
                    Cc0Record {
                        durations: Vec::new(),
                        keys: vec![[0.0; 3]],
                    };
                    HUMAN_POINT_COUNT + 1
                ],
            }))
        });
        (source, looped)
    }

    /// Sample capture points for `pose`, returning capture-local `(forward,
    /// up, right)` coordinates. Frame selection maps the session snapshot's
    /// normalized clip progress onto the source capture's frame range.
    pub fn sample_points(
        &self,
        pose: &crate::render3d::sprites::CharacterAnimationPose,
    ) -> Option<[[f32; 3]; HUMAN_POINT_COUNT]> {
        let (source, looped) = self.clip_for(pose.clip_kind, pose.pose.as_deref());
        let frames = source.frame_count().max(1);
        let snapshot_frames = pose.frame_count.max(1);
        let source_frame = match pose.clip_kind {
            crate::animation::AnimationClipKind::Idle => 0,
            crate::animation::AnimationClipKind::Walk
            | crate::animation::AnimationClipKind::Run => {
                if looped {
                    let progress = pose.frame_index as f32 / snapshot_frames as f32;
                    ((progress * frames as f32).floor() as u32).min(frames - 1)
                } else {
                    pose.frame_index % frames
                }
            }
            _ => {
                let progress = if snapshot_frames <= 1 {
                    if pose.clip_kind == crate::animation::AnimationClipKind::Death {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    pose.frame_index as f32 / (snapshot_frames - 1) as f32
                };
                let progress = if progress.is_finite() {
                    progress.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (progress * frames.saturating_sub(1) as f32).round() as u32
            }
        };
        let mut points = [[0.0f32; 3]; HUMAN_POINT_COUNT];
        source.sample(source_frame, &mut points);
        Some(points)
    }
}
