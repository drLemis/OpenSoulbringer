# Audio Backend and FFmpeg Cutscene Decode — Phase 6 P6.5

Status: P6.5 backend and FFmpeg decode implementation complete for the audio module. Default tests, replay, and headless sessions still use `NullSoundBackend`. Real audio is opt-in only. The original game was not launched, and no game file was modified.

## 1. Files

| Path | Purpose |
| --- | --- |
| `src/audio/mixer.rs` | Pure 32 kHz stereo PCM16 mixer. Resampling, 64 SFX slots, music and voice streams, loop wrap, linear fade, bus gains, pause, soft clip. No device dependency. |
| `src/audio/winmm.rs` | Raw FFI `winmm` backend, `waveOutOpen`/`PrepareHeader`/`Write`/`Reset`/`UnprepareHeader`/`Close`, background mixing thread, device error handling, `SelectedSoundBackend` fallback wrapper. |
| `src/audio/cutscene.rs` | Existing `CutscenePlayer` plus completed FFmpeg video/audio decode, stderr capture, exit-error reporting, raw RGBA frame helper, and present-ready frame accessors. |
| `src/audio/events.rs` | `SoundBackend` gained default `reset`, `set_assets`, and `set_voice_language` hooks. Existing backends stay source-compatible. |
| `src/audio/engine.rs` | Opt-in `AudioEngine::with_real_backend` and `AudioEngine::with_real_or_null_backend`. Asset and language notifications to the backend. Cutscene RGBA accessor. |
| `tests/audio_backend.rs` | Synthetic mixer, backend fallback, trait lifecycle tests, and one ignored manual device smoke test. |
| `tests/audio_ffmpeg.rs` | Raw RGBA stream conversion, present-ready cutscene API, missing executable errors, unexpected exit errors, and tiny synthetic Bink decode through FFmpeg. |
| `tests/audio_real_data.rs` | Ignored original-data tests. New test decodes real `intro.bik` frames and audio, saves PNG samples, and verifies the PNG files. |

No crate was added. The backend uses `std`, raw `#[link(name = "winmm")]` FFI, and the existing FFmpeg command-line tool.

## 2. Real Windows Sound Backend

### 2.1 Output format and thread model

- Output format is 32000 Hz, 16-bit, stereo. This matches the original engine format from `FUN_0069a730` in `ghidra/notes/audio-bink.md`.
- `WinmmSoundBackend::open` opens `WAVE_MAPPER` with `waveOutOpen` and `CALLBACK_NULL` before it returns. Device failure returns `AudioError` with the `MMRESULT` code and a readable name.
- A background thread named `opensoulbringer-winmm` fills 4 output buffers of 20 ms each (640 stereo frames). It queues them with `waveOutWrite` and refills any buffer after `WHDR_DONE`. This uses multi-buffer double buffering with 80 ms of queued audio.
- On shutdown, the backend sets the stop flag, joins the thread, calls `waveOutReset`, unprepares prepared headers, and closes the device with `waveOutClose`.
- `Drop` calls `close()`. A failed thread spawn returns an error. Drop is safe to call more than once.
- `WaveHdr` memory stays at a stable address because each header lives in a `Box` inside a fixed `Vec` that never resizes. Sample buffers also stay fixed size.
- `winmm.rs` also provides a non-Windows stub that returns a clear unsupported error, so `SelectedSoundBackend` fallback stays portable.

### 2.2 Mixer behavior

- `PcmClip` stores interleaved stereo `i16` samples at 32000 Hz. `from_wav` and `from_interleaved` resample mono or stereo PCM16 with linear interpolation and duplicate mono to both channels.
- `Mixer` tracks 64 SFX slots, one music stream, and one voice stream. SFX one-shots finish at clip end. Looping SFX, music, and voice wrap with modulo at clip length.
- `Mixer::fade_sfx` fades the current factor to 0. `Mixer::fade_music` fades from the supplied start gain to the target gain. A zero-duration fade completes immediately.
- Bus gains apply as `master * sfx`, `master * music`, and `master * voice`. Master `0` mutes output exactly and keeps timelines running. `set_paused(true)` freezes positions and writes silence.
- `soft_clip_sample` is identity within `[-0.85, 0.85]`. Above the knee it uses a smooth `tanh` curve that approaches `±1`. `normalize_to_i16` converts and clamps to `i16`.
- `Mixer::mix_into` returns the number of stereo frames written. It accepts any even output length and ignores a trailing odd sample.

### 2.3 Engine volume adapter

The engine sends effective request volumes that already include bus and master gains. Example: `SfxStartRequest::volume` equals `percent * 0.01 * wavs.dat_volume * sfx * master`. The mixer applies live bus gains itself, so the backend converts the request back to a per-voice base gain by dividing by the current bus and master factor. This keeps live slider changes exact and avoids double scaling. If the bus is muted at request time, the backend falls back to the un-scaled percent (SFX) or unity (music/voice) so a later unmute still produces sound.

