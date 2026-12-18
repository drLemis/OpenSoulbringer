//! Ignored original-data tests for Phase 4.1.
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test world_real_data -- --ignored --nocapture

use std::path::PathBuf;

use opensoulbringer::renderer::{Color, RenderConfig, Renderer};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::world::{StartSource, WorldRenderResources, WorldTilePages, uv_to_float};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn session_with(map_id: &str) -> GameSession {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("session");
    session.load_map(map_id).expect("load map");
    session
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_loads_expected_cells_counts_and_start() {
    let session = session_with("eriv");
    let world = session.map().expect("world");
    let snapshot = session.snapshot().expect("snapshot");
    assert_eq!(world.entry().code, "ER");
    assert_eq!(world.header().map_name, "east.map");
    assert_eq!(world.header().version, 4);
    assert_eq!(world.dimensions(), (128, 128));
    assert_eq!(snapshot.cell_count, 16384);
    assert_eq!(snapshot.walkable_count, 5172);
    assert_eq!(snapshot.blocked_count, 11212);
    assert_eq!(snapshot.room_count, 3);
    assert_eq!(snapshot.model_count, 37);
    assert_eq!(snapshot.object_placement_count, 110);
    assert_eq!(snapshot.area_count, 17);
    assert_eq!(snapshot.invisible_override_count, 12);
    assert_eq!(snapshot.special_cell_count, 243);
    assert_eq!(snapshot.placement_count, 12);
    assert_eq!(world.models().len(), 37);
    assert_eq!(world.objects().len(), 110);
    assert_eq!(world.areas().len(), 17);
    assert_eq!(world.spt().len(), 243);
    assert_eq!(world.spg().len(), 345);
    assert!(world.has_invis());

    let cell = *world.cell(10, 10).expect("cell 10,10");
    assert_eq!(cell.height, 1024);
    assert_eq!(cell.tpage, 1);
    assert_eq!(cell.lighting, 0);
    assert_eq!(cell.flags, 1);
    assert_eq!(cell.has_spt, 0);
    assert_eq!(cell.spt_id, 0);
    assert_eq!(cell.object_head, -1);
    assert_eq!(cell.cell_flags, 0);
    assert!((uv_to_float(cell.us[0]) - 3.0).abs() < 1e-4);
    assert!((uv_to_float(cell.vs[0]) - 2.0).abs() < 1e-4);

    let cell = *world.cell(2, 9).expect("cell 2,9");
    assert_eq!(cell.height, 1024);
    assert_eq!(cell.tpage, 1);
    assert_eq!(cell.lighting, 152);
    assert_eq!(cell.flags, 0);
    assert_eq!(cell.has_spt, 249);
    assert_eq!(cell.spt_id, 142);
    let plane = world.spt_record(142).expect("spt 142");
    assert_eq!(plane.shape_type, 0);
    assert_eq!(plane.corner_dy, [0, 0, 0, 0]);
    assert_eq!((plane.bound_a, plane.bound_b), (128, 128));

    // New-game spawn from eriv.s `PlaceC P pP_START` via spos.dat.
    let start = world.player_start().expect("player start");
    assert_eq!(start.name, "pP_START");
    assert_eq!((start.x, start.y), (20070, 4432));
    assert!((start.angle - 0.785315).abs() < 1e-5);
    assert_eq!((start.size_a, start.size_b), (64, 64));
    assert_eq!(start.source, StartSource::Spos);
    let entry = world.entry_start().expect("entry start");
    assert_eq!(entry.name, "ER_ALLIS_HUT_OUT");
    assert_eq!((entry.x, entry.y), (15360, 3328));
    assert_eq!(entry.source, StartSource::Tele);

    // NWOBJ placement inclusion on eriv.
    assert_eq!(world.placements().len(), 12);
    let first = &world.placements()[0];
    assert_eq!(
        (first.item_type.as_str(), first.id.as_str()),
        ("arrow", "erarrow")
    );
    assert_eq!((first.count, first.x, first.y), (3, 11166, 23759));
    assert_eq!(
        (first.z_offset, first.initial_reveal, first.chance),
        (0, false, 100)
    );
    let stones = world.placements_by_id("erstone");
    assert_eq!(stones.len(), 1);
    assert_eq!(stones[0].item_type, "sack");
    assert_eq!(stones[0].contents.len(), 3);
    assert_eq!(world.placements_by_id("erm3sk").len(), 1);
    assert_eq!(world.placements_by_id("erm3sk")[0].initial_reveal, true);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn tpalace_loads_expected_cells_counts_and_nwobj() {
    let session = session_with("tpalace");
    let world = session.map().expect("world");
    let snapshot = session.snapshot().expect("snapshot");
    assert_eq!(world.entry().code, "TP");
    assert_eq!(world.header().map_name, "tpal.map");
    assert_eq!(world.dimensions(), (128, 128));
    assert_eq!(snapshot.cell_count, 16384);
    assert_eq!(snapshot.walkable_count, 1867);
    assert_eq!(snapshot.blocked_count, 14517);
    assert_eq!(snapshot.room_count, 3);
    assert_eq!(snapshot.model_count, 19);
    assert_eq!(snapshot.object_placement_count, 159);
    assert_eq!(snapshot.area_count, 4);
    assert_eq!(snapshot.invisible_override_count, 42);
    assert_eq!(snapshot.special_cell_count, 518);
    assert_eq!(snapshot.placement_count, 11);
    assert_eq!(world.objects().len(), 159);
    assert_eq!(world.models().len(), 19);
    assert_eq!(world.areas().len(), 4);
    assert_eq!(world.spt().len(), 518);
    assert_eq!(world.spg().len(), 493);

    let cell = *world.cell(0, 0).expect("cell 0,0");
    assert_eq!(cell.height, 1728);
    assert_eq!(cell.tpage, 0);
    assert_eq!(cell.reserved, [0x8A, 0x47, 0x00]);
    assert_eq!(cell.lighting, 0);
    assert_eq!(cell.flags, 1);
    assert_eq!(cell.has_spt, 0);
    assert_eq!(cell.spt_id, 0);
    assert_eq!(cell.object_head, -1);
    assert_eq!(cell.cell_flags, 0);
    // Stored UVs are 0x3FFFFF (1.0 - 1/4194304), not exactly 0x400000.
    assert_eq!(cell.us, [0, 0x3FFFFF, 0x3FFFFF, 0]);
    assert_eq!(cell.vs, [0, 0, 0x3FFFFF, 0x3FFFFF]);
    assert!((uv_to_float(cell.us[1]) - 1.0).abs() < 1e-5);

    let cell = *world.cell(59, 109).expect("cell 59,109");
    assert_eq!(cell.height, 1728);
    assert_eq!(cell.tpage, 28);
    assert_eq!(cell.lighting, 8);
    assert_eq!(cell.flags, 1);
    assert_eq!(cell.has_spt, 246);
    assert_eq!(cell.spt_id, 516);
    assert_eq!(cell.object_head, 150);
    let plane = world.spt_record(516).expect("spt 516");
    assert_eq!(plane.shape_type, 7);
    assert_eq!(plane.refs, [479, 480, 481, 482, 483, 484, 487, 488]);
    assert_eq!(plane.corner_dy, [144, 144, 144, 144]);
    assert_eq!(plane.extra_heights, [144, 144]);
    assert_eq!((plane.bound_a, plane.bound_b), (48, 32));

    let object = world.object(150).expect("object 150");
    assert_eq!((object.x, object.y), (15106, 27936));
    assert_eq!(object.height, 1728);
    assert_eq!((object.cell_x, object.cell_y), (59, 109));
    let cell_objects = world.cell_objects(59, 109);
    assert!(!cell_objects.is_empty());
    assert_eq!(cell_objects[0].index, 150);
    assert!(
        cell_objects
            .iter()
            .all(|object| object.cell_x == 59 && object.cell_y == 109)
    );

    let cell = *world.cell(40, 49).expect("cell 40,49");
    assert_eq!(cell.tpage, 7);
    assert_eq!(cell.height, 1728);
    assert_eq!(cell.lighting, 136);
    assert_eq!(cell.flags, 0);
    assert_eq!(cell.has_spt, 249);
    assert_eq!(cell.spt_id, 446);
    let plane = world.spt_record(446).expect("spt 446");
    assert_eq!(plane.shape_type, 0);
    assert_eq!(plane.refs, [364, 372, 0, 144, 157, 0, 0, 0]);
    assert_eq!(plane.corner_dy, [0, 0, 0, 0]);
    assert_eq!((plane.bound_a, plane.bound_b), (128, 128));

    let gems = world.placements_by_id("tiger1");
    assert_eq!(gems.len(), 1);
    assert_eq!(gems[0].item_type, "gem");
    assert_eq!((gems[0].x, gems[0].y), (14069, 29191));
    assert_eq!((gems[0].count, gems[0].chance), (2, 100));
    assert_eq!((gems[0].z_offset, gems[0].initial_reveal), (0, false));
    let sacks = world.placements_by_id("crate1");
    assert_eq!(sacks.len(), 1);
    assert_eq!((sacks[0].x, sacks[0].y), (17881, 21524));
    assert_eq!((sacks[0].z_offset, sacks[0].initial_reveal), (200, false));
    assert_eq!(sacks[0].contents.len(), 3);
    assert_eq!(sacks[0].contents[0].id, "tpal9");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn stemptop_256x128_loads_expected_counts() {
    let session = session_with("stemptop");
    let world = session.map().expect("world");
    let snapshot = session.snapshot().expect("snapshot");
    assert_eq!(world.header().map_name, "ttop.map");
    assert_eq!(world.dimensions(), (256, 128));
    assert_eq!(snapshot.cell_count, 32768);
    assert_eq!(snapshot.walkable_count, 12907);
    assert_eq!(snapshot.blocked_count, 19861);
    assert_eq!(snapshot.room_count, 5);
    assert_eq!(snapshot.model_count, 28);
    assert_eq!(snapshot.object_placement_count, 322);
    assert_eq!(snapshot.area_count, 23);
    assert_eq!(snapshot.invisible_override_count, 0);
    assert_eq!(snapshot.special_cell_count, 1665);
    assert_eq!(snapshot.placement_count, 42);
    assert_eq!(world.spt().len(), 1664);
    assert_eq!(world.spg().len(), 2108);
    assert_eq!(snapshot.cells.len(), 32768);
    assert!(!world.has_invis());
    let start = world.entry_start().expect("entry start");
    assert_eq!(start.name, "ST_EAST_PATH");
    assert_eq!((start.x, start.y), (64512, 13824));
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_renders_png_to_temp() {
    let session = session_with("eriv");
    let world = session.map().expect("world");
    let snapshot = session.snapshot().expect("snapshot");
    let pages = WorldTilePages::load_for_world(world).expect("pages");
    assert_eq!(pages.page_count(), 36);
    let config = RenderConfig::headless(640, 480);
    let mut renderer = Renderer::new(&config).expect("renderer");
    let mut resources = WorldRenderResources::upload(&mut renderer, &pages).expect("upload");
    assert_eq!(resources.page_count(), 36);

    renderer.begin_frame().expect("begin");
    renderer.clear(Color::rgb(12, 14, 20)).expect("clear");
    opensoulbringer::world::draw_world_snapshot(&mut renderer, &snapshot, Some(&resources))
        .expect("draw");
    let frame = renderer.end_frame().expect("end");
    assert_eq!((frame.width(), frame.height()), (640, 480));
    let path = std::env::temp_dir().join("opensoulbringer_world_eriv.png");
    frame.save_png(&path).expect("save png");
    assert!(path.is_file());
    assert!(std::fs::metadata(&path).expect("metadata").len() > 10_000);
    resources.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
