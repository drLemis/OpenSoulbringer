use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::audio::*;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-cutscene-ffmpeg-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, bytes).expect("write file");
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path).expect("metadata").permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).expect("set execute permission");
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) {}

#[test]
fn ffmpeg_discovery_prefers_valid_env_override_over_sibling() {
    let dir = TempDir::new("override-valid");
    let exe_dir = dir.path().join("dist");
    let exe_path = exe_dir.join("opensoulbringer.exe");
    let sibling = exe_dir.join(FFMPEG_SIBLING_FILE_NAME);
    let override_path = dir.path().join("tools").join("custom-ffmpeg.exe");
    write_file(&exe_path, b"exe placeholder");
    write_file(&sibling, b"sibling placeholder");
    write_file(&override_path, b"override placeholder");

    let resolved =
        resolve_ffmpeg_program_with(Some(override_path.as_os_str()), Some(&exe_path), |path| {
            path.is_file()
        })
        .expect("valid override resolves");

    assert_eq!(resolved.source(), FfmpegProgramSource::EnvironmentOverride);
    assert_eq!(resolved.program(), override_path.as_os_str());
    assert_eq!(
        resolved.describe(),
        format!("{} (environment_override)", override_path.display())
    );

    // Surrounding whitespace and double quotes around an explicit path are ignored.
    let quoted = OsString::from(format!("  \"{}\"  ", override_path.display()));
    let resolved =
        resolve_ffmpeg_program_with(Some(&quoted), Some(&exe_path), |path| path.is_file())
            .expect("quoted override resolves");
    assert_eq!(resolved.source(), FfmpegProgramSource::EnvironmentOverride);
    assert_eq!(resolved.program(), override_path.as_os_str());

    let program = resolved.into_program();
    assert_eq!(program, override_path.as_os_str());
}

#[test]
fn ffmpeg_discovery_invalid_env_override_reports_clear_error() {
    let dir = TempDir::new("override-invalid");
    let exe_dir = dir.path().join("dist");
    let exe_path = exe_dir.join("opensoulbringer.exe");
    let sibling = exe_dir.join(FFMPEG_SIBLING_FILE_NAME);
    write_file(&sibling, b"sibling placeholder");

    let missing = dir.path().join("no-such-ffmpeg.exe");
    let error = resolve_ffmpeg_program_with(Some(missing.as_os_str()), Some(&exe_path), |path| {
        path.is_file()
    })
    .expect_err("missing override must not fall through to sibling or PATH");
    assert_eq!(error.variable, FFMPEG_OVERRIDE_ENV);
    assert_eq!(error.path, missing);
    let message = error.to_string();
    assert!(
        message.contains("OPENSOULBRINGER_FFMPEG"),
        "message: {message}"
    );
    assert!(
        message.contains(&missing.display().to_string()),
        "message: {message}"
    );
    assert!(message.contains("executable file"), "message: {message}");

    // A directory named by the variable is not an executable file.
    let directory = dir.path().join("ffmpeg-dir");
    fs::create_dir_all(&directory).expect("create directory");
    let error = resolve_ffmpeg_program_with(Some(directory.as_os_str()), Some(&exe_path), |path| {
        path.is_file()
    })
    .expect_err("directory override must fail");
    assert_eq!(error.path, directory);
}

#[test]
fn ffmpeg_discovery_empty_env_uses_sibling_beside_running_executable() {
    let dir = TempDir::new("sibling");
    let exe_dir = dir.path().join("dist");
    let exe_path = exe_dir.join("opensoulbringer.exe");
    let sibling = exe_dir.join(FFMPEG_SIBLING_FILE_NAME);
    write_file(&exe_path, b"exe placeholder");
    write_file(&sibling, b"sibling placeholder");

    let inputs: [Option<&OsStr>; 4] = [
        None,
        Some(OsStr::new("")),
        Some(OsStr::new("   ")),
        Some(OsStr::new("\"\"")),
    ];
    for env_override in inputs {
        let resolved =
            resolve_ffmpeg_program_with(env_override, Some(&exe_path), |path| path.is_file())
                .expect("sibling resolves");
        assert_eq!(resolved.source(), FfmpegProgramSource::SiblingExecutable);
        assert_eq!(resolved.program(), sibling.as_os_str());
    }
}