The engine notifies the backend of assets through `SoundBackend::set_assets` and of the voice language through `set_voice_language`. The backend resolves SFX, music, and voice paths with the same `AudioAssets` rules as the engine. It caches up to 64 small SFX/voice clips and loads music directly per track.

### 2.4 Opt-in selection and fallback

Default behavior is unchanged:

```rust
let engine = AudioEngine::new(config); // AudioEngine<NullSoundBackend>
```

Real backend constructors live in `src/audio/engine.rs`:

```rust
// Returns Err with a clear device error when waveOutOpen fails.
let engine = AudioEngine::with_real_backend(config)?;
// Always succeeds. Uses the real backend or a null fallback.
let engine = AudioEngine::with_real_or_null_backend(config);
assert!(engine.backend().is_real() || engine.backend().fallback_error().is_some());
```

`AudioEngine::with_real_backend` returns `AudioResult<AudioEngine<WinmmSoundBackend>>`. `AudioEngine::with_real_or_null_backend` returns `AudioEngine<SelectedSoundBackend>`. `SelectedSoundBackend` forwards all `SoundBackend` calls. In fallback mode it forwards to `NullSoundBackend`, so `engine.backend().null_events()` records the full call log and `fallback_error()` keeps the device error. Tests can build this fallback without a device through `SelectedSoundBackend::from_backend_result(Err(error))` or `SelectedSoundBackend::fallback(error)`.

`AudioEngine::with_real_or_null_backend` calls `set_volumes` with the initial config volumes before the engine starts. This seeds the mixer gains without changing `AudioEngine::with_backend` or `NullSoundBackend` call logs.

### 2.5 Enabling real audio in the game (app wiring still pending)

The P6.5 task scope excluded `src/app/**` and `src/session/**`. The windowed `AudioRuntime` in `src/app/common.rs` still uses `AudioEngine<NullSoundBackend>`. To enable real audio later:

1. Change the `AudioRuntime::engine` type to `AudioEngine<SelectedSoundBackend>` or add a second field with that type.
2. In `AudioRuntime::new`, replace `AudioEngine::new(config)` with `AudioEngine::with_real_or_null_backend(config)`.
3. Log `engine.backend().fallback_error()` once when `!engine.backend().is_real()`. Do not block play on device failure.
4. Keep `engine.set_assets(...)`, `apply_wav_table`, and `load_voice_language` calls. They already forward to the backend.
5. Keep volume updates through `engine.set_volumes(...)`. The mixer applies live bus and master gains, including the focus-loss master mute.
6. Call `engine.backend_mut().set_paused(...)` or `close()` on shutdown if the app wants explicit device control. Drop also closes the device.
7. Keep replay and headless session audio on `AudioEngine<NullSoundBackend>`. Replay state and snapshots do not need a device.

The `AudioEngine::<NullSoundBackend>::with_real_or_null_backend` path is not called by any test or replay path today. Default tests never open a `waveOut` device.

## 3. FFmpeg Cutscene Pipeline

### 3.1 Video decode

`FfmpegVideoSource` starts one long-lived child process on the first frame request:

```text
ffmpeg -v error -nostdin -i <path> -map 0:v:0 -an -f rawvideo -pix_fmt rgba pipe:1
```

- FFmpeg writes raw RGBA8 frames of `width * height * 4` bytes (307200 bytes for `intro.bik` 320x240) to stdout.
- `next_frame` reads exactly `width * height * 4` bytes. Short reads loop until the frame is full. `rgba_frame_from_raw` validates the byte count and assigns the Bink timestamp (`index * 1000 * fps_den / fps_num`, rounded).
- Stdin is null. Stderr is piped. The arguments include `-nostdin` and `-v error`.
- If stdout closes before the next expected frame, `next_frame` waits for the child, collects the exit code and stderr, and returns a clear `DataError`. It does not report a clean EOF.
- If the stream ends mid-frame, `next_frame` kills the child, collects stderr, and returns a truncated-frame error.
- Missing executable spawn errors name the program and the spawn error. `open` is lazy, so metadata still opens when FFmpeg is absent. The first frame request reports the error.
- `seek(frame_index)` validates range, kills and restarts the pipe, and skips frames from 0 by decoding and discarding them. `frame_at(frame_index)` seeks and returns that frame. `intro.bik` has one keyframe and 2461 frames, so sequential decode is fast: frame 600 decoded in under one second locally.
- `Drop` kills and waits for the child process. `close` also runs when `next_frame` hits an error.
- `read_rgba_frame` is a public helper that reads raw RGBA frames from any `Read`. Tests use it with a synthetic raw stream and `Cursor`.
- `rgba_frame_from_raw` is a public helper that converts a raw frame buffer to `VideoFrame` with index and timestamp validation.

### 3.2 Present-ready cutscene API

The window loop can read the current frame without touching private state:

