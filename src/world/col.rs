//! Per-model ASCII `.col` collision resources.
//!
//! The original `levels/<level>/*.col` files are simple text records with
//! sections `AXIS_RECTS`, `POLYS`, `CIRCLES`, and `FLAGS`. A model is solid
//! when its flags contain `CAN_COLLIDE`; `IS_DOOR` marks door models whose
//! collision follows the runtime door state instead of the static map pass.
//!
//! Local collision coordinates use the same axes as `.ob` vertices: `x` is
//! the width axis and `y` is the depth/thickness axis. Placement rotation and
//! scale follow the renderer transform in `render3d::objects`:
//!
//! ```text
//! worldX = X + y * SZ * sin(RX) + x * SX * cos(RX)
//! worldY = Y + y * SZ * cos(RX) - x * SX * sin(RX)
//! ```

use std::fs;
use std::path::Path;

use crate::ai::geometry::WorldPoint;

use super::hed::find_file_ci;

/// One local axis-aligned collision rectangle (`x1,y1,x2,y2` lines).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColAxisRect {
    pub min_x: i32,
    pub min_y: i32,
    pub max_x: i32,
    pub max_y: i32,
}

/// One local collision polygon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColPolygon {
    pub points: Vec<(i32, i32)>,
}

/// One local collision circle (`radius` line followed by `x,y`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColCircle {
    pub center_x: i32,
    pub center_y: i32,
    pub radius: i32,
}

/// Parsed `.col` file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColFile {
    pub axis_rects: Vec<ColAxisRect>,
    pub polygons: Vec<ColPolygon>,
    pub circles: Vec<ColCircle>,
    pub can_collide: bool,
    pub can_move: bool,
    pub is_door: bool,
}

impl ColFile {
    /// True when the model has a collision flag and at least one shape.
    pub fn has_collision_shapes(&self) -> bool {
        self.can_collide
            && (!self.axis_rects.is_empty()
                || !self.polygons.is_empty()
                || !self.circles.is_empty())
    }
}

/// One local collision shape used by world/object collision checks.
#[derive(Debug, Clone, PartialEq)]
pub enum ColShape {
    Rect {
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
    },
    Polygon(Vec<(f32, f32)>),
    Circle {
        center_x: f32,
        center_y: f32,
        radius: f32,
    },
}

/// Collision resource attached to one `<code>.dat` object placement.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectCollider {
    pub object_index: usize,
    pub model: String,
    pub x: i32,
    pub y: i32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_z: f32,
    pub is_door: bool,
    pub shapes: Vec<ColShape>,
}

