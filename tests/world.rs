#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::Path;

use common::{Fixture, area_record};
use opensoulbringer::data::nwobj;
use opensoulbringer::world::{MapsTable, StartSource, WorldError, WorldMap};

fn load_nwobj(root: &Path) -> nwobj::NwObjFile {
    nwobj::parse_file(&root.join("data").join("nwobj.dat")).expect("parse nwobj")
}

fn load_demo(fixture: &Fixture) -> WorldMap {
    let nwobj = load_nwobj(&fixture.root);
    WorldMap::load_identifier(&fixture.root, "demo", Some(&nwobj)).expect("load demo map")
}

#[test]
fn maps_table_parses_variable_columns_and_resolves() {
    let fixture = Fixture::new();
    let table = MapsTable::load(&fixture.root).expect("maps table");
    assert_eq!(table.entries().len(), 2);
    let demo = &table.entries()[0];
    assert_eq!(demo.code, "DM");
    assert_eq!(demo.level, "demo");
    assert_eq!(demo.subdir, None);
    assert_eq!(demo.map_file, "demo.map");
    assert_eq!(demo.entry_point, "DM_hut_out");
    assert!(table.resolve("DEMO").is_some());
    assert!(table.resolve("thard").is_some());
    assert!(table.resolve("missing").is_none());
    let err = table.resolve_required("missing").expect_err("unknown");
    assert_eq!(
        err,
        WorldError::UnknownMap {
            identifier: "missing".to_owned()
        }
    );

    let path = Path::new("synthetic_maps.dat");
    let parsed = MapsTable::parse_bytes(
        path,
        b"ER\teriv\t\teast.map\tER_allis_hut_out\nTP\ttpalace\ttpal.map\tTP_TD\n",
    )
    .expect("mixed row shapes");
    assert_eq!(parsed.entries().len(), 2);
    assert_eq!(parsed.entries()[0].subdir, None);
    assert_eq!(parsed.entries()[1].map_file, "tpal.map");
    assert_eq!(parsed.entries()[1].entry_point, "TP_TD");

    let err = MapsTable::parse_bytes(path, b"only\tthree\tcolumns\n").expect_err("bad columns");
    assert!(matches!(err, WorldError::InvalidMapsTable { .. }));
    assert!(err.to_string().contains("4 or 5"));
}