- `CutscenePlayer::current_frame()` returns `Option<&VideoFrame>`.
- `CutscenePlayer::current_frame_rgba()` returns `Option<&[u8]>` with tightly packed RGBA8 pixels.
- `CutscenePlayer::current_frame_rgba_indexed()` returns `Option<(u32, &[u8])>` with the frame index.
- `AudioEngine::current_cutscene_rgba()` returns the same RGBA slice through the engine-owned cutscene player.
- `CutscenePlayer::tick(dt_ms)` emits `FramePresented` for each due frame and advances multiple frames when a large tick spans them. At duration end it emits `Finished { reason: Eof }` and clears the frame.
- `CutscenePlayer::skip()` or `handle_input(true)` emits `Skipped` and `Finished { reason: Skipped }`, clears the frame, and stops later ticks.

How to wire later in the window loop:

1. Check `should_play_intro(&flags, intro_played)` before the main loop.
2. Call `engine.open_cutscene(&intro_path)` or `CutscenePlayer::open_intro_from_root(game_root)`.
3. Each frame, pass elapsed milliseconds to `engine.advance(dt_ms)` from the audio timeline. Read `engine.current_cutscene_rgba()` and upload it to a 320x240 texture. Present it top-left or centered as decided by the window layer.
4. On any key or mouse press, call `engine.skip_cutscene()`.
5. On `Finished` or `Error`, set `intro_played = true` and return to play. Drop the cutscene to kill any decoder child.
6. When `FRONTEND=0`, do not open `intro.bik`.

### 3.3 Audio decode

`FfmpegAudioSource` uses the same pattern with this command:

```text
ffmpeg -v error -nostdin -i <path> -map 0:a:0 -vn -f s16le -acodec pcm_s16le -ac 2 -ar 44100 pipe:1
```

- `read_samples(max_frames)` returns up to `max_frames` interleaved `i16` stereo frames. EOF with exit code 0 returns an empty vector.
- Stderr is piped. A non-zero exit at EOF or a read failure returns a `DataError` with the exit code and stderr text.
- The real `intro.bik` audio track decoded to 4,343,040 frames at 44.1 kHz stereo (about 98.48 s).
- Cutscene audio is not mixed into the engine timeline yet. The standalone `FfmpegAudioSource` is ready for a future cutscene audio feeder.

## 4. Tests and Results

### 4.1 Synthetic tests

Run:

```text
cargo test audio
```

Covered behavior:

- Mixer: resampling, mono to stereo, loop wrap, one-shot finish, SFX fade, music fade, pause, mute, bus and master gains, soft clip, invalid slots, empty clips.
- Backend fallback: `SelectedSoundBackend` fallback records the device error and forwards the full engine lifecycle to `NullSoundBackend`. Default `AudioEngine::new` still records only `NullSoundBackend` events.
- FFmpeg error paths: missing executable by injected program name and missing program path, out-of-range seek, non-zero child exit with status and stderr.
- FFmpeg decode: tiny synthetic Bink frames through the real `ffmpeg` process when FFmpeg is on PATH; raw RGBA stream conversion through `read_rgba_frame` and `rgba_frame_from_raw`; cutscene player presentation and engine RGBA access.

### 4.2 Ignored real-data tests

Run:

```text
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
cargo test --test audio_real_data -- --ignored --nocapture
```

Result: 4 passed, 0 failed.

The new real-data test checks:

- `intro.bik` metadata: 320x240, 25 fps, 2461 frames, 98,440 ms.
- Frame 0 through `CutscenePlayer`, frame 1 via `tick(40)`, skip clears the frame.
- Frame 600 through `FfmpegVideoSource::frame_at`, frame 601 through the same pipe, timestamps 24,000 ms and 24,040 ms.
- Each sampled frame has 307,200 RGBA bytes, more than 64 unique colors, more than 10 percent non-black pixels, and opaque alpha.
- Saved PNG samples: `captures/audio/intro_frame_0000.png` and `captures/audio/intro_frame_0600.png`. `captures/` is gitignored. Each PNG was decoded back and compared byte for byte with the frame buffer at 320x240 RGBA.
- Full audio decode: 44.1 kHz stereo PCM16, non-silent first chunk, 4,343,040 total frames.

### 4.3 Manual device smoke

An ignored test opens a real `waveOut` device, plays a quiet 100 ms 220 Hz tone for 150 ms, pauses and resumes, resets, and drops the engine:

```text
cargo test --test audio_backend audio_winmm_real_device_manual_smoke -- --ignored --nocapture
```

Result: passed. The backend opened the default mapper, the mixing thread queued 10 buffers with `waveOutWrite`, and shutdown joined the thread and closed the device without error. No subjective audible check was recorded. No device state was changed because the backend only opens and closes the shared default mapper.

### 4.4 Full regression

The final run of `cargo test audio`, the ignored real-data tests, and `cargo test --lib --tests` is recorded in `docs/notes/audio-implementation.md`.

## 5. Remaining Gaps