/// Load and parse `<model-stem>.col` from `level_dir`, if present.
pub fn load_model_col(level_dir: &Path, model: &str) -> Option<ColFile> {
    let stem = model_stem(model);
    let file_name = format!("{stem}.col");
    let path = find_file_ci(level_dir, &file_name)?;
    let bytes = fs::read(&path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let col = parse_col_text(&text);
    Some(col)
}

/// Return a model name without a trailing `.ob` and without path components.
pub fn model_stem(model: &str) -> String {
    let name = model.rsplit(['/', '\\']).next().unwrap_or(model);
    if name.len() > 3 && name[name.len() - 3..].eq_ignore_ascii_case(".ob") {
        name[..name.len() - 3].to_owned()
    } else {
        name.to_owned()
    }
}

/// Parse `.col` text leniently. Unknown or malformed lines are ignored.
pub fn parse_col_text(text: &str) -> ColFile {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Section {
        None,
        AxisRects,
        Polys,
        Circles,
        Flags,
    }

    let mut out = ColFile::default();
    let mut section = Section::None;
    let mut rect_values: Vec<i32> = Vec::new();
    let mut poly_remaining: Option<usize> = None;
    let mut poly_points: Vec<(i32, i32)> = Vec::new();
    let mut circle_radius: Option<i32> = None;

    let flush_poly =
        |remaining: &mut Option<usize>, points: &mut Vec<(i32, i32)>, out: &mut ColFile| {
            if *remaining == Some(0) && points.len() >= 3 {
                out.polygons.push(ColPolygon {
                    points: std::mem::take(points),
                });
            } else {
                points.clear();
            }
            *remaining = None;
        };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let upper = line.to_ascii_uppercase();
        let header = [
            ("AXIS_RECTS:", Section::AxisRects),
            ("POLYS:", Section::Polys),
            ("CIRCLES:", Section::Circles),
            ("FLAGS:", Section::Flags),
            ("SETTINGS:", Section::None),
            ("CENTRE_OF_MASS:", Section::None),
        ];
        if let Some((prefix, next_section)) =
            header.iter().find(|(prefix, _)| upper.starts_with(prefix))
        {
            let rest = line[prefix.len()..].trim();
            // Header summary lines (`AXIS_RECTS: 1`) carry a count; body
            // section headers are empty after the colon.
            if rest.is_empty() {
                flush_poly(&mut poly_remaining, &mut poly_points, &mut out);
                rect_values.clear();
                circle_radius = None;
                section = *next_section;
            }
            continue;
        }

        match section {
            Section::None => {}
            Section::Flags => {
                for token in upper.split_whitespace() {
                    match token {
                        "CAN_COLLIDE" => out.can_collide = true,
                        "CAN_MOVE" => out.can_move = true,
                        "IS_DOOR" => out.is_door = true,
                        _ => {}
                    }
                }
            }
            Section::AxisRects => {
                for value in parse_i32s(line) {
                    rect_values.push(value);
                    if rect_values.len() == 4 {
                        let min_x = rect_values[0].min(rect_values[2]);
                        let max_x = rect_values[0].max(rect_values[2]);
                        let min_y = rect_values[1].min(rect_values[3]);
                        let max_y = rect_values[1].max(rect_values[3]);
                        out.axis_rects.push(ColAxisRect {
                            min_x,
                            min_y,
                            max_x,
                            max_y,
                        });
                        rect_values.clear();
                    }
                }
            }
            Section::Polys => {
                if let Some(remaining) = poly_remaining {
                    if let Some((x, y)) = parse_pair(line) {
                        poly_points.push((x, y));
                        let next = remaining.saturating_sub(1);
                        poly_remaining = Some(next);
                        if next == 0 {
                            flush_poly(&mut poly_remaining, &mut poly_points, &mut out);
                        }
                    } else {
                        flush_poly(&mut poly_remaining, &mut poly_points, &mut out);
                    }
                } else if let Some(count) = parse_single_i32(line) {
                    if count >= 3 {
                        poly_remaining = Some(count as usize);
                        poly_points.clear();
                    }
                }
            }
            Section::Circles => {
                if let Some(radius) = circle_radius {
                    if let Some((center_x, center_y)) = parse_pair(line) {
                        out.circles.push(ColCircle {
                            center_x,
                            center_y,
                            radius,
                        });
                        circle_radius = None;
                    } else {
                        circle_radius = None;
                    }
                } else if let Some(radius) = parse_single_i32(line) {
                    circle_radius = Some(radius);
                } else {
                    let values = parse_i32s(line);
                    if values.len() >= 3 {
                        out.circles.push(ColCircle {
                            center_x: values[1],
                            center_y: values[2],
                            radius: values[0],
                        });
                    }
                }
            }
        }
    }
    out
}

fn parse_i32s(line: &str) -> Vec<i32> {
    line.split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<i32>().ok())
        .collect()
}

fn parse_pair(line: &str) -> Option<(i32, i32)> {
    let values = parse_i32s(line);
    (values.len() == 2).then_some((values[0], values[1]))
}

fn parse_single_i32(line: &str) -> Option<i32> {
    let values = parse_i32s(line);
    (values.len() == 1).then_some(values[0])
}

impl ColFile {
    /// Convert parsed records to local shapes.
    pub fn shapes(&self) -> Vec<ColShape> {
        let mut shapes = Vec::new();
        for rect in &self.axis_rects {
            shapes.push(ColShape::Rect {
                min_x: rect.min_x as f32,
                min_y: rect.min_y as f32,
                max_x: rect.max_x as f32,
                max_y: rect.max_y as f32,
            });
        }
        for polygon in &self.polygons {
            if polygon.points.len() >= 3 {
                shapes.push(ColShape::Polygon(
                    polygon
                        .points
                        .iter()
                        .map(|&(x, y)| (x as f32, y as f32))
                        .collect(),
                ));
            }
        }
        for circle in &self.circles {
            shapes.push(ColShape::Circle {
                center_x: circle.center_x as f32,
                center_y: circle.center_y as f32,
                radius: circle.radius as f32,
            });
        }
        shapes
    }
}