#[test]
fn world_loads_synthetic_map_and_parses_all_files() {
    let fixture = Fixture::new();
    let world = load_demo(&fixture);
    assert_eq!(world.header().version, 4);
    assert_eq!(world.header().map_name, "demo.map");
    assert_eq!(world.dimensions(), (5, 5));
    assert_eq!(world.cell_count(), 25);
    assert_eq!(world.entry().code, "DM");
    assert_eq!(world.entry().entry_point, "DM_hut_out");

    let cell = *world.cell(0, 0).expect("cell 0,0");
    assert_eq!(cell.us, [0, 0x400000, 0x400000, 0]);
    assert_eq!(cell.vs, [0, 0, 0x400000, 0x400000]);
    assert_eq!(cell.tpage, 0);
    assert_eq!(cell.reserved, [1, 2, 3]);
    assert_eq!(cell.height, 0);
    assert_eq!(cell.lighting, 8);
    assert_eq!(cell.flags, 1);
    assert!(!cell.has_spt());
    assert_eq!(cell.padding, 0);
    assert_eq!(cell.spt_id, 0);
    assert_eq!(cell.unknown_u16, 0);
    assert_eq!(cell.object_head, -1);
    assert_eq!(cell.cell_flags, 4);

    let cell = *world.cell(2, 0).expect("cell 2,0");
    assert_eq!(cell.tpage, 1);
    assert_eq!(cell.height, 1000);
    assert!(cell.alternate_diagonal());
    assert_eq!(cell.us, [3 * 0x400000, 0x3FFFFF, 0x3FFFFF, 3 * 0x400000]);
    assert_eq!(
        cell.vs,
        [2 * 0x400000, 2 * 0x400000, 3 * 0x400000, 3 * 0x400000]
    );

    let cell = *world.cell(0, 2).expect("cell 0,2");
    assert!(cell.has_spt());
    assert_eq!(cell.spt_id, 0);
    assert_eq!(cell.has_spt, 0xF0);
    assert!(!cell.alternate_diagonal());

    assert_eq!(world.cell(1, 1).expect("cell").object_head, 1);
    assert_eq!(world.cell(3, 3).expect("cell").object_head, 2);
    assert!(world.cell(5, 0).is_none());
    assert!(world.cell_at(300, 400).is_some());
    assert_eq!(world.cell_at(300, 400).expect("cell").height, 300);
    assert!(world.cell_at(5 * 256, 0).is_none());

    assert_eq!(world.room_at(0, 0), Some(0));
    assert_eq!(world.room_at(2, 0), Some(1));
    assert_eq!(world.room_at(1, 2), Some(2));
    assert_eq!(world.room_at(5, 0), None);
    assert_eq!(world.rooms().len(), 3);
    let room2 = world
        .rooms()
        .iter()
        .find(|room| room.room == 2)
        .expect("room 2");
    assert_eq!(room2.cell_count, 5);
    assert_eq!(room2.walkable_count, 4);

    assert_eq!(world.hcoll_at(0, 0), Some(0));
    assert_eq!(world.hcoll_at(1, 1), Some(1));
    assert!(world.walkable(0, 0));
    assert!(!world.walkable(1, 1));
    assert!(!world.walkable(5, 0));
    assert!(world.walkable_at(300, 400) == false);
    assert!(world.walkable_at(10, 10));

    assert_eq!(
        world.surface_at(0, 0),
        Some(opensoulbringer::world::SurfaceInfo {
            category: 3,
            param_a: 10,
            param_b: 20,
        })
    );
    assert_eq!(
        world.surface_at(1, 0),
        Some(opensoulbringer::world::SurfaceInfo {
            category: 9,
            param_a: 2,
            param_b: 2,
        })
    );
    assert_eq!(
        world.surface_at(1, 1),
        Some(opensoulbringer::world::SurfaceInfo {
            category: 7,
            param_a: 40,
            param_b: 50,
        })
    );
    // Slope tile (0,2): type 0, thresholds 128/128.
    assert_eq!(
        world.surface_at(0, 2),
        Some(opensoulbringer::world::SurfaceInfo {
            category: 0,
            param_a: 128,
            param_b: 128,
        })
    );
    // Flat blocked cell not overridden by invis.
    assert_eq!(
        world.surface_at(2, 2),
        Some(opensoulbringer::world::SurfaceInfo {
            category: 9,
            param_a: 2,
            param_b: 2,
        })
    );
    assert!(world.surface_at(9, 9).is_none());

    assert!(world.has_invis());
    let invisible = world.invis_at(0, 0).expect("active invis");
    assert_eq!(
        (invisible.shape, invisible.bound_a, invisible.bound_b),
        (3, 10, 20)
    );
    assert!(world.invis_at(1, 0).is_none());
    let raw = world.invis_raw(1, 0).expect("raw inactive");
    assert!(!raw.active);
    assert_eq!((raw.shape, raw.bound_a, raw.bound_b), (0, 0, 0));
    let other = world.invis_at(1, 1).expect("active 0x20");
    assert_eq!((other.shape, other.bound_a, other.bound_b), (7, 40, 50));

    assert_eq!(world.areas().len(), 2);
    assert_eq!(world.areas()[0].name, "outside");
    assert_eq!(world.areas()[0].rectangles.len(), 1);
    assert_eq!(world.areas()[1].name, "spot");
    assert_eq!(world.areas()[1].rectangles.len(), 2);
    assert_eq!(
        (
            world.areas()[1].rectangles[1].x1,
            world.areas()[1].rectangles[1].y2
        ),
        (1000, 1200)
    );
    assert_eq!(world.areas_at(100, 100).len(), 1);
    assert_eq!(world.areas_at(100, 100)[0].name, "outside");
    let overlapping = world.areas_at(350, 450);
    assert_eq!(overlapping.len(), 2);
    assert_eq!(overlapping[0].name, "outside");
    assert_eq!(overlapping[1].name, "spot");
    assert_eq!(world.area_at(350, 450).expect("area").name, "outside");
    assert_eq!(world.area_at(1100, 1100).expect("area").name, "spot");
    assert!(world.areas_at(700, 700).is_empty());
    // Rectangle containment is inclusive on both edges, matching 0x00688f40.
    assert_eq!(world.areas_at(600, 100).len(), 1);
    assert_eq!(world.areas_at(600, 100)[0].name, "outside");
    assert_eq!(world.areas_at(1000, 1200)[0].name, "spot");

    assert_eq!(world.spg().len(), 2);
    assert_eq!(world.spg()[0].tpage, 0);
    assert_eq!(world.spg()[1].tpage, 5);
    assert_eq!(world.spg()[1].us[0], 0x100000);
    assert_eq!(world.spt().len(), 4);
    let spt = world.spt_record(1).expect("spt 1");
    assert_eq!(spt.shape_type, 1);
    assert_eq!(spt.corner_dy, [25, 25, 25, 25]);
    assert_eq!((spt.bound_a, spt.bound_b), (64, 64));
    assert_eq!(spt.refs, [1, 2, 3, 4, 5, 6, 7, 8]);
    let spt3 = world.spt_record(3).expect("spt 3");
    assert_eq!(spt3.shape_type, 7);
    assert_eq!(spt3.extra_heights, [15, 15]);
    assert_eq!(spt3.secondary_height, 0);

    assert_eq!(
        world.models(),
        &["crate.ob".to_owned(), "tree.ob".to_owned()]
    );
    assert_eq!(world.objects().len(), 3);
    let first = &world.objects()[0];
    assert_eq!(
        (first.index, first.model_index, first.model.as_str()),
        (0, 0, "crate.ob")
    );
    assert_eq!((first.x, first.y, first.height), (300, 400, 120));
    assert_eq!((first.cell_x, first.cell_y), (1, 1));
    assert_eq!((first.df, first.col), (2, 0));
    assert!((first.rotation - 0.0).abs() < 1e-6);
    let second = &world.objects()[1];
    assert_eq!(second.model, "tree.ob");
    assert!((second.rotation - 1.57063).abs() < 1e-5);
    assert!((second.scale_x - 0.5).abs() < 1e-6);
    assert_eq!((second.df, second.col), (2, 4));
    let list = world.cell_objects(1, 1);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].index, 1);
    assert_eq!(list[1].index, 0);
    let list = world.cell_objects(3, 3);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].index, 2);
    assert!(world.cell_objects(0, 0).is_empty());

    let text = world.text();
    assert_eq!(text.cam.len(), 1);
    assert_eq!(text.cam[0].name, "pos01");
    assert_eq!((text.cam[0].x1, text.cam[0].z2), (1, 6));
    assert_eq!(text.doors.len(), 2);
    assert_eq!(text.doors[0].name, "d1");
    assert_eq!(text.doors[0].declared_count, 2);
    assert_eq!(text.doors[0].entries.len(), 1);
    let entry = &text.doors[0].entries[0];
    assert_eq!(entry.object_id, 9);
    assert_eq!(entry.closed, [100, 200, 300]);
    assert_eq!(entry.open, [110, 210, 310]);
    assert!((entry.closed_angle - 1.5).abs() < 1e-6);
    assert!((entry.open_angle - 3.0).abs() < 1e-6);
    assert_eq!(text.doors[1].name, "d2");
    assert_eq!(text.doors[1].entries.len(), 1);
    assert_eq!(text.spos.len(), 2);
    assert_eq!(text.spos[0].id, "DM_start");
    assert_eq!(text.spos[0].linked_id, None);
    assert_eq!(text.spos[1].id, "pP_START");
    assert_eq!(text.tele.len(), 1);
    assert_eq!(text.tele[0].id, "DM_hut_out");
    assert_eq!(text.tele[0].linked_id.as_deref(), Some("DM_hut_in"));

    // Known player spawn `pP_START` wins over the maps.dat entry point.
    let start = world.player_start().expect("player start");
    assert_eq!(start.name, "pP_START");
    assert_eq!((start.x, start.y), (150, 250));
    assert!((start.angle - 0.25).abs() < 1e-6);
    assert_eq!((start.size_a, start.size_b), (64, 64));
    assert_eq!(start.source, StartSource::Spos);
    let entry_start = world.entry_start().expect("entry start");
    assert_eq!(entry_start.name, "DM_hut_out");
    assert_eq!((entry_start.x, entry_start.y), (300, 400));
    assert!((entry_start.angle - 1.25).abs() < 1e-6);
    assert_eq!((entry_start.size_a, entry_start.size_b), (256, 256));
    assert_eq!(entry_start.linked_id.as_deref(), Some("DM_hut_in"));
    assert_eq!(entry_start.source, StartSource::Tele);
    assert!(world.reference_issues().is_empty());
}

