//! Deterministic map traversal, teleports, doors, and carts.
//!
//! These are the backend APIs used by the window/host commands. They resolve
//! links through `maps.dat`, `tele.dat`, and `spos.dat` exactly as the loader
//! does, and update `last_teleport`, AI sync, and presentation state.

use crate::entity::{DoorId, DoorState, NamedPosition, WorldPosition};
use crate::session::{GameSession, SessionConfig, SessionError};
use crate::world::map::{PlayerStart, WorldMap};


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

impl GameSession {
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

        // Load the target map first to resolve the entry point.
        let world = self.load_map(map_id)?;

        let entry_name = if let Some(entry) = entry_point {
            entry.to_owned()
        } else if let Some(entry_start) = world.entry_start() {
            entry_start.name.clone()
        } else if let Some(player_start) = world.player_start() {
            player_start.name.clone()
        } else {
            return Err(SessionError::InvalidState(format!(
                "no entry point found for map {map_id}"
            )));
        };

        // Resolve the entry point to a position and angle.
        let (position, angle) = self.resolve_named_position(&entry_name)?;

        // Place the player at the resolved position.
        if let Ok(entity) = self.entities.character_by_name_mut("P") {
            entity.position = position;
            entity.facing = angle;
        }

        // Update last_teleport so saves preserve the transition.
        self.last_teleport = crate::save::LastTeleport::new(0, &entry_name);

        // Sync AI with the new entity positions.
        self.sync_ai_from_entities();

        // Run map-entry hooks (EnteringMap then TempSetup).
        self.run_map_entry_hooks();

        Ok(TraversalOutcome {
            from_map,
            to_map: map_id.to_owned(),
            entry: entry_name,
            player_position: position,
        })
    }

    /// Resolve a named position from `tele.dat` (preferred) or `spos.dat`
    /// on the current map. Returns (WorldPosition, angle).
    pub fn resolve_named_position(
        &self,
        name: &str,
    ) -> Result<(WorldPosition, f32), SessionError> {
        let world = self
            .map()
            .ok_or_else(|| SessionError::InvalidState("no active map".to_owned()))?;
        let text = world.text();

        // Try tele.dat first (teleports).
        if let Some(point) = text
            .tele
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(name))
        {
            let pos = self.named_point_to_position(world, point)?;
            return Ok((pos, point.angle));
        }

        // Fall back to spos.dat (spawn points).
        if let Some(point) = text
            .spos
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(name))
        {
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
        let z = world
            .height_at(i32::from(cx), i32::from(cy))
            .unwrap_or(0);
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
        // Resolve target map and entry from tele.dat and maps.dat on the current map.
        let (target_map, target_entry) = {
            let world = self
                .map()
                .ok_or_else(|| SessionError::InvalidState("no active map".to_owned()))?;
            let text = world.text();

            let tele_record = text
                .tele
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(teleport))
                .ok_or_else(|| {
                    SessionError::InvalidState(format!(
                        "teleport {teleport} not found in tele.dat"
                    ))
                })?;

            let target_entry = tele_record
                .linked_id
                .as_deref()
                .filter(|linked| linked.eq_ignore_ascii_case(posid))
                .ok_or_else(|| {
                    SessionError::InvalidState(format!(
                        "teleport {teleport} linked_id does not match posid {posid}"
                    ))
                })?;

            let target_map = self
                .maps
                .entries()
                .iter()
                .find(|e| e.entry_point.eq_ignore_ascii_case(target_entry))
                .map(|e| e.level.clone())
                .ok_or_else(|| {
                    SessionError::InvalidState(format!(
                        "no map with entry_point {target_entry} in maps.dat"
                    ))
                })?;

            (target_map, target_entry.to_owned())
        };

        // Travel to the target map at the resolved entry.
        let outcome = self.travel_to_map(&target_map, Some(&target_entry))?;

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

    /// Toggle the nearest door within `range` world units of the player.
    /// Returns the door's new state. If the door is locked and the player
    /// lacks the key, returns `DoorState::Locked` and `was_locked = true`.
    pub fn toggle_nearest_door(
        &mut self,
        range: i32,
    ) -> Result<DoorOutcome, SessionError> {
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

        let range_sq = (range as f32 / 256.0).powi(2);
        let Some((door_id, name, map, old_state, keys)) = door_ids
            .into_iter()
            .filter_map(|(id, name, map, state, keys)| {
                if let Ok(door) = self.entities.door(id) {
                    let pos = door.components[0].closed_position_world();
                    let dx = pos[0] - (player.position.x as f32 / 256.0);
                    let dy = pos[1] - (player.position.y as f32 / 256.0);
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
            let player_inv = self
                .character_inventory("P")
                .ok_or_else(|| SessionError::InvalidState("player inventory not found".to_owned()))?;
            keys.iter().any(|key_id| {
                player_inv
                    .backpack
                    .slots()
                    .iter()
                    .flatten()
                    .any(|slot_id| {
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
            DoorState::Locked => DoorState::Closed, // unlocked
            DoorState::Closing => DoorState::Open,
            DoorState::Opening => DoorState::Closed,
            DoorState::Locking => DoorState::Locked,
        };
        door_mut.state = new_state;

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

        let range_sq = (range as f32 / 256.0).powi(2);
        let Some((door_id, name, map, old_state, keys)) = door_ids
            .into_iter()
            .filter_map(|(id, name, map, state, keys)| {
                if let Ok(door) = self.entities.door(id) {
                    let pos = door.components[0].closed_position_world();
                    let dx = pos[0] - (player.position.x as f32 / 256.0);
                    let dy = pos[1] - (player.position.y as f32 / 256.0);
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
            let player_inv = self
                .character_inventory("P")
                .ok_or_else(|| SessionError::InvalidState("player inventory not found".to_owned()))?;
            keys.iter().any(|key_id| {
                player_inv
                    .backpack
                    .slots()
                    .iter()
                    .flatten()
                    .any(|slot_id| {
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

        door_mut.state = DoorState::Open;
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

    /// Check if the player has any of the required keys for a door.
    fn has_door_key(&self, keys: &[String]) -> Result<bool, SessionError> {
        if keys.is_empty() {
            return Ok(true); // no key required
        }
        let player_inv = self
            .character_inventory("P")
            .ok_or_else(|| SessionError::InvalidState("player inventory not found".to_owned()))?;
        for key_id in keys {
            if player_inv
                .backpack
                .slots()
                .iter()
                .flatten()
                .any(|slot_id| {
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
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// List all carts on the current map with their positions.
    pub fn cart_positions(&self) -> Vec<CartView> {
        let mut views = Vec::new();
        for (id, cart) in &self.presentation.carts {
            views.push(CartView {
                id: *id,
                name: None, // rtr.dat names not stored currently
                position: cart.position,
            });
        }
        views
    }
}

/// Unit test helpers (no game data required).
#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{GameSession, SessionConfig};
    use std::env;

    #[test]
    fn traverse_requires_active_map() {
        let mut session =
            GameSession::new(SessionConfig::new(env::temp_dir()).with_seed(0)).unwrap();
        let err = session
            .travel_to_map("eriv", None)
            .unwrap_err();
        assert!(err.to_string().contains("no active map"));
    }
}