impl ObjectCollider {
    /// Build a collider from one `.dat` placement and its parsed `.col` file.
    pub fn from_col(
        object_index: usize,
        model: &str,
        x: i32,
        y: i32,
        rotation: f32,
        scale_x: f32,
        scale_z: f32,
        col: &ColFile,
    ) -> Option<Self> {
        if !col.has_collision_shapes() {
            return None;
        }
        Some(Self {
            object_index,
            model: model.to_owned(),
            x,
            y,
            rotation,
            scale_x,
            scale_z,
            is_door: col.is_door,
            shapes: col.shapes(),
        })
    }

    fn world_to_local(&self, pose: (f32, f32, f32), point: [f32; 2]) -> [f32; 2] {
        let (x, y, rotation) = pose;
        let (sin, cos) = rotation.sin_cos();
        let dx = point[0] - x;
        let dy = point[1] - y;
        let scale_x = self.scale_x.abs().max(1.0e-4);
        let scale_z = self.scale_z.abs().max(1.0e-4);
        [
            (dx * cos - dy * sin) / scale_x,
            (dx * sin + dy * cos) / scale_z,
        ]
    }

    fn local_padding(&self, padding: f32) -> f32 {
        let scale_x = self.scale_x.abs().max(1.0e-4);
        let scale_z = self.scale_z.abs().max(1.0e-4);
        padding.abs() / scale_x.min(scale_z)
    }

    /// True when the segment `from -> to` hits this collider with the base
    /// placement pose. `padding` expands the shape by a world-unit radius.
    pub fn blocked_by_segment(&self, from: [f32; 2], to: [f32; 2], padding: f32) -> bool {
        self.blocked_by_segment_with_pose(
            from,
            to,
            padding,
            self.x as f32,
            self.y as f32,
            self.rotation,
        )
    }

    /// True when the segment hits this collider with an overridden world
    /// position/rotation (used by animated door components).
    pub fn blocked_by_segment_with_pose(
        &self,
        from: [f32; 2],
        to: [f32; 2],
        padding: f32,
        x: f32,
        y: f32,
        rotation: f32,
    ) -> bool {
        if !from[0].is_finite()
            || !from[1].is_finite()
            || !to[0].is_finite()
            || !to[1].is_finite()
            || !x.is_finite()
            || !y.is_finite()
            || !rotation.is_finite()
        {
            return false;
        }
        let pose = (x, y, rotation);
        let local_from = self.world_to_local(pose, from);
        let local_to = self.world_to_local(pose, to);
        let padding = self.local_padding(padding);
        for shape in &self.shapes {
            let hit = match shape {
                ColShape::Rect {
                    min_x,
                    min_y,
                    max_x,
                    max_y,
                } => segment_intersects_rect(
                    local_from,
                    local_to,
                    [*min_x - padding, *min_y - padding],
                    [*max_x + padding, *max_y + padding],
                ),
                ColShape::Polygon(points) => {
                    segment_intersects_polygon(local_from, local_to, points, padding)
                }
                ColShape::Circle {
                    center_x,
                    center_y,
                    radius,
                } => {
                    point_segment_distance_squared([*center_x, *center_y], local_from, local_to)
                        <= (*radius + padding).max(0.0).powi(2)
                }
            };
            if hit {
                return true;
            }
        }
        false
    }