#[test]
fn heights_cover_normal_diagonal_spt_clamp_and_bounds() {
    let fixture = Fixture::new();
    let world = load_demo(&fixture);
    // Normal cell (0,0): heights 0, 100, 200, 300.
    assert_eq!(world.height_at(128, 128), Some(150));
    assert_eq!(world.height_at(192, 64), Some(125));
    assert_eq!(world.height_at(0, 0), Some(0));

    // Alternate-diagonal cell (2,0): heights 1000, 1100, 1200, 1300.
    assert_eq!(world.height_at(2 * 256 + 64, 64), Some(1075));
    assert_eq!(world.height_at(2 * 256 + 192, 192), Some(1225));

    // Special flat type 0 and type 9 cells.
    assert_eq!(world.height_at(32, 2 * 256 + 200), Some(550));
    assert_eq!(world.height_at(2 * 256 + 10, 2 * 256 + 10), Some(780));

    // Type 1 region (fy < A = 64) inside and outside integer fallback.
    assert_eq!(world.height_at(256 + 32, 2 * 256 + 32), Some(725));
    assert_eq!(world.height_at(256 + 200, 2 * 256 + 200), Some(934));

    // Type 7 region (fy > 256 - A || fx > 256 - B) on cell (2,1).
    assert_eq!(world.height_at(2 * 256 + 10, 256 + 220), Some(1215));
    assert_eq!(world.height_at(2 * 256 + 100, 256 + 100), Some(1082));

    // Inside-map coordinates clamp to (width-2)*256 / (height-2)*256.
    assert_eq!(world.height_at(4 * 256 + 10, 0), Some(1100));
    assert_eq!(
        world.height_at(4 * 256 + 10, 0),
        world.height_at(3 * 256, 0)
    );

    assert_eq!(world.height_at(-1, 0), None);
    assert_eq!(world.height_at(0, -1), None);
    assert_eq!(world.height_at(5 * 256, 0), None);
    assert_eq!(world.height_at(0, 5 * 256), None);
}

