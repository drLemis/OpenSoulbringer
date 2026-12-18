//! Cell height sampling for world positions.
//!
//! World positions use the raw integer map units: `cell_x = X >> 8` and
//! `cell_y = Y >> 8`; each cell is 256 x 256 units.
//!
//! The flat formula and `.spt` slope predicates match the EXE height lookup
//! (`0x005d6e1c`, see `ghidra/notes/world-load.md` section 2.4):
//!
//! - Valid terrain height interpolation clamps `X` to `[0, (width - 2) * 256]`
//!   and `Y` to `[0, (height - 2) * 256]`; the last row and column are border
//!   cells.
//! - Flat tiles use integer bilinear arithmetic with `>> 8` on the selected
//!   diagonal.
//! - Slope tiles (`has_spt != 0`) use `cell.height + plane.corner_dy[0]` flat
//!   for plane types `0` and `9`, and inside the type-specific threshold region
//!   for types `1..=8`. Outside that region they fall back to the flat formula.

use super::assets::SptRecord;
use super::cells::MapCell;

/// World units per cell edge.
pub const WORLD_CELL_SIZE: i32 = 256;
/// Shift from world units to cell coordinates.
pub const WORLD_CELL_SHIFT: u32 = 8;

/// Convert a fixed-point UV value (`0x400000` = 1.0) to a float.
pub fn uv_to_float(raw: u32) -> f32 {
    raw as f32 / 4_194_304.0
}

/// Sample terrain height at world position `(x, y)`.
///
/// Returns `None` when `(x, y)` is outside the map rectangle
/// `[0, width * 256) x [0, height * 256)`. Inside the map the lookup matches
/// the EXE clamp to `[0, (width - 2) * 256]` x `[0, (height - 2) * 256]`.
/// The result is the integer height in world units produced by the game's
/// `>> 8` bilinear formula.
pub fn sample_height(
    cells: &[MapCell],
    spts: &[SptRecord],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
) -> Option<i32> {
    if x < 0 || y < 0 {
        return None;
    }
    let map_max_x = (width as i32).checked_mul(WORLD_CELL_SIZE)?;
    let map_max_y = (height as i32).checked_mul(WORLD_CELL_SIZE)?;
    if x >= map_max_x || y >= map_max_y {
        return None;
    }

    let clamp_max_x = width.saturating_sub(2) as i32 * WORLD_CELL_SIZE;
    let clamp_max_y = height.saturating_sub(2) as i32 * WORLD_CELL_SIZE;
    let x = x.min(clamp_max_x);
    let y = y.min(clamp_max_y);

    let cx = (x >> WORLD_CELL_SHIFT) as u32;
    let cy = (y >> WORLD_CELL_SHIFT) as u32;
    let cell = cell_at_unchecked(cells, width, cx, cy)?;
    let fx = (x & 0xFF) as i64;
    let fy = (y & 0xFF) as i64;

    if cell.has_spt != 0 {
        if let Some(spt) = spts.get(cell.spt_id as usize) {
            let flat = cell.height + spt.corner_dy[0] as i32;
            match spt.shape_type {
                0 | 9 => return Some(flat),
                1..=8 => {
                    if spt_region_contains(spt.shape_type, spt.bound_a, spt.bound_b, fx, fy) {
                        return Some(flat);
                    }
                }
                _ => {
                    // Unknown plane type: fall back to the flat formula.
                }
            }
        }
    }

    Some(bilinear_height(cells, width, height, cx, cy, cell, fx, fy))
}

fn cell_at_unchecked(cells: &[MapCell], width: u32, x: u32, y: u32) -> Option<&MapCell> {
    (x as usize)
        .checked_add((y as usize).checked_mul(width as usize)?)
        .and_then(|index| cells.get(index))
}

fn bilinear_height(
    cells: &[MapCell],
    width: u32,
    height: u32,
    cx: u32,
    cy: u32,
    cell: &MapCell,
    fx: i64,
    fy: i64,
) -> i32 {
    let h00 = cell.height as i64;
    let h10 = if cx + 1 < width {
        cell_at_unchecked(cells, width, cx + 1, cy).map_or(h00, |c| c.height as i64)
    } else {
        h00
    };
    let h01 = if cy + 1 < height {
        cell_at_unchecked(cells, width, cx, cy + 1).map_or(h00, |c| c.height as i64)
    } else {
        h00
    };
    let h11 = if cx + 1 < width && cy + 1 < height {
        cell_at_unchecked(cells, width, cx + 1, cy + 1).map_or(h10, |c| c.height as i64)
    } else if cx + 1 < width {
        h10
    } else {
        h01
    };

    let value = if !cell.alternate_diagonal() {
        if fy < fx {
            (h10 * 256 + (h00 - h10) * (256 - fx) + (h11 - h10) * fy) >> 8
        } else {
            (h01 * 256 + (h00 - h01) * (256 - fy) + (h11 - h01) * fx) >> 8
        }
    } else if fx + fy < 257 {
        (h00 * 256 + (h10 - h00) * fx + (h01 - h00) * fy) >> 8
    } else {
        (h11 * 256 + (h10 - h11) * (256 - fx) + (h01 - h11) * (256 - fy)) >> 8
    };
    value as i32
}