    /// Unit world-space push-out direction for a point inside the padded
    /// collider at an overridden pose. Returns `None` when the point is clear.
    ///
    /// Shapes use their local axes; the chosen direction is the shortest local
    /// exit from the shape so callers can place a teleported actor just clear
    /// of a door leaf on the correct side. Deterministic on exact ties.
    pub fn push_out_direction_with_pose(
        &self,
        point: [f32; 2],
        padding: f32,
        x: f32,
        y: f32,
        rotation: f32,
    ) -> Option<[f32; 2]> {
        if !point[0].is_finite()
            || !point[1].is_finite()
            || !x.is_finite()
            || !y.is_finite()
            || !rotation.is_finite()
        {
            return None;
        }
        let pose = (x, y, rotation);
        let local = self.world_to_local(pose, point);
        let pad = self.local_padding(padding.max(0.0));
        let mut best: Option<(f32, [f32; 2])> = None;
        let mut consider = |distance: f32, dir: [f32; 2]| {
            if !distance.is_finite() || !dir[0].is_finite() || !dir[1].is_finite() {
                return;
            }
            match best {
                Some((current, _)) if distance >= current - 1.0e-4 => {}
                _ => best = Some((distance, dir)),
            }
        };
        for shape in &self.shapes {
            match shape {
                ColShape::Rect {
                    min_x,
                    min_y,
                    max_x,
                    max_y,
                } => {
                    let left = min_x - pad;
                    let right = max_x + pad;
                    let bottom = min_y - pad;
                    let top = max_y + pad;
                    if local[0] < left || local[0] > right || local[1] < bottom || local[1] > top {
                        continue;
                    }
                    let distances = [
                        ((local[0] - left).max(0.0), [-1.0, 0.0]),
                        ((right - local[0]).max(0.0), [1.0, 0.0]),
                        ((local[1] - bottom).max(0.0), [0.0, -1.0]),
                        ((top - local[1]).max(0.0), [0.0, 1.0]),
                    ];
                    for (distance, dir) in distances {
                        consider(distance, dir);
                    }
                }
                ColShape::Polygon(points) => {
                    if points.len() < 3 {
                        continue;
                    }
                    let inside = point_in_polygon(local, points);
                    let mut best_edge: Option<(f32, [f32; 2])> = None;
                    let area = {
                        let mut sum = 0.0f32;
                        for index in 0..points.len() {
                            let a = points[index];
                            let b = points[(index + 1) % points.len()];
                            sum += a.0 * b.1 - b.0 * a.1;
                        }
                        sum
                    };
                    for index in 0..points.len() {
                        let a = [points[index].0, points[index].1];
                        let b = [
                            points[(index + 1) % points.len()].0,
                            points[(index + 1) % points.len()].1,
                        ];
                        let squared = point_segment_distance_squared(local, a, b);
                        let edge_dx = b[0] - a[0];
                        let edge_dy = b[1] - a[1];
                        let length = (edge_dx * edge_dx + edge_dy * edge_dy).sqrt();
                        if length <= f32::EPSILON {
                            continue;
                        }
                        let (mut nx, mut ny) = if area >= 0.0 {
                            (edge_dy / length, -edge_dx / length)
                        } else {
                            (-edge_dy / length, edge_dx / length)
                        };
                        // Closest point on the edge.
                        let t = (((local[0] - a[0]) * edge_dx + (local[1] - a[1]) * edge_dy)
                            / (length * length))
                            .clamp(0.0, 1.0);
                        let closest = [a[0] + edge_dx * t, a[1] + edge_dy * t];
                        let to_point = [local[0] - closest[0], local[1] - closest[1]];
                        if inside {
                            if (to_point[0] * nx + to_point[1] * ny) < 0.0 {
                                nx = -nx;
                                ny = -ny;
                            }
                            let distance = (squared.sqrt() + pad).max(0.0);
                            if best_edge.is_none_or(|(current, _)| distance < current) {
                                best_edge = Some((distance, [nx, ny]));
                            }
                        } else {
                            let dist = squared.sqrt();
                            if dist <= pad {
                                let dir = if dist > 1.0e-4 {
                                    [to_point[0] / dist, to_point[1] / dist]
                                } else {
                                    [nx, ny]
                                };
                                let distance = (pad - dist).max(0.0);
                                if best_edge.is_none_or(|(current, _)| distance < current) {
                                    best_edge = Some((distance, dir));
                                }
                            }
                        }
                    }
                    if let Some((distance, dir)) = best_edge {
                        consider(distance, dir);
                    }
                }
                ColShape::Circle {
                    center_x,
                    center_y,
                    radius,
                } => {
                    let dx = local[0] - center_x;
                    let dy = local[1] - center_y;
                    let distance_squared = dx * dx + dy * dy;
                    let limit = radius + pad;
                    if distance_squared > limit * limit {
                        continue;
                    }
                    let distance = distance_squared.sqrt();
                    let dir = if distance > 1.0e-4 {
                        [dx / distance, dy / distance]
                    } else {
                        [1.0, 0.0]
                    };
                    consider((limit - distance).max(0.0), dir);
                }
            }
        }
        let (_, local_dir) = best?;
        let scale_x = self.scale_x;
        let scale_z = self.scale_z;
        let (sin, cos) = rotation.sin_cos();
        let lx = local_dir[0] * scale_x;
        let ly = local_dir[1] * scale_z;
        let world_x = ly * sin + lx * cos;
        let world_y = ly * cos - lx * sin;
        let length = (world_x * world_x + world_y * world_y).sqrt();
        (length > 1.0e-5).then_some([world_x / length, world_y / length])
    }