- App and session wiring for the real backend: `src/app/common.rs` still stores `AudioEngine<NullSoundBackend>`. The type and constructor change is small, but it was outside the P6.5 file scope.
- Windowed cutscene presentation: the window layer does not draw `current_cutscene_rgba()` frames or handle intro skip input yet. The present-ready API and RGBA source exist.
- Cutscene audio sync: Bink audio decodes through `FfmpegAudioSource`, but the engine does not mix it with video timeline frames. `intro.bik` audio needs a feeder into `WinmmSoundBackend` or a cutscene audio bus with drift control.
- EAX reverb presets and DirectSound 3D attenuation/pan: the mixer has group buses but no reverb, listener model, or per-target pan/attenuation. `SfxTarget` and `random_position` are still recorded state only.
- Ambient and random `wsfx.dat` scheduling: not wired to session area or cell transitions yet.
- Focus-loss mute wiring in the app exists for the null engine. With `SelectedSoundBackend`, master volume changes apply to live mixer output through `set_volumes`; this needs an app smoke check once wired.
- FFmpeg random seek: `seek` decodes and discards from frame 0 because `intro.bik` has one keyframe. A future Bink with more keyframes may still want native `-ss` mapping if many/random seeks are needed.
- FFmpeg RGB conversion: FFmpeg outputs `rgba` directly. There is no separate `rgb24` CPU conversion step in Rust because FFmpeg performs the conversion. If a future backend needs `rgb24`, `ffmpeg_video_args` and the frame reader are the single place to change.
- Real backend output rate: fixed at 32000 Hz stereo. A future config option can expose another rate if needed, but 32000 Hz matches the original engine.

## 6. App/Window Integration (P6.5 completion)

Status: implemented in `src/app/**` and `tests/app*.rs`. No `src/audio/**`, `src/session/**`, `src/config/**`, or original game file was modified. Default tests, headless play, and replay remain on `NullSoundBackend` and never open a device. The original game was not launched.

### 6.1 Backend selection and fallback in windowed play

`src/app/common.rs` now owns the real-backend wiring:

- Backend selection is a pure helper:
  `select_audio_backend(flags: &FlagsFile, env_override: Option<&str>) -> AudioBackendSelection`.
  - `AudioBackendSelection::Null`: do not open a device.
  - `AudioBackendSelection::RealOrNull`: attempt the real `winmm` device and fall back to Null.
- Default (no environment override): `RealOrNull` when `flags.dat` has `SFX != 0` or `MUSIC != 0`; otherwise `Null`.
- Environment override `OPENSOULBRINGER_AUDIO`:
  - `null`, `off`, `none`, `disabled`, `0` force `Null` (explicit opt-out).
  - `real`, `winmm`, `on`, `1` force `RealOrNull` (even if flags are off; engine gates still block playback).
  - unset, empty, `auto`, or any other value follows `flags.dat`.
- `AudioRuntime::new` reads `OPENSOULBRINGER_AUDIO` and delegates to
  `AudioRuntime::new_with_env(game_root, resolved, seed, env_override)`.
  Tests use `new_with_env(..., Some("null"))` so they never touch a device.
- `AudioRuntime.engine` is now `AudioEngine<SelectedSoundBackend>`.
  - Real path: `AudioEngine::with_real_or_null_backend(config)`. Device open failure is
    logged once as `warning: audio device unavailable, using Null sound backend: ...`
    and stored in `AudioRuntime::backend_diagnostic()`; launch continues.
  - Null path: `SelectedSoundBackend::fallback(AudioError::new(reason))` with a
    diagnostic reason (`OPENSOULBRINGER_AUDIO=...` or `flags.dat` gates off) and the
    configured volumes seeded into the recording Null backend (`VolumesSet`).
  - `SelectedSoundBackend::fallback` records all playback calls in `null_events()`;
    diagnostics are exposed by `backend_selection()`, `backend_diagnostic()`,
    `is_real_backend()`, and `flags()`.
- Headless play (`play --headless`) and `replay` do not construct `AudioRuntime`;
  they remain on the session's `AudioEngine<NullSoundBackend>` and ignore
  `OPENSOULBRINGER_AUDIO`.
- Configured `[audio]` master/music/sfx/voice volumes are passed in
  `AudioEngineConfig.volumes` and reach the backend at startup (real backend
  `set_volumes` inside `with_real_or_null_backend`; Null fallback seeded explicitly).
- Focus-loss mute (`[audio] mute_on_focus_loss`): `AudioRuntime::set_window_focus`
  sets master to `0.0`, pauses the real device mixer with
  `SelectedSoundBackend::set_paused(true)`, restores the configured master on focus
  gain, and resumes mixing. With the option off it remains a no-op. The windowed
  loop also mirrors the same volumes to the session-owned Null engine.
- Lifecycle: `AudioRuntime::shutdown()` clears any cutscene child process and calls
  `SelectedSoundBackend::close()`, which joins the winmm thread and closes the
  `waveOut` device. It is idempotent, called from `GameWindowApp::exiting`, and also
  covered by `Drop`.

