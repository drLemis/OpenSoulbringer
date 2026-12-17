use opensoulbringer::ai::{
    AiMapSource, AiSurface, GridCoord, NavCell, NavGrid, PathEnd, PathError, PathProvider,
    PathfindError, PathfindTyy, PathfindTyz, WorldPoint, load_pathfind_tyy, load_pathfind_tyz,
};

fn center(x: u32, y: u32) -> WorldPoint {
    GridCoord::new(x, y).center_world()
}

/// 7x5 grid with a vertical wall at x=3 except for a gap at y=4.
fn wall_grid() -> NavGrid {
    NavGrid::from_walkable_fn(7, 5, |x, y| !(x == 3 && y != 4)).unwrap()
}

#[test]
fn ai_nav_grid_surface_and_walkability_queries() {
    let grid = NavGrid::from_cells(
        2,
        2,
        vec![
            NavCell {
                surface: AiSurface::new(9, 2, 2),
                passable: true,
            },
            NavCell {
                surface: AiSurface::new(0, 1, 1),
                passable: false,
            },
            NavCell {
                surface: AiSurface::new(15, 2, 7),
                passable: true,
            },
            NavCell {
                surface: AiSurface::new(4, 0, 0),
                passable: false,
            },
        ],
    )
    .unwrap();
    assert_eq!(grid.width(), 2);
    assert_eq!(grid.height(), 2);
    assert_eq!(grid.cell_count(), 4);
    assert!(grid.walkable(0, 0));
    assert!(!grid.walkable(1, 0));
    assert!(grid.walkable(0, 1));
    assert!(!grid.walkable(1, 1));
    assert!(!grid.walkable(9, 9));
    assert_eq!(grid.surface_at(0, 1), Some(AiSurface::new(9, 2, 7)));
    assert_eq!(
        grid.surface_at(1, 1),
        Some(AiSurface {
            category: 4,
            param_a: 2,
            param_b: 2
        })
    );
    assert_eq!(grid.walkable_count(), 2);
    assert_eq!(
        grid.nearest_walkable(GridCoord::new(1, 0)),
        Some(GridCoord::new(0, 0))
    );

    // List length validation.
    assert!(matches!(
        NavGrid::from_cells(2, 2, Vec::new()),
        Err(PathError::InvalidGrid { .. })
    ));
    assert!(matches!(
        NavGrid::from_walkable(0, 4, Vec::<bool>::new()),
        Err(PathError::InvalidGrid { .. })
    ));
}

#[test]
fn ai_fallback_grid_from_hcoll_and_invis() {
    let hcoll = [0, 1, 0, 0]; // 2x2 row-major
    let invis = [
        [0, 9, 0, 0],
        [0, 9, 0, 0],
        [1, 5, 1, 9],  // active override on cell (0, 1)
        [1, 12, 0, 1], // active override, category clamps to 9
    ];
    let grid = NavGrid::from_hcoll_invis(2, 2, &hcoll, Some(&invis)).unwrap();
    assert!(grid.walkable(0, 0));
    assert!(!grid.walkable(1, 0));
    assert!(grid.walkable(0, 1));
    assert_eq!(grid.surface_at(0, 0), Some(AiSurface::new(9, 2, 2)));
    assert_eq!(grid.surface_at(1, 0), Some(AiSurface::new(0, 2, 2)));
    assert_eq!(grid.surface_at(0, 1), Some(AiSurface::new(5, 2, 9)));
    assert_eq!(grid.surface_at(1, 1), Some(AiSurface::new(9, 2, 2)));

    let flat = NavGrid::from_hcoll_invis(2, 2, &hcoll, None).unwrap();
    assert!(!flat.walkable(1, 0));
    assert!(matches!(
        NavGrid::from_hcoll_invis(2, 2, &[0, 0], None),
        Err(PathError::InvalidGrid { .. })
    ));
}

struct SyntheticMap {
    width: u32,
    height: u32,
    blocked: Vec<(u32, u32)>,
}

impl AiMapSource for SyntheticMap {
    fn width(&self) -> u32 {
        self.width
    }
    fn height(&self) -> u32 {
        self.height
    }
    fn surface_at(&self, x: u32, y: u32) -> Option<AiSurface> {
        if x >= self.width || y >= self.height {
            return None;
        }
        if self.blocked.contains(&(x, y)) {
            Some(AiSurface::HARD_COLLISION_FLAT)
        } else {
            Some(AiSurface::new(5, 16, 32))
        }
    }
    fn passable_at(&self, x: u32, y: u32) -> bool {
        x < self.width && y < self.height && !self.blocked.contains(&(x, y))
    }
}

#[test]
fn ai_nav_grid_from_map_source_uses_surface_and_passability() {
    let source = SyntheticMap {
        width: 4,
        height: 3,
        blocked: vec![(1, 1), (2, 1)],
    };
    let grid = NavGrid::from_map_source(&source).unwrap();
    assert_eq!(grid.width(), 4);
    assert_eq!(grid.height(), 3);
    assert_eq!(grid.surface_at(0, 0), Some(AiSurface::new(5, 16, 32)));
    assert_eq!(grid.surface_at(1, 1), Some(AiSurface::HARD_COLLISION_FLAT));
    assert!(!grid.walkable(1, 1));
    assert!(grid.walkable(3, 2));
}