    /// World-space circle proxies used by the shared collision blocker list.
    pub fn proxy_circles(&self, padding: f32) -> Vec<(WorldPoint, f32)> {
        self.proxy_circles_with_pose(padding, self.x as f32, self.y as f32, self.rotation)
    }

    /// World-space circle proxies for an overridden door pose.
    pub fn proxy_circles_with_pose(
        &self,
        padding: f32,
        x: f32,
        y: f32,
        rotation: f32,
    ) -> Vec<(WorldPoint, f32)> {
        let padding = padding.max(0.0);
        let scale_x = self.scale_x.abs();
        let scale_z = self.scale_z.abs();
        let mut out = Vec::new();
        for shape in &self.shapes {
            match shape {
                ColShape::Rect {
                    min_x,
                    min_y,
                    max_x,
                    max_y,
                } => {
                    let center_x = (min_x + max_x) * 0.5;
                    let center_y = (min_y + max_y) * 0.5;
                    let half_x = ((max_x - min_x) * 0.5 * scale_x).abs();
                    let half_z = ((max_y - min_y) * 0.5 * scale_z).abs();
                    let base_radius = half_x.min(half_z).max(16.0);
                    let radius = base_radius + padding;
                    // Sample the long axis of the local rectangle with
                    // overlapping circles so rotated fences/doors block
                    // without an oversized axis-aligned box.
                    let (along_x, half_len) = if half_x >= half_z {
                        (true, half_x)
                    } else {
                        (false, half_z)
                    };
                    let spacing = (base_radius * 1.5).max(8.0);
                    let count = if half_len <= 1.0e-3 {
                        1
                    } else {
                        ((half_len * 2.0) / spacing).ceil() as usize + 1
                    };
                    for index in 0..count {
                        let t = if count <= 1 {
                            0.0
                        } else {
                            -1.0 + 2.0 * index as f32 / (count - 1) as f32
                        };
                        let (lx, ly) = if along_x {
                            (center_x + t * (max_x - min_x) * 0.5, center_y)
                        } else {
                            (center_x, center_y + t * (max_y - min_y) * 0.5)
                        };
                        out.push((
                            local_to_world(x, y, rotation, self.scale_x, self.scale_z, lx, ly),
                            radius,
                        ));
                    }
                }
                ColShape::Polygon(points) => {
                    if points.is_empty() {
                        continue;
                    }
                    let (mut min_x, mut min_y) = points[0];
                    let (mut max_x, mut max_y) = points[0];
                    for &(px, py) in points {
                        min_x = min_x.min(px);
                        min_y = min_y.min(py);
                        max_x = max_x.max(px);
                        max_y = max_y.max(py);
                    }
                    let center_x = (min_x + max_x) * 0.5;
                    let center_y = (min_y + max_y) * 0.5;
                    let half_x = ((max_x - min_x) * 0.5 * scale_x).abs().max(16.0);
                    let half_z = ((max_y - min_y) * 0.5 * scale_z).abs().max(16.0);
                    // A small grid of circles approximates arbitrary polygons
                    // with bounded size and deterministic ordering.
                    let nx = ((half_x * 2.0) / 48.0).ceil().max(1.0) as usize;
                    let ny = ((half_z * 2.0) / 48.0).ceil().max(1.0) as usize;
                    for iy in 0..ny {
                        for ix in 0..nx {
                            let fx = if nx <= 1 {
                                0.0
                            } else {
                                -1.0 + 2.0 * ix as f32 / (nx - 1) as f32
                            };
                            let fy = if ny <= 1 {
                                0.0
                            } else {
                                -1.0 + 2.0 * iy as f32 / (ny - 1) as f32
                            };
                            let lx = center_x + fx * (max_x - min_x) * 0.5;
                            let ly = center_y + fy * (max_y - min_y) * 0.5;
                            out.push((
                                local_to_world(x, y, rotation, self.scale_x, self.scale_z, lx, ly),
                                16.0 + padding,
                            ));
                        }
                    }
                }
                ColShape::Circle {
                    center_x,
                    center_y,
                    radius,
                } => {
                    let center = local_to_world(
                        x,
                        y,
                        rotation,
                        self.scale_x,
                        self.scale_z,
                        *center_x,
                        *center_y,
                    );
                    out.push((
                        center,
                        (*radius * self.scale_x.abs().max(self.scale_z.abs())).max(0.0) + padding,
                    ));
                }
            }
        }
        out
    }
}

