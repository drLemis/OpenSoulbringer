use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use opensoulbringer::session::{GameSession, SessionConfig};
use serde_json::Value;

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer_replay_{label}_{}_{}",
            std::process::id(),
            unique
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.0.join(relative)
    }

    fn write(&self, relative: &str, text: &str) -> PathBuf {
        let path = self.path(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&path, text).expect("write temp file");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn run_replay(args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"));
    command.env_remove("SOULBRINGER_GAME_DIR");
    command.env_remove("OPENSOULBRINGER_CONFIG");
    command.arg("replay");
    for arg in args {
        command.arg(arg);
    }
    command.output().expect("run opensoulbringer replay")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn png_dimensions(path: &Path) -> (u32, u32) {
    let bytes = fs::read(path).expect("read png");
    assert!(bytes.len() >= 24, "short png");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    (width, height)
}

fn decode_png_rgba(path: &Path) -> (u32, u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::BufReader::new(
        fs::File::open(path).expect("open png"),
    ));
    let mut reader = decoder.read_info().expect("png header");
    let mut pixels = vec![0u8; reader.output_buffer_size().expect("png output size")];
    let info = reader.next_frame(&mut pixels).expect("png frame");
    pixels.truncate(info.buffer_size());
    (info.width, info.height, pixels)
}

fn count_non_black_pixels(pixels: &[u8]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        .count()
}

fn save_item_slots(checkpoint: &Value) -> usize {
    checkpoint["inventory"]["item_slots"]
        .as_u64()
        .expect("item_slots") as usize
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_replay_60_ticks_is_deterministic_with_frames_and_save() {
    let root = game_root();
    let temp = TempDir::new("eriv");
    let config = temp.write("config.toml", "schema_version = 1\n");
    let frames_a = temp.path("frames_a");
    let frames_b = temp.path("frames_b");
    let save_a = temp.path("save_exit");

    let root_str = root.to_string_lossy().into_owned();
    let config_str = config.to_string_lossy().into_owned();
    let frames_a_str = frames_a.to_string_lossy().into_owned();
    let frames_b_str = frames_b.to_string_lossy().into_owned();
    let save_a_str = save_a.to_string_lossy().into_owned();

    let args_a = [
        "--config",
        &config_str,
        "--data-root",
        &root_str,
        "--map",
        "eriv",
        "--seed",
        "7",
        "--ticks",
        "60",
        "--checkpoint-ticks",
        "1,30,60",
        "--frames-dir",
        &frames_a_str,
        "--save-on-exit",
        &save_a_str,
        "--quiet",
    ];
    let output_a = run_replay(&args_a);
    assert!(
        output_a.status.success(),
        "run A failed: {}",
        stderr(&output_a)
    );
    let args_b = [
        "--config",
        &config_str,
        "--data-root",
        &root_str,
        "--map",
        "eriv",
        "--seed",
        "7",
        "--ticks",
        "60",
        "--checkpoint-ticks",
        "1,30,60",
        "--frames-dir",
        &frames_b_str,
        "--quiet",
    ];
    let output_b = run_replay(&args_b);
    assert!(
        output_b.status.success(),
        "run B failed: {}",
        stderr(&output_b)
    );

    for tick in [1u64, 30, 60] {
        let checkpoint_a = frames_a.join(format!("checkpoint_{tick}.json"));
        let checkpoint_b = frames_b.join(format!("checkpoint_{tick}.json"));
        let frame_a = frames_a.join(format!("frame_{tick}.png"));
        let frame_b = frames_b.join(format!("frame_{tick}.png"));
        assert!(checkpoint_a.is_file(), "missing {}", checkpoint_a.display());
        assert!(frame_a.is_file(), "missing {}", frame_a.display());
        assert_eq!(png_dimensions(&frame_a), (640, 480));
        assert_eq!(png_dimensions(&frame_b), (640, 480));
        assert_eq!(
            fs::read(&checkpoint_a).expect("read checkpoint A"),
            fs::read(&checkpoint_b).expect("read checkpoint B"),
            "checkpoint tick {tick} must be byte-identical across runs"
        );
        assert_eq!(
            fs::read(&frame_a).expect("read frame A"),
            fs::read(&frame_b).expect("read frame B"),
            "frame tick {tick} must be byte-identical across runs"
        );
    }
    let checkpoint_60: Value = serde_json::from_str(
        &fs::read_to_string(frames_a.join("checkpoint_60.json")).expect("read checkpoint 60"),
    )
    .expect("checkpoint JSON");
    assert_eq!(checkpoint_60["map"], "eriv");
    assert_eq!(checkpoint_60["seed"], 7);
    assert_eq!(checkpoint_60["tick"], 60);
    assert!(
        checkpoint_60["entities"]["character_count"]
            .as_u64()
            .is_some_and(|count| count >= 4)
    );
    assert!(
        checkpoint_60["inventory"]["item_slots"]
            .as_u64()
            .is_some_and(|count| count >= 180)
    );
    assert!(checkpoint_60["flags"].is_object());
    assert!(
        checkpoint_60["persistent_snapshot_sha256"]
            .as_str()
            .is_some_and(|digest| digest.len() == 64)
    );

    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert!(
            save_a.join(file).is_file(),
            "missing save file {}",
            save_a.join(file).display()
        );
    }
    let mut reloaded =
        GameSession::new(SessionConfig::new(&root).with_seed(7)).expect("fresh session");
    reloaded.load_from_path(&save_a).expect("load saved replay");
    assert_eq!(reloaded.map().expect("map").entry().level, "eriv");
    assert!(reloaded.entities().character_count() >= 4);
    assert!(reloaded.entities().door_count() >= 4);
    assert_eq!(reloaded.items().len(), save_item_slots(&checkpoint_60));
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_slot_save_1_loads_in_replay() {
    let root = game_root();
    let temp = TempDir::new("save1");
    let config = temp.write("config.toml", "schema_version = 1\n");
    let frames = temp.path("frames");
    let root_str = root.to_string_lossy().into_owned();
    let config_str = config.to_string_lossy().into_owned();
    let frames_str = frames.to_string_lossy().into_owned();
    let args = [
        "--config",
        &config_str,
        "--data-root",
        &root_str,
        "--load",
        "save-1",
        "--seed",
        "0",
        "--ticks",
        "30",
        "--checkpoint-ticks",
        "1,30",
        "--frames-dir",
        &frames_str,
        "--quiet",
    ];
    let output = run_replay(&args);
    assert!(
        output.status.success(),
        "replay --load save-1 failed: {}",
        stderr(&output)
    );
    for tick in [1u64, 30] {
        assert!(frames.join(format!("checkpoint_{tick}.json")).is_file());
        assert_eq!(
            png_dimensions(&frames.join(format!("frame_{tick}.png"))),
            (640, 480)
        );
    }
    let checkpoint: Value = serde_json::from_str(
        &fs::read_to_string(frames.join("checkpoint_30.json")).expect("read checkpoint 30"),
    )
    .expect("checkpoint JSON");
    assert_eq!(checkpoint["map"], "eriv");
    assert_eq!(checkpoint["inventory"]["item_slots"], 199);
    assert!(
        checkpoint["entities"]["character_count"]
            .as_u64()
            .is_some_and(|count| count >= 4)
    );

    // Also exercise numeric slot `-1` (the same shipped save-1 directory).
    let frames_slot = temp.path("frames_slot");
    let frames_slot_str = frames_slot.to_string_lossy().into_owned();
    let args_slot = [
        "--config",
        &config_str,
        "--data-root",
        &root_str,
        "--load",
        "-1",
        "--ticks",
        "2",
        "--checkpoint-ticks",
        "2",
        "--checkpoint-dir",
        &frames_slot_str,
        "--quiet",
    ];
    let output = run_replay(&args_slot);
    assert!(
        output.status.success(),
        "replay --load -1 failed: {}",
        stderr(&output)
    );
    let checkpoint: Value = serde_json::from_str(
        &fs::read_to_string(frames_slot.join("checkpoint_2.json")).expect("read checkpoint 2"),
    )
    .expect("checkpoint JSON");
    assert_eq!(checkpoint["map"], "eriv");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_1_replay_uses_terrain_camera_and_is_deterministic() {
    let root = game_root();
    let temp = TempDir::new("save1_terrain");
    let config = temp.write("config.toml", "schema_version = 1\n");
    let frames_a = temp.path("frames_a");
    let frames_b = temp.path("frames_b");
    let frames_default_camera = temp.path("frames_default_camera");
    let root_str = root.to_string_lossy().into_owned();
    let config_str = config.to_string_lossy().into_owned();
    let frames_a_str = frames_a.to_string_lossy().into_owned();
    let frames_b_str = frames_b.to_string_lossy().into_owned();
    let frames_default_str = frames_default_camera.to_string_lossy().into_owned();

    // Default camera selection on `--load save-1` must use the save CAM and
    // render oblique terrain deterministically.
    for frames in [&frames_a_str, &frames_b_str] {
        let args = [
            "--config",
            &config_str,
            "--data-root",
            &root_str,
            "--load",
            "save-1",
            "--seed",
            "0",
            "--ticks",
            "1",
            "--checkpoint-ticks",
            "1",
            "--frames-dir",
            frames.as_str(),
            "--quiet",
        ];
        let output = run_replay(&args);
        assert!(
            output.status.success(),
            "terrain save-1 replay failed: {}",
            stderr(&output)
        );
    }
    let frame_a = frames_a.join("frame_1.png");
    let frame_b = frames_b.join("frame_1.png");
    assert_eq!(png_dimensions(&frame_a), (640, 480));
    let bytes_a = fs::read(&frame_a).expect("frame A");
    let bytes_b = fs::read(&frame_b).expect("frame B");
    assert_eq!(
        bytes_a, bytes_b,
        "terrain replay frames must be deterministic"
    );

    let (width, height, pixels) = decode_png_rgba(&frame_a);
    assert_eq!((width, height), (640, 480));
    let non_black = count_non_black_pixels(&pixels);
    assert!(
        non_black > 100_000,
        "save-1 terrain frame should cover the frame, non-black={non_black}"
    );

    // `--camera default` selects the verified new-level camera instead of the
    // save CAM, producing a visibly different terrain view.
    let args_default = [
        "--config",
        &config_str,
        "--data-root",
        &root_str,
        "--load",
        "save-1",
        "--seed",
        "0",
        "--ticks",
        "1",
        "--checkpoint-ticks",
        "1",
        "--frames-dir",
        &frames_default_str,
        "--camera",
        "default",
        "--quiet",
    ];
    let output = run_replay(&args_default);
    assert!(
        output.status.success(),
        "default-camera replay failed: {}",
        stderr(&output)
    );
    let frame_default = frames_default_camera.join("frame_1.png");
    assert_eq!(png_dimensions(&frame_default), (640, 480));
    assert_ne!(
        bytes_a,
        fs::read(&frame_default).expect("default camera frame"),
        "--camera default must differ from the save CAM terrain view"
    );
    let (_, _, default_pixels) = decode_png_rgba(&frame_default);
    assert!(count_non_black_pixels(&default_pixels) > 100_000);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_1_capture_camera_replay_is_deterministic() {
    let root = game_root();
    let temp = TempDir::new("save1_capture");
    let config = temp.write("config.toml", "schema_version = 1\n");
    let frames_a = temp.path("frames_a");
    let frames_b = temp.path("frames_b");
    let input = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("parity")
        .join("inputs")
        .join("eriv-arrival.txt");
    assert!(input.is_file(), "missing parity input {}", input.display());
    let root_str = root.to_string_lossy().into_owned();
    let config_str = config.to_string_lossy().into_owned();
    let input_str = input.to_string_lossy().into_owned();
    let frames_a_str = frames_a.to_string_lossy().into_owned();
    let frames_b_str = frames_b.to_string_lossy().into_owned();

    for frames in [&frames_a_str, &frames_b_str] {
        let args = [
            "--config",
            &config_str,
            "--data-root",
            &root_str,
            "--inputs",
            &input_str,
            "--load",
            "save-1",
            "--camera",
            "capture",
            "--seed",
            "0",
            "--ticks",
            "100",
            "--checkpoint-ticks",
            "100",
            "--frames-dir",
            frames.as_str(),
            "--quiet",
        ];
        let output = run_replay(&args);
        assert!(
            output.status.success(),
            "capture-camera replay failed: {}",
            stderr(&output)
        );
    }
    let frame_a = frames_a.join("frame_100.png");
    let frame_b = frames_b.join("frame_100.png");
    assert_eq!(png_dimensions(&frame_a), (640, 480));
    let bytes_a = fs::read(&frame_a).expect("capture frame A");
    assert_eq!(
        bytes_a,
        fs::read(&frame_b).expect("capture frame B"),
        "capture-camera replay frames must be deterministic"
    );
    let (width, height, pixels) = decode_png_rgba(&frame_a);
    assert_eq!((width, height), (640, 480));
    assert!(count_non_black_pixels(&pixels) > 100_000);
    let checkpoint: Value = serde_json::from_str(
        &fs::read_to_string(frames_a.join("checkpoint_100.json")).expect("read checkpoint 100"),
    )
    .expect("checkpoint JSON");
    assert_eq!(checkpoint["map"], "eriv");
    assert_eq!(checkpoint["tick"], 100);
}