#[test]
fn ffmpeg_discovery_falls_back_to_path_when_no_override_or_sibling_exists() {
    let dir = TempDir::new("path-fallback");
    let exe_dir = dir.path().join("dist");
    let exe_path = exe_dir.join("opensoulbringer.exe");
    write_file(&exe_path, b"exe placeholder");

    let resolved = resolve_ffmpeg_program_with(None, Some(&exe_path), |path| path.is_file())
        .expect("fallback");
    assert_eq!(resolved.source(), FfmpegProgramSource::PathLookup);
    assert_eq!(resolved.program(), OsStr::new(FFMPEG_PATH_PROGRAM));
    assert_eq!(resolved.program(), OsStr::new("ffmpeg"));
    assert_eq!(resolved.describe(), "ffmpeg (path_lookup)");

    // No running executable path also uses the PATH fallback.
    let resolved =
        resolve_ffmpeg_program_with(None, None, |path| path.is_file()).expect("fallback no exe");
    assert_eq!(resolved.source(), FfmpegProgramSource::PathLookup);
    assert_eq!(resolved.program(), OsStr::new("ffmpeg"));

    // A directory named ffmpeg.exe beside the executable is not a sibling binary.
    fs::create_dir_all(exe_dir.join(FFMPEG_SIBLING_FILE_NAME)).expect("create sibling dir");
    let resolved = resolve_ffmpeg_program_with(None, Some(&exe_path), |path| path.is_file())
        .expect("fallback");
    assert_eq!(resolved.source(), FfmpegProgramSource::PathLookup);
}

#[test]
fn ffmpeg_discovery_real_executable_predicate_checks_file_and_permissions() {
    let dir = TempDir::new("real-predicate");
    let override_path = dir.path().join("real-ffmpeg.exe");
    write_file(&override_path, b"placeholder");
    make_executable(&override_path);

    let resolved = resolve_ffmpeg_program_with(
        Some(override_path.as_os_str()),
        Some(dir.path().join("opensoulbringer.exe").as_path()),
        is_executable_file,
    )
    .expect("real executable file resolves");
    assert_eq!(resolved.source(), FfmpegProgramSource::EnvironmentOverride);
    assert_eq!(resolved.program(), override_path.as_os_str());

    let directory = dir.path().join("not-a-file");
    fs::create_dir_all(&directory).expect("create directory");
    let error = resolve_ffmpeg_program_with(Some(directory.as_os_str()), None, is_executable_file)
        .expect_err("directory is not executable");
    assert_eq!(error.path, directory);
}

#[test]
#[ignore = "requires SOULBRINGER_GAME_DIR pointing at the original game root and ffmpeg"]
fn ffmpeg_discovery_real_intro_video_decodes_through_resolved_program() {
    let Some(root) = std::env::var_os("SOULBRINGER_GAME_DIR").map(PathBuf::from) else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    let intro_path = if root.join("data").join("intro.bik").is_file() {
        root.join("data").join("intro.bik")
    } else {
        root.join("intro.bik")
    };
    assert!(
        intro_path.is_file(),
        "intro.bik not found under {}",
        root.display()
    );

    let mut player = CutscenePlayer::open_intro(&intro_path).expect("open intro player");
    let metadata = player.metadata();
    assert_eq!((metadata.width, metadata.height), (320, 240));
    assert_eq!(metadata.frame_count, 2461);

    let events = player.tick(0);
    assert!(matches!(events[0], CutsceneEvent::Started { .. }));
    assert_eq!(
        events[1],
        CutsceneEvent::FramePresented {
            index: 0,
            timestamp_ms: 0
        }
    );
    assert_eq!(
        player.current_frame_rgba().map(<[u8]>::len),
        Some(320 * 240 * 4)
    );
    let events = player.tick(40);
    assert_eq!(
        events,
        vec![CutsceneEvent::FramePresented {
            index: 1,
            timestamp_ms: 40
        }]
    );
    let skipped = player.skip();
    assert!(skipped.contains(&CutsceneEvent::Skipped));
    assert!(player.is_done());
}
