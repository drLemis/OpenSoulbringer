//! Level object files, NWOBJ placements, and optional text marker files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::data::nwobj::NwObjFile;

use super::error::WorldError;

/// One placed model object from `<code>.dat` (`O=...` line).
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectPlacement {
    /// Zero-based object index in `<code>.dat` file order.
    pub index: usize,
    /// 1-based line number in `<code>.dat`.
    pub line: usize,
    /// Model index from the `O` field.
    pub model_index: u32,
    /// Model resource name resolved from `MODEL=` list.
    pub model: String,
    /// World X coordinate (raw integer units).
    pub x: i32,
    /// World Y coordinate (raw integer units).
    pub y: i32,
    /// World base height `H`.
    pub height: i32,
    /// X rotation in radians.
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub scale_z: f32,
    /// `DF` field (room/draw flag candidate).
    pub df: i32,
    /// `COL` field (collision/class candidate).
    pub col: i32,
    /// Derived cell X (`x >> 8`).
    pub cell_x: i32,
    /// Derived cell Y (`y >> 8`).
    pub cell_y: i32,
}

/// Parsed `<code>.dat` resource file.
#[derive(Debug, Clone, PartialEq)]
pub struct DatFile {
    pub path: PathBuf,
    pub models: Vec<String>,
    pub objects: Vec<ObjectPlacement>,
}

/// Parse `<code>.dat` object resource text. The file starts with
/// `SJLRESOURCEFILEV1.0`, then `MODELS=<n>`, `<n>` `MODEL=` lines, and `O=`
/// placement lines.
pub fn parse_dat_file(path: &Path) -> Result<DatFile, WorldError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(WorldError::missing(path));
        }
        Err(err) => return Err(WorldError::io(path, format!("cannot read file: {err}"))),
    };
    let text = String::from_utf8_lossy(&bytes);
    parse_dat_text(path, &text)
}

