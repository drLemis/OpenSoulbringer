//! Validated window placement persistence beside the active user config.
//!
//! When `[display] window_persist = true`, the windowed loop restores and saves
//! a small JSON sidecar next to the active config file (for example
//! `<config>.window.json`). Nothing is written under the game root. Placement
//! is validated against the currently available monitors before use; a stale
//! position from a disconnected monitor is ignored instead of opening an
//! off-screen window.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{ConfigError, lexical_absolute, write_atomic_bytes};
use crate::renderer::MAX_DIMENSION;

/// Minimum visible window width/height required on a monitor before a saved
/// placement is accepted.
pub const MIN_VISIBLE_WIDTH: u32 = 64;
/// Minimum visible window height required on a monitor before a saved
/// placement is accepted.
pub const MIN_VISIBLE_HEIGHT: u32 = 32;

/// Saved outer window position and inner client size in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    /// Outer window left edge in virtual-desktop physical pixels.
    pub x: i32,
    /// Outer window top edge in virtual-desktop physical pixels.
    pub y: i32,
    /// Client width in physical pixels (`1..=MAX_DIMENSION`).
    pub width: u32,
    /// Client height in physical pixels (`1..=MAX_DIMENSION`).
    pub height: u32,
}

impl WindowPlacement {
    /// True when the width and height are in the supported range.
    pub fn has_valid_size(&self) -> bool {
        self.width >= 1
            && self.height >= 1
            && self.width <= MAX_DIMENSION
            && self.height <= MAX_DIMENSION
    }
}

/// One monitor's virtual-desktop rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Monitor width.
    pub width: u32,
    /// Monitor height.
    pub height: u32,
}

impl MonitorRect {
    /// Construct a monitor rectangle.
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn right(&self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    fn bottom(&self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }
}

/// Sidecar path for the active config: `<config file name>.window.json`
/// beside the config file.
pub fn window_state_path(config_path: &Path) -> PathBuf {
    let mut name = config_path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "config.toml".into());
    name.push(".window.json");
    match config_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        Some(parent) => parent.join(name),
        None => PathBuf::from(name),
    }
}

/// True when writing the sidecar for `config_path` does not target a path
/// inside `game_root` (the original install must stay read-only).
pub fn sidecar_allowed(config_path: &Path, game_root: &Path) -> bool {
    let sidecar = lexical_absolute(&window_state_path(config_path));
    let root = lexical_absolute(game_root);
    !path_starts_with(&sidecar, &root)
}

fn path_starts_with(path: &Path, prefix: &Path) -> bool {
    let path_parts: Vec<String> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    let prefix_parts: Vec<String> = prefix
        .components()
        .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    !prefix_parts.is_empty()
        && path_parts.len() >= prefix_parts.len()
        && path_parts[..prefix_parts.len()] == prefix_parts[..]
}

/// Validate a saved placement against the available monitors.
///
/// Returns `None` when the size is invalid or when the saved rectangle does
/// not overlap any monitor enough to grab or see the window. A valid
/// placement is clamped into the selected monitor so the whole window stays
/// visible.
pub fn validate_window_placement(
    saved: WindowPlacement,
    monitors: &[MonitorRect],
) -> Option<WindowPlacement> {
    if !saved.has_valid_size() {
        return None;
    }
    if monitors.is_empty() {
        return Some(saved);
    }

    let saved_left = i64::from(saved.x);
    let saved_top = i64::from(saved.y);
    let saved_right = saved_left + i64::from(saved.width);
    let saved_bottom = saved_top + i64::from(saved.height);

    let mut best: Option<(i64, usize)> = None;
    for (index, monitor) in monitors.iter().enumerate() {
        if monitor.width == 0 || monitor.height == 0 {
            continue;
        }
        let overlap_left = saved_left.max(i64::from(monitor.x));
        let overlap_top = saved_top.max(i64::from(monitor.y));
        let overlap_right = saved_right.min(monitor.right());
        let overlap_bottom = saved_bottom.min(monitor.bottom());
        let overlap_width = (overlap_right - overlap_left).max(0);
        let overlap_height = (overlap_bottom - overlap_top).max(0);
        let area = overlap_width.saturating_mul(overlap_height);
        if best.is_none_or(|(best_area, _)| area > best_area) {
            best = Some((area, index));
        }
    }

    let (_, monitor_index) = best?;
    let monitor = monitors[monitor_index];
    let min_visible_width = u64::from(saved.width.min(MIN_VISIBLE_WIDTH));
    let min_visible_height = u64::from(saved.height.min(MIN_VISIBLE_HEIGHT));
    if !has_visible_overlap(saved, monitor, min_visible_width, min_visible_height) {
        return None;
    }

    let width = saved.width.min(monitor.width).max(1);
    let height = saved.height.min(monitor.height).max(1);
    let max_x = i64::from(monitor.x) + i64::from(monitor.width) - i64::from(width);
    let max_y = i64::from(monitor.y) + i64::from(monitor.height) - i64::from(height);
    let x = (saved.x as i64).clamp(i64::from(monitor.x), max_x);
    let y = (saved.y as i64).clamp(i64::from(monitor.y), max_y);
    Some(WindowPlacement {
        x: x as i32,
        y: y as i32,
        width,
        height,
    })
}

fn has_visible_overlap(
    saved: WindowPlacement,
    monitor: MonitorRect,
    min_width: u64,
    min_height: u64,
) -> bool {
    let saved_left = i64::from(saved.x);
    let saved_top = i64::from(saved.y);
    let saved_right = saved_left + i64::from(saved.width);
    let saved_bottom = saved_top + i64::from(saved.height);
    let overlap_left = saved_left.max(i64::from(monitor.x));
    let overlap_top = saved_top.max(i64::from(monitor.y));
    let overlap_right = saved_right.min(monitor.right());
    let overlap_bottom = saved_bottom.min(monitor.bottom());
    let overlap_width = (overlap_right - overlap_left).max(0) as u64;
    let overlap_height = (overlap_bottom - overlap_top).max(0) as u64;
    overlap_width >= min_width && overlap_height >= min_height
}

/// Load and validate the sidecar placement. Missing, unreadable, corrupt, or
/// stale files return `None` so startup falls back to the configured size.
pub fn load_window_placement(path: &Path, monitors: &[MonitorRect]) -> Option<WindowPlacement> {
    let bytes = fs::read(path).ok()?;
    let saved: WindowPlacement = serde_json::from_slice(&bytes).ok()?;
    validate_window_placement(saved, monitors)
}

/// Write the placement sidecar atomically (temp file + rename).
pub fn save_window_placement(path: &Path, placement: WindowPlacement) -> Result<(), ConfigError> {
    if !placement.has_valid_size() {
        return Err(ConfigError::validation(
            "window state",
            "display.window_persist",
            format!(
                "invalid window size {}x{}",
                placement.width, placement.height
            ),
        ));
    }
    let mut text = serde_json::to_string_pretty(&placement).map_err(|error| {
        ConfigError::validation("window state", "display.window_persist", error.to_string())
    })?;
    text.push('\n');
    write_atomic_bytes(path, text.as_bytes())
}
