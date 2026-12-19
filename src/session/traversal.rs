//! Deterministic map traversal, teleports, doors, and carts.
//!
//! These are the backend APIs used by the window/host commands. They resolve
//! links through `maps.dat`, `tele.dat`, and `spos.dat` exactly as the loader
//! does, and update `last_teleport`, AI sync, and presentation state.

use crate::entity::{DoorState, NamedPosition, WorldPosition};
use crate::session::{GameSession, SessionError};
use crate::world::map::WorldMap;

/// Result of a map travel or named teleport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraversalOutcome {
    /// Map id we left (level name).
    pub from_map: String,
    /// Map id we entered (level name).
    pub to_map: String,
    /// Resolved entry point name (e.g. `ER_ALLIS_HUT_IN`).
    pub entry: String,
    /// Player position after placement (world units, 24.8 fixed-point divided by 256).
    pub player_position: WorldPosition,
}

/// Result of toggling/opening a door.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoorOutcome {
    /// Door script name (e.g. `dallis`).
    pub name: String,
    /// Map name the door belongs to.
    pub map: String,
    /// New state after the action.
    pub state: DoorState,
    /// Whether the door was locked (requires key).
    pub was_locked: bool,
}

/// Read-only cart state for rendering/UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartView {
    pub id: i32,
    pub name: Option<String>,
    pub position: Option<(i32, i32)>,
}

/// Number of session ticks used by the map-transition fade-in hook.
///
/// The session owns the fade state (`presentation.fade`). The window/render
/// layer decides how to draw it (issue #65 owns the overlay pixels).
pub const MAP_ARRIVAL_FADE_TICKS: u32 = 4;

/// Forward offset in world units applied to same-map door-pair landings.
/// One player walk tick advances 48 world units; moving that step clear of
/// the door leaf keeps the actor out of the closed-door collider.
pub const DOOR_EXIT_FORWARD_OFFSET: i32 = 48;

/// Original `FUN_00549c8c` teleport-arrival quadrant thresholds in radians.
///
/// `tele.dat` destination rectangles place the arriving actor at one quarter
/// of the rectangle toward the side selected by the record angle:
/// `0` -> south (+Y), `PI/2` -> east (+X), `PI` -> north (-Y), `3*PI/2` ->
/// west (-X). The thresholds match the original EXE constants (`0.78531495`,
/// `2.35594485`, `3.92657475`, `5.49720465`).
const TELEPORT_ARRIVAL_EAST_LOWER: f64 = 0.78531495;
const TELEPORT_ARRIVAL_EAST_UPPER: f64 = 2.35594485;
const TELEPORT_ARRIVAL_NORTH_UPPER: f64 = 3.92657475;
const TELEPORT_ARRIVAL_WEST_UPPER: f64 = 5.49720465;

/// Ticks player input stays locked through a map or door transition.
pub const TRANSITION_INPUT_LOCK_TICKS: u32 = MAP_ARRIVAL_FADE_TICKS;

/// Session-side record of the latest map arrival or teleport.
///
/// This is transient UI/lifecycle state. It is not written to save files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapArrival {
    /// Monotonic arrival counter for change detection.
    pub sequence: u64,
    /// Map id left by the transition (same as `to_map` for in-map teleports).
    pub from_map: String,
    /// Map id entered.
    pub to_map: String,
    /// Entry/named point used on the destination map.
    pub entry: String,
    /// Player position after placement.
    pub player_position: WorldPosition,
    /// Session tick at which the arrival happened.
    pub tick: u64,
    /// True when the arrival started the transition fade hook.
    pub fade_started: bool,
}

impl MapArrival {
    /// True when the transition stayed on the same map id.
    pub fn is_same_map(&self) -> bool {
        self.from_map.eq_ignore_ascii_case(&self.to_map)
    }

    /// Short status line for windowed feedback.
    pub fn status_message(&self) -> String {
        if self.is_same_map() {
            format!("Moved to {}", self.entry)
        } else {
            format!("Entered {} ({})", self.to_map, self.entry)
        }
    }
}

impl GameSession {
    /// Latest map arrival record, if a map was loaded or a teleport fired.
    pub fn last_map_arrival(&self) -> Option<&MapArrival> {
        self.last_arrival.as_ref()
    }

    /// Monotonic map-arrival counter for window change detection.
    pub fn arrival_sequence(&self) -> u64 {
        self.arrival_sequence
    }

    /// Start the session-side transition fade hook (`100 -> 0` over
    /// [`MAP_ARRIVAL_FADE_TICKS`] ticks). Returns true when a fade started.
    ///
    /// A script fade that already targets opaque black is preserved so the
    /// script keeps control of when the screen becomes visible again.
    pub fn start_transition_fade(&mut self) -> bool {
        self.presentation
            .begin_transition_fade_in(MAP_ARRIVAL_FADE_TICKS);
        self.presentation.fade.active
    }

    pub(crate) fn record_map_arrival(
        &mut self,
        from_map: String,
        to_map: String,
        entry: String,
        player_position: WorldPosition,
        start_fade: bool,
    ) -> MapArrival {
        self.arrival_sequence = self.arrival_sequence.wrapping_add(1);
        let fade_started = if start_fade {
            self.start_transition_fade()
        } else {
            false
        };
        let arrival = MapArrival {
            sequence: self.arrival_sequence,
            from_map,
            to_map,
            entry,
            player_position,
            tick: self.tick,
            fade_started,
        };
        self.last_arrival = Some(arrival.clone());
        arrival
    }