fn local_to_world(
    x: f32,
    y: f32,
    rotation: f32,
    scale_x: f32,
    scale_z: f32,
    local_x: f32,
    local_y: f32,
) -> WorldPoint {
    let (sin, cos) = rotation.sin_cos();
    let lx = local_x * scale_x;
    let ly = local_y * scale_z;
    WorldPoint::new(x + ly * sin + lx * cos, y + ly * cos - lx * sin)
}

fn point_segment_distance_squared(point: [f32; 2], from: [f32; 2], to: [f32; 2]) -> f32 {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f32::EPSILON {
        let px = point[0] - from[0];
        let py = point[1] - from[1];
        return px * px + py * py;
    }
    let t = (((point[0] - from[0]) * dx + (point[1] - from[1]) * dy) / len_sq).clamp(0.0, 1.0);
    let cx = from[0] + dx * t;
    let cy = from[1] + dy * t;
    let px = point[0] - cx;
    let py = point[1] - cy;
    px * px + py * py
}

fn segment_intersects_rect(from: [f32; 2], to: [f32; 2], min: [f32; 2], max: [f32; 2]) -> bool {
    let mut t_min = 0.0f32;
    let mut t_max = 1.0f32;
    let axes = [
        (from[0], to[0] - from[0], min[0], max[0]),
        (from[1], to[1] - from[1], min[1], max[1]),
    ];
    for (origin, delta, low, high) in axes {
        if delta.abs() <= f32::EPSILON {
            if origin < low || origin > high {
                return false;
            }
            continue;
        }
        let mut t1 = (low - origin) / delta;
        let mut t2 = (high - origin) / delta;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        t_min = t_min.max(t1);
        t_max = t_max.min(t2);
        if t_min > t_max {
            return false;
        }
    }
    true
}

