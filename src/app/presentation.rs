//! Consume session presentation state in the renderer scene.
//!
//! Script commands store world presentation state in `PresentationState`.
//! This module converts that state into deterministic visible output:
//! weather/snow/rain gating, door and cart transform state, swaps, fires, FX
//! records, doves, and ambient props. Light-radius commands update
//! session/predicate state only and draw no overlay. World-space water
//! surfaces live in `render3d::water`.
//!
//! Maps without these presentation states keep the legacy scene bytes: snow
//! stays enabled by default, no extra overlay draws, and the base object mesh
//! is unchanged.

use std::collections::{BTreeMap, BTreeSet};

use crate::entity::{DoorId, DoorState, WorldPosition};
use crate::render3d::{Camera, ObModel, Projection, SnowOptions};
use crate::renderer::{
    Color, Rect, Renderer, UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH, output_to_ui_point,
};
use crate::session::{GameSession, SwapRecord, WeatherState};
use crate::world::{ObjectPlacement, WorldMap};

use super::common::world_markers_visible_from_session;

/// Legacy snow particle count when no weather command touched the map.
pub const LEGACY_SNOW_COUNT: usize = 110;

/// Resolved weather visuals from session weather cues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeatherVisualState {
    /// True when any weather cue or `SetWeather` record exists.
    pub explicit: bool,
    /// True when the active level or player position is indoors.
    pub indoors: bool,
    pub snow_enabled: bool,
    pub snow_count: usize,
    pub rain_enabled: bool,
    pub rain_count: usize,
    pub mist_enabled: bool,
    pub sand_enabled: bool,
}

impl Default for WeatherVisualState {
    fn default() -> Self {
        Self {
            explicit: false,
            indoors: false,
            snow_enabled: true,
            snow_count: LEGACY_SNOW_COUNT,
            rain_enabled: false,
            rain_count: 0,
            mist_enabled: false,
            sand_enabled: false,
        }
    }
}

/// Resolve weather visuals for `session`.
///
/// With no weather state at all, snow stays enabled and keeps the legacy
/// deterministic default so fixture maps render unchanged. Any explicit cue
/// or `SetWeather` record switches to gated weather:
///
/// - `CueSnow`/`CueRain`/`CueHail`/`CueMist`/`CueSand` pairs are active when
///   either value is nonzero.
/// - `SetWeather` fields `0..=4` are treated as rain, hail, snow, mist, and
///   sand intensities. An all-zero `SetWeather` disables weather.
///
/// All precipitation is suppressed when the player is indoors: either the
/// active level script clears weather on entry (`SetWeather 0 ...` in
/// `SETUP`/`TempSetup`, as every original interior level does) or the player
/// stands in an original indoor area (`int`, `intwind`, or `justinside`).
pub fn weather_visual_state(session: &GameSession) -> WeatherVisualState {
    let mut visuals = weather_visual_state_from(&session.presentation().weather);
    if session.player_is_indoors() {
        visuals.indoors = true;
        visuals.snow_enabled = false;
        visuals.snow_count = 0;
        visuals.rain_enabled = false;
        visuals.rain_count = 0;
        visuals.mist_enabled = false;
        visuals.sand_enabled = false;
    }
    visuals
}

/// Resolve weather visuals from a `WeatherState` snapshot.
pub fn weather_visual_state_from(weather: &WeatherState) -> WeatherVisualState {
    let has_state = weather.rain.is_some()
        || weather.hail.is_some()
        || weather.snow.is_some()
        || weather.mist.is_some()
        || weather.sand.is_some()
        || weather.wind.is_some()
        || weather.set_weather.is_some()
        || !weather.active_cues.is_empty();
    if !has_state {
        return WeatherVisualState::default();
    }
    let set_weather = weather.set_weather.unwrap_or([0; 8]);
    let rain = weather.rain.unwrap_or((set_weather[0], 0));
    let hail = weather.hail.unwrap_or((set_weather[1], 0));
    let snow = weather.snow.unwrap_or((set_weather[2], 0));
    let mist = weather.mist.unwrap_or((set_weather[3], 0));
    let sand = weather.sand.unwrap_or((set_weather[4], 0));
    let active = |pair: (i32, i32)| pair.0 != 0 || pair.1 != 0;
    let snow_enabled = active(snow);
    let rain_enabled = active(rain) || active(hail);
    WeatherVisualState {
        explicit: true,
        indoors: false,
        snow_enabled,
        snow_count: if snow_enabled {
            precipitation_count(snow, 44, 16, 200)
        } else {
            0
        },
        rain_enabled,
        rain_count: if rain_enabled {
            precipitation_count(rain, 50, 20, 240).max(if active(hail) { 70 } else { 0 })
        } else {
            0
        },
        mist_enabled: active(mist),
        sand_enabled: active(sand),
    }
}