/// Parse `<code>.dat` resource text.
pub fn parse_dat_text(path: &Path, text: &str) -> Result<DatFile, WorldError> {
    let mut models: Vec<String> = Vec::new();
    let mut declared_models: Option<u32> = None;
    let mut objects: Vec<ObjectPlacement> = Vec::new();
    let mut saw_header = false;

    for (offset, line) in text.lines().enumerate() {
        let line_number = offset + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !saw_header {
            if trimmed != "SJLRESOURCEFILEV1.0" {
                return Err(WorldError::bad_record(
                    path,
                    format!(
                        "line {line_number}: expected 'SJLRESOURCEFILEV1.0', found '{trimmed}'"
                    ),
                ));
            }
            saw_header = true;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("MODELS=") {
            if declared_models.is_some() {
                return Err(WorldError::bad_record(
                    path,
                    format!("line {line_number}: duplicate MODELS line"),
                ));
            }
            let value = parse_u32(path, line_number, "MODELS", rest.trim())?;
            declared_models = Some(value);
        } else if let Some(rest) = trimmed.strip_prefix("MODEL=") {
            let name = rest.trim();
            if name.is_empty() {
                return Err(WorldError::bad_record(
                    path,
                    format!("line {line_number}: MODEL name is empty"),
                ));
            }
            models.push(name.to_owned());
        } else if let Some(rest) = trimmed.strip_prefix("O=") {
            // Re-attach the `O=` prefix so the field parser sees all 10 fields.
            let line_body = format!("O={rest}");
            let object = parse_object_line(path, line_number, objects.len(), &line_body, &models)?;
            objects.push(object);
        } else {
            return Err(WorldError::bad_record(
                path,
                format!("line {line_number}: unrecognized resource line '{trimmed}'"),
            ));
        }
    }

    if !saw_header {
        return Err(WorldError::bad_record(path, "resource file is empty"));
    }
    let declared =
        declared_models.ok_or_else(|| WorldError::bad_record(path, "missing MODELS= line"))?;
    if declared as usize != models.len() {
        return Err(WorldError::bad_record(
            path,
            format!(
                "MODELS={declared} declares {declared} models but {} MODEL= lines were found",
                models.len()
            ),
        ));
    }
    Ok(DatFile {
        path: path.to_path_buf(),
        models,
        objects,
    })
}

fn parse_object_line(
    path: &Path,
    line_number: usize,
    index: usize,
    line: &str,
    models: &[String],
) -> Result<ObjectPlacement, WorldError> {
    let fields: Vec<&str> = line.split(',').collect();
    if fields.len() != 10 {
        return Err(WorldError::bad_record(
            path,
            format!(
                "line {line_number}: object record must have 10 fields, found {}",
                fields.len()
            ),
        ));
    }
    let get = |key: &str| -> Result<&str, WorldError> {
        for field in &fields {
            if let Some((name, value)) = field.split_once('=') {
                if name.trim() == key {
                    return Ok(value.trim());
                }
            }
        }
        Err(WorldError::bad_record(
            path,
            format!("line {line_number}: object record is missing field '{key}'"),
        ))
    };
    let model_index = parse_u32(path, line_number, "O", get("O")?)?;
    let model = models.get(model_index as usize).cloned().ok_or_else(|| {
        WorldError::bad_record(
            path,
            format!(
                "line {line_number}: model index {model_index} is out of range for {} models",
                models.len()
            ),
        )
    })?;
    let x = parse_i32(path, line_number, "X", get("X")?)?;
    let y = parse_i32(path, line_number, "Y", get("Y")?)?;
    let height = parse_i32(path, line_number, "H", get("H")?)?;
    let rotation = parse_f32(path, line_number, "RX", get("RX")?)?;
    let scale_x = parse_f32(path, line_number, "SX", get("SX")?)?;
    let scale_y = parse_f32(path, line_number, "SY", get("SY")?)?;
    let scale_z = parse_f32(path, line_number, "SZ", get("SZ")?)?;
    let df = parse_i32(path, line_number, "DF", get("DF")?)?;
    let col = parse_i32(path, line_number, "COL", get("COL")?)?;
    Ok(ObjectPlacement {
        index,
        line: line_number,
        model_index,
        model,
        x,
        y,
        height,
        rotation,
        scale_x,
        scale_y,
        scale_z,
        df,
        col,
        cell_x: x >> 8,
        cell_y: y >> 8,
    })
}

fn parse_u32(path: &Path, line: usize, field: &str, value: &str) -> Result<u32, WorldError> {
    value.parse::<u32>().map_err(|_| {
        WorldError::bad_record(
            path,
            format!("line {line}: invalid integer for {field}: '{value}'"),
        )
    })
}

fn parse_i32(path: &Path, line: usize, field: &str, value: &str) -> Result<i32, WorldError> {
    value.parse::<i32>().map_err(|_| {
        WorldError::bad_record(
            path,
            format!("line {line}: invalid integer for {field}: '{value}'"),
        )
    })
}

fn parse_f32(path: &Path, line: usize, field: &str, value: &str) -> Result<f32, WorldError> {
    let parsed = value.parse::<f32>().map_err(|_| {
        WorldError::bad_record(
            path,
            format!("line {line}: invalid float for {field}: '{value}'"),
        )
    })?;
    if !parsed.is_finite() {
        return Err(WorldError::bad_record(
            path,
            format!("line {line}: non-finite float for {field}: '{value}'"),
        ));
    }
    Ok(parsed)
}

/// One NWOBJ world placement merged for the active map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// 1-based source line in `nwobj.dat`.
    pub source_line: usize,
    pub item_type: String,
    pub id: String,
    pub map: String,
    pub count: u32,
    pub x: u32,
    pub y: u32,
    pub cell_x: u32,
    pub cell_y: u32,
    /// `field6`: vertical Z offset above terrain height in world units.
    /// `-1` is the ground-snap sentinel meaning "terrain height, no offset".
    pub z_offset: i32,
    /// `field7`: initial reveal/visible flag. `true` spawns at level script
    /// load; `false` waits for a script `Reveal`.
    pub initial_reveal: bool,
    /// `chance` (10..100). The runtime object multiplies a template field by
    /// `chance / 100` into object `+0x0e`.
    pub chance: u32,
    pub contents: Vec<PlacementItem>,
}

impl Placement {
    /// True when `z_offset == -1` selects terrain height with no offset.
    pub fn snaps_to_ground(&self) -> bool {
        self.z_offset == -1
    }
}

/// One contained item of an NWOBJ placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementItem {
    pub item_type: String,
    pub id: String,
    pub count: u32,
    /// Child chance stored directly at runtime object `+0x0e`.
    pub chance: u32,
}