#[test]
fn distance_and_area_helpers_follow_exe_semantics() {
    use opensoulbringer::world::within_distance_tiles;
    assert!(within_distance_tiles(0, 0, 0, 0, 0));
    assert!(within_distance_tiles(0, 0, 256, 0, 1));
    assert!(within_distance_tiles(0, 0, 257, 0, 1));
    assert!(!within_distance_tiles(0, 0, 288, 0, 1));
    assert!(within_distance_tiles(0, 0, 512, 0, 2));
    assert!(!within_distance_tiles(0, 0, 1024, 0, 2));
    assert!(!within_distance_tiles(0, 0, 0, 0, -1));
}

#[test]
fn nwobj_placements_merge_case_insensitively_and_preserve_duplicates() {
    let fixture = Fixture::new();
    let world = load_demo(&fixture);
    assert_eq!(world.placements().len(), 5);
    let gems = world.placements_by_id("g1");
    assert_eq!(gems.len(), 2);
    assert_eq!(gems[0].item_type, "gem");
    assert_eq!((gems[0].count, gems[0].x, gems[0].y), (2, 300, 400));
    assert_eq!((gems[0].cell_x, gems[0].cell_y), (1, 1));
    assert_eq!(
        (gems[0].z_offset, gems[0].initial_reveal, gems[0].chance),
        (0, false, 100)
    );
    assert!(!gems[0].snaps_to_ground());
    assert_eq!((gems[1].count, gems[1].x, gems[1].y), (1, 700, 800));
    assert_eq!((gems[1].cell_x, gems[1].cell_y), (2, 3));
    assert_eq!(
        (gems[1].z_offset, gems[1].initial_reveal, gems[1].chance),
        (350, false, 70)
    );

    let sacks = world.placements_by_type("sack");
    assert_eq!(sacks.len(), 1);
    let sack = sacks[0];
    assert_eq!(sack.map, "DEMO");
    assert_eq!(
        (sack.z_offset, sack.initial_reveal, sack.chance),
        (200, true, 90)
    );
    assert_eq!(sack.contents.len(), 1);
    assert_eq!(sack.contents[0].item_type, "coin");
    assert_eq!(sack.contents[0].id, "c1");
    assert_eq!((sack.contents[0].count, sack.contents[0].chance), (5, 100));

    // Unresolved IDs/types remain represented instead of being rejected.
    let orphan = world.placements_by_type("orphan");
    assert_eq!(orphan.len(), 1);
    assert_eq!(orphan[0].id, "o1");
    let thing = world.placements_by_type("thing");
    assert_eq!(thing.len(), 1);
    assert_eq!(thing[0].map, "Demo");
    assert!(world.placements_by_id("missing").is_empty());
    assert!(world.placements_by_type("pick").is_empty());
}

