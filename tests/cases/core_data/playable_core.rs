//! Playable-preview core tests: pier walkability, movement, and windowed start.
//!
//! Real-data tests are ignored by default. Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test playable_core -- --ignored

use std::path::PathBuf;

use opensoulbringer::app::camera::camera_relative_movement;
use opensoulbringer::render3d::Camera;
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::world::is_walkable_surface;

#[test]
fn walkable_surface_allows_hard_collision_and_shape_nine_platforms() {
    assert!(is_walkable_surface(0, 0, None));
    assert!(is_walkable_surface(0, 255, Some(3)));
    assert!(is_walkable_surface(1, 255, Some(9)));
    assert!(!is_walkable_surface(1, 0, None));
    assert!(!is_walkable_surface(1, 255, Some(0)));
    assert!(!is_walkable_surface(1, 255, None));
}