#[test]
fn ai_astar_and_bfs_find_shortest_route_around_wall() {
    let grid = wall_grid();
    let from = center(1, 1);
    let to = center(5, 1);
    let astar = grid.find_path_astar(from, to).unwrap();
    let bfs = grid.find_path_bfs(from, to).unwrap();
    let trait_path = grid.find_path(from, to).unwrap();
    assert_eq!(astar, trait_path);
    assert_eq!(astar.cells, bfs.cells);

    // Start (1,1) -> around wall through gap at x=3,y=4 -> goal (5,1):
    // horizontal distance 4 + vertical detour 3 down and 3 up = 10 steps => 11 cells.
    assert_eq!(astar.cells.len(), 11);
    assert_eq!(astar.cells.first(), Some(&GridCoord::new(1, 1)));
    assert_eq!(astar.cells.last(), Some(&GridCoord::new(5, 1)));
    assert!(astar.cells.iter().all(|cell| grid.walkable_coord(*cell)));
    for pair in astar.cells.windows(2) {
        let dx = pair[0].x.abs_diff(pair[1].x);
        let dy = pair[0].y.abs_diff(pair[1].y);
        assert_eq!(dx + dy, 1, "non-adjacent path step: {pair:?}");
    }
    assert_eq!(astar.waypoints.len(), astar.cells.len() - 1);
    let expected_waypoint = GridCoord::new(1, 2).center_world();
    // A* and BFS both choose a deterministic route; the first waypoint must be
    // an adjacent cell center.
    let first = astar.waypoints[0];
    let first_cell = first.to_cell().unwrap();
    assert_eq!(first_cell.x.abs_diff(1) + first_cell.y.abs_diff(1), 1);
    assert_ne!(
        first, expected_waypoint,
        "wall cell above start must be blocked"
    );
}

#[test]
fn ai_path_same_cell_has_no_waypoints_and_same_route_identical() {
    let grid = wall_grid();
    let path = grid.find_path_astar(center(1, 1), center(1, 1)).unwrap();
    assert_eq!(path.cells, vec![GridCoord::new(1, 1)]);
    assert!(path.waypoints.is_empty());
    let a = grid.find_path_astar(center(1, 1), center(5, 1)).unwrap();
    let b = grid.find_path_astar(center(1, 1), center(5, 1)).unwrap();
    assert_eq!(a, b);
}

#[test]
fn ai_unreachable_blocked_and_out_of_bounds_paths_return_errors() {
    // Fully walled-off goal cell (3,2) inside 5x5.
    let grid = NavGrid::from_walkable_fn(5, 5, |x, y| {
        !(x == 3 && y == 2)
            && !(x == 2 && y == 2)
            && !(x == 4 && y == 2)
            && !(x == 3 && y == 1)
            && !(x == 3 && y == 3)
    })
    .unwrap();
    let err = grid
        .find_path_astar(center(0, 0), center(3, 2))
        .unwrap_err();
    assert_eq!(
        err,
        PathError::BlockedCell {
            end: PathEnd::Goal,
            cell: GridCoord::new(3, 2)
        }
    );

    // Blocked start.
    let err = grid.find_path_bfs(center(3, 2), center(0, 0)).unwrap_err();
    assert_eq!(
        err,
        PathError::BlockedCell {
            end: PathEnd::Start,
            cell: GridCoord::new(3, 2)
        }
    );

    // Unreachable: open 5x5 split by solid wall at x=2.
    let split = NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap();
    let err = split
        .find_path_astar(center(0, 0), center(4, 4))
        .unwrap_err();
    assert_eq!(
        err,
        PathError::Unreachable {
            from: GridCoord::new(0, 0),
            to: GridCoord::new(4, 4)
        }
    );

    // Out of bounds and invalid coordinate.
    let open = NavGrid::from_walkable_fn(3, 3, |_, _| true).unwrap();
    assert!(matches!(
        open.find_path_astar(WorldPoint::new(-10.0, 0.0), center(0, 0)),
        Err(PathError::OutOfBounds {
            end: PathEnd::Start,
            ..
        })
    ));
    assert!(matches!(
        open.find_path_astar(center(0, 0), WorldPoint::new(3.0 * 256.0, 10.0)),
        Err(PathError::OutOfBounds {
            end: PathEnd::Goal,
            ..
        })
    ));
    assert!(matches!(
        open.find_path_astar(WorldPoint::new(f32::NAN, 0.0), center(0, 0)),
        Err(PathError::InvalidCoordinate {
            end: PathEnd::Start,
            ..
        })
    ));
}

#[test]
fn ai_path_provider_trait_object_works() {
    let grid = wall_grid();
    let provider: &dyn PathProvider = &grid;
    assert_eq!(provider.grid_bounds(), Some((7, 5)));
    assert!(provider.is_walkable_cell(GridCoord::new(0, 0)));
    assert!(!provider.is_walkable_cell(GridCoord::new(3, 1)));
    let path = provider.find_path(center(0, 0), center(6, 0)).unwrap();
    assert!(path.len() >= 11);
}