    /// Travel to a map by its identifier (level name like `eriv`, `faith`, etc.)
    /// and optionally resolve a specific entry point. The entry point can be a
    /// `tele.dat` name, a `spos.dat` name, or `maps.dat` entry_point. If
    /// `None`, the `maps.dat` entry_point for that level is used.
    ///
    /// This preserves inventory/gold/party/definitions across the map change,
    /// runs `EnteringMap` and `TempSetup` hooks in the same order as the
    /// original loader, and updates `last_teleport` for save/reload.
    pub fn travel_to_map(
        &mut self,
        map_id: &str,
        entry_point: Option<&str>,
    ) -> Result<TraversalOutcome, SessionError> {
        let from_map = self
            .active_map
            .as_ref()
            .map(|m| m.clone())
            .unwrap_or_default();
        let previous_player_facing = self
            .entities
            .find_character_by_name("P")
            .map(|character| character.facing);

        // Travel keeps player/party inventories, gold, and shops. `load_map`
        // builds fresh map state, so merge the previous inventory back over
        // the freshly created defaults.
        let previous_inventory = std::mem::take(&mut self.inventory);
        if let Err(error) = self.load_map_impl(map_id, false) {
            self.inventory = previous_inventory;
            return Err(error);
        }
        let loaded_inventory = std::mem::replace(&mut self.inventory, previous_inventory);
        for entry in loaded_inventory.characters {
            if self.inventory.find_index(&entry.name).is_none() {
                self.inventory.insert(&entry.name, entry.inventory);
            }
        }
        self.sync_inventory_gold_to_entities();

        let entry_name = if let Some(entry) = entry_point {
            entry.to_owned()
        } else if let Some(world) = self.world.as_ref() {
            if let Some(entry_start) = world.entry_start() {
                entry_start.name.clone()
            } else if let Some(player_start) = world.player_start() {
                player_start.name.clone()
            } else {
                return Err(SessionError::InvalidState(format!(
                    "no entry point found for map {map_id}"
                )));
            }
        } else {
            return Err(SessionError::InvalidState(format!(
                "no entry point found for map {map_id}"
            )));
        };

        // If entry_name has "t_" prefix, try stripping it for teleport destinations
        // (e.g. "t_FS_EAST_ARCH" -> "FS_EAST_ARCH" for lookup on target map).
        let entry_name_for_resolve = entry_name
            .strip_prefix("t_")
            .unwrap_or(&entry_name)
            .to_owned();

        // Resolve the entry point to a position and angle (strip t_ prefix if present).
        let (position, angle) = self.resolve_named_position(&entry_name_for_resolve)?;

        // Place the player at the resolved position, snapping to a nearby
        // walkable cell so the player is not trapped inside the gate trigger.
        // Cross-map door destinations follow original `FUN_00549c8c` arrival
        // placement (the rectangle quarter selected by the record angle),
        // which keeps the actor clear of a closed exterior/interior door leaf
        // that overlaps the rectangle center. Same-map door-pair exits keep
        // the #118 center-plus-forward-step placement.
        let placed = {
            let world = self.world.as_ref().expect("map was just loaded");
            let raw_x = i32::from(position.x);
            let raw_y = i32::from(position.y);
            let center_base = snap_walkable(world, raw_x, raw_y).unwrap_or((raw_x, raw_y));
            let (center_near_door, _) =
                self.closed_door_contact(world, center_base.0, center_base.1);
            let (raw_near_door, _) = self.closed_door_contact(world, raw_x, raw_y);
            let cross_map = is_cross_map_destination(world, &entry_name_for_resolve);
            let base = if cross_map && (center_near_door || raw_near_door) {
                let (arrival_x, arrival_y) =
                    teleport_arrival_coordinates(world, &entry_name_for_resolve)
                        .unwrap_or((raw_x, raw_y));
                snap_walkable(world, arrival_x, arrival_y).unwrap_or((arrival_x, arrival_y))
            } else {
                center_base
            };
            let (near_door, door_push) = self.closed_door_contact(world, base.0, base.1);
            let base_blocked = self.placement_blocked_at(world, base.0, base.1);
            let prefer_forward = if cross_map {
                near_door && base_blocked
            } else {
                near_door && is_door_pair_destination(world, &entry_name_for_resolve)
            };
            let preferred = door_push.unwrap_or_else(|| {
                previous_player_facing
                    .filter(|facing| facing.is_finite())
                    .unwrap_or(angle)
            });
            let (x, y) = self.resolve_clear_position(world, base, preferred, prefer_forward);
            let z = world.height_at(x, y).unwrap_or(position.z);
            WorldPosition::new(
                x.clamp(0, i32::from(u16::MAX)) as u16,
                y.clamp(0, i32::from(u16::MAX)) as u16,
                z,
            )
        };
        if let Ok(entity) = self.entities.character_by_name_mut("P") {
            let player_id = entity.id;
            entity.position = placed;
            entity.facing = angle;
            self.mark_character_discontinuity(player_id);
        }
        self.riding_cart = None;
        self.transition_input_lock_ticks = TRANSITION_INPUT_LOCK_TICKS;

        // Update last_teleport so saves preserve the transition.
        self.last_teleport = crate::save::LastTeleport::new(0, &entry_name);

        // Sync AI with the new entity positions.
        self.sync_ai_from_entities();

        // `load_map` already runs map-entry hooks when level setup is enabled.
        // Run them here only for configurations that skipped them there.
        if self.presentation.map_hook_runs.is_empty() {
            self.run_map_entry_hooks();
        }

        // Suppress an immediate bounce when the entry lies inside a teleport
        // rectangle on the destination map.
        if let Some(world) = self.world.as_ref() {
            self.last_tele_rect =
                tele_rect_at(world, i32::from(placed.x), i32::from(placed.y)).map(|rect| rect.id);
            self.tele_tracker_initialized = true;
        }
        self.clear_world_interaction_state();

        let to_map = self.active_level().unwrap_or_else(|| map_id.to_owned());
        self.record_map_arrival(
            from_map.clone(),
            to_map.clone(),
            entry_name.clone(),
            placed,
            true,
        );
        self.sync_world_wsfx();

        Ok(TraversalOutcome {
            from_map,
            to_map,
            entry: entry_name,
            player_position: placed,
        })
    }

