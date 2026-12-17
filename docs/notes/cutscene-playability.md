# Cutscene Playability (Intro Video Decoding)

Status: implemented, 2026-12-17. Supports issue #56 and
`docs/notes/playable-preview-plan.md`.

The windowed intro cutscene (`data\intro.bik`) plays through
`FfmpegVideoSource` and the engine-owned `CutscenePlayer`. FFmpeg video and
audio adapters now resolve the FFmpeg executable deterministically instead of
always assuming `ffmpeg` is on `PATH`.

## Executable discovery order

`resolve_ffmpeg_program` in `src/audio/cutscene.rs` checks these rules in
order:

1. `OPENSOULBRINGER_FFMPEG` when non-empty after trimming whitespace and
   optional surrounding double quotes. The value must point to an existing
   executable file. A missing or non-executable path returns a clear error
   naming the variable and path. It does not fall through to the next rules.
2. `ffmpeg.exe` beside the running executable
   (`opensoulbringer.exe` in the preview distribution). On non-Windows systems
   the sibling name is `ffmpeg`.
3. `ffmpeg` on `PATH`, which is the previous behavior.

Only `OPENSOULBRINGER_FFMPEG` is read. The codebase does not use a legacy
`FFMPEG` environment variable.

Both `FfmpegVideoSource::open` and `FfmpegAudioSource::open` use this resolver.
`CutscenePlayer::open_intro` and `AudioEngine::open_cutscene` route through
`FfmpegVideoSource::open`, so the windowed intro uses the same order.
`open_with_program` remains available for tests and explicit callers.

The adapters start the resolved executable with `std::process::Command::new`
and the existing argument lists. No shell is used. Frame decoding, timing,
checksums, and replay behavior are unchanged.

## Environment variable usage

PowerShell:

```powershell
$env:OPENSOULBRINGER_FFMPEG = 'C:\tools\ffmpeg\bin\ffmpeg.exe'
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer'
```

cmd.exe:

```bat
set OPENSOULBRINGER_FFMPEG=C:\tools\ffmpeg\bin\ffmpeg.exe
opensoulbringer.exe play --data-root C:\path\to\Soulbringer
```

Behavior when the variable is set:

- Valid executable file: use that file.
- Missing path or non-executable file: opening the intro fails with a clear
  error, and the window prints
  `warning: cannot start intro cutscene, continuing to main menu: ...`.
  The game continues to the main menu without the intro.
- Empty or whitespace-only value: ignore the variable and continue with the
  sibling rule and then `PATH`.

When no override exists and no sibling executable is present, discovery
returns `ffmpeg` for `PATH` lookup. If `ffmpeg` is also absent from `PATH`, the
existing lazy decode failure still emits a warning and continues to the main
menu.

## Placing `ffmpeg.exe` beside the preview executable

The repository and distribution zip do not include an FFmpeg binary. Check the
FFmpeg license for the build you supply, and do not commit a binary to this
repository.

For a preview zip that already contains `opensoulbringer.exe` and
`opensoulbringer-launcher.exe`:

1. Extract the zip to a writable folder.
2. Copy your `ffmpeg.exe` into that same folder, beside
   `opensoulbringer.exe` and `opensoulbringer-launcher.exe`.
3. Start the launcher or run `opensoulbringer.exe play` from that folder.

`std::env::current_exe()` then resolves the sibling `ffmpeg.exe`, so
`PATH` and `OPENSOULBRINGER_FFMPEG` are not required.

`scripts/build_dist.ps1` currently accepts only an explicit list of files and
writes that list into `SHA256SUMS.txt`. If FFmpeg should be bundled into an
automated preview zip, the distribution owner must update that script and its
allowlist/checksum handling separately. This change does not modify the
packaging script.

## Known limitations

- **Intro audio is not wired into the app cutscene path.** `FfmpegAudioSource`
  can decode the Bink audio track to 44.1 kHz stereo signed 16-bit PCM, and
  tests cover it. However, `AudioRuntime::start_intro` and
  `AudioEngine::open_cutscene` open only the video `CutscenePlayer`; no caller
  in `src/app/**` starts `FfmpegAudioSource` or mixes its PCM with the audio
  backend. The windowed intro therefore shows video only. Intro audio playback
  and audio/video sync remain open work, as noted in the release README.
- **Missing FFmpeg still skips the intro.** If discovery finds no override and
  no sibling `ffmpeg.exe`, and `ffmpeg` is absent from `PATH`, the intro is
  skipped with a warning. Place `ffmpeg.exe` beside `opensoulbringer.exe` or set
  `OPENSOULBRINGER_FFMPEG` to watch the intro.

## Tests and results

New test file: `tests/cutscene_ffmpeg_discovery.rs`.

It covers the pure resolver with injected environment value, running
executable path, and file predicate:

- valid `OPENSOULBRINGER_FFMPEG` override wins over a sibling executable;
  surrounding whitespace and double quotes are ignored
- missing override path and directory override return a clear error naming
  `OPENSOULBRINGER_FFMPEG` and the path, without falling through
- empty, whitespace-only, and empty-quoted override values are ignored and the
  sibling executable beside the running executable is used
- absent override and sibling directory fall back to `ffmpeg` on `PATH`
- real executable predicate accepts a file and rejects a directory
- ignored real-data test decodes the intro video through
  `CutscenePlayer::open_intro` using the resolved program

Commands run on Windows, 2026-12-17:

| Command | Result |
|---|---|
| `cargo test --test cutscene_ffmpeg_discovery` | 5 passed, 0 failed, 1 ignored |
| `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer` with `cargo test --test cutscene_ffmpeg_discovery ffmpeg_discovery_real_intro_video_decodes_through_resolved_program -- --ignored --nocapture` | 1 passed, 0 failed; decoded real `intro.bik` metadata (320x240, 2461 frames), frames 0 and 1, then skipped cleanly |
| `cargo test --test audio_cutscene --test audio_ffmpeg --test audio_backend --test cutscene_ffmpeg_discovery` | `audio_backend` 6 passed / 1 ignored; `audio_cutscene` 8 passed; `audio_ffmpeg` 5 passed; `cutscene_ffmpeg_discovery` 5 passed / 1 ignored |
| `cargo test --lib audio` | 14 passed, 0 failed (165 filtered out) |

No original game files were modified during verification. `intro.bik` was
opened read-only by the FFmpeg child process.