/// Exact `.spt` plane type `1..=8` height-region predicate from
/// `0x005d6e1c` (`ghidra/notes/world-load.md` section 2.4).
pub fn spt_region_contains(shape_type: u8, bound_a: u16, bound_b: u16, fx: i64, fy: i64) -> bool {
    let a = bound_a as i64;
    let b = bound_b as i64;
    match shape_type {
        1 => fy < a,
        2 => fx > 256 - b,
        3 => fy > 256 - a,
        4 => fx < b,
        5 => fy < a || fx < b,
        6 => fy < a || fx > 256 - b,
        // Renderer and height lookup branches `0x50273f`/`0x5d70af` use
        // east for type 7 and west for type 8 (opposite of the early note).
        7 => fy > 256 - a || fx > 256 - b,
        8 => fy > 256 - a || fx < b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_cell(height: i32) -> MapCell {
        MapCell {
            us: [0, 0x400000, 0x400000, 0],
            vs: [0, 0, 0x400000, 0x400000],
            tpage: 0,
            reserved: [0, 0, 0],
            height,
            lighting: 0,
            flags: 1,
            has_spt: 0,
            padding: 0,
            spt_id: 0,
            unknown_u16: 0,
            object_head: -1,
            cell_flags: 0,
        }
    }

    fn spt(shape_type: u8, dy: i16, a: u16, b: u16) -> SptRecord {
        SptRecord {
            refs: [0; 8],
            corner_dy: [dy; 4],
            extra_heights: [0; 2],
            reserved: 0,
            secondary_height: 0,
            shape_type,
            reserved2: 0,
            bound_a: a,
            bound_b: b,
        }
    }

    #[test]
    fn flat_formula_truncates_and_selects_diagonal() {
        let mut cells = vec![base_cell(0); 16];
        cells[1].height = 100;
        cells[4].height = 200;
        cells[5].height = 300;
        let heights = |cells: &[MapCell], x, y| sample_height(cells, &[], 4, 4, x, y).unwrap();
        assert_eq!(heights(&cells, 128, 128), 150);
        assert_eq!(heights(&cells, 192, 64), 125);
        assert_eq!(heights(&cells, 64, 192), 175);

        cells[0].flags = 3;
        assert_eq!(heights(&cells, 64, 64), 75);
        assert_eq!(heights(&cells, 192, 192), 225);
        assert_eq!(heights(&cells, 128, 128), 150);

        // Clamp to (width-2)*256 and (height-2)*256 inside bounds.
        assert_eq!(
            heights(&cells, 4 * 256 - 1, 4 * 256 - 1),
            heights(&cells, 2 * 256, 2 * 256)
        );
        assert_eq!(sample_height(&cells, &[], 4, 4, 4 * 256, 0), None);
        assert_eq!(sample_height(&cells, &[], 4, 4, -1, 0), None);
    }

    #[test]
    fn spt_type_predicates_match_section_2_4() {
        let outside = (100i64, 100i64);
        let cases: [(u8, (i64, i64), (i64, i64)); 8] = [
            (1, (200, 32), outside),  // fy < A (A=64)
            (2, (240, 200), outside), // fx > 256 - B (B=32)
            (3, (200, 220), outside), // fy > 256 - A (A=64)
            (4, (10, 200), outside),  // fx < B (B=32)
            (5, (100, 10), outside),  // fy < A || fx < B
            (6, (240, 100), outside), // fy < A || fx > 256 - B
            (7, (240, 220), outside), // fy > 256 - A || fx > 256 - B
            (8, (10, 220), outside),  // fy > 256 - A || fx < B
        ];
        for (shape_type, inside, outside) in cases {
            let mut cells = vec![base_cell(2000); 16];
            cells[0] = base_cell(1000);
            cells[0].has_spt = 1;
            let planes = [spt(shape_type, 100, 64, 32)];
            let sample = |fx: i64, fy: i64| {
                sample_height(&cells, &planes, 4, 4, fx as i32, fy as i32).unwrap()
            };
            assert_eq!(sample(inside.0, inside.1), 1100, "type {shape_type} inside");
            assert_eq!(
                sample(outside.0, outside.1),
                1390,
                "type {shape_type} outside"
            );
        }
    }

    #[test]
    fn spt_flat_types_0_and_9_and_unknown_type() {
        let mut cells = vec![base_cell(2000); 16];
        cells[0] = base_cell(1000);
        cells[0].has_spt = 1;
        let flat0 = [spt(0, 100, 128, 128)];
        assert_eq!(sample_height(&cells, &flat0, 4, 4, 50, 50), Some(1100));
        let flat9 = [spt(9, -25, 128, 128)];
        assert_eq!(sample_height(&cells, &flat9, 4, 4, 50, 50), Some(975));
        let unknown = [spt(10, 100, 128, 128)];
        assert_eq!(sample_height(&cells, &unknown, 4, 4, 100, 100), Some(1390));
        // Missing plane record also falls back to the flat formula.
        cells[0].spt_id = 99;
        assert_eq!(sample_height(&cells, &flat0, 4, 4, 100, 100), Some(1390));
    }
}