### 6.2 Session audio event forwarding (what plays)

The session keeps its deterministic `AudioEngine<NullSoundBackend>` for scripts,
snapshots, and replay state (`src/session/**` unchanged). Windowed play calls
`AudioRuntime::sync_session_events(&session)` after each `session.tick()`, after map
load/save load, and after quickload. It reads new `session.audio_events()` entries
(recovering from the 512-entry bounded log by anchoring on the last forwarded event)
and mirrors playback intents into `AudioRuntime.engine`:

| Session event | Forwarded to runtime engine | Effect with real backend |
| --- | --- | --- |
| `SfxStarted { name, target, percent, looped }` | `play_sfx(name, options)` | Plays SFX through mixer/winmm (or records in Null fallback). |
| `SfxStopped { name }` | `stop_sfx(name)` | Stops matching SFX slots. |
| `SfxFadeStarted { name }` | `fade_sfx(name)` | Linear fade-out over `sfx_fade_ms`. |
| `MusicQueued { name, looped }` | `play_music_with_loop(name, looped)` | Starts/fades/queues music track. |
| `MusicStopped { reason }` | `stop_music()` unless reason is `Transition` | Stop/Finished/MissingAsset stop the runtime track; `Transition` is left to the pending track from `MusicQueued`. |
| `VoiceStarted { line_id, part, duration_ms, has_audio }` | `start_voice_part(line_id, part, Some(duration_ms))` when `has_audio` | Plays the dialogue voice WAV if resolved. |
| `VoiceStopped { reason }` | `stop_voice(reason)` | Stops the runtime voice stream. |

Events that are not mirrored: `MusicStarted`, `MusicFadeStarted`, `VoiceMissing`,
`AttachedAdded`/`AttachedRemoved`/`AttachedTriggered`, `SamplesChanged`,
`NextAreaSfxRandomSet`, `VolumesChanged`, and `Cutscene`. Volume changes are applied
directly to both engines by `configure_session_audio` and focus handling. Script
`PlaySFX*`, `StopSFX`, `FadeSFX`, `PlayMusic`, `PlayLoopedMusic`, and dialogue
`Say`/`QuickSay`/`UnimportantSay`/`UUSay` paths therefore become audible in windowed
play; attached/ambient scheduling and script `Say` (handled by dialogue) remain
unchanged constraints. The runtime advances by 100 ms per window tick before
`session.tick()`, so forwarded starts begin on the next runtime step (one tick of
phase offset, documented as acceptable).

### 6.3 Intro cutscene presentation

- Decision helper: `decide_intro(flags, already_played, cli_skip, headless,
  intro_path) -> IntroDecision` (`Play(PathBuf)` or `Skip(IntroSkipReason)`).
  Precedence: `HeadlessMode` -> `AlreadyPlayed` -> `CliSkip` (`--skip-intro`) ->
  `FrontendDisabled` (`FRONTEND=0`/missing) -> `MissingAsset` (`data\intro.bik`
  absent) -> `Play`. `resolve_intro_path(game_root)` uses `AudioAssets::intro_bik_path`.
- New CLI flag `--skip-intro` on `play` (`src/app/cli.rs`) sets `PlayArgs.skip_intro`.
  `FRONTEND=1` is still required to play the intro by default; headless play/replay
  always skip it.
- Window startup (`begin_intro_or_start` in `src/app/window.rs`) runs after the
  renderer/UI is created and before the main menu or direct `--map`/`--load` start.
  `AudioRuntime::start_intro` calls `engine.open_cutscene(path)` which creates a
  `CutscenePlayer` over `FfmpegVideoSource` (320x240 RGBA8, 25 fps, 2461 frames).
  Validation errors (bad/missing metadata) log a warning, mark `intro_played`, and
  continue to the menu/map without blocking.
- While active, `about_to_wait` advances only the cutscene
  (`AudioRuntime::advance_cutscene(dt_ms)`, real elapsed dt capped at 250 ms) and
  redraws; normal game ticks and menu input wait until the intro ends. `advance_cutscene`
  drains engine events and reports `CutsceneTick { started, frame_presented, skipped,
  finished, end_reason, error }`. Decode errors (for example missing `ffmpeg`) emit
  `CutsceneEvent::Error`, log `warning: intro cutscene failed, continuing to main
  menu: ...`, clear the cutscene child, and continue.
- Rendering: `render_frame` draws the current RGBA frame through
  `present_rgba_frame(renderer, ...)`, which creates/updates a texture
  (`Renderer::create_texture_rgba`/`update_texture_rgba`) and draws it as a linear
  filtered UI quad fitted onto the 640x480 canvas (`fit_frame_rect`; 320x240 -> full
  640x480 at 2x). The offscreen frame then goes through the existing
  `WindowPresenter`; normal game rendering, replay, and headless frames are
  untouched.
