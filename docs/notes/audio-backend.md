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