#[test]
fn snapshot_is_stable_and_complete() {
    let fixture = Fixture::new();
    let world = load_demo(&fixture);
    let snapshot = world.snapshot();
    assert_eq!(snapshot, world.snapshot());
    assert_eq!(snapshot.map_id, "demo");
    assert_eq!(snapshot.code, "DM");
    assert_eq!(snapshot.level, "demo");
    assert_eq!(snapshot.map_file, "demo.map");
    assert_eq!(snapshot.entry_point, "DM_hut_out");
    assert_eq!(snapshot.header_version, 4);
    assert_eq!((snapshot.width, snapshot.height), (5, 5));
    assert_eq!(snapshot.cell_count, 25);
    assert_eq!(snapshot.room_count, 3);
    assert_eq!(snapshot.walkable_count, 22);
    assert_eq!(snapshot.blocked_count, 3);
    assert_eq!(snapshot.special_cell_count, 4);
    assert_eq!(snapshot.placement_count, 5);
    assert_eq!(snapshot.object_placement_count, 3);
    assert_eq!(snapshot.model_count, 2);
    assert_eq!(snapshot.area_count, 2);
    assert_eq!(snapshot.invisible_override_count, 2);
    assert_eq!(snapshot.cells.len(), 25);
    assert_eq!(snapshot.sample_cells.len(), 8);
    assert_eq!(snapshot.sample_placements.len(), 5);
    assert_eq!(snapshot.rooms.len(), 3);
    assert_eq!(snapshot.areas.len(), 2);
    assert_eq!(
        snapshot.player_start.as_ref().expect("start").name,
        "pP_START"
    );
    assert_eq!(
        snapshot.entry_start.as_ref().expect("entry").name,
        "DM_hut_out"
    );
    assert!(snapshot.reference_issues.is_empty());

    let cell = snapshot
        .cells
        .iter()
        .find(|cell| cell.x == 2 && cell.y == 0)
        .expect("cell 2,0");
    assert_eq!(cell.tpage, 1);
    assert_eq!(cell.height, 1000);
    assert_eq!(cell.room, 1);
    assert!(cell.walkable);
    let uv = cell.corner_uv();
    assert!((uv[0][0] - 0.75).abs() < 1e-6);
    assert!((uv[1][0] - 0.25).abs() < 1e-4);
    let spt_cell = snapshot
        .cells
        .iter()
        .find(|cell| cell.x == 0 && cell.y == 2)
        .expect("cell 0,2");
    assert_eq!(spt_cell.spt_id, 0);
    assert_eq!(spt_cell.spt_type, Some(0));
}

#[test]
fn selects_thard_header_matching_map_file() {
    let fixture = Fixture::new();
    let world = WorldMap::load_identifier(&fixture.root, "thard", Some(&load_nwobj(&fixture.root)))
        .expect("load thard");
    assert_eq!(world.header().version, 4);
    assert_eq!(world.header().map_name, "thar.map");
    assert_eq!(
        world.header().path.file_name().and_then(|n| n.to_str()),
        Some("thar.hed")
    );
    assert_eq!(
        world.map_path().file_name().and_then(|n| n.to_str()),
        Some("thar.map")
    );
    assert_eq!(world.dimensions(), (4, 4));
    assert_eq!(world.cell_count(), 16);
}

#[test]
fn errors_are_clear_for_missing_and_bad_files() {
    let fixture = Fixture::new();
    let nwobj = load_nwobj(&fixture.root);
    let err = WorldMap::load_identifier(&fixture.root, "nope", Some(&nwobj)).expect_err("unknown");
    assert_eq!(
        err,
        WorldError::UnknownMap {
            identifier: "nope".to_owned()
        }
    );

    let fixture = Fixture::new();
    fixture.overwrite("levels/demo/demo.map", &vec![0u8; 100]);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("truncated map");
    assert!(matches!(err, WorldError::InvalidMapData { .. }));
    assert!(err.to_string().contains("expected"));

    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/demo.hed",
        "MAP NAME:demo.map\nDIMENSIONS: WIDTH:4\nVER:4\n",
    );
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad header");
    assert!(matches!(err, WorldError::InvalidHeader { .. }));
    assert!(err.to_string().contains("HEIGHT"));

    let fixture = Fixture::new();
    fixture.write_text("data/maps.dat", "bad row\n");
    let err = MapsTable::load(&fixture.root).expect_err("bad maps row");
    assert!(matches!(err, WorldError::InvalidMapsTable { .. }));
    assert!(err.to_string().contains("line 1"));

    let fixture = Fixture::new();
    fixture.write_text(
        "data/nwobj.dat",
        "1\r\ngem g1 demo 1 5000 5000 0 0 0 100\r\n",
    );
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad placement cell");
    assert!(matches!(err, WorldError::PlacementOutOfBounds { .. }));
    assert!(err.to_string().contains("NWOBJ"));
}