- Input: any pressed keyboard key (non-repeat) or mouse button during the intro calls
  `AudioRuntime::skip_cutscene()` and finishes immediately; the same press does not
  activate menu/game controls. On finish, skip, or error, `finish_intro` releases the
  texture, calls `AudioRuntime::clear_cutscene()` (kills/joins the FFmpeg child),
  sets `intro_played = true`, and starts the configured initial content (main menu or
  direct `--map`/`--load` start).
- Intro audio track is not yet mixed; only video frames are presented.

### 6.4 Integration tests and results

Default tests (`cargo test --test app_audio_cutscene --test app_settings --test app_cli --test replay_cli -- --test-threads=1`):

- `tests/app_audio_cutscene.rs` (7 passed, 1 ignored):
  backend selection rules for flags/env; Null runtime opens no device, seeds volumes,
  mirrors focus mute, is idempotent on shutdown; session SFX/music/voice events forward
  once to the backend and stops forward too; intro decision covers FRONTEND on/off,
  skip flag, already-played, headless, missing asset; `fit_frame_rect` fit/center math;
  cutscene timing (frames at 0/40/80 ms, EOF at 120 ms), skip clears frame, missing
  FFmpeg reports `CutsceneEvent::Error` instead of blocking, invalid intro open error;
  headless play with `flags.dat` SFX/MUSIC/FRONTEND=1 and
  `OPENSOULBRINGER_AUDIO=real` succeeds without opening a device or starting the intro.
- Existing `tests/app_settings.rs` (8 passed) and `tests/app_cli.rs` (2 passed) pass
  after switching assertions to `backend().null_events()`.
- `tests/replay_cli.rs` (5 passed) unchanged: checkpoint/frame determinism remains.
- Ignored window smoke (`cargo test --test app_window -- --ignored --test-threads=1`,
  5 passed): includes new smoke with `SFX=1 MUSIC=1 FRONTEND=1`,
  `OPENSOULBRINGER_AUDIO=real`, `--skip-intro` (device opened/closed with process exit,
  save written, no intro opened) and invalid `intro.bik` fallback to map. No
  `opensoulbringer` process was left running.
- Ignored real-data decision test
  (`SOULBRINGER_GAME_DIR=... cargo test --test app_audio_cutscene
  intro_decision_and_metadata_with_real_data -- --ignored`): passed; original
  `flags.dat` has `FRONTEND=1`, `data/intro.bik` resolves, metadata is 320x240 with
  2461 frames, and the fitted rect is 640x480.
- Full default regression: `cargo test --lib --tests -- --test-threads=1` passed
  all enabled targets (0 failed; ignored original-data/manual-device tests remain
  ignored). No `waveOut` device was opened by the default suite.

### 6.5 Remaining gaps after app integration

- Cutscene audio sync: `FfmpegAudioSource` is still not fed to the mixer; `intro.bik`
  audio is silent during playback and video timing is real-time dt only (no drift
  correction against audio).
- Cutscene decode runs synchronously on the UI thread; first frame spawn/decode and
  per-frame decode can produce a short hitch. A worker/ring buffer is future work.
- Ambient/random/emitter `wsfx.dat` scheduling and cell/area triggers are not wired to
  session transitions.
- Attached SFX entries are recorded by the session engine but not forwarded to the
  runtime engine, and there is no 3D pan/attenuation or EAX reverb.
- Script `Say`/`QuickSay`/`UnimportantSay`/`UUSay` wait semantics remain in the
  session/dialogue layer; dialogue voice forwarding is driven by `VoiceStarted` events
  from the windowed dialogue route.
- Real backend output remains fixed at 32000 Hz stereo; no cutscene/voice ducking or
  volume fades beyond existing SFX/music fades.
- Focus-loss pause is applied only when `mute_on_focus_loss` is enabled; with the
  option off focus loss intentionally stays a no-op.

## 7. Wave 2: Cutscene Audio Sync and World SFX Scheduling (Issues #67, #84)

Status: implemented on branch `wave2-audio`. Default/headless/replay paths stay
on `NullSoundBackend` and record deterministic events only. No audio device is
opened unless real backend selection is active.

### 7.1 Cutscene audio (#67)

- `CutsceneAudioSource` in `src/audio/cutscene.rs` exposes `sample_rate`,
  `channels`, `read_samples`, and `skip_frames`. `FfmpegAudioSource` implements
  it; tests inject deterministic stub sources.
- `SoundBackend` gained `supports_cutscene_audio`, `cutscene_audio_start`,
  `cutscene_audio_stop`, and `cutscene_audio_position_ms`. `NullSoundBackend`
  records `CutsceneAudioStart`/`CutsceneAudioStop` events and never spawns a
  decoder. `WinmmSoundBackend` returns `true` for support and maps the lifecycle
  onto a background decoder thread and the mixer.
- `src/audio/stream.rs` provides a streaming linear resampler (any PCM16 rate /
  channels to 32 kHz stereo) and a bounded queue with absolute output frame
  indexing. A decoder worker reads FFmpeg chunks, resamples, and blocks on a
  bounded queue; the mixer consumes frames by absolute index and drops late
  frames after an underrun instead of letting audio drift.
