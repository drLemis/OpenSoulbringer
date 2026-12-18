//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use opensoulbringer::ai::{
    AI_SURFACE_CATEGORY_REMAP, AI_SURFACE_RAW_CATEGORY, ActorSpawn, AiConfig, AiEngine,
    AiMapSource, AiSurface, CharacterRef, Controller, ControllerKind, EngageTarget, GridCoord,
    NavCell, NavGrid, PathEnd, PathError, PathProvider, PathfindError, PathfindTyy, PathfindTyz,
    WorldPoint, clear_special_cell_flag, load_pathfind_tyy, load_pathfind_tyz,
    remap_surface_category,
};

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn ai_real_pathfind_files_parse() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        });
    let levels = root.join("levels");
    let mut tyy_count = 0usize;
    let mut tyz_count = 0usize;
    for entry in std::fs::read_dir(&levels).expect("read levels") {
        let entry = entry.expect("level dir entry");
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let tyy_path = dir.join("pathfind.tyy");
        if tyy_path.is_file() {
            let file_len = std::fs::metadata(&tyy_path).expect("tyy metadata").len() as usize;
            let tyy = PathfindTyy::read(&tyy_path).expect("parse real pathfind.tyy");
            let h = tyy.header;
            let cells = h.width as usize * h.height as usize;
            assert!(
                h.width > 0 && h.height > 0,
                "zero dimensions in {}",
                tyy_path.display()
            );
            assert_eq!(
                file_len,
                20 + 4 * h.a as usize + 10 * h.b as usize + 48 * h.c as usize + 8 * cells,
                "tyy size formula for {}",
                tyy_path.display()
            );
            assert_eq!(tyy.records_b.len(), h.b as usize);
            assert_eq!(tyy.records_c.len(), h.c as usize);
            assert_eq!(tyy.markers.len(), h.a as usize);
            assert_eq!(tyy.grid0.len(), cells);
            assert_eq!(tyy.grid1.len(), cells);
            assert_eq!(tyy.total_len(), file_len);
            assert!(tyy.grid1.iter().all(|value| *value <= h.a));
            if dir.file_name().and_then(|n| n.to_str()) == Some("altomb4") {
                assert_eq!(
                    (h.a, h.b, h.c, h.width, h.height),
                    (1230, 318, 155, 127, 127)
                );
            }
            tyy_count += 1;
        }
        let tyz_path = dir.join("pathfind.tyz");
        if tyz_path.is_file() {
            let file_len = std::fs::metadata(&tyz_path).expect("tyz metadata").len() as usize;
            let tyz = PathfindTyz::read(&tyz_path).expect("parse real pathfind.tyz");
            let nodes = tyz.node_count() as usize;
            let edges = tyz.edge_count() as usize;
            assert!(nodes > 0, "zero nodes in {}", tyz_path.display());
            assert_eq!(
                file_len,
                6 * edges + 8 * nodes,
                "tyz size formula for {}",
                tyz_path.display()
            );
            assert_eq!(tyz.neighbors.len(), edges);
            assert_eq!(tyz.weights.len(), edges);
            assert_eq!(tyz.table.len(), 4 * nodes - 4);
            assert_eq!(tyz.total_len(), file_len);
            assert!(
                tyz.neighbors
                    .iter()
                    .all(|neighbor| u32::from(*neighbor) < tyz.node_count())
            );
            if dir.file_name().and_then(|n| n.to_str()) == Some("altomb4") {
                assert_eq!((tyz.node_count(), tyz.edge_count()), (1061, 4824));
            }
            tyz_count += 1;
        }
    }
    assert!(tyy_count >= 58, "expected at least 58 pathfind.tyy files");
    assert!(tyz_count >= 58, "expected at least 58 pathfind.tyz files");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn ai_real_world_map_builds_nav_grid() {
    use opensoulbringer::ai::AiMapSource;
    use opensoulbringer::session::{GameSession, SessionConfig};
    use opensoulbringer::world::WorldMap;

    struct Adapter<'a>(&'a WorldMap);
    impl AiMapSource for Adapter<'_> {
        fn width(&self) -> u32 {
            self.0.width()
        }
        fn height(&self) -> u32 {
            self.0.height()
        }
        fn surface_at(&self, x: u32, y: u32) -> Option<AiSurface> {
            self.0
                .surface_at(x, y)
                .map(|info| AiSurface::new(info.category, info.param_a, info.param_b))
        }
        fn passable_at(&self, x: u32, y: u32) -> bool {
            self.0.walkable(x, y)
        }
    }

    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        });
    let mut session = GameSession::new(SessionConfig::new(&root)).expect("session");
    session.load_map("eriv").expect("load eriv");
    let world = session.map().expect("world");
    let grid = NavGrid::from_map_source(&Adapter(world)).expect("nav grid");
    assert_eq!(grid.width(), 128);
    assert_eq!(grid.height(), 128);
    assert_eq!(grid.walkable_count(), 5172);
    // eriv (10, 10) has hcoll != 0, so the EXE flat-cell mapping gives category 0.
    assert_eq!(grid.surface_at(10, 10), Some(AiSurface::new(0, 2, 2)));
}
