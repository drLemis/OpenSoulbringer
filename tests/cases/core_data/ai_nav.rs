use opensoulbringer::ai::{
    AI_SURFACE_CATEGORY_REMAP, AI_SURFACE_RAW_CATEGORY, ActorId, ActorSpawn, AiConfig, AiEngine,
    AiMapSource, AiSurface, CharacterRef, Controller, ControllerKind, EngageTarget, GridCoord,
    NavCell, NavGrid, PathEnd, PathError, PathProvider, PathfindError, PathfindTyy, PathfindTyz,
    WorldPoint, clear_special_cell_flag, load_pathfind_tyy, load_pathfind_tyz,
    remap_surface_category,
};

fn center(x: u32, y: u32) -> WorldPoint {
    GridCoord::new(x, y).center_world()
}

fn spawn(engine: &mut AiEngine, name: &str, character: u32, position: WorldPoint) -> ActorId {
    engine
        .spawn_actor(ActorSpawn::new(CharacterRef(character), name, position))
        .unwrap()
}
fn open_grid(width: u32, height: u32) -> NavGrid {
    NavGrid::from_walkable_fn(width, height, |_, _| true).unwrap()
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

fn tyy_blob(a: u32, b: u32, c: u32, width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in [a, b, c, width, height] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for index in 0..b {
        let mut record = [0u8; 10];
        record[0] = 0x07;
        record[1] = (index & 0xff) as u8;
        record[2..].fill(index as u8);
        bytes.extend_from_slice(&record);
    }
    for index in 0..c {
        let mut record = [0u8; 48];
        record[0..4].copy_from_slice(&index.to_le_bytes());
        record[4..].fill(index as u8);
        bytes.extend_from_slice(&record);
    }
    for index in 0..a {
        bytes.extend_from_slice(&(1000 + index).to_le_bytes());
    }
    let cells = width * height;
    for index in 0..cells {
        bytes.extend_from_slice(&(2000 + index).to_le_bytes());
    }
    for index in 0..cells {
        bytes.extend_from_slice(&(3000 + index).to_le_bytes());
    }
    bytes
}

fn tyz_blob(nodes: u32, edges: u32, neighbors: &[u16], weights: &[u32], table: &[u16]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&nodes.to_le_bytes());
    bytes.extend_from_slice(&edges.to_le_bytes());
    for value in neighbors {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in weights {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in table {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

#[test]
fn ai_pathfind_tyy_parses_complete_sections() {
    let blob = tyy_blob(5, 2, 2, 3, 2);
    assert_eq!(blob.len(), 20 + 4 * 5 + 10 * 2 + 48 * 2 + 8 * 3 * 2);
    let parsed = PathfindTyy::parse(&blob).unwrap();
    assert_eq!(parsed.header.a, 5);
    assert_eq!(parsed.header.b, 2);
    assert_eq!(parsed.header.c, 2);
    assert_eq!(parsed.header.width, 3);
    assert_eq!(parsed.header.height, 2);
    assert_eq!(parsed.records_b.len(), 2);
    assert_eq!(parsed.records_b[1][0], 0x07);
    assert_eq!(parsed.records_b[1][1], 1);
    assert_eq!(parsed.records_c.len(), 2);
    assert_eq!(&parsed.records_c[1][0..4], &1u32.to_le_bytes());
    assert_eq!(parsed.markers, vec![1000, 1001, 1002, 1003, 1004]);
    assert_eq!(parsed.grid0, vec![2000, 2001, 2002, 2003, 2004, 2005]);
    assert_eq!(parsed.grid1, vec![3000, 3001, 3002, 3003, 3004, 3005]);
    assert_eq!(parsed.cell_count(), 6);
    assert_eq!(parsed.grid_value(0, 0), Some(3000));
    assert_eq!(parsed.grid_value(2, 1), Some(3005));
    assert_eq!(parsed.grid_value(3, 0), None);
    assert_eq!(parsed.grid_row(1), Some(&parsed.grid1[3..6]));
    assert_eq!(parsed.grid_row(2), None);
    assert_eq!(parsed.grid0_value(1, 0), Some(2001));
    assert_eq!(parsed.grid0_row(1), Some(&parsed.grid0[3..6]));
    assert_eq!(parsed.total_len(), blob.len());

    // Raw record views decode b/c fields, flags, and visible edge tables.
    let b_raw: [u8; 10] = [0x07, 0x04, 0x34, 0x12, 0x78, 0x56, 0xbc, 0x9a, 0xf0, 0xde];
    let mut c_raw = [0u8; 48];
    c_raw[0x18] = 0x73;
    c_raw[0x1a] = 0x2a;
    c_raw[0x1b] = 0x11;
    c_raw[0x1c] = 0x55;
    c_raw[0x1d] = 0x22;
    let mut raw_blob = Vec::new();
    for value in [0u32, 1, 1, 2, 2] {
        raw_blob.extend_from_slice(&value.to_le_bytes());
    }
    raw_blob.extend_from_slice(&b_raw);
    raw_blob.extend_from_slice(&c_raw);
    for value in [0u32; 8] {
        raw_blob.extend_from_slice(&value.to_le_bytes());
    }
    let raw_parsed = PathfindTyy::parse(&raw_blob).unwrap();
    let b = raw_parsed.b_record(0).unwrap();
    assert!(b.cache_valid);
    assert_eq!(b.orientation, 4);
    assert_eq!((b.x1, b.y1, b.x2, b.y2), (0x1234, 0x5678, 0x9abc, 0xdef0));
    assert_eq!(b.raw, b_raw);
    let c = raw_parsed.c_record(0).unwrap();
    assert_eq!(c.flags_0x18, 0x0073);
    assert_eq!(c.field_0x1a, 0x112a);
    assert_eq!(c.field_0x1c, 0x2255);
    assert_eq!(c.direction(), 3);
    assert!(c.bounded());
    assert_eq!(c.raw, c_raw);
    assert_eq!(raw_parsed.decoded_b_records(), vec![b]);
    assert_eq!(raw_parsed.decoded_c_records(), vec![c]);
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

    // Maximum dimensions overflow the grid byte size.
    let mut overflow = Vec::new();
    for value in [1u32, 0, 0, u32::MAX, u32::MAX] {
        overflow.extend_from_slice(&value.to_le_bytes());
    }
    assert!(matches!(
        PathfindTyy::parse(&overflow).unwrap_err(),
        PathfindError::SizeOverflow {
            file: "pathfind.tyy",
            ..
        }
    ));

    // Zero dimension is invalid.
    let mut zero = Vec::new();
    for value in [1u32, 0, 0, 0, 4] {
        zero.extend_from_slice(&value.to_le_bytes());
    }
    assert!(matches!(
        PathfindTyy::parse(&zero).unwrap_err(),
        PathfindError::InvalidHeader {
            file: "pathfind.tyy",
            ..
        }
    ));

    // Truncated b records: declared count 1 needs 10 record bytes.
    let full = tyy_blob(0, 1, 0, 1, 1);
    let err = PathfindTyy::parse(&full[..25]).unwrap_err();
    assert_eq!(
        err,
        PathfindError::TruncatedSection {
            file: "pathfind.tyy",
            section: "b records",
            needed: 20 + 10 + 8,
            available: 25
        }
    );

    // Truncated trailing grids: header says 2x1 (two 8-byte grids) but only
    // 4 grid bytes are present.
    let full = tyy_blob(0, 0, 0, 2, 1);
    let err = PathfindTyy::parse(&full[..24]).unwrap_err();
    assert_eq!(
        err,
        PathfindError::TruncatedGrid {
            file: "pathfind.tyy",
            width: 2,
            height: 1,
            needed: 20 + 8 + 8,
            available: 24
        }
    );

    // Trailing bytes are rejected by exact length validation.
    let mut trailing = tyy_blob(1, 0, 0, 1, 1);
    trailing.push(0);
    let expected = trailing.len() - 1;
    assert_eq!(
        PathfindTyy::parse(&trailing).unwrap_err(),
        PathfindError::UnexpectedLength {
            file: "pathfind.tyy",
            expected,
            actual: trailing.len()
        }
    );
}

#[test]
fn ai_pathfind_tyz_parses_complete_layout() {
    let neighbors = [1u16, 2];
    let weights = [100u32, 200];
    let table: Vec<u16> = (0..8).collect();
    let bytes = tyz_blob(3, 2, &neighbors, &weights, &table);
    assert_eq!(bytes.len(), 6 * 2 + 8 * 3);
    let parsed = PathfindTyz::parse(&bytes).unwrap();
    assert_eq!(parsed.first, 3);
    assert_eq!(parsed.second, 2);
    assert_eq!(parsed.node_count(), 3);
    assert_eq!(parsed.edge_count(), 2);
    assert_eq!(parsed.neighbors, neighbors);
    assert_eq!(parsed.weights, weights);
    assert_eq!(parsed.table, table);
    assert_eq!(parsed.total_len(), bytes.len());
    assert_eq!(parsed.edge(0), Some((1, 100)));
    assert_eq!(parsed.edge(1), Some((2, 200)));
    assert_eq!(parsed.edge(2), None);
    assert_eq!(parsed.edges(), vec![(1, 100), (2, 200)]);
    assert_eq!(parsed.table_entry(7), Some(7));
    assert_eq!(parsed.table_entry(8), None);
    assert_eq!(parsed.edge(0), Some((1, 100)));
    assert_eq!(parsed.edge(1), Some((2, 200)));
    assert_eq!(parsed.edge(2), None);
    assert_eq!(parsed.edges(), vec![(1, 100), (2, 200)]);
    assert_eq!(parsed.table_entry(7), Some(7));
    assert_eq!(parsed.table_entry(8), None);

    let short = [0u8; 7];
    assert_eq!(
        PathfindTyz::parse(&short).unwrap_err(),
        PathfindError::TruncatedHeader {
            file: "pathfind.tyz",
            needed: 8,
            available: 7
        }
    );

    let zero_nodes = tyz_blob(0, 0, &[], &[], &[]);
    assert!(matches!(
        PathfindTyz::parse(&zero_nodes).unwrap_err(),
        PathfindError::InvalidHeader {
            file: "pathfind.tyz",
            ..
        }
    ));

    let full = tyz_blob(2, 1, &[1], &[50], &[0, 0, 0, 0]);
    assert_eq!(
        PathfindTyz::parse(&full[..20]).unwrap_err(),
        PathfindError::TruncatedSection {
            file: "pathfind.tyz",
            section: "navigation tables",
            needed: 8 + 2 + 4 + 8,
            available: 20
        }
    );
    let mut trailing = full;
    trailing.push(0);
    let expected = trailing.len() - 1;
    assert_eq!(
        PathfindTyz::parse(&trailing).unwrap_err(),
        PathfindError::UnexpectedLength {
            file: "pathfind.tyz",
            expected,
            actual: trailing.len()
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

#[test]
fn surface_category_remap_matches_fun_10003cc0() {
    let expected = [9u8, 1, 2, 3, 4, 8, 5, 6, 7, 0];
    assert_eq!(AI_SURFACE_CATEGORY_REMAP, expected);
    for (raw, mapped) in expected.iter().copied().enumerate() {
        assert_eq!(remap_surface_category(raw as u8), mapped);
        assert_eq!(
            remap_surface_category(raw as u8),
            AI_SURFACE_CATEGORY_REMAP[raw]
        );
        assert_eq!(AI_SURFACE_RAW_CATEGORY[mapped as usize], raw as u8);
    }
    // Values >= 10 map to 0.
    assert_eq!(remap_surface_category(10), 0);
    assert_eq!(remap_surface_category(15), 0);
    assert_eq!(remap_surface_category(255), 0);

    // Parameters are clamped to at least 2 by the EXE loader (`0058f810`).
    let surface = AiSurface::new(5, 0, 1);
    assert_eq!(surface.category, 8);
    assert_eq!((surface.param_a, surface.param_b), (2, 2));
    assert_eq!(surface.raw_category(), 5);

    let stored = AiSurface::from_stored_category(8, 3, 4);
    assert_eq!(stored, AiSurface::new(5, 3, 4));
    assert_eq!(AiSurface::PASSABLE_FLAT.category, 0);
    assert_eq!(AiSurface::PASSABLE_FLAT.raw_category(), 9);
    assert_eq!(AiSurface::HARD_COLLISION_FLAT.category, 9);
    assert_eq!(AiSurface::HARD_COLLISION_FLAT.raw_category(), 0);
}

#[test]
fn fallback_grid_remaps_invis_and_hcoll_categories() {
    let hcoll = [0, 1, 1, 0]; // 2x2 row-major
    let invis = [
        [0, 9, 0, 0],
        [1, 5, 1, 9], // active override on (1,0), raw category 5 -> stored 8
        [0, 7, 0, 0],
        [1, 12, 1, 1], // active override on (1,1), raw >= 10 -> stored 0
    ];
    let grid = NavGrid::from_hcoll_invis(2, 2, &hcoll, Some(&invis)).unwrap();
    // Passive cells use the flat constants: passable raw 9 -> stored 0;
    // blocked raw 0 -> stored 9.
    assert_eq!(grid.surface_at(0, 0), Some(AiSurface::PASSABLE_FLAT));
    assert_eq!(grid.surface_at(0, 0).unwrap().category, 0);
    assert_eq!(grid.surface_at(0, 1), Some(AiSurface::HARD_COLLISION_FLAT));
    assert_eq!(grid.surface_at(0, 1).unwrap().category, 9);
    assert_eq!(grid.surface_at(1, 0), Some(AiSurface::new(5, 1, 9)));
    assert_eq!(grid.surface_at(1, 0).unwrap().category, 8);
    assert_eq!(
        grid.surface_at(1, 1),
        Some(AiSurface::from_stored_category(0, 1, 1))
    );
    assert!(grid.walkable(0, 0));
    assert!(!grid.walkable(1, 0));
    assert!(!grid.walkable(0, 1));
    assert!(grid.walkable(1, 1));
}

#[test]
fn path_search_window_clamps_to_grid_bounds() {
    let grid = open_grid(10, 8);
    let window = grid.path_search_window(GridCoord::new(1, 1), 3);
    assert_eq!(
        (window.min_x, window.min_y, window.max_x, window.max_y),
        (0, 0, 4, 4)
    );
    assert!(window.contains(GridCoord::new(0, 0)));
    assert!(window.contains(GridCoord::new(4, 4)));
    assert!(!window.contains(GridCoord::new(5, 4)));

    let far = grid.path_search_window(GridCoord::new(9, 7), 3);
    assert_eq!((far.min_x, far.min_y, far.max_x, far.max_y), (6, 4, 9, 7));
    let whole = grid.path_search_window(GridCoord::new(5, 4), 100);
    assert_eq!(
        (whole.min_x, whole.min_y, whole.max_x, whole.max_y),
        (0, 0, 9, 7)
    );

    // Windowed A* finds the route around the wall only when the gap is inside
    // the window; a window that excludes the gap returns Unreachable.
    let wall = NavGrid::from_walkable_fn(7, 5, |x, y| !(x == 3 && y != 4)).unwrap();
    let path = wall
        .find_path_astar_in_window(center(1, 1), center(5, 1), 10)
        .unwrap();
    assert_eq!(path.cells.len(), 11);
    let narrow = wall.path_search_window(GridCoord::new(5, 1), 1);
    assert!(!narrow.contains(GridCoord::new(1, 1)));
    assert!(
        wall.find_path_astar_in_window(center(1, 1), center(5, 1), 1)
            .is_err()
    );
}

#[test]
fn direct_segment_clear_and_find_direct_path_use_walkability() {
    let wall = NavGrid::from_walkable_fn(7, 5, |x, y| !(x == 3 && y != 4)).unwrap();
    assert!(!wall.direct_segment_clear(center(1, 1), center(5, 1)));
    assert!(
        wall.direct_segment_cells(center(1, 1), center(5, 1))
            .is_none()
    );
    // Route through the gap row is clear.
    assert!(wall.direct_segment_clear(center(1, 4), center(5, 4)));
    let cells = wall
        .direct_segment_cells(center(1, 4), center(5, 4))
        .unwrap();
    assert!(cells.contains(&GridCoord::new(3, 4)));

    use opensoulbringer::ai::PathProvider;
    let blocked_direct = wall.find_direct_path(center(1, 1), center(5, 1));
    assert!(blocked_direct.is_none());
    let clear_direct = wall.find_direct_path(center(1, 4), center(5, 4)).unwrap();
    assert_eq!(clear_direct.waypoints, vec![center(5, 4)]);
    assert_eq!(clear_direct.cells.first(), Some(&GridCoord::new(1, 4)));
    assert_eq!(clear_direct.cells.last(), Some(&GridCoord::new(5, 4)));

    // Engine stores the direct path waypoint without A* cell expansion when
    // the line is clear.
    let mut engine = AiEngine::new(AiConfig::default());
    engine.set_nav_grid(open_grid(10, 10));
    let a = spawn(&mut engine, "A", 1, center(1, 1));
    engine
        .push_controller(
            a,
            Controller::engage(EngageTarget::Point(center(6, 1)), 0.0, false),
        )
        .unwrap();
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => {
            let path = engage.movement.path().expect("direct path stored");
            assert_eq!(path.waypoints, vec![center(6, 1)]);
        }
        other => panic!("expected engage, got {other:?}"),
    }
}

#[test]
fn special_cell_pass_clears_flag_2000() {
    assert_eq!(clear_special_cell_flag(0x2000), 0);
    assert_eq!(clear_special_cell_flag(0x2000 | 0x10 | 0x800), 0x10 | 0x800);
    assert_eq!(clear_special_cell_flag(0x10), 0x10);
}