#[test]
fn errors_are_clear_for_bad_records_and_references() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/demo.dat",
        concat!(
            "SJLRESOURCEFILEV1.0\r\n",
            "MODELS=1\r\n",
            "MODEL=crate.ob\r\n",
            "O=0,X=5000,Y=5000,H=0,RX=0,SX=1,SY=1,SZ=1,DF=0,COL=0\r\n",
        ),
    );
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("object out of bounds");
    assert!(matches!(err, WorldError::PlacementOutOfBounds { .. }));
    assert!(err.to_string().contains(".dat object"));

    let fixture = Fixture::new();
    let mut map = fs::read(fixture.path("levels/demo/demo.map")).expect("read map");
    map[0x30..0x34].copy_from_slice(&99i32.to_le_bytes());
    fixture.overwrite("levels/demo/demo.map", &map);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("object head out of range");
    assert!(matches!(err, WorldError::InvalidReference { .. }));
    assert!(err.to_string().contains("object_head 99"));

    let fixture = Fixture::new();
    fixture.overwrite("levels/demo/demo.spg", &[0u8; 10]);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad spg");
    assert!(matches!(err, WorldError::BadRecord { .. }));
    assert!(err.to_string().contains(".spg"));

    let fixture = Fixture::new();
    fixture.overwrite("levels/demo/demo.spt", &[0u8; 39]);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad spt");
    assert!(matches!(err, WorldError::BadRecord { .. }));
    assert!(err.to_string().contains(".spt"));

    let fixture = Fixture::new();
    fixture.overwrite("levels/demo/invis.dat", &[0u8; 10]);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad invis");
    assert!(matches!(err, WorldError::InvalidMapData { .. }));
    assert!(err.to_string().contains("invis.dat"));

    let fixture = Fixture::new();
    let mut hcoll = vec![0u8; 65536];
    hcoll[0] = 2;
    fixture.overwrite("levels/demo/hcoll.dat", &hcoll);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad hcoll value");
    assert!(matches!(err, WorldError::InvalidMapData { .. }));
    assert!(err.to_string().contains("hcoll"));

    let fixture = Fixture::new();
    fixture.write("levels/demo/areas.dat", &area_record("too_many", &[]));
    let mut bad_areas = vec![0u8; 296];
    bad_areas[0x100..0x104].copy_from_slice(&33u32.to_le_bytes());
    fixture.overwrite("levels/demo/areas.dat", &bad_areas);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad area count");
    assert!(matches!(err, WorldError::BadRecord { .. }));
    assert!(err.to_string().contains("count 33"));

    let fixture = Fixture::new();
    fixture.overwrite("levels/demo/areas.dat", &[0u8; 10]);
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad areas size");
    assert!(matches!(err, WorldError::BadRecord { .. }));

    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/demo.dat",
        "SJLRESOURCEFILEV1.0\r\nMODELS=1\r\nMODEL=a.ob\r\nBOGUS LINE\r\n",
    );
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("bad dat line");
    assert!(matches!(err, WorldError::BadRecord { .. }));
    assert!(err.to_string().contains("BOGUS LINE"));

    let fixture = Fixture::new();
    fs::remove_file(fixture.path("levels/demo/demo.rom")).expect("remove rom");
    let err = WorldMap::load_identifier(&fixture.root, "demo", Some(&load_nwobj(&fixture.root)))
        .expect_err("missing rom");
    assert!(matches!(err, WorldError::MissingFile { .. }));
    assert!(err.to_string().contains("demo.rom"));
}

#[test]
fn optional_invis_and_cam_text_may_be_absent() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.path("levels/demo/invis.dat")).expect("remove invis");
    fs::remove_file(fixture.path("levels/demo/cam.dat")).expect("remove cam");
    let world = load_demo(&fixture);
    assert!(!world.has_invis());
    assert!(world.invis_at(0, 0).is_none());
    assert!(world.text().cam.is_empty());
    assert_eq!(world.snapshot().invisible_override_count, 0);
}