fn precipitation_count(pair: (i32, i32), base: usize, per_level: usize, max: usize) -> usize {
    let level = if pair.0 > 0 {
        pair.0.clamp(1, 8) as usize
    } else if pair.1 > 0 {
        4
    } else {
        0
    };
    if level == 0 {
        return 0;
    }
    (base + level * per_level).min(max)
}

/// Deterministic snow options for the session tick.
pub fn snow_options_for_session(session: &GameSession) -> SnowOptions {
    let visuals = weather_visual_state(session);
    SnowOptions {
        enabled: visuals.snow_enabled,
        seed: 0,
        tick: session.tick_count(),
        count: visuals.snow_count,
    }
}

/// One deterministic rain streak rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RainStreak {
    pub x: u32,
    pub y: u32,
    pub length: u32,
    pub brightness: u8,
}

/// Generate deterministic rain streaks inside `[0, width) x [0, height)`.
pub fn rain_streaks(
    width: u32,
    height: u32,
    seed: u64,
    tick: u64,
    count: usize,
) -> Vec<RainStreak> {
    let width = width.max(1);
    let height = height.max(1);
    let mut state = seed
        .wrapping_mul(0xA076_1D64_78BD_642F)
        .wrapping_add(tick.wrapping_mul(0xE703_7ED1_A0B4_28DB))
        ^ 0x8EBC_6AF0_9C88_C6E3;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let r = next();
        out.push(RainStreak {
            x: (r % u64::from(width)) as u32,
            y: ((r >> 20) % u64::from(height)) as u32,
            length: 6 + ((r >> 40) % 8) as u32,
            brightness: 150 + ((r >> 48) % 70) as u8,
        });
    }
    out
}

/// Visible door state for the active map.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorVisualState {
    pub name: String,
    pub map: String,
    pub state: DoorState,
    pub closed_ratio: f32,
    /// Interpolated door center from the first present component.
    pub world_position: Option<[f32; 3]>,
    /// Object placement indices matched by door components.
    pub matched_object_indices: Vec<usize>,
}

/// Read visible door state on `world`'s active map.
pub fn door_visual_states(session: &GameSession, world: &WorldMap) -> Vec<DoorVisualState> {
    let level = world.entry().level.clone();
    let placement_indices: BTreeSet<usize> = world.objects().iter().map(|p| p.index).collect();
    let mut states = Vec::new();
    for door in session.entities().doors() {
        if !door.map.eq_ignore_ascii_case(&level) || door.is_not_a_door() {
            continue;
        }
        let ratio = door.closed_ratio.clamp(0.0, 1.0);
        let mut world_position = None;
        let mut matched = Vec::new();
        for component in door
            .components
            .iter()
            .filter(|component| component.is_present())
        {
            if world_position.is_none() {
                world_position = Some(component.interpolated_position(ratio));
            }
            let index = component.object_index as usize;
            if placement_indices.contains(&index) && !matched.contains(&index) {
                matched.push(index);
            }
        }
        states.push(DoorVisualState {
            name: door.name.clone(),
            map: door.map.clone(),
            state: door.state,
            closed_ratio: ratio,
            world_position,
            matched_object_indices: matched,
        });
    }
    states
}

/// Visible cart state for the active map.
#[derive(Debug, Clone, PartialEq)]
pub struct CartVisualState {
    pub id: i32,
    pub position: Option<[f32; 3]>,
    pub last_direction: String,
    pub move_count: u64,
}

/// Read cart state on `world`'s active map.
pub fn cart_visual_states(session: &GameSession, world: &WorldMap) -> Vec<CartVisualState> {
    session
        .presentation()
        .carts
        .values()
        .map(|cart| CartVisualState {
            id: cart.id,
            position: cart.position.map(|(x, y)| {
                let height = world.height_at(x, y).unwrap_or(0) as f32;
                [x as f32, y as f32, height]
            }),
            last_direction: cart.last_direction.clone(),
            move_count: cart.move_count,
        })
        .collect()
}