fn tyy_blob(
    a: u32,
    b: u32,
    c: u32,
    width: u32,
    height: u32,
    middle: &[u8],
    grid: &[u32],
) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in [a, b, c, width - 1, height - 1] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(middle);
    for value in grid {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

#[test]
fn ai_pathfind_tyy_parses_header_middle_and_grid() {
    let middle = vec![0x07, 0x02, 1, 2, 3, 4, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0];
    let grid = vec![0, 1, 2, 3, 4, 5];
    let blob = tyy_blob(5, 1, 9, 3, 2, &middle, &grid);
    let parsed = PathfindTyy::parse(&blob).unwrap();
    assert_eq!(parsed.header.a, 5);
    assert_eq!(parsed.header.b, 1);
    assert_eq!(parsed.header.c, 9);
    assert_eq!(parsed.header.width, 3);
    assert_eq!(parsed.header.height, 2);
    assert_eq!(parsed.middle, middle);
    assert_eq!(parsed.grid, grid);
    assert_eq!(parsed.grid_value(0, 0), Some(0));
    assert_eq!(parsed.grid_value(2, 1), Some(5));
    assert_eq!(parsed.grid_value(3, 0), None);
    assert_eq!(parsed.grid_row(1), Some(&grid[3..6]));
    assert_eq!(parsed.grid_row(2), None);
    assert_eq!(parsed.middle_len(), middle.len());
    assert_eq!(parsed.total_len(), blob.len());
}

#[test]
fn ai_pathfind_tyy_rejects_malformed_input() {
    let short = vec![0u8; 19];
    assert_eq!(
        PathfindTyy::parse(&short).unwrap_err(),
        PathfindError::TruncatedHeader {
            file: "pathfind.tyy",
            needed: 20,
            available: 19
        }
    );

    // Width word u32::MAX overflows +1.
    let mut overflow = Vec::new();
    for value in [1u32, 0, 0, u32::MAX, 0] {
        overflow.extend_from_slice(&value.to_le_bytes());
    }
    assert!(matches!(
        PathfindTyy::parse(&overflow).unwrap_err(),
        PathfindError::SizeOverflow {
            file: "pathfind.tyy",
            ..
        }
    ));

    // Truncated trailing grid: header says 3x2 (24 bytes) but file only has 4.
    let blob = tyy_blob(1, 0, 0, 3, 2, &[], &[0]);
    let err = PathfindTyy::parse(&blob).unwrap_err();
    assert_eq!(
        err,
        PathfindError::TruncatedGrid {
            file: "pathfind.tyy",
            width: 3,
            height: 2,
            needed: 44,
            available: 24
        }
    );

    // Missing grid entirely.
    let no_grid = tyy_blob(1, 0, 0, 1, 1, &[], &[]);
    assert!(matches!(
        PathfindTyy::parse(&no_grid).unwrap_err(),
        PathfindError::TruncatedGrid { .. }
    ));
}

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
            let tyy = PathfindTyy::read(&tyy_path).expect("parse real pathfind.tyy");
            let dx = tyy.header.width;
            let dy = tyy.header.height;
            assert!(
                dx > 0 && dy > 0,
                "zero dimensions in {}",
                tyy_path.display()
            );
            assert_eq!(tyy.grid.len(), dx as usize * dy as usize);
            assert!(tyy.grid.iter().all(|value| *value <= tyy.header.a));
            tyy_count += 1;
        }
        let tyz_path = dir.join("pathfind.tyz");
        if tyz_path.is_file() {
            let tyz = PathfindTyz::read(&tyz_path).expect("parse real pathfind.tyz");
            assert!(
                !tyz.data.is_empty(),
                "empty tyz data in {}",
                tyz_path.display()
            );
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

#[test]
fn ai_pathfind_tyz_parses_header_and_opaque_data() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&588u32.to_le_bytes());
    bytes.extend_from_slice(&3256u32.to_le_bytes());
    bytes.extend_from_slice(&[1, 2, 3, 4, 5]);
    let parsed = PathfindTyz::parse(&bytes).unwrap();
    assert_eq!(parsed.first, 588);
    assert_eq!(parsed.second, 3256);
    assert_eq!(parsed.data, vec![1, 2, 3, 4, 5]);
    assert_eq!(parsed.total_len(), 13);

    let short = [0u8; 7];
    assert_eq!(
        PathfindTyz::parse(&short).unwrap_err(),
        PathfindError::TruncatedHeader {
            file: "pathfind.tyz",
            needed: 8,
            available: 7
        }
    );

    // I/O errors include the path and are explicit.
    let missing = std::env::temp_dir().join("opensoulbringer_no_such_pathfind.tyy");
    assert!(matches!(
        load_pathfind_tyy(&missing).unwrap_err(),
        PathfindError::Io { .. }
    ));
    let missing_tyz = std::env::temp_dir().join("opensoulbringer_no_such_pathfind.tyz");
    assert!(matches!(
        load_pathfind_tyz(&missing_tyz).unwrap_err(),
        PathfindError::Io { .. }
    ));
}