    /// Resolve a named position from `tele.dat` (preferred) or `spos.dat`
    /// on the current map. Returns (WorldPosition, angle).
    pub fn resolve_named_position(&self, name: &str) -> Result<(WorldPosition, f32), SessionError> {
        let world = self
            .map()
            .ok_or_else(|| SessionError::InvalidState("no active map".to_owned()))?;
        let text = world.text();

        // Try tele.dat first (teleports).
        if let Some(point) = text.tele.iter().find(|p| p.id.eq_ignore_ascii_case(name)) {
            let pos = self.named_point_to_position(world, point)?;
            return Ok((pos, point.angle));
        }

        // Fall back to spos.dat (spawn points).
        if let Some(point) = text.spos.iter().find(|p| p.id.eq_ignore_ascii_case(name)) {
            let pos = self.named_point_to_position(world, point)?;
            return Ok((pos, point.angle));
        }

        Err(SessionError::InvalidState(format!(
            "named position {name} not found in tele.dat or spos.dat"
        )))
    }

    /// Convert a NamedPoint from text data to a WorldPosition with height lookup.
    fn named_point_to_position(
        &self,
        world: &WorldMap,
        point: &crate::world::NamedPoint,
    ) -> Result<WorldPosition, SessionError> {
        let np = NamedPosition {
            name: point.id.clone(),
            x: point.x.clamp(0, i32::from(u16::MAX)) as u16,
            y: point.y.clamp(0, i32::from(u16::MAX)) as u16,
            angle: point.angle,
            size_a: point.size_a,
            size_b: point.size_b,
            linked_id: point.linked_id.clone(),
        };
        let (cx, cy) = np.center();
        let z = world.height_at(i32::from(cx), i32::from(cy)).unwrap_or(0);
        Ok(WorldPosition::new(cx, cy, z))
    }

    /// Trigger a named teleport by its `tele.dat`/`maps.dat` name. This is
    /// the script-side `MoveC_1tel` path: resolve the teleport name to a
    /// destination point, then travel there.
    ///
    /// The `teleport` argument is the teleport identifier from `tele.dat`
    /// (e.g. `ER_ALLIS_HUT_OUT`), and `posid` is the destination point id
    /// (e.g. `m_ER_ALLIS_HUT_IN`). If the teleport record's linked_id matches
    /// `posid`, we travel to the linked map and entry.
    pub fn trigger_named_teleport(
        &mut self,
        character: &str,
        teleport: &str,
        posid: &str,
        mode: Option<&str>,
    ) -> Result<TraversalOutcome, SessionError> {
        // Resolve the teleport record and its linked destination on the
        // current map.
        let linked = {
            let world = self
                .map()
                .ok_or_else(|| SessionError::InvalidState("no active map".to_owned()))?;
            let tele_record = world
                .text()
                .tele
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(teleport))
                .ok_or_else(|| {
                    SessionError::InvalidState(format!("teleport {teleport} not found in tele.dat"))
                })?;
            let linked = tele_record
                .linked_id
                .as_deref()
                .filter(|linked| linked.eq_ignore_ascii_case(posid))
                .ok_or_else(|| {
                    SessionError::InvalidState(format!(
                        "teleport {teleport} linked_id does not match posid {posid}"
                    ))
                })?;
            linked.to_owned()
        };

        let outcome = match resolve_teleport_link(self.maps(), &linked) {
            Some(TeleportLink::Travel {
                map_level,
                entry_name,
            }) => self.travel_to_map(&map_level, Some(&entry_name))?,
            Some(TeleportLink::SameMap { point_name }) => {
                self.apply_same_map_named_teleport(character, &point_name, &linked)?
            }
            None => {
                return Err(SessionError::InvalidState(format!(
                    "teleport {teleport} linked_id {linked} has no resolvable destination"
                )));
            }
        };

        // Record the teleport move in presentation (mirrors host command).
        self.presentation
            .teleports
            .moves
            .push(crate::session::presentation::TeleportMoveRecord {
                character: character.to_owned(),
                teleport: teleport.to_owned(),
                posid: posid.to_owned(),
                mode: mode.map(|s| s.to_owned()),
                applied: true,
            });