/// Fallback marker for a door without a rendered object model.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorMarker {
    pub position: [f32; 3],
    pub closed_ratio: f32,
    pub state: DoorState,
}

/// Visible marker for a cart without a rendered object model.
#[derive(Debug, Clone, PartialEq)]
pub struct CartMarker {
    pub id: i32,
    pub position: [f32; 3],
}

/// Object placements after door, cart, and swap transforms.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectivePlacements {
    pub placements: Vec<ObjectPlacement>,
    /// True when any placement differs from `world.objects()`.
    pub changed: bool,
    pub door_markers: Vec<DoorMarker>,
    pub cart_markers: Vec<CartMarker>,
}

fn normalize_model_name(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    lower
        .strip_suffix(".ob")
        .map(str::to_owned)
        .unwrap_or(lower)
}

/// Resolve a swap/cart target name to a loaded model cache key.
pub fn resolve_model_key(models: &BTreeMap<String, ObModel>, target: &str) -> Option<String> {
    let wanted = normalize_model_name(target);
    for key in models.keys() {
        if normalize_model_name(key) == wanted {
            return Some(key.clone());
        }
    }
    None
}

/// Apply recorded `SwapObj` commands to one model name in command order.
pub fn swapped_model_name(
    model: &str,
    models: &BTreeMap<String, ObModel>,
    swaps: &[SwapRecord],
) -> String {
    let mut current = model.to_owned();
    for swap in swaps {
        if !swap.command.eq_ignore_ascii_case("swapobj") {
            continue;
        }
        if normalize_model_name(&current) == normalize_model_name(&swap.from) {
            if let Some(target) = resolve_model_key(models, &swap.to) {
                current = target;
            }
        }
    }
    current
}

/// Apply recorded `SwapModel` commands to one character model name.
pub fn effective_character_model_name(name: &str, swaps: &[SwapRecord]) -> String {
    let mut current = name.to_owned();
    for swap in swaps {
        if swap.command.eq_ignore_ascii_case("swapmodel")
            && current.eq_ignore_ascii_case(&swap.from)
        {
            current = swap.to.clone();
        }
    }
    current
}

/// Optional visual-only overrides for interpolated presentation draws.
///
/// The session's collision and door/cart state stay untouched; only rendered
/// placements, markers, and door ratios use these values.
#[derive(Debug, Clone, Copy, Default)]
pub struct PresentationOverrides<'a> {
    /// Interpolated closed ratio per door ID (`0.0` open, `1.0` closed).
    pub door_closed_ratios: Option<&'a BTreeMap<DoorId, f32>>,
    /// Interpolated world position per cart ID.
    pub cart_positions: Option<&'a BTreeMap<i32, [f32; 2]>>,
}

impl PresentationOverrides<'_> {
    fn door_ratio(&self, door_id: DoorId, fallback: f32) -> f32 {
        self.door_closed_ratios
            .and_then(|ratios| ratios.get(&door_id).copied())
            .filter(|ratio| ratio.is_finite())
            .unwrap_or(fallback)
            .clamp(0.0, 1.0)
    }

    fn cart_position(&self, cart_id: i32, fallback: Option<(i32, i32)>) -> Option<[f32; 2]> {
        self.cart_positions
            .and_then(|positions| positions.get(&cart_id).copied())
            .or_else(|| fallback.map(|(x, y)| [x as f32, y as f32]))
    }
}

/// Door markers for active-map doors that have no matching `.dat` object
/// placement or model.
pub fn unmatched_door_markers(
    session: &GameSession,
    world: &WorldMap,
) -> Vec<(String, DoorMarker)> {
    unmatched_door_markers_with_overrides(session, world, None)
}