- `Mixer` owns one optional cutscene stream (master gain only). `Winmm` stops
  and joins the worker and drops the FFmpeg source (killing/waiting the child)
  on skip, finish, error, focus loss, replacement, reset, close, and shutdown.
- `AudioEngine::open_cutscene` opens video metadata and starts cutscene audio
  only on backends that support live mixing. Silent backends log start/stop with
  the movie track metadata. Missing FFmpeg audio or a missing audio track leaves
  video playback available and records a clean `cutscene_audio_error`.
- A/V sync uses `sync_cutscene_tick_dt`: wall-clock ticks are used within the
  80 ms tolerance; outside tolerance the mixed cutscene audio position drives
  the video timeline (stalling if audio is behind, catching up gradually if
  audio is ahead). Backends that do not report a position keep wall-clock
  timing.
- `AudioRuntime::set_window_focus` stops cutscene audio on focus loss
  (`FocusLost`) even when the regular mute option is off, and resumes at the
  current cutscene timeline offset on focus gain (FFmpeg source reopened with
  offset skipping).
- Tests: `tests/audio_cutscene.rs` covers sync drift, stub source cleanup on
  skip, Null focus/skip event sequence, and an ignored real-device intro check.
  `tests/audio_real_data.rs` still decodes all 4,343,040 intro audio frames and
  now also checks the Null engine open/skip lifecycle.

### 7.2 World SFX scheduling (#84)

- `src/audio/wsfx.rs` defines the pure deterministic `WsfxScheduler`:
  - emitter (`mode 0`) plays on area/cell entry (cell entry for `all` records);
  - ambient (`mode 2`) starts a looping SFX on area entry, restarts on cell
    changes and while active after the 5 s cooldown, and stops on leave;
  - random (`mode 1`) schedules deterministic random intervals in
    `0..=freq*1000` ms from the session seed and plays one-shots.
  - All plays target `SfxTarget::Area(record.area)` so
    `NextAreaSFXRandom` forces random positioning on the consuming play.
- `SessionAudio` owns the scheduler and `WsfxScheduler::evaluate` runs from
  `GameSession::load_map_impl`, `travel_to_map`, `place_player_at_named_point`,
  and each `tick` (after teleport checks) using the current level, player cell,
  and `WorldMap::areas_at`. Entered areas call `activate_area`, cell/map changes
  call `activate_current_cell`, and record actions call `play_sfx`/`stop_sfx`.
- `AudioRuntime::sync_session_events` now forwards `AttachedAdded`,
  `AttachedRemoved`, `AttachedTriggered` (deduplicated when the session emitted
  the matching `SfxStarted`), `SamplesChanged`, `NextAreaSfxRandomSet`,
  `VolumesChanged`, `MusicFadeStarted`, and `MusicStarted`. Music fades update
  the runtime stream/backend and `MusicStarted` finishes or corrects pending
  transitions so the runtime track matches the session track.
- Dialogue voice stops on skip/end: `GameSession::skip_speech`/`skip_dialogue`
  stop the session voice with `StopCommand`; `tick` stops the session voice when
  a speaking line ends; `AudioRuntime::route_dialogue` stops the runtime voice
  when dialogue is no longer speaking or skipped.
- Tests: `tests/audio_wsfx.rs` covers map/area entry emitter and ambient loop,
  ambient stop on leave, attached area/cell triggers and `StopSFX` detach,
  missing WAV fallback, deterministic random scheduling, session music fade
  transitions, and dialogue skip voice stop. `tests/app_audio_cutscene.rs`
  extends runtime forwarding coverage for attached events, samples, random
  flag, volume changes, music fade/transition, and voice skip stop.

### 7.3 Manual check notes

Automated real-device smoke commands (not the original game executable):

```text
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
cargo test --test audio_winmm_real_device_manual_smoke -- --ignored --nocapture
cargo test --test audio_cutscene audio_cutscene_intro_real_device_manual_check -- --ignored --nocapture
cargo test --test audio_real_data -- --ignored --nocapture
```

Results on this machine: winmm smoke queued 10 buffers; real intro cutscene
audio queued 31 buffers and reported position 540 ms after a 500 ms playback
window, then skipped and stopped the decoder; real-data decode report showed
4,343,040 decoded intro audio frames. Subjective speaker audibility was not
confirmed by a human in this automated run, and the original game was not
launched.

Manual audible windowed check:

1. Set `SOULBRINGER_GAME_DIR` or run from the data root with FFmpeg available
   (`OPENSOULBRINGER_FFMPEG` or `ffmpeg` beside the executable).
2. Ensure `flags.dat` has `SFX=1`, `MUSIC=1`, `FRONTEND=1`, and run without
   `OPENSOULBRINGER_AUDIO=null` (or set `OPENSOULBRINGER_AUDIO=real`).
