use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::save::{
    SaveDat, SaveError, SavePaths, backup_file_path, read_save_files, resolve_data_dir,
    write_save_files,
};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-save-original-{label}-{}-{nanos}",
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

fn dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read directory")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_hardened_load_resave_and_corrupt_copy() {
    let root = game_root();
    let data_dir = resolve_data_dir(&root);
    let original_paths = SavePaths::new(&root, -1);
    let original_dir = original_paths.slot_dir.clone();
    let original_names_before = dir_names(&original_dir);

    let original_main = fs::read(&original_paths.main).expect("read original s_main.sav");
    let original_script = fs::read(&original_paths.script).expect("read original s_script.sav");
    let original_ai = fs::read(&original_paths.ai).expect("read original s_ai.sav");
    let original_dat_path = data_dir.join("save.dat");
    let original_dat = fs::read(&original_dat_path).expect("read original save.dat");

    // Hardened loader validates references and structure.
    let bundle = read_save_files(&root, -1).expect("hardened read of shipped save-1");
    assert_eq!(bundle.slot, -1);
    assert_eq!(bundle.main.to_bytes().unwrap(), original_main);
    assert_eq!(bundle.script.to_bytes().unwrap(), original_script);
    assert_eq!(bundle.ai.to_bytes().unwrap(), original_ai);

    // Resave into a temporary copy with atomic writes and backups.
    let temp = TempDir::new("resave");
    let temp_root = temp.path();
    let temp_data = temp_root.join("data");
    let temp_slot = temp_data.join("save").join("save-1");
    fs::create_dir_all(&temp_slot).expect("create temp slot dir");
    fs::create_dir_all(temp_data.join("save").join("save-2")).expect("create temp slot -2");
    let temp_paths = SavePaths::new(temp_root, -1);
    assert_eq!(temp_paths.slot_dir, temp_slot);

    write_save_files(temp_root, &bundle).expect("first hardened resave");
    assert_eq!(fs::read(&temp_paths.main).unwrap(), original_main);
    assert_eq!(fs::read(&temp_paths.script).unwrap(), original_script);
    assert_eq!(fs::read(&temp_paths.ai).unwrap(), original_ai);
    assert!(!opensoulbringer::save::backup_directory(&temp_paths.main).exists());

    write_save_files(temp_root, &bundle).expect("second hardened resave");
    assert_eq!(fs::read(&temp_paths.main).unwrap(), original_main);
    assert_eq!(fs::read(&temp_paths.script).unwrap(), original_script);
    assert_eq!(fs::read(&temp_paths.ai).unwrap(), original_ai);
    assert_eq!(
        fs::read(backup_file_path(&temp_paths.main, 1)).unwrap(),
        original_main
    );
    assert_eq!(
        fs::read(backup_file_path(&temp_paths.script, 1)).unwrap(),
        original_script
    );
    assert_eq!(
        fs::read(backup_file_path(&temp_paths.ai, 1)).unwrap(),
        original_ai
    );

    // save.dat also round-trips and is backed up in the temp copy.
    let temp_dat_path = temp_data.join("save.dat");
    let dat = SaveDat::parse(&original_dat).expect("parse original save.dat");
    dat.write(&temp_dat_path).expect("write temp save.dat");
    assert_eq!(fs::read(&temp_dat_path).unwrap(), original_dat);
    dat.write(&temp_dat_path).expect("rewrite temp save.dat");
    assert_eq!(fs::read(&temp_dat_path).unwrap(), original_dat);
    assert_eq!(
        fs::read(backup_file_path(&temp_dat_path, 1)).unwrap(),
        original_dat
    );

    // A corrupt copy of the shipped save is rejected with a clear typed error.
    let corrupt_slot = temp_data.join("save").join("save-2");
    for (source, name) in [
        (&original_paths.main, "s_main.sav"),
        (&original_paths.script, "s_script.sav"),
        (&original_paths.ai, "s_ai.sav"),
    ] {
        fs::copy(source, corrupt_slot.join(name)).expect("copy corrupt fixture");
    }
    let mut corrupt_main = fs::read(corrupt_slot.join("s_main.sav")).unwrap();
    corrupt_main[0] = b'X';
    fs::write(corrupt_slot.join("s_main.sav"), &corrupt_main).unwrap();
    let error = read_save_files(temp_root, -2).expect_err("corrupt copy must fail");
    assert!(matches!(
        error,
        SaveError::BadMarker {
            file: "s_main.sav",
            ..
        }
    ));
    assert!(error.to_string().contains("s_main.sav"));

    // Original install files were never modified by any of the above.
    assert_eq!(fs::read(&original_paths.main).unwrap(), original_main);
    assert_eq!(fs::read(&original_paths.script).unwrap(), original_script);
    assert_eq!(fs::read(&original_paths.ai).unwrap(), original_ai);
    assert_eq!(fs::read(&original_dat_path).unwrap(), original_dat);
    assert_eq!(dir_names(&original_dir), original_names_before);
    assert!(!opensoulbringer::save::backup_directory(&original_paths.main).exists());
}