/// Same as [`unmatched_door_markers`] with optional interpolated door ratios.
pub fn unmatched_door_markers_with_overrides(
    session: &GameSession,
    world: &WorldMap,
    overrides: Option<&PresentationOverrides<'_>>,
) -> Vec<(String, DoorMarker)> {
    let level = world.entry().level.clone();
    let placement_indices: BTreeSet<usize> = world.objects().iter().map(|p| p.index).collect();
    let mut markers = Vec::new();
    for door in session.entities().doors() {
        if !door.map.eq_ignore_ascii_case(&level) || door.is_not_a_door() {
            continue;
        }
        let ratio = overrides
            .map(|values| values.door_ratio(door.id, door.closed_ratio))
            .unwrap_or_else(|| door.closed_ratio.clamp(0.0, 1.0));
        let present: Vec<_> = door
            .components
            .iter()
            .filter(|component| component.is_present())
            .collect();
        let has_placement = present
            .iter()
            .any(|component| placement_indices.contains(&(component.object_index as usize)));
        if has_placement {
            continue;
        }
        let Some(component) = present.first() else {
            continue;
        };
        let key = format!(
            "{}:{}",
            door.map.to_ascii_lowercase(),
            door.name.to_ascii_lowercase()
        );
        markers.push((
            key,
            DoorMarker {
                position: component.interpolated_position(ratio),
                closed_ratio: ratio,
                state: door.state,
            },
        ));
    }
    markers
}

/// Compute effective object placements for session presentation state.
///
/// `cart_origins` remembers each cart's initial position so a moved cart can
/// stay associated with its original `.dat` object placement.
pub fn effective_object_placements(
    world: &WorldMap,
    session: &GameSession,
    models: &BTreeMap<String, ObModel>,
    cart_origins: &mut BTreeMap<i32, (i32, i32)>,
) -> EffectivePlacements {
    effective_object_placements_with_overrides(world, session, models, cart_origins, None)
}

/// Same as [`effective_object_placements`] with optional interpolated door
/// ratios and cart positions for rendering. Session state is not changed.
pub fn effective_object_placements_with_overrides(
    world: &WorldMap,
    session: &GameSession,
    models: &BTreeMap<String, ObModel>,
    cart_origins: &mut BTreeMap<i32, (i32, i32)>,
    visual_overrides: Option<&PresentationOverrides<'_>>,
) -> EffectivePlacements {
    let level = world.entry().level.clone();
    let base_by_index: BTreeMap<usize, &ObjectPlacement> =
        world.objects().iter().map(|p| (p.index, p)).collect();
    let mut overrides: BTreeMap<usize, ObjectPlacement> = BTreeMap::new();
    let mut controlled: BTreeSet<usize> = BTreeSet::new();
    let mut door_markers = Vec::new();

    // Doors interpolate matched object placements between closed and open.
    for door in session.entities().doors() {
        if !door.map.eq_ignore_ascii_case(&level) || door.is_not_a_door() {
            continue;
        }
        let ratio = visual_overrides
            .map(|values| values.door_ratio(door.id, door.closed_ratio))
            .unwrap_or_else(|| door.closed_ratio.clamp(0.0, 1.0));
        let mut marker_added = false;
        for component in door
            .components
            .iter()
            .filter(|component| component.is_present())
        {
            let index = component.object_index as usize;
            let Some(base) = base_by_index.get(&index) else {
                continue;
            };
            if resolve_model_key(models, &base.model).is_some() {
                let mut effective = (*base).clone();
                let position = component.interpolated_position(ratio);
                effective.x = position[0].round() as i32;
                effective.y = position[1].round() as i32;
                effective.height = position[2].round() as i32;
                effective.rotation = component.interpolated_angle(ratio);
                effective.cell_x = effective.x >> 8;
                effective.cell_y = effective.y >> 8;
                overrides.insert(index, effective);
                controlled.insert(index);
            } else if !marker_added {
                door_markers.push(DoorMarker {
                    position: component.interpolated_position(ratio),
                    closed_ratio: ratio,
                    state: door.state,
                });
                marker_added = true;
            }
        }
    }

    // Carts move matched object placements; unmatched carts use a marker.
    let mut used: BTreeSet<usize> = controlled.clone();
    for cart in session.presentation().carts.values() {
        if let Some(position) = cart.position {
            cart_origins.entry(cart.id).or_insert(position);
        }
    }
    let mut cart_controls: BTreeMap<i32, usize> = BTreeMap::new();
    for cart in session.presentation().carts.values() {
        let Some(origin) = cart_origins.get(&cart.id).copied() else {
            continue;
        };
        if let Some(base) = world.objects().iter().find(|placement| {
            !used.contains(&placement.index) && placement.x == origin.0 && placement.y == origin.1
        }) {
            used.insert(base.index);
            cart_controls.insert(cart.id, base.index);
        }
    }
    let mut cart_markers = Vec::new();
    for cart in session.presentation().carts.values() {
        let Some(raw_position) = visual_overrides
            .map(|values| values.cart_position(cart.id, cart.position))
            .unwrap_or_else(|| cart.position.map(|(x, y)| [x as f32, y as f32]))
        else {
            continue;
        };
        let position = [
            raw_position[0].round() as i32,
            raw_position[1].round() as i32,
        ];
        let height = world
            .height_at(position[0], position[1])
            .map(|value| value as f32)
            .unwrap_or(0.0);
        let marker_position = [raw_position[0], raw_position[1], height];
        let rendered_model = cart_controls.get(&cart.id).and_then(|index| {
            let base = base_by_index.get(index)?;
            resolve_model_key(models, &base.model).map(|_| (*index, *base))
        });
        if let Some((index, base)) = rendered_model {
            let mut effective = base.clone();
            effective.x = position[0];
            effective.y = position[1];
            effective.height = world
                .height_at(position[0], position[1])
                .unwrap_or(base.height);
            effective.cell_x = effective.x >> 8;
            effective.cell_y = effective.y >> 8;
            overrides.insert(index, effective);
            controlled.insert(index);
        } else {
            cart_markers.push(CartMarker {
                id: cart.id,
                position: marker_position,
            });
        }
    }

    // Swaps replace matching object models in command order.
    let swaps = &session.presentation().swaps;
    let placements: Vec<ObjectPlacement> = world
        .objects()
        .iter()
        .map(|base| {
            let mut placement = overrides
                .get(&base.index)
                .cloned()
                .unwrap_or_else(|| base.clone());
            placement.model = swapped_model_name(&base.model, models, swaps);
            placement
        })
        .collect();
    let changed = placements
        .iter()
        .zip(world.objects().iter())
        .any(|(effective, base)| effective != base);
    EffectivePlacements {
        placements,
        changed,
        door_markers,
        cart_markers,
    }
}