3. Confirm intro audio is audible and in sync with video, mute/pause behavior
   follows focus loss/gain, skipping with any key/click stops sound immediately,
   and no `ffmpeg.exe` audio child remains after skip/exit.
4. Set `OPENSOULBRINGER_AUDIO=null` and confirm intro video remains silent.
5. Enter maps/areas and confirm ambient loops start/stop, emitters trigger on
   entry, random world effects repeat with interval gaps, and attached SFX
   start/stop with area/cell changes; confirm dialogue skip cuts voice immediately
   and music transitions fade without leftover tracks.

## 8. Multi-Part Dialogue Voice and Split Subtitles (Issue #113)

Status: implemented on branch `fix-voice-parts`. Default/headless/replay paths
remain on `NullSoundBackend` with deterministic text timing and no device.
Windowed play uses resolved voice WAV durations to advance all subtitle/voice
parts.

### 8.1 Root cause and evidence

- Dialogue had no runtime part enumeration: `GameSession` never populated
  `VoicePartMap`, so every line had `part_count = 1` and only `<lineid>a.wav`
  was requested. `DialogueView.current_text` always held the full line and no
  subtitle chunking existed.
- `AudioRuntime::route_dialogue` passed a text-derived duration
  (`part_duration_ticks * 100`) as `Some(duration_ms)`, overriding the actual
  WAV length in both session and runtime engines. Multi-part lines could not
  sequence `b`/`c` parts, and text/audio timing could cut or gap voice audio.
- Original evidence: `0x4559d0` initializes the text chunk width `+0x7c` to
  200 (`0xc8`); `0x621af4` extracts subtitle chunks at `.`, then `,?!`, then
  space, with near-end snapping; `0x454e34` advances the part letter and calls
  `0x54b1b8` with `<lineid><letter>`; `0x4513c4`/`0x451464` arm part timing
  from the voice WAV file duration.
- Data evidence: `vo/english` has 1,264 `<6-char-line-id><letter>.wav` files
  (plus `test.wav`) in 1,055 line groups: 180 multi-part lines (152 two-part,
  27 three-part, 1 four-part; 389 part files). The 200-character splitter
  reproduces the shipped group count for all 1,055 lines and preserves full
  text. All 1,000 script `Say` IDs have a part `a` file; 171 are multi-part.
  Affected lines include `ah004b` (3 parts: 83/191/70 chars), `ah004d`
  (2 parts: 198/47), and `Hx0001` (1 part: 86).

### 8.2 Runtime behavior

- `Dialogue` splits full text into `part_count` chunks mirroring `0x621af4`;
  each part exposes `part_text`, `voice_part`, `voice_file`, and
  `part_duration_ticks`. `DialogueView.current_text` is the current chunk.
- `AudioRuntime::route_dialogue` probes `AudioEngine::voice_part_duration_ms`.
  When present, it calls `Dialogue::set_active_part_duration_ms` (rounding up
  to 100 ms ticks) and starts the part with that duration, matching original
  WAV-backed timing. When the file is missing, deterministic text timing is
  used and the dialogue still advances through later parts.
- The route key is `(line_id, part_index, line_sequence)`, so repeated `Say` of
  the same line restarts part `a`.
- `AudioRuntime::forward_session_event` forwards each `VoiceStarted` part with
  the chosen duration; `WinmmSoundBackend` replaces the mixer voice stream on
  each part start. Skip/end through `skip_speech`, `skip_dialogue`,
  `skip_cutscene`, or natural dialogue completion stops the session and runtime
  voice streams (`VoiceStopped`/`StopCommand`); skipped lines never start later
  parts.
- `AudioEngine::with_backend` now forwards an explicit `config.voice_language`
  to the backend at construction, so explicit language selections resolve the
  same voice directory in the backend as in the engine.

### 8.3 Tests and results

Default suite (`cargo test --lib --tests -- --test-threads=1`): all enabled
targets passed, 0 failed. Counts: lib 200 passed / 1 ignored; `core_data` 223
passed (includes splitter/chunk tests); `core_session` 94 passed; `manual` 10
ignored; `media_runtime` 74 passed (includes 4 new multi-part runtime tests);
`render_gpu` 113 passed; `ui_text_cli` 101 passed.

Real-data suite
(`SOULBRINGER_GAME_DIR=... cargo test --features real-data --test real_data <filter> -- --ignored`):
- `dialogue_real_`: 4 passed (splitter matches all 1,055 voiced groups,
  `ah004b` 3 chunks, `ah004d` 2 chunks, `Hx0001` 1 chunk, headless
  `GameSession` part progression).
- `app_audio_runtime_real_long_line_plays_all_voice_parts_and_skip_stops_audio`:
  1 passed (Null backend `AudioRuntime` plays `ah004b` parts `a`, `b`, `c` with
  real WAV durations in 220 ticks, subtitles track the three chunks, skip
  during `b` stops audio with `StopCommand` and never starts `c`).
