//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use opensoulbringer::config::{
    CheckState, InstallFlavor, normalize_root, read_flags_reference, read_soul_opt_reference,
    validate_root,
};

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_data_root_validates_and_detects_eriv_tpalace() {
    let Ok(value) = std::env::var("SOULBRINGER_GAME_DIR") else {
        eprintln!("SOULBRINGER_GAME_DIR is not set; skipping");
        return;
    };
    let root = PathBuf::from(value);
    let report = validate_root(&root);
    assert!(report.is_valid(), "{:?}", report.blocking_lines());
    let resolved = report.resolved.as_ref().expect("resolved");
    assert_eq!(resolved.game_root, root);
    assert!(
        report
            .flavor_evidence
            .iter()
            .any(|line| line.contains("Steam library path"))
            || !report.flavor_evidence.is_empty()
    );

    let maps_path = resolved.data_dir.join("maps.dat");
    let maps = opensoulbringer::world::MapsTable::parse_bytes(
        &maps_path,
        &fs::read(&maps_path).expect("read maps.dat"),
    )
    .expect("parse maps.dat");
    assert!(maps.resolve("eriv").is_some(), "eriv missing from maps.dat");
    assert!(
        maps.resolve("tpalace").is_some(),
        "tpalace missing from maps.dat"
    );

    let nwobj_path = resolved.data_dir.join("nwobj.dat");
    let nwobj = opensoulbringer::data::nwobj::parse_file(&nwobj_path).expect("parse nwobj.dat");
    assert!(
        !nwobj.objects_on_map("tpalace").is_empty(),
        "no tpalace placements"
    );
    assert!(nwobj.record_count() > 0);
}