fn project_point(camera: Camera, size: (u32, u32), point: [f32; 3]) -> Option<[f32; 2]> {
    if size.0 == 0 || size.1 == 0 || !camera.is_valid() {
        return None;
    }
    let projection = Projection::for_output(camera.rotated(), size.0, size.1);
    let projected = projection.project(point[0], point[1], point[2])?;
    (projected.sx.is_finite() && projected.sy.is_finite()).then_some([projected.sx, projected.sy])
}

fn anchor_visible(size: (u32, u32), anchor: [f32; 2]) -> bool {
    let scale_x = size.0 as f32 / UI_CANVAS_WIDTH as f32;
    let scale_y = size.1 as f32 / UI_CANVAS_HEIGHT as f32;
    let margin_x = 96.0 * scale_x;
    let margin_y = 128.0 * scale_y;
    anchor[0] >= -margin_x
        && anchor[0] <= size.0 as f32 + margin_x
        && anchor[1] >= -margin_y
        && anchor[1] <= size.1 as f32 + margin_y
}

/// Convert an output-pixel projection anchor to the 640x480 canvas units used
/// by marker rectangles so marker sizes and offsets scale with the output.
fn canvas_anchor(anchor: [f32; 2], size: (u32, u32)) -> [f32; 2] {
    let (x, y) = output_to_ui_point(anchor[0], anchor[1], size.0, size.1);
    [x, y]
}

fn world_point_from_position(world: &WorldMap, position: WorldPosition) -> [f32; 3] {
    let x = i32::from(position.x);
    let y = i32::from(position.y);
    let z = world
        .height_at(x, y)
        .map(|height| height as f32)
        .unwrap_or(position.z as f32);
    [x as f32, y as f32, z]
}

fn resolve_named_point(session: &GameSession, name: &str) -> Option<[f32; 3]> {
    let world = session.map()?;
    let (point, _angle) = session.resolve_named_position(name).ok()?;
    Some(world_point_from_position(world, point))
}

// Marker draw helpers take anchors in 640x480 canvas units and draw through
// the renderer UI path so sizes and offsets scale with the output frame.