/// Extract NWOBJ placements for `level`, matching the map name
/// case-insensitively and validating each placement cell.
pub fn placements_for_map(
    nwobj: &NwObjFile,
    nwobj_path: &Path,
    level: &str,
    width: u32,
    height: u32,
) -> Result<Vec<Placement>, WorldError> {
    let mut placements = Vec::new();
    for object in nwobj.objects_on_map(level) {
        let cell_x = object.x >> 8;
        let cell_y = object.y >> 8;
        if cell_x >= width || cell_y >= height {
            return Err(WorldError::PlacementOutOfBounds {
                path: nwobj_path.to_path_buf(),
                context: format!(
                    "NWOBJ {} '{}' (line {})",
                    object.item_type, object.id, object.line
                ),
                cell_x: cell_x as i32,
                cell_y: cell_y as i32,
                width,
                height,
            });
        }
        placements.push(Placement {
            source_line: object.line,
            item_type: object.item_type.clone(),
            id: object.id.clone(),
            map: object.map.clone(),
            count: object.count,
            x: object.x,
            y: object.y,
            cell_x,
            cell_y,
            z_offset: object.field6 as i32,
            initial_reveal: object.field7 != 0,
            chance: object.chance,
            contents: object
                .contents
                .iter()
                .map(|item| PlacementItem {
                    item_type: item.item_type.clone(),
                    id: item.id.clone(),
                    count: item.count,
                    chance: item.chance,
                })
                .collect(),
        });
    }
    Ok(placements)
}

/// Camera marker from `cam.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CamSpot {
    pub x1: i32,
    pub y1: i32,
    pub z1: i32,
    pub x2: i32,
    pub y2: i32,
    pub z2: i32,
    pub name: String,
}

/// One door component entry from `doors.dat`.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorEntry {
    pub object_id: i32,
    pub closed: [i32; 3],
    pub open: [i32; 3],
    pub closed_angle: f32,
    pub open_angle: f32,
}

/// One door block from `doors.dat`.
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub name: String,
    pub declared_count: u32,
    pub field_a: i32,
    pub field_b: i32,
    pub speed: f32,
    pub field_c: i32,
    pub field_d: i32,
    pub level: String,
    pub entries: Vec<DoorEntry>,
}

/// Named point from `spos.dat`, `tele.dat`, or `hexstone.dat`.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedPoint {
    pub x: i32,
    pub y: i32,
    pub angle: f32,
    pub size_a: u16,
    pub size_b: u16,
    pub id: String,
    pub linked_id: Option<String>,
}

/// Best-effort optional text data for a level.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextData {
    pub cam: Vec<CamSpot>,
    pub doors: Vec<Door>,
    pub spos: Vec<NamedPoint>,
    pub tele: Vec<NamedPoint>,
}

impl TextData {
    /// Load optional text files from `level_dir`. Missing or empty files
    /// produce empty lists; malformed lines are skipped.
    pub fn load(level_dir: &Path) -> Result<Self, WorldError> {
        let mut data = Self::default();
        if let Some(text) = read_optional_text(&level_dir.join("cam.dat"))? {
            data.cam = parse_cam_text(&text);
        }
        if let Some(text) = read_optional_text(&level_dir.join("doors.dat"))? {
            data.doors = parse_doors_text(&text);
        }
        if let Some(text) = read_optional_text(&level_dir.join("spos.dat"))? {
            data.spos = parse_points_text(&text);
        }
        if let Some(text) = read_optional_text(&level_dir.join("tele.dat"))? {
            data.tele = parse_points_text(&text);
        }
        Ok(data)
    }
}

fn read_optional_text(path: &Path) -> Result<Option<String>, WorldError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(WorldError::io(path, format!("cannot read file: {err}"))),
    }
}

/// Parse `cam.dat` lines in `%d,%d,%d,%d,%d,%d,%s` format.
pub fn parse_cam_text(text: &str) -> Vec<CamSpot> {
    let mut spots = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() != 7 {
            continue;
        }
        let parsed: Option<Vec<i32>> = fields[..6].iter().map(|field| field.parse().ok()).collect();
        let Some(values) = parsed else { continue };
        if fields[6].is_empty() {
            continue;
        }
        spots.push(CamSpot {
            x1: values[0],
            y1: values[1],
            z1: values[2],
            x2: values[3],
            y2: values[4],
            z2: values[5],
            name: fields[6].to_owned(),
        });
    }
    spots
}