fn point_in_polygon(point: [f32; 2], points: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = points.len().saturating_sub(1);
    for i in 0..points.len() {
        let xi = points[i].0;
        let yi = points[i].1;
        let xj = points[j].0;
        let yj = points[j].1;
        let crosses = (yi > point[1]) != (yj > point[1])
            && point[0] < (xj - xi) * (point[1] - yi) / (yj - yi) + xi;
        if crosses {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segment_intersects_polygon(
    from: [f32; 2],
    to: [f32; 2],
    points: &[(f32, f32)],
    padding: f32,
) -> bool {
    if points.len() < 3 {
        return false;
    }
    if point_in_polygon(from, points) || point_in_polygon(to, points) {
        return true;
    }
    let padding = padding.max(0.0);
    let padding_squared = padding * padding;
    for i in 0..points.len() {
        let a = [points[i].0, points[i].1];
        let b = [
            points[(i + 1) % points.len()].0,
            points[(i + 1) % points.len()].1,
        ];
        if segments_intersect(from, to, a, b) {
            return true;
        }
        if padding > 0.0 {
            let distance_squared = point_segment_distance_squared(from, a, b)
                .min(point_segment_distance_squared(to, a, b))
                .min(point_segment_distance_squared(a, from, to))
                .min(point_segment_distance_squared(b, from, to));
            if distance_squared <= padding_squared {
                return true;
            }
        }
    }
    false
}

fn segments_intersect(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let orient = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| -> f32 {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    if (o1 > 0.0 && o2 < 0.0 || o1 < 0.0 && o2 > 0.0)
        && (o3 > 0.0 && o4 < 0.0 || o3 < 0.0 && o4 > 0.0)
    {
        return true;
    }
    let on_segment = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| -> bool {
        q[0] >= p[0].min(r[0]) - 1.0e-5
            && q[0] <= p[0].max(r[0]) + 1.0e-5
            && q[1] >= p[1].min(r[1]) - 1.0e-5
            && q[1] <= p[1].max(r[1]) + 1.0e-5
    };
    (o1.abs() <= 1.0e-5 && on_segment(a, c, b))
        || (o2.abs() <= 1.0e-5 && on_segment(a, d, b))
        || (o3.abs() <= 1.0e-5 && on_segment(c, a, d))
        || (o4.abs() <= 1.0e-5 && on_segment(c, b, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_axis_rects_polygons_circles_and_flags() {
        let text = "\
D:\\rpg\\levels\\eriv\\sample.col\r\n\
\r\n\
AXIS_RECTS: 1\r\n\
POLYS:      1\r\n\
CIRCLES:    1\r\n\
\r\n\
AXIS_RECTS:\r\n\
\r\n\
-11\r\n\
-15\r\n\
377\r\n\
17\r\n\
\r\n\
POLYS:\r\n\
\r\n\
4\r\n\
0,0\r\n\
64,0\r\n\
64,64\r\n\
0,64\r\n\
\r\n\
CIRCLES:\r\n\
\r\n\
129\r\n\
8,-5\r\n\
\r\n\
FLAGS:\r\n\
\r\n\
CAN_COLLIDE\r\n\
IS_DOOR\r\n";
        let col = parse_col_text(text);
        assert!(col.can_collide);
        assert!(col.is_door);
        assert_eq!(
            col.axis_rects,
            vec![ColAxisRect {
                min_x: -11,
                min_y: -15,
                max_x: 377,
                max_y: 17
            }]
        );
        assert_eq!(col.polygons.len(), 1);
        assert_eq!(col.polygons[0].points.len(), 4);
        assert_eq!(
            col.circles,
            vec![ColCircle {
                center_x: 8,
                center_y: -5,
                radius: 129
            }]
        );
        assert_eq!(col.shapes().len(), 3);
    }

    #[test]
    fn rotated_rect_blocks_across_leaf_but_not_behind_hinge() {
        let col = ColFile {
            axis_rects: vec![ColAxisRect {
                min_x: 0,
                min_y: -10,
                max_x: 256,
                max_y: 10,
            }],
            polygons: Vec::new(),
            circles: Vec::new(),
            can_collide: true,
            can_move: false,
            is_door: true,
        };
        let collider = ObjectCollider::from_col(0, "door.ob", 1000, 2000, 0.0, 1.0, 1.0, &col)
            .expect("collider");
        // Leaves the hinge at x=1000 extending east to x=1256.
        assert!(collider.blocked_by_segment([1200.0, 1900.0], [1200.0, 2100.0], 16.0));
        assert!(!collider.blocked_by_segment([900.0, 1900.0], [900.0, 2100.0], 16.0));

        // Rotated 90 degrees the leaf extends north along -Y.
        assert!(collider.blocked_by_segment_with_pose(
            [900.0, 1900.0],
            [1200.0, 1900.0],
            16.0,
            1000.0,
            2000.0,
            std::f32::consts::FRAC_PI_2
        ));
    }

    #[test]
    fn padded_polygon_blocks_point_and_segment_near_edge_midpoint() {
        let col = ColFile {
            axis_rects: Vec::new(),
            polygons: vec![ColPolygon {
                points: vec![(0, 0), (400, 0), (400, 40), (0, 40)],
            }],
            circles: Vec::new(),
            can_collide: true,
            can_move: false,
            is_door: true,
        };
        let collider =
            ObjectCollider::from_col(0, "door.ob", 0, 0, 0.0, 1.0, 1.0, &col).expect("collider");
        // Point just outside the middle of the long top edge is blocked by
        // the 16-unit body padding, not only near polygon vertices.
        let near_edge = [200.0, 50.0];
        assert!(collider.blocked_by_segment(near_edge, [200.01, 50.0], 16.0));
        let clear = [200.0, 60.0];
        assert!(!collider.blocked_by_segment(clear, [200.01, 60.0], 16.0));
    }
}