fn draw_door_marker(
    renderer: &mut Renderer,
    anchor: [f32; 2],
    marker: &DoorMarker,
) -> Result<(), String> {
    let [sx, sy] = anchor;
    let panel_height = 10.0 + 30.0 * marker.closed_ratio;
    let fill = match marker.state {
        DoorState::Open => Color::rgb(116, 200, 140),
        DoorState::Closed => Color::rgb(196, 128, 76),
        DoorState::Locked => Color::rgb(150, 150, 166),
        DoorState::Opening | DoorState::Closing | DoorState::Locking => Color::rgb(230, 190, 90),
    };
    renderer
        .draw_ui_rect(
            Rect::new(sx - 8.0, sy - panel_height - 2.0, 16.0, panel_height + 4.0),
            Color::rgb(18, 16, 22),
        )
        .map_err(|error| format!("door marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 6.0, sy - panel_height, 12.0, panel_height),
            fill,
        )
        .map_err(|error| format!("door marker draw failed: {error}"))?;
    Ok(())
}

fn draw_cart_marker(
    renderer: &mut Renderer,
    anchor: [f32; 2],
    marker: &CartMarker,
) -> Result<(), String> {
    let [sx, sy] = anchor;
    let palette = [
        Color::rgb(176, 132, 84),
        Color::rgb(146, 156, 184),
        Color::rgb(186, 112, 96),
        Color::rgb(120, 164, 132),
    ];
    let fill = palette[(marker.id.unsigned_abs() as usize) % palette.len()];
    renderer
        .draw_ui_rect(
            Rect::new(sx - 10.0, sy - 2.0, 20.0, 5.0),
            Color::rgba(0, 0, 0, 120),
        )
        .map_err(|error| format!("cart marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 10.0, sy - 17.0, 20.0, 16.0),
            Color::rgb(18, 16, 22),
        )
        .map_err(|error| format!("cart marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(Rect::new(sx - 8.0, sy - 15.0, 16.0, 12.0), fill)
        .map_err(|error| format!("cart marker draw failed: {error}"))?;
    Ok(())
}

fn draw_flame(
    renderer: &mut Renderer,
    anchor: [f32; 2],
    scale: f32,
    tick: u64,
    phase: u64,
) -> Result<(), String> {
    let [sx, sy] = anchor;
    let sway = ((tick.wrapping_add(phase) / 3) % 3) as f32 - 1.0;
    let height = 16.0 * scale;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 4.0 * scale + sway, sy - height, 8.0 * scale, height),
            Color::rgba(236, 96, 32, 220),
        )
        .map_err(|error| format!("fire marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(
                sx - 2.0 * scale + sway * 0.5,
                sy - height * 0.7,
                4.0 * scale,
                height * 0.7,
            ),
            Color::rgba(255, 214, 92, 235),
        )
        .map_err(|error| format!("fire marker draw failed: {error}"))?;
    Ok(())
}

fn draw_fire_markers(
    renderer: &mut Renderer,
    session: &GameSession,
    world: &WorldMap,
    camera: Camera,
    size: (u32, u32),
    tick: u64,
) -> Result<(), String> {
    for (index, fire) in session.presentation().big_fires.iter().enumerate() {
        let height = world.height_at(fire.x, fire.y).unwrap_or(0) as f32;
        let point = [fire.x as f32, fire.y as f32, height];
        let Some(anchor) = project_point(camera, size, point) else {
            continue;
        };
        if !anchor_visible(size, anchor) {
            continue;
        }
        draw_flame(
            renderer,
            canvas_anchor(anchor, size),
            1.25,
            tick,
            index as u64 * 5,
        )?;
    }
    Ok(())
}

fn parse_effect_position(
    session: &GameSession,
    world: &WorldMap,
    args: &[String],
) -> Option<[f32; 3]> {
    if args.len() >= 2 {
        if let (Ok(x), Ok(y)) = (args[0].parse::<i32>(), args[1].parse::<i32>()) {
            let z = args
                .get(2)
                .and_then(|token| token.parse::<i32>().ok())
                .map(|value| value as f32)
                .or_else(|| world.height_at(x, y).map(|height| height as f32))
                .unwrap_or(0.0);
            return Some([x as f32, y as f32, z]);
        }
    }
    let player = session.entities().find_character_by_name("P")?;
    Some(world_point_from_position(world, player.position))
}

fn draw_effect_markers(
    renderer: &mut Renderer,
    session: &GameSession,
    world: &WorldMap,
    camera: Camera,
    size: (u32, u32),
    tick: u64,
) -> Result<(), String> {
    for (index, effect) in session.presentation().effects.iter().enumerate() {
        let Some(point) = parse_effect_position(session, world, &effect.args) else {
            continue;
        };
        let Some(anchor) = project_point(camera, size, point) else {
            continue;
        };
        if !anchor_visible(size, anchor) {
            continue;
        }
        if effect.name.eq_ignore_ascii_case("fx_torch") {
            draw_flame(
                renderer,
                canvas_anchor(anchor, size),
                0.8,
                tick,
                index as u64 * 3,
            )?;
            continue;
        }
        let [sx, sy] = canvas_anchor(anchor, size);
        let phase = (tick.wrapping_add(index as u64)) % 4;
        let color = if effect.name.contains("torch") || effect.name.contains("fire") {
            Color::rgba(255, 168, 72, 220)
        } else if effect.name.contains("slaver") || effect.name.contains("mine") {
            Color::rgba(214, 112, 236, 220)
        } else {
            Color::rgba(136, 212, 255, 210)
        };
        let offset = phase as f32 * 1.5;
        renderer
            .draw_ui_rect(
                Rect::new(sx - 5.0 - offset * 0.2, sy - 24.0 - offset, 10.0, 2.0),
                color,
            )
            .map_err(|error| format!("effect marker draw failed: {error}"))?;
        renderer
            .draw_ui_rect(Rect::new(sx - 1.0, sy - 28.0 - offset, 2.0, 10.0), color)
            .map_err(|error| format!("effect marker draw failed: {error}"))?;
    }
    Ok(())
}

fn draw_ambient_markers(
    renderer: &mut Renderer,
    session: &GameSession,
    world: &WorldMap,
    camera: Camera,
    size: (u32, u32),
    tick: u64,
) -> Result<(), String> {
    for (index, record) in session.presentation().ambient_records.iter().enumerate() {
        if record.kind == "blue_fly" || record.kind == "fire_fly" {
            let (Some(x), Some(y)) = (
                record
                    .args
                    .first()
                    .and_then(|value| value.parse::<i32>().ok()),
                record
                    .args
                    .get(1)
                    .and_then(|value| value.parse::<i32>().ok()),
            ) else {
                continue;
            };
            let height = world.height_at(x, y).unwrap_or(0) as f32;
            let Some(anchor) = project_point(camera, size, [x as f32, y as f32, height]) else {
                continue;
            };
            if !anchor_visible(size, anchor) {
                continue;
            }
            let color = if record.kind == "blue_fly" {
                Color::rgb(104, 176, 255)
            } else {
                Color::rgb(255, 208, 96)
            };
            let [sx, sy] = canvas_anchor(anchor, size);
            for dot in 0..3u64 {
                let phase = (tick + dot * 7 + index as u64 * 5) % 9;
                let dx = (phase as f32 - 4.0) * 1.5;
                let dy = (((phase * 3) % 9) as f32 - 4.0) * 1.5;
                renderer
                    .draw_ui_rect(Rect::new(sx + dx, sy - 16.0 + dy, 2.0, 2.0), color)
                    .map_err(|error| format!("ambient fly marker draw failed: {error}"))?;
            }
            continue;
        }
        let position_name = record.position.as_deref().unwrap_or(record.name.as_str());
        let Some(anchor) = resolve_named_point(session, position_name)
            .and_then(|point| project_point(camera, size, point))
        else {
            continue;
        };
        if !anchor_visible(size, anchor) {
            continue;
        }
        let [sx, sy] = canvas_anchor(anchor, size);
        let (w, h, color) = match record.kind.as_str() {
            "frog" => (12.0, 6.0, Color::rgb(96, 178, 104)),
            "kraken" => (18.0, 24.0, Color::rgb(170, 112, 214)),
            "beehive" => (14.0, 18.0, Color::rgb(224, 180, 72)),
            _ => (8.0, 8.0, Color::rgb(220, 220, 220)),
        };
        renderer
            .draw_ui_rect(
                Rect::new(sx - w * 0.5, sy - h - 1.0, w, h),
                Color::rgb(18, 16, 22),
            )
            .map_err(|error| format!("ambient marker draw failed: {error}"))?;
        renderer
            .draw_ui_rect(
                Rect::new(sx - w * 0.5 + 1.0, sy - h, w - 2.0, h - 2.0),
                color,
            )
            .map_err(|error| format!("ambient marker draw failed: {error}"))?;
    }
    Ok(())
}

fn draw_dove_markers(
    renderer: &mut Renderer,
    session: &GameSession,
    camera: Camera,
    size: (u32, u32),
    tick: u64,
) -> Result<(), String> {
    for (index, dove) in session.presentation().doves.values().enumerate() {
        let start = dove
            .position
            .as_deref()
            .and_then(|name| resolve_named_point(session, name));
        let target = dove
            .target_position
            .as_deref()
            .and_then(|name| resolve_named_point(session, name));
        let mut point = if dove.flying {
            match (start, target) {
                (Some(from), Some(to)) => {
                    let progress = (1.0 - dove.flight_remaining_ticks as f32 / 5.0).clamp(0.0, 1.0);
                    Some([
                        from[0] + (to[0] - from[0]) * progress,
                        from[1] + (to[1] - from[1]) * progress,
                        from[2] + (to[2] - from[2]) * progress,
                    ])
                }
                (Some(from), None) => Some(from),
                (None, Some(to)) => Some(to),
                (None, None) => None,
            }
        } else {
            start.or(target)
        };
        if let Some(value) = point.as_mut() {
            if !dove.flying {
                if let Some(radius) = dove.circling_radius {
                    let angle = (tick as f32) * 0.2 + index as f32;
                    value[0] += angle.cos() * radius as f32;
                    value[1] += angle.sin() * radius as f32;
                }
            }
        }
        let Some(point) = point else {
            continue;
        };
        let Some(anchor) = project_point(camera, size, point) else {
            continue;
        };
        if !anchor_visible(size, anchor) {
            continue;
        }
        let [sx, sy] = canvas_anchor(anchor, size);
        let bob = if dove.flying {
            ((tick + index as u64) % 3) as f32
        } else {
            0.0
        };
        renderer
            .draw_ui_rect(
                Rect::new(sx - 5.0, sy - 12.0 - bob, 4.0, 5.0),
                Color::rgb(242, 242, 232),
            )
            .map_err(|error| format!("dove marker draw failed: {error}"))?;
        renderer
            .draw_ui_rect(
                Rect::new(sx + 1.0, sy - 12.0 - bob, 4.0, 5.0),
                Color::rgb(214, 224, 232),
            )
            .map_err(|error| format!("dove marker draw failed: {error}"))?;
    }
    Ok(())
}

/// Draw projection-based world markers for door/cart fallbacks, fires, FX
/// records, ambient props, and doves.
pub fn draw_world_presentation_markers(
    renderer: &mut Renderer,
    session: &GameSession,
    world: &WorldMap,
    camera: Camera,
    size: (u32, u32),
    tick: u64,
    door_markers: &[DoorMarker],
    cart_markers: &[CartMarker],
) -> Result<(), String> {
    if world_markers_visible_from_session(session) {
        for marker in door_markers {
            let Some(anchor) = project_point(camera, size, marker.position) else {
                continue;
            };
            if anchor_visible(size, anchor) {
                draw_door_marker(renderer, canvas_anchor(anchor, size), marker)?;
            }
        }
        for marker in cart_markers {
            let Some(anchor) = project_point(camera, size, marker.position) else {
                continue;
            };
            if anchor_visible(size, anchor) {
                draw_cart_marker(renderer, canvas_anchor(anchor, size), marker)?;
            }
        }
    }
    draw_fire_markers(renderer, session, world, camera, size, tick)?;
    draw_effect_markers(renderer, session, world, camera, size, tick)?;
    draw_ambient_markers(renderer, session, world, camera, size, tick)?;
    draw_dove_markers(renderer, session, camera, size, tick)?;
    Ok(())
}

/// Draw deterministic rain streaks when a rain or hail cue is active.
pub fn draw_rain_overlay(
    renderer: &mut Renderer,
    session: &GameSession,
    size: (u32, u32),
    tick: u64,
) -> Result<(), String> {
    let visuals = weather_visual_state(session);
    if !visuals.rain_enabled || visuals.rain_count == 0 {
        return Ok(());
    }
    for streak in rain_streaks(size.0, size.1, 0, tick, visuals.rain_count) {
        renderer
            .draw_screen_rect(
                Rect::new(streak.x as f32, streak.y as f32, 1.0, streak.length as f32),
                Color::rgba(
                    streak.brightness.saturating_sub(40),
                    streak.brightness,
                    255,
                    118,
                ),
            )
            .map_err(|error| format!("rain draw failed: {error}"))?;
    }
    Ok(())
}