/// Parse `doors.dat` blocks separated by blank lines.
pub fn parse_doors_text(text: &str) -> Vec<Door> {
    let lines: Vec<&str> = text.lines().collect();
    let mut doors = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        let line = lines[index].trim();
        if line.is_empty() {
            index += 1;
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.len() != 9 || !tokens[0].eq_ignore_ascii_case("DOOR") {
            index += 1;
            continue;
        }
        let parsed_header = (|| -> Option<Door> {
            Some(Door {
                name: tokens[1].to_owned(),
                declared_count: tokens[2].parse().ok()?,
                field_a: tokens[3].parse().ok()?,
                field_b: tokens[4].parse().ok()?,
                speed: tokens[5].parse().ok()?,
                field_c: tokens[6].parse().ok()?,
                field_d: tokens[7].parse().ok()?,
                level: tokens[8].to_owned(),
                entries: Vec::new(),
            })
        })();
        let Some(mut door) = parsed_header else {
            index += 1;
            continue;
        };
        if !door.speed.is_finite() {
            index += 1;
            continue;
        }
        index += 1;
        while index < lines.len() && !lines[index].trim().is_empty() {
            let entry_tokens: Vec<&str> = lines[index].split_whitespace().collect();
            if entry_tokens.len() == 9 {
                if let Some(entry) = parse_door_entry(&entry_tokens) {
                    if entry.object_id != 0 || entry.closed != [0, 0, 0] || entry.open != [0, 0, 0]
                    {
                        door.entries.push(entry);
                    }
                }
            }
            index += 1;
            if door.entries.len() >= 4 {
                // A block has at most four entry lines; consume padded lines.
                while index < lines.len()
                    && !lines[index].trim().is_empty()
                    && lines[index].split_whitespace().count() == 9
                {
                    index += 1;
                }
                break;
            }
        }
        doors.push(door);
    }
    doors
}

fn parse_door_entry(tokens: &[&str]) -> Option<DoorEntry> {
    if tokens.len() != 9 {
        return None;
    }
    let parse_i32 = |value: &str| value.parse::<i32>().ok();
    let parse_f32 = |value: &str| value.parse::<f32>().ok().filter(|v| v.is_finite());
    Some(DoorEntry {
        object_id: parse_i32(tokens[0])?,
        closed: [
            parse_i32(tokens[1])?,
            parse_i32(tokens[2])?,
            parse_i32(tokens[3])?,
        ],
        open: [
            parse_i32(tokens[4])?,
            parse_i32(tokens[5])?,
            parse_i32(tokens[6])?,
        ],
        closed_angle: parse_f32(tokens[7])?,
        open_angle: parse_f32(tokens[8])?,
    })
}

/// Parse `spos.dat` / `tele.dat` / `hexstone.dat` three-line entries.
pub fn parse_points_text(text: &str) -> Vec<NamedPoint> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let mut points = Vec::new();
    let mut index = 0usize;
    while index + 2 < lines.len() {
        let header = lines[index];
        let fields: Vec<&str> = header.split(',').map(str::trim).collect();
        if fields.len() != 5 {
            index += 1;
            continue;
        }
        let parsed = (|| -> Option<NamedPoint> {
            let x = fields[0].parse::<i32>().ok()?;
            let y = fields[1].parse::<i32>().ok()?;
            let angle = fields[2].parse::<f32>().ok()?;
            if !angle.is_finite() {
                return None;
            }
            let size_a = fields[3].parse::<u16>().ok()?;
            let size_b = fields[4].parse::<u16>().ok()?;
            let id = lines[index + 1].to_owned();
            let linked_raw = lines[index + 2];
            let linked_id = if linked_raw.is_empty() || linked_raw.eq_ignore_ascii_case("NULL") {
                None
            } else {
                Some(linked_raw.to_owned())
            };
            Some(NamedPoint {
                x,
                y,
                angle,
                size_a,
                size_b,
                id,
                linked_id,
            })
        })();
        match parsed {
            Some(point) => {
                points.push(point);
                index += 3;
            }
            None => index += 1,
        }
    }
    points
}