        Ok(outcome)
    }

    /// Place `character` at a named point on the current map, snapping to a
    /// walkable cell. Used by `m_` teleport links and scripted moves.
    fn apply_same_map_named_teleport(
        &mut self,
        character: &str,
        point_name: &str,
        entry: &str,
    ) -> Result<TraversalOutcome, SessionError> {
        let from_map = self
            .active_map
            .as_ref()
            .map(|m| m.clone())
            .unwrap_or_default();
        let (position, angle) = self.resolve_named_position(point_name)?;
        let actor_facing = self
            .entities
            .character_by_name(character)
            .ok()
            .map(|entity| entity.facing);
        let door_pair = self
            .world
            .as_ref()
            .is_some_and(|world| is_door_pair_destination(world, point_name));
        let placed = {
            let world = self
                .map()
                .ok_or_else(|| SessionError::InvalidState("no active map".to_owned()))?;
            let raw_x = i32::from(position.x);
            let raw_y = i32::from(position.y);
            let base = snap_walkable(world, raw_x, raw_y).unwrap_or((raw_x, raw_y));
            let (near_door, door_push) = self.closed_door_contact(world, base.0, base.1);
            let prefer_forward = door_pair && near_door;
            let preferred = door_push.unwrap_or_else(|| {
                actor_facing
                    .filter(|facing| facing.is_finite())
                    .unwrap_or(angle)
            });
            let (x, y) = self.resolve_clear_position(world, base, preferred, prefer_forward);
            let z = world.height_at(x, y).unwrap_or(position.z);
            WorldPosition::new(
                x.clamp(0, i32::from(u16::MAX)) as u16,
                y.clamp(0, i32::from(u16::MAX)) as u16,
                z,
            )
        };
        if let Ok(entity) = self.entities.character_by_name_mut(character) {
            let character_id = entity.id;
            entity.position = placed;
            entity.facing = angle;
            self.mark_character_discontinuity(character_id);
        }
        let is_player = character.eq_ignore_ascii_case("P");
        if is_player {
            self.riding_cart = None;
            self.clear_world_interaction_state();
            self.transition_input_lock_ticks = TRANSITION_INPUT_LOCK_TICKS;
        }
        self.sync_ai_from_entities();
        self.presentation
            .begin_transition_fade_in(crate::session::TRANSITION_FADE_TICKS);
        self.last_teleport = crate::save::LastTeleport::new(0, entry);
        // Suppress an immediate bounce when the destination lies inside a
        // teleport rectangle.
        if let Some(world) = self.world.as_ref() {
            self.last_tele_rect =
                tele_rect_at(world, i32::from(placed.x), i32::from(placed.y)).map(|rect| rect.id);
            self.tele_tracker_initialized = true;
        }
        if is_player {
            self.record_map_arrival(
                from_map.clone(),
                from_map.clone(),
                entry.to_owned(),
                placed,
                true,
            );
        }
        Ok(TraversalOutcome {
            from_map: from_map.clone(),
            to_map: from_map,
            entry: entry.to_owned(),
            player_position: placed,
        })
    }

    /// Toggle the nearest door within `range` world units of the player.
    /// Returns the door's new state. If the door is locked and the player
    /// lacks the key, returns `DoorState::Locked` and `was_locked = true`.
    pub fn toggle_nearest_door(&mut self, range: i32) -> Result<DoorOutcome, SessionError> {
        let player = self
            .entities()
            .find_character_by_name("P")
            .ok_or_else(|| SessionError::InvalidState("player not found".to_owned()))?;

        let world = self
            .map()
            .ok_or_else(|| SessionError::InvalidState("no active map".to_owned()))?;
        let level = world.entry().level.clone();

        // Find all doors on this map and pick the nearest.
        let door_ids: Vec<_> = self
            .entities
            .doors()
            .filter(|d| d.map.eq_ignore_ascii_case(&level))
            .map(|d| (d.id, d.name.clone(), d.map.clone(), d.state, d.keys.clone()))
            .collect();

        let range_sq = (range as f32).powi(2);
        let Some((door_id, name, map, old_state, keys)) = door_ids
            .into_iter()
            .filter_map(|(id, name, map, state, keys)| {
                if let Ok(door) = self.entities.door(id) {
                    let pos = door.nearest_ground_position(
                        f32::from(player.position.x),
                        f32::from(player.position.y),
                    )?;
                    let dx = pos[0] - f32::from(player.position.x);
                    let dy = pos[1] - f32::from(player.position.y);
                    let dist_sq = dx * dx + dy * dy;
                    if dist_sq <= range_sq {
                        Some((id, name, map, state, keys, dist_sq))
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .min_by(|a, b| a.5.partial_cmp(&b.5).unwrap())
            .map(|(id, name, map, state, keys, _)| (id, name, map, state, keys))
        else {
            return Err(SessionError::InvalidState(
                "no door within range".to_owned(),
            ));
        };

        let was_locked = matches!(old_state, DoorState::Locked);

        // If locked, check for key before mutating.
        let has_key = if was_locked {
            let player_inv = self.character_inventory("P").ok_or_else(|| {
                SessionError::InvalidState("player inventory not found".to_owned())
            })?;
            keys.iter().any(|key_id| {
                player_inv.backpack.slots().iter().flatten().any(|slot_id| {
                    self.items()
                        .get_active(*slot_id)
                        .map(|inst| inst.def_ref)
                        .is_ok_and(|def_ref| {
                            self.item_db()
                                .get(def_ref)
                                .map(|def| def.id.eq_ignore_ascii_case(key_id))
                                .unwrap_or(false)
                        })
                })
            })
        } else {
            true
        };
        if !has_key {
            return Ok(DoorOutcome {
                name,
                map,
                state: DoorState::Locked,
                was_locked: true,
            });
        }

        let door_mut = self.entities.door_mut(door_id)?;

        // Toggle state: Closed <-> Open, Locked stays unless unlocked via key.
        let new_state = match door_mut.state {
            DoorState::Closed => DoorState::Open,
            DoorState::Open => DoorState::Closed,
            DoorState::Locked => DoorState::Closed,
            DoorState::Closing => DoorState::Open,
            DoorState::Opening => DoorState::Closed,
            DoorState::Locking => DoorState::Locked,
        };
        door_mut.state = new_state;
        door_mut.closed_ratio = match new_state {
            DoorState::Open | DoorState::Opening => 0.0,
            DoorState::Closed | DoorState::Closing | DoorState::Locked | DoorState::Locking => 1.0,
        };

        // Queue a door transition event for the tick loop.
        self.pending_events
            .push(crate::session::SessionEvent::DoorTransition {
                door_id,
                name: name.clone(),
                state: new_state,
            });

        Ok(DoorOutcome {
            name,
            map,
            state: new_state,
            was_locked,
        })
    }

    /// Open the nearest door within `range` world units.
    pub fn open_nearest_door(&mut self, range: i32) -> Result<DoorOutcome, SessionError> {
        let player = self
            .entities()
            .find_character_by_name("P")
            .ok_or_else(|| SessionError::InvalidState("player not found".to_owned()))?;

        let world = self
            .map()
            .ok_or_else(|| SessionError::InvalidState("no active map".to_owned()))?;
        let level = world.entry().level.clone();

        let door_ids: Vec<_> = self
            .entities
            .doors()
            .filter(|d| d.map.eq_ignore_ascii_case(&level))
            .map(|d| (d.id, d.name.clone(), d.map.clone(), d.state, d.keys.clone()))
            .collect();

        let range_sq = (range as f32).powi(2);
        let Some((door_id, name, map, old_state, keys)) = door_ids
            .into_iter()
            .filter_map(|(id, name, map, state, keys)| {
                if let Ok(door) = self.entities.door(id) {
                    let pos = door.nearest_ground_position(
                        f32::from(player.position.x),
                        f32::from(player.position.y),
                    )?;
                    let dx = pos[0] - f32::from(player.position.x);
                    let dy = pos[1] - f32::from(player.position.y);
                    let dist_sq = dx * dx + dy * dy;
                    if dist_sq <= range_sq {
                        Some((id, name, map, state, keys, dist_sq))
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .min_by(|a, b| a.5.partial_cmp(&b.5).unwrap())
            .map(|(id, name, map, state, keys, _)| (id, name, map, state, keys))
        else {
            return Err(SessionError::InvalidState(
                "no door within range".to_owned(),
            ));
        };

        let was_locked = matches!(old_state, DoorState::Locked);

        // If locked, check for key before mutating.
        let has_key = if was_locked {
            let player_inv = self.character_inventory("P").ok_or_else(|| {
                SessionError::InvalidState("player inventory not found".to_owned())
            })?;
            keys.iter().any(|key_id| {
                player_inv.backpack.slots().iter().flatten().any(|slot_id| {
                    self.items()
                        .get_active(*slot_id)
                        .map(|inst| inst.def_ref)
                        .is_ok_and(|def_ref| {
                            self.item_db()
                                .get(def_ref)
                                .map(|def| def.id.eq_ignore_ascii_case(key_id))
                                .unwrap_or(false)
                        })
                })
            })
        } else {
            true
        };
        if !has_key {
            return Ok(DoorOutcome {
                name,
                map,
                state: DoorState::Locked,
                was_locked: true,
            });
        }

        let door_mut = self.entities.door_mut(door_id)?;

        door_mut.open_direct();
        self.pending_events
            .push(crate::session::SessionEvent::DoorTransition {
                door_id,
                name: name.clone(),
                state: DoorState::Open,
            });

        Ok(DoorOutcome {
            name,
            map,
            state: DoorState::Open,
            was_locked,
        })
    }

    /// True when a closed or partly closed door on the current map blocks the
    /// straight segment `from` to `to` in world units.
    pub(crate) fn door_blocks_segment(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        let Some(world) = self.world.as_ref() else {
            return false;
        };
        let level = world.entry().level.clone();
        let start = [from.0 as f32, from.1 as f32];
        let end = [to.0 as f32, to.1 as f32];
        let radius = crate::combat::CHARACTER_COLLISION_RADIUS;
        for door in self.entities.doors() {
            if !door.map.eq_ignore_ascii_case(&level) || door.is_not_a_door() {
                continue;
            }
            if door.closed_ratio <= 0.05 {
                continue;
            }
            let ratio = door.closed_ratio.clamp(0.0, 1.0);
            for component in door.components.iter().filter(|c| c.is_present()) {
                // Raw `doors.dat` component tokens are `(x, height, y)`;
                // `interpolated_position` returns ground order `(x, y, z)`.
                let position = component.interpolated_position(ratio);
                let angle = component.interpolated_angle(ratio);
                if let Some(collider) = world.collider_for_object(component.object_index as usize) {
                    if collider.blocked_by_segment_with_pose(
                        start,
                        end,
                        radius,
                        position[0],
                        position[1],
                        angle,
                    ) {
                        return true;
                    }
                    continue;
                }
                if point_to_segment_distance_squared(position, start, end)
                    <= (DOOR_BLOCK_RADIUS + radius).powi(2)
                {
                    return true;
                }
            }
        }
        false
    }

    /// List all carts on the current map with their positions.
    pub fn cart_positions(&self) -> Vec<CartView> {
        let mut views = Vec::new();
        for (id, cart) in &self.presentation.carts {
            views.push(CartView {
                id: *id,
                name: Some(cart_name(*id)),
                position: cart.position,
            });
        }
        views
    }

    /// Current cart world position `(x, y)` in raw 24.8 world units, when the
    /// cart exists and has a position.
    pub fn cart_position(&self, cart_id: i32) -> Option<(i32, i32)> {
        self.presentation
            .carts
            .get(&cart_id)
            .and_then(|cart| cart.position)
    }

    /// Numeric cart ID currently ridden by the player, if any.
    pub fn riding_cart(&self) -> Option<i32> {
        self.riding_cart
    }

    /// Move the player onto the current position of `cart_id`. Used after
    /// `MoveCart` moves a ridden cart.
    pub(crate) fn sync_riding_cart_player(&mut self, cart_id: i32) -> bool {
        let Some((x, y)) = self.cart_position(cart_id) else {
            return false;
        };
        let Some(world) = self.world.as_ref() else {
            return false;
        };
        let z = world.height_at(x, y).unwrap_or(0);
        let Ok(player) = self.entities.character_by_name_mut("P") else {
            return false;
        };
        player.position = WorldPosition::new(
            x.clamp(0, i32::from(u16::MAX)) as u16,
            y.clamp(0, i32::from(u16::MAX)) as u16,
            z,
        );
        self.sync_ai_from_entities();
        true
    }

    /// Move the ridden cart (and the player) by a raw world delta. Used by
    /// window movement input.
    pub(crate) fn move_riding_cart_delta(&mut self, dx: i32, dy: i32) -> bool {
        if dx == 0 && dy == 0 {
            return false;
        }
        let Some(cart_id) = self.riding_cart else {
            return false;
        };
        let Some((cx, cy)) = self.cart_position(cart_id) else {
            return false;
        };
        let Some(world) = self.world.as_ref() else {
            return false;
        };
        let (width, height) = world.dimensions();
        let max_x = i32::try_from(width)
            .unwrap_or(i32::MAX / 256)
            .saturating_mul(256)
            .saturating_sub(1);
        let max_y = i32::try_from(height)
            .unwrap_or(i32::MAX / 256)
            .saturating_mul(256)
            .saturating_sub(1);
        let nx = cx.saturating_add(dx).clamp(0, max_x);
        let ny = cy.saturating_add(dy).clamp(0, max_y);
        if nx == cx && ny == cy {
            return false;
        }
        let direction = if dx.abs() >= dy.abs() {
            if dx >= 0 { "e" } else { "w" }
        } else if dy >= 0 {
            "s"
        } else {
            "n"
        };
        let z = world.height_at(nx, ny).unwrap_or(0);
        if let Some(cart) = self.presentation.carts.get_mut(&cart_id) {
            cart.position = Some((nx, ny));
            cart.last_direction = direction.to_owned();
            cart.move_count = cart.move_count.saturating_add(1);
        }
        if let Ok(player) = self.entities.character_by_name_mut("P") {
            player.position = WorldPosition::new(
                nx.clamp(0, i32::from(u16::MAX)) as u16,
                ny.clamp(0, i32::from(u16::MAX)) as u16,
                z,
            );
            player.facing = (dy as f32).atan2(dx as f32);
        }
        self.sync_ai_from_entities();
        true
    }

    /// True when `(x, y)` collides with a static `.col` object, a closed or
    /// partly closed live door, or a non-walkable map cell. Used by transition
    /// placement so actors never land embedded in door leaves or walls.
    fn placement_blocked_at(&self, world: &WorldMap, x: i32, y: i32) -> bool {
        if !(0..=i32::from(u16::MAX)).contains(&x) || !(0..=i32::from(u16::MAX)).contains(&y) {
            return true;
        }
        if !world.walkable_for_actor_at(x, y) {
            return true;
        }
        let point = [x as f32, y as f32];
        let end = [x as f32 + 0.01, y as f32];
        let radius = crate::combat::CHARACTER_COLLISION_RADIUS;
        let hits_proxy = |center: crate::ai::WorldPoint, proxy_radius: f32| {
            let dx = point[0] - center.x;
            let dy = point[1] - center.y;
            dx * dx + dy * dy <= proxy_radius * proxy_radius
        };
        for collider in world.colliders() {
            if collider.is_door {
                continue;
            }
            if collider.blocked_by_segment(point, end, radius) {
                return true;
            }
            if collider
                .proxy_circles(radius)
                .into_iter()
                .any(|(center, proxy_radius)| hits_proxy(center, proxy_radius))
            {
                return true;
            }
        }
        let level = world.entry().level.as_str();
        for door in self.entities.doors() {
            if !door.map.eq_ignore_ascii_case(level) || door.is_not_a_door() {
                continue;
            }
            if door.closed_ratio <= 0.05 {
                continue;
            }
            let ratio = door.closed_ratio.clamp(0.0, 1.0);
            for component in door.components.iter().filter(|c| c.is_present()) {
                let position = component.interpolated_position(ratio);
                let angle = component.interpolated_angle(ratio);
                if let Some(collider) = world.collider_for_object(component.object_index as usize) {
                    if collider.blocked_by_segment_with_pose(
                        point,
                        end,
                        radius,
                        position[0],
                        position[1],
                        angle,
                    ) {
                        return true;
                    }
                    if collider
                        .proxy_circles_with_pose(radius, position[0], position[1], angle)
                        .into_iter()
                        .any(|(center, proxy_radius)| hits_proxy(center, proxy_radius))
                    {
                        return true;
                    }
                } else if point_to_segment_distance_squared(position, point, end)
                    <= (DOOR_BLOCK_RADIUS + radius).powi(2)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Closed-pose door contact at `(x, y)`: `(overlaps_closed_leaf,
    /// push_out_angle)`. The push angle points from the door leaf toward the
    /// side of the landing point (for example exterior for an outward door).
    fn closed_door_contact(&self, world: &WorldMap, x: i32, y: i32) -> (bool, Option<f32>) {
        let point = [x as f32, y as f32];
        let radius = crate::combat::CHARACTER_COLLISION_RADIUS;
        let level = world.entry().level.as_str();
        let mut any = false;
        let mut sum = [0.0f32, 0.0f32];
        for door in self.entities.doors() {
            if !door.map.eq_ignore_ascii_case(level) || door.is_not_a_door() {
                continue;
            }
            for component in door.components.iter().filter(|c| c.is_present()) {
                let position = component.closed_ground_position();
                let direction = if let Some(collider) =
                    world.collider_for_object(component.object_index as usize)
                {
                    collider.push_out_direction_with_pose(
                        point,
                        radius,
                        position[0],
                        position[1],
                        component.angle_1,
                    )
                } else {
                    let dx = point[0] - position[0];
                    let dy = point[1] - position[1];
                    let distance = (dx * dx + dy * dy).sqrt();
                    if distance <= DOOR_BLOCK_RADIUS + radius {
                        Some(if distance > 1.0e-4 {
                            [dx / distance, dy / distance]
                        } else {
                            [1.0, 0.0]
                        })
                    } else {
                        None
                    }
                };
                if let Some(direction) = direction {
                    any = true;
                    sum[0] += direction[0];
                    sum[1] += direction[1];
                }
            }
        }
        let length = (sum[0] * sum[0] + sum[1] * sum[1]).sqrt();
        let push = (any && length > 0.1).then(|| sum[1].atan2(sum[0]));
        (any, push)
    }

    /// Resolve a collision-free placement near `base`. Door-pair transitions
    /// prefer one forward step ([`DOOR_EXIT_FORWARD_OFFSET`]) along
    /// `preferred_angle`; blocked or wall-adjacent landings search the nearest
    /// clear walkable point, preferring the forward direction first.
    fn resolve_clear_position(
        &self,
        world: &WorldMap,
        base: (i32, i32),
        preferred_angle: f32,
        prefer_forward: bool,
    ) -> (i32, i32) {
        let preferred = if preferred_angle.is_finite() {
            preferred_angle
        } else {
            0.0
        };
        let clear = |x: i32, y: i32| !self.placement_blocked_at(world, x, y);
        if prefer_forward {
            let fx = base.0 + (preferred.cos() * DOOR_EXIT_FORWARD_OFFSET as f32).round() as i32;
            let fy = base.1 + (preferred.sin() * DOOR_EXIT_FORWARD_OFFSET as f32).round() as i32;
            if (fx, fy) != base && clear(fx, fy) {
                return (fx, fy);
            }
        } else if clear(base.0, base.1) {
            return base;
        }
        let mut angles: Vec<f32> = (0..32)
            .map(|index| std::f32::consts::TAU * index as f32 / 32.0)
            .collect();
        angles.sort_by(|left, right| {
            angle_distance(*left, preferred)
                .total_cmp(&angle_distance(*right, preferred))
                .then_with(|| left.total_cmp(right))
        });
        for distance in (16..=512).step_by(16) {
            for &angle in &angles {
                let x = base.0 + (angle.cos() * distance as f32).round() as i32;
                let y = base.1 + (angle.sin() * distance as f32).round() as i32;
                if (x, y) != base && clear(x, y) {
                    return (x, y);
                }
            }
        }
        for distance in (576..=2048).step_by(64) {
            for &angle in &angles {
                let x = base.0 + (angle.cos() * distance as f32).round() as i32;
                let y = base.1 + (angle.sin() * distance as f32).round() as i32;
                if clear(x, y) {
                    return (x, y);
                }
            }
        }
        base
    }
}

/// Stable display name for a numeric cart ID.
pub(crate) fn cart_name(cart_id: i32) -> String {
    format!("cart{cart_id}")
}

/// True when `name` is a `tele.dat` destination record paired with a
/// same-map return link (`linked_id` starts with `m_`). These are the
/// interior/exterior door pairs such as `ER_ALLIS_HUT_OUT`.
fn is_door_pair_destination(world: &WorldMap, name: &str) -> bool {
    teleport_point(world, name).is_some_and(|point| {
        point.linked_id.as_deref().is_some_and(|linked| {
            linked
                .get(..2)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("m_"))
        })
    })
}

/// True when `name` is a cross-map `tele.dat` destination record (`linked_id`
/// starts with `t_`, for example `SG_INN_IN` linked to `t_NS_INN_OUT`).
fn is_cross_map_destination(world: &WorldMap, name: &str) -> bool {
    teleport_point(world, name).is_some_and(|point| {
        point.linked_id.as_deref().is_some_and(|linked| {
            linked
                .get(..2)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("t_"))
        })
    })
}

fn teleport_point<'a>(world: &'a WorldMap, name: &str) -> Option<&'a crate::world::NamedPoint> {
    world
        .text()
        .tele
        .iter()
        .find(|point| point.id.eq_ignore_ascii_case(name))
}

/// Original `FUN_00549c8c` teleport arrival placement for a `tele.dat`
/// destination record. Returns `(x, y)` at one quarter of the rectangle
/// toward the side selected by the record angle.
fn teleport_arrival_coordinates(world: &WorldMap, name: &str) -> Option<(i32, i32)> {
    let point = teleport_point(world, name)?;
    let x = point.x;
    let y = point.y;
    let width = i32::from(point.size_a);
    let height = i32::from(point.size_b);
    let angle = f64::from(point.angle);
    Some(
        if angle <= TELEPORT_ARRIVAL_EAST_UPPER && angle >= TELEPORT_ARRIVAL_EAST_LOWER {
            (x + (3 * width) / 4, y + height / 2)
        } else if angle <= TELEPORT_ARRIVAL_NORTH_UPPER && angle >= TELEPORT_ARRIVAL_EAST_UPPER {
            (x + width / 2, y + height / 4)
        } else if angle <= TELEPORT_ARRIVAL_WEST_UPPER && angle >= TELEPORT_ARRIVAL_NORTH_UPPER {
            (x + width / 4, y + height / 2)
        } else {
            (x + width / 2, y + (3 * height) / 4)
        },
    )
}

fn angle_distance(left: f32, right: f32) -> f32 {
    let delta = (left - right).rem_euclid(std::f32::consts::TAU);
    if delta > std::f32::consts::PI {
        std::f32::consts::TAU - delta
    } else {
        delta
    }
}

/// World-unit radius used for fallback closed-door center blocking in
/// `move_player` when no `.col` door shape is available.
pub(crate) const DOOR_BLOCK_RADIUS: f32 = 32.0;

/// Squared distance from world `point` to segment `start..end` in the X/Y plane.
fn point_to_segment_distance_squared(point: [f32; 3], start: [f32; 2], end: [f32; 2]) -> f32 {
    let px = point[0] - start[0];
    let py = point[1] - start[1];
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let length_squared = dx * dx + dy * dy;
    let t = if length_squared > 0.0 {
        ((px * dx + py * dy) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let closest_x = start[0] + t * dx;
    let closest_y = start[1] + t * dy;
    let ex = point[0] - closest_x;
    let ey = point[1] - closest_y;
    ex * ex + ey * ey
}

/// Destination resolved from a `tele.dat` `linked_id` value.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TeleportLink {
    /// `m_<name>`: a named point (`tele.dat`/`spos.dat`) on the same map.
    SameMap { point_name: String },
    /// `t_<name>`: an entry point on another (or same) map.
    Travel {
        map_level: String,
        entry_name: String,
    },
}

/// Resolve `m_`/`t_` teleport links through `maps.dat` and the current map.
fn resolve_teleport_link(maps: &crate::world::MapsTable, linked: &str) -> Option<TeleportLink> {
    let (prefix, rest) = linked.split_once('_')?;
    if prefix.eq_ignore_ascii_case("m") {
        return Some(TeleportLink::SameMap {
            point_name: rest.to_owned(),
        });
    }
    if prefix.eq_ignore_ascii_case("t") {
        let code_prefix = rest.split_once('_').map(|(code, _)| code);
        let entry = maps.entries().iter().find(|entry| {
            entry.entry_point.eq_ignore_ascii_case(rest)
                || code_prefix.is_some_and(|code| entry.code.eq_ignore_ascii_case(code))
        })?;
        return Some(TeleportLink::Travel {
            map_level: entry.level.clone(),
            entry_name: linked.to_owned(),
        });
    }
    None
}

/// First `tele.dat` trigger rectangle containing world position `(x, y)`.
fn tele_rect_at(world: &WorldMap, x: i32, y: i32) -> Option<crate::world::NamedPoint> {
    world.text().tele.iter().find_map(|point| {
        let width = i32::from(point.size_a.max(1));
        let height = i32::from(point.size_b.max(1));
        let inside = x >= point.x
            && x < point.x.saturating_add(width)
            && y >= point.y
            && y < point.y.saturating_add(height);
        inside.then(|| point.clone())
    })
}

/// Return `(x, y)` when walkable for the player, otherwise the nearest
/// walkable cell center in a deterministic ring search (up to 8 cells).
fn snap_walkable(world: &WorldMap, x: i32, y: i32) -> Option<(i32, i32)> {
    if world.walkable_for_actor_at(x, y) {
        return Some((x, y));
    }
    let cell = crate::world::WORLD_CELL_SIZE;
    let half = cell / 2;
    let cx = x.div_euclid(cell);
    let cy = y.div_euclid(cell);
    for radius in 1i32..=8 {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx.abs() != radius && dy.abs() != radius {
                    continue;
                }
                let wx = (cx + dx) * cell + half;
                let wy = (cy + dy) * cell + half;
                if !(0..=i32::from(u16::MAX)).contains(&wx)
                    || !(0..=i32::from(u16::MAX)).contains(&wy)
                {
                    continue;
                }
                if world.walkable_for_actor_at(wx, wy) {
                    return Some((wx, wy));
                }
            }
        }
    }
    None
}

/// Check whether the player has newly entered a `tele.dat` trigger rectangle
/// and perform the linked same-map or cross-map transition.
///
/// The first check after `load_map` only records the current rectangle so
/// map entry points and windowed preview starts do not immediately bounce.
/// A transition fires only on entry; leaving and re-entering the rectangle
/// fires again. Destination occupancy suppresses an immediate reverse bounce.
pub fn check_teleport_transitions(session: &mut GameSession) -> Option<TraversalOutcome> {
    let current = {
        let world = session.map()?;
        let player = session.entities().find_character_by_name("P")?;
        let px = i32::from(player.position.x);
        let py = i32::from(player.position.y);
        tele_rect_at(world, px, py).map(|rect| (rect.id, rect.linked_id))
    };

    if !session.tele_tracker_initialized {
        session.tele_tracker_initialized = true;
        session.last_tele_rect = current.as_ref().map(|(id, _)| id.clone());
        return None;
    }

    let current_id = current.as_ref().map(|(id, _)| id.clone());
    if session.last_tele_rect == current_id {
        return None;
    }
    session.last_tele_rect = current_id;

    let (_rect_id, linked) = current?;
    let linked = linked?;
    match resolve_teleport_link(session.maps(), &linked)? {
        TeleportLink::SameMap { point_name } => session
            .apply_same_map_named_teleport("P", &point_name, &linked)
            .ok(),
        TeleportLink::Travel {
            map_level,
            entry_name,
        } => {
            // Original `FUN_006804d0` fires `t_` map travel only while the
            // frame pump pause mode (`DAT_035767e4`) is zero. Blocking script
            // commands (`Say`, `Wait`, `UUComplete`, ...) pump with EAX=2, so
            // scripted movement (`MoveC`/`MoveCDir` controllers) across a
            // travel rectangle such as `ErivFerryVig` moving P across
            // `ER_JETTY` to `pP_TALK` must not leave the map. Direct player
            // movement while a timer-only VIG waits still triggers travel.
            let scripted_player_movement = session.pending_job.is_some()
                && session
                    .entities()
                    .find_character_by_name("P")
                    .and_then(|player| session.ai_actor_for_character.get(&player.id))
                    .and_then(|actor_id| session.ai.actor(*actor_id))
                    .is_some_and(|actor| !actor.is_idle());
            if scripted_player_movement {
                return None;
            }
            session.travel_to_map(&map_level, Some(&entry_name)).ok()
        }
    }
}

/// Unit test helpers (no game data required).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_arrival_status_messages_distinguish_same_map_and_travel() {
        let travel = MapArrival {
            sequence: 1,
            from_map: "demo".to_owned(),
            to_map: "thard".to_owned(),
            entry: "TD_TP".to_owned(),
            player_position: WorldPosition::default(),
            tick: 3,
            fade_started: true,
        };
        assert!(!travel.is_same_map());
        assert_eq!(travel.status_message(), "Entered thard (TD_TP)");
        let same = MapArrival {
            from_map: "demo".to_owned(),
            to_map: "demo".to_owned(),
            entry: "m_DM_start".to_owned(),
            ..travel
        };
        assert!(same.is_same_map());
        assert_eq!(same.status_message(), "Moved to m_DM_start");
    }

    #[test]
    fn cart_names_are_stable_per_numeric_id() {
        assert_eq!(cart_name(0), "cart0");
        assert_eq!(cart_name(6), "cart6");
    }
}
