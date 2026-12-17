use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::config::{
    CheckState, InstallFlavor, normalize_root, read_flags_reference, read_soul_opt_reference,
    validate_root,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-root-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, bytes).expect("write file");
}

const VALID_NWOBJ: &[u8] = b"1\r\ngem tiger1 tpalace 2 14069 29191 0 0 0 100\r\n";
const VALID_MAPS: &[u8] =
    b"ER\teriv\teast.map\tER_allis_hut_out\r\nTP\ttpalace\ttpal.map\tTP_TD\r\n";

fn make_root(base: &Path, name: &str) -> PathBuf {
    let root = base.join(name);
    fs::create_dir_all(&root).expect("create root");
    write(&root.join("data").join("nwobj.dat"), VALID_NWOBJ);
    write(&root.join("data").join("maps.dat"), VALID_MAPS);
    write(&root.join("data").join("script").join("setup.s"), b"");
    write(
        &root.join("data").join("script").join("eriv.s"),
        b"SETUP\nEND\n",
    );
    fs::create_dir_all(root.join("levels").join("eriv")).expect("create level");
    root
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, (u64, Vec<u8>)> {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<PathBuf, (u64, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            let relative = path.strip_prefix(base).unwrap().to_path_buf();
            let metadata = fs::metadata(&path).expect("metadata");
            if metadata.is_dir() {
                out.insert(
                    relative,
                    (
                        metadata
                            .modified()
                            .unwrap()
                            .duration_since(UNIX_EPOCH)
                            .unwrap()
                            .as_nanos() as u64,
                        vec![1],
                    ),
                );
                walk(&path, base, out);
            } else {
                out.insert(
                    relative,
                    (
                        metadata
                            .modified()
                            .unwrap()
                            .duration_since(UNIX_EPOCH)
                            .unwrap()
                            .as_nanos() as u64,
                        fs::read(&path).expect("read"),
                    ),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn check(report: &opensoulbringer::config::ValidationReport, name: &str) -> CheckState {
    report
        .required
        .iter()
        .find(|check| check.name == name)
        .unwrap_or_else(|| panic!("missing required check {name}"))
        .state
}

#[test]
fn valid_game_root_and_data_folder_normalize_equally() {
    let temp = TempDir::new("valid");
    let root = make_root(temp.path(), "Game");
    let report = validate_root(&root);
    assert!(report.is_valid(), "{:?}", report.blocking_lines());
    assert!(!report.blocking);
    assert_eq!(report.flavor, InstallFlavor::Retail);
    assert_eq!(check(&report, "data\\nwobj.dat"), CheckState::Ok);
    assert_eq!(check(&report, "data\\maps.dat"), CheckState::Ok);
    assert_eq!(check(&report, "data\\script\\*.s"), CheckState::Ok);
    assert_eq!(check(&report, "levels\\"), CheckState::Ok);
    assert!(
        report
            .required
            .iter()
            .all(|check| check.state == CheckState::Ok)
    );
    let resolved = report.resolved.as_ref().unwrap();
    assert_eq!(resolved.game_root, root);
    assert_eq!(resolved.data_dir, root.join("data"));
    assert!(resolved.game_root.is_absolute());

    // Passing the data folder resolves to the same game root.
    let data_report = validate_root(&root.join("data"));
    assert!(data_report.is_valid());
    let data_resolved = data_report.resolved.unwrap();
    assert_eq!(data_resolved.game_root, root);
    assert_eq!(data_resolved.data_dir, root.join("data"));

    let normalized = normalize_root(&root.join("data")).expect("normalize data dir");
    assert_eq!(normalized.game_root, root);
}

#[test]
fn case_variant_names_are_accepted() {
    let temp = TempDir::new("case");
    let root = temp.path().join("CASE_GAME");
    write(&root.join("DATA").join("NWOBJ.DAT"), VALID_NWOBJ);
    write(&root.join("DATA").join("MAPS.DAT"), VALID_MAPS);
    write(&root.join("DATA").join("SCRIPT").join("zero.s"), b"");
    fs::create_dir_all(root.join("LEVELS").join("eriv")).unwrap();
    let report = validate_root(&root);
    assert!(report.is_valid(), "{:?}", report.blocking_lines());
    let resolved = report.resolved.unwrap();
    assert_eq!(resolved.data_dir, root.join("DATA"));
}

#[test]
fn missing_or_invalid_required_checks_block_with_details() {
    let temp = TempDir::new("invalid");
    let root = make_root(temp.path(), "Broken");

    // Missing nwobj.dat.
    fs::remove_file(root.join("data").join("nwobj.dat")).unwrap();
    let report = validate_root(&root);
    assert!(report.blocking && !report.is_valid());
    assert_eq!(check(&report, "data\\nwobj.dat"), CheckState::Missing);
    assert!(
        report
            .blocking_lines()
            .iter()
            .any(|line| line.contains("nwobj.dat"))
    );

    // Zero-byte nwobj.dat.
    write(&root.join("data").join("nwobj.dat"), b"");
    assert_eq!(
        check(&validate_root(&root), "data\\nwobj.dat"),
        CheckState::Invalid
    );

    // Malformed nwobj.dat.
    write(&root.join("data").join("nwobj.dat"), b"1\nbad record\n");
    let report = validate_root(&root);
    assert_eq!(check(&report, "data\\nwobj.dat"), CheckState::Invalid);
    assert!(
        report
            .required
            .iter()
            .find(|check| check.name == "data\\nwobj.dat")
            .unwrap()
            .message
            .contains("line 2")
    );
    write(&root.join("data").join("nwobj.dat"), VALID_NWOBJ);

    // Missing and malformed maps.dat.
    fs::remove_file(root.join("data").join("maps.dat")).unwrap();
    assert_eq!(
        check(&validate_root(&root), "data\\maps.dat"),
        CheckState::Missing
    );
    write(&root.join("data").join("maps.dat"), b"only\tone\n");
    assert_eq!(
        check(&validate_root(&root), "data\\maps.dat"),
        CheckState::Invalid
    );
    write(&root.join("data").join("maps.dat"), VALID_MAPS);

    // Empty script directory / no .s files.
    fs::remove_file(root.join("data").join("script").join("setup.s")).unwrap();
    fs::remove_file(root.join("data").join("script").join("eriv.s")).unwrap();
    assert_eq!(
        check(&validate_root(&root), "data\\script\\*.s"),
        CheckState::Invalid
    );
    write(&root.join("data").join("script").join("empty.s"), b"");
    assert_eq!(
        check(&validate_root(&root), "data\\script\\*.s"),
        CheckState::Ok,
        "zero-byte script file is valid"
    );

    // Empty levels directory.
    fs::remove_dir(root.join("levels").join("eriv")).unwrap();
    assert_eq!(
        check(&validate_root(&root), "levels\\"),
        CheckState::Invalid
    );
    fs::create_dir_all(root.join("levels").join("eriv")).unwrap();
    assert!(validate_root(&root).is_valid());
}

#[test]
fn bad_input_shapes_report_errors_without_panicking() {
    let temp = TempDir::new("shapes");
    let missing = temp.path().join("does-not-exist");
    let report = validate_root(&missing);
    assert!(!report.is_valid());
    assert!(report.blocking);
    assert!(report.resolved.is_none());
    assert!(report.error.as_ref().unwrap().contains("does not exist"));
    assert!(report.flavor_evidence.is_empty());

    let file = temp.path().join("file.txt");
    write(&file, b"x");
    let report = validate_root(&file);
    assert!(!report.is_valid());
    assert!(report.error.as_ref().unwrap().contains("not a directory"));

    let empty = temp.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    let report = validate_root(&empty);
    assert!(!report.is_valid());
    assert!(report.resolved.is_none());
    assert!(report.error.as_ref().unwrap().contains("not a Soulbringer"));

    // Game root with data child but missing required files reports missing checks.
    let layout = temp.path().join("layout");
    fs::create_dir_all(layout.join("data")).unwrap();
    fs::create_dir_all(layout.join("levels")).unwrap();
    let report = validate_root(&layout);
    assert!(!report.is_valid());
    assert!(report.resolved.is_some());
    assert_eq!(check(&report, "data\\nwobj.dat"), CheckState::Missing);
    assert_eq!(check(&report, "data\\maps.dat"), CheckState::Missing);
    assert_eq!(check(&report, "data\\script\\*.s"), CheckState::Missing);
    assert_eq!(check(&report, "levels\\"), CheckState::Invalid);
}

#[test]
fn validation_never_modifies_the_game_root() {
    let temp = TempDir::new("readonly");
    let root = make_root(temp.path(), "Game");
    write(
        &root.join("flags.dat"),
        b"SFX=0\r\nMUSIC=1\r\nFRONTEND=1\r\n",
    );
    write(&root.join("data").join("intro.bik"), b"BIKh");
    fs::create_dir_all(root.join("data").join("save").join("save-1")).unwrap();
    write(&root.join("data").join("save").join("save.dat"), b"save");

    let before = snapshot_tree(&root);
    let started = std::time::Instant::now();
    let report = validate_root(&root);
    assert!(report.is_valid());
    let elapsed = started.elapsed();
    // Re-read after validation for duration comparison; mtimes must match exactly.
    let after = snapshot_tree(&root);
    assert_eq!(before, after, "validation modified files or mtimes");
    assert!(elapsed.as_secs() < 10);
    assert!(!root.join("config.toml").exists());
}

#[test]
fn flavor_detection_uses_file_markers_before_path_markers() {
    let temp = TempDir::new("flavor");
    let root = make_root(temp.path(), "Plain");
    assert_eq!(validate_root(&root).flavor, InstallFlavor::Retail);

    write(&root.join("goggame-1207658958.info"), b"gog");
    let report = validate_root(&root);
    assert_eq!(report.flavor, InstallFlavor::Gog);
    assert!(
        report
            .flavor_evidence
            .iter()
            .any(|line| line.contains("GOG files"))
    );

    write(&root.join("steam_api.dll"), b"steam");
    let report = validate_root(&root);
    assert_eq!(report.flavor, InstallFlavor::Unknown);
    assert!(
        report
            .flavor_evidence
            .iter()
            .any(|line| line.contains("Conflicting"))
    );

    fs::remove_file(root.join("goggame-1207658958.info")).unwrap();
    let report = validate_root(&root);
    assert_eq!(report.flavor, InstallFlavor::Steam);
    assert!(
        report
            .flavor_evidence
            .iter()
            .any(|line| line.contains("Steam files"))
    );

    // GOG-patched files count as GOG evidence and outrank a Steam library path.
    let steam_lib = temp
        .path()
        .join("SteamLibrary")
        .join("steamapps")
        .join("common")
        .join("Soulbringer");
    write(&steam_lib.join("data").join("nwobj.dat"), VALID_NWOBJ);
    write(&steam_lib.join("data").join("maps.dat"), VALID_MAPS);
    write(&steam_lib.join("data").join("script").join("eriv.s"), b"");
    fs::create_dir_all(steam_lib.join("levels").join("eriv")).unwrap();
    write(&steam_lib.join("patch.dll"), b"patch");
    write(&steam_lib.join("SoulbringeVCnoeax.exe"), b"exe");
    let report = validate_root(&steam_lib);
    assert!(report.is_valid());
    assert_eq!(report.flavor, InstallFlavor::Gog);
    assert!(
        report
            .flavor_evidence
            .iter()
            .any(|line| line.contains("GOG-patched"))
    );
    assert!(
        report
            .flavor_evidence
            .iter()
            .any(|line| line.contains("Steam library path"))
    );
}

#[test]
fn optional_checks_and_reference_reads_are_read_only() {
    let temp = TempDir::new("optional");
    let root = make_root(temp.path(), "Game");
    write(
        &root.join("flags.dat"),
        b"SFX=0\r\nMUSIC=1\r\nFRONTEND=1\r\n",
    );
    write(&root.join("data").join("lang.dat"), b"english e\r\n");
    fs::create_dir_all(root.join("data").join("lang").join("english")).unwrap();
    fs::create_dir_all(root.join("data").join("lang").join("french")).unwrap();
    write(&root.join("data").join("intro.bik"), b"");
    fs::write(root.join("data").join("soul.opt"), {
        let mut bytes = vec![0u8; 32];
        bytes[0x14..0x18].copy_from_slice(&75.0f32.to_le_bytes());
        bytes[0x18..0x1C].copy_from_slice(&100.0f32.to_le_bytes());
        bytes[0x1C..0x20].copy_from_slice(&75.0f32.to_le_bytes());
        bytes
    })
    .unwrap();
    fs::create_dir_all(root.join("data").join("save").join("save-1")).unwrap();
    fs::create_dir_all(root.join("data").join("wavs")).unwrap();

    let before = snapshot_tree(&root);
    let report = validate_root(&root);
    assert!(report.is_valid());
    let optional = |name: &str| {
        report
            .optional
            .iter()
            .find(|check| check.name == name)
            .unwrap_or_else(|| panic!("missing optional {name}"))
    };
    for name in [
        "flags.dat",
        "data\\lang.dat",
        "data\\lang\\",
        "data\\soul.opt",
        "data\\save\\",
        "data\\intro.bik",
        "data\\wavs\\",
    ] {
        assert_eq!(optional(name).state, CheckState::Ok, "{name}");
    }
    assert!(optional("flags.dat").message.contains("SFX=0"));
    assert!(optional("data\\lang\\").message.contains("english"));
    assert!(optional("data\\save\\").message.contains("save-1"));
    assert!(optional("data\\intro.bik").message.contains("0 bytes"));

    let flags = read_flags_reference(&root).expect("flags reference");
    assert_eq!(flags.sfx, 0);
    assert_eq!(flags.music, 1);
    assert_eq!(flags.frontend, 1);
    let soul = read_soul_opt_reference(&root).expect("soul.opt reference");
    assert_eq!(soul.music_percent, 75.0);
    assert_eq!(soul.sfx_percent, 100.0);
    assert_eq!(soul.voice_percent, 75.0);
    assert_eq!(soul.music_gain(), 0.75);
    assert_eq!(soul.sfx_gain(), 1.0);
    assert_eq!(soul.voice_gain(), 0.75);

    assert_eq!(before, snapshot_tree(&root));
}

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
