# Audio and Cutscene Implementation — Phase 5.3

Status: Phase 5.3 audio and cutscene module complete. The module is headless by
default. It opens no audio device and starts no game process in tests. The
original game data was read only.

## Scope and Files

| Path | Purpose |
| --- | --- |
| `src/audio/mod.rs` | Module docs and public re-exports. |
| `src/audio/error.rs` | `AudioError` and `AudioResult`. |
| `src/audio/flags.rs` | `flags.dat` parser with lossless round-trip. |
| `src/audio/tables.rs` | `wavs.dat` and `wsfx.dat` tables and lookups. |
| `src/audio/wav.rs` | RIFF/WAVE PCM16 reader and header probe. |
| `src/audio/assets.rs` | Case-insensitive SFX/music/voice/intro paths and missing reports. |
| `src/audio/events.rs` | Volumes, targets, backend trait, `NullSoundBackend`, event types. |
| `src/audio/engine.rs` | Playback state, 64-slot cache, music, voice, attached SFX, tick, snapshots. |
| `src/audio/commands.rs` | Script command and predicate handlers, argument tokenizer. |
| `src/audio/cutscene.rs` | `CutscenePlayer`, timeline, skip handling, FFmpeg adapters. |
| `tests/audio.rs` | 36 synthetic tests for parsers, WAV, assets, engine, and commands. |
| `tests/audio_cutscene.rs` | 8 synthetic tests for cutscene timing, skip, engine tick, and FFmpeg failure paths. |
| `tests/audio_real_data.rs` | 3 ignored tests gated on `SOULBRINGER_GAME_DIR`. |

No crate was added. The module uses `std` and the existing `data::bink` and
`data::lang` readers.

## Public API

### Configuration and tables

- `FlagsFile::parse(bytes) -> AudioResult<FlagsFile>`
- `FlagsFile::parse_str(text) -> FlagsFile`
- `FlagsFile::{sfx_enabled, music_enabled, frontend_enabled, audio_initialized, voice_enabled}`
- `FlagsFile::{get, get_i32, to_text}` and public `lines: Vec<FlagLine>`
- `load_flags(path) -> AudioResult<FlagsFile>`
- `should_play_intro(&FlagsFile, already_played: bool) -> bool`
- `WavTable::parse(bytes) -> AudioResult<WavTable>`
- `WavTable::{entries, len, lookup_id, lookup_file, entries_for_file, volume_for_file, missing_files_in_dir}`
- `WsfxTable::parse(bytes) -> AudioResult<WsfxTable>`
- `WsfxTable::{declared_count, records, len, lookup_by_level, lookup_by_area, lookup, lookup_by_wav, mode_counts, missing_files_in_dir}`
- `WsfxMode::{Emitter, Random, Ambient}`, `WsfxRecord`, `WsfxModeCounts`

`FlagsFile` preserves each physical line, line ending, unknown key, comment,
blank line, BOM, and trailing control byte. `to_text()` returns the exact source
text unless the caller changed the line data.

### WAV and asset resolution

- `WavFile::parse(bytes) -> AudioResult<WavFile>`
- `WavFile::{header, raw_samples, sample, frames, duration_ms, channels, sample_rate}`
- `parse_wav_header(bytes) -> AudioResult<WavHeader>`
- `read_wav(path) -> AudioResult<WavFile>`
- `read_wav_header(path) -> AudioResult<WavHeader>`
- `AudioAssets::new(game_root)` with `data_dir`, `wavs_dir`, `music_dir`, `vo_root_dir`, `voice_dir`
- `AudioAssets::{load_language, resolve_voice_dir, resolve_sfx_file, resolve_music_file, resolve_voice_file, intro_bik_path, missing_report}`
- `resolve_relative_case_insensitive(base, relative)`
- `voice_file_name(line_id, part)`, `voice_part_letter(index)`, `voice_relative_path(language, line_id, part)`, `voice_file_path(...)`
- `MissingReport`, `MissingWavRow`, `MissingWsfxRecord`, `MissingAssetTracker`
- Constants: `WAVS_DAT_ROW_COUNT = 783`, `WSFX_DAT_RECORD_COUNT = 378`
- Constants: `KNOWN_MISSING_WAV_FILES`, `KNOWN_MISSING_MUSIC_FILES`

The WAV reader accepts PCM16 mono or stereo files at any non-zero sample rate.
It validates the RIFF/WAVE signature, chunk bounds, format tag 1, channel count
1 or 2, bits per sample 16, block align, byte rate, and data alignment. Every
shipped WAV header (2,380 files) passes these checks.

The asset resolver never uses `chdir`. It walks each relative path component
and compares names case-insensitively. It rejects absolute paths, `..`
components, and empty names.

### Engine and backend

- `AudioEngine::new(config)` creates a `NullSoundBackend` engine.
- `AudioEngine::with_backend(config, backend)` accepts a `SoundBackend`.
- `SoundBackend` has `sfx_start`, `sfx_stop`, `sfx_fade`, `music_start`, `music_stop`, `music_fade`, `voice_start`, `voice_stop`, and `set_volumes`.
- `NullSoundBackend` records every call as `BackendEvent`.
- `AudioEngineConfig::{from_flags, sfx_enabled, music_enabled, volumes, music_fade_ms, sfx_fade_ms, voice_fallback_ms, seed, strict_targets, voice_language}`
- `AudioEngine::{play_sfx, stop_sfx, fade_sfx, attach_sfx, trigger_attached, activate_area, activate_current_cell}`
- `AudioEngine::{play_music, play_looped_music, play_music_with_loop, stop_music, is_music_stop_sentinel}`
- `AudioEngine::{say, quick_say, unimportant_say, uu_say, start_voice_part, stop_voice, is_speaking, active_voice}`
- `AudioEngine::{set_samples_off, samples_off, arm_next_area_sfx_random, next_area_sfx_random}`
- `AudioEngine::{set_master_volume, set_music_volume, set_sfx_volume, set_voice_volume, set_volumes, volumes}`
- `AudioEngine::{set_assets, load_voice_language, set_voice_language, apply_wav_table, set_asset_volume, add_missing_sfx, set_missing_sfx, add_missing_music, set_missing_music, missing_tracker}`
- `AudioEngine::{set_sfx_duration, set_music_duration, set_voice_file_duration, mark_target_known, set_known_targets}`
- `AudioEngine::{advance, snapshot, events, take_events, drain_events}`
- `AudioEngine::{start_cutscene, start_cutscene_source, open_cutscene, skip_cutscene, cutscene, cutscene_mut, clear_cutscene, current_cutscene_frame}`
- `AudioEngine::{is_sfx_playing, handle_command, handle_command_tokens, handle_script_line, handle_predicate}`
- Snapshot types: `AudioSnapshot`, `SfxSlotSnapshot`, `AttachedSfxSnapshot`, `MusicSnapshot`, `PendingMusicSnapshot`, `VoiceSnapshot`, `CutsceneSnapshot`

`AudioSnapshot` is a read-only value. It contains the clock, RNG state, gates,
`SamplesOff`, volumes, active SFX slots, attached entries, music state, voice
state, `SPEAKING`, `NextAreaSFXRandom` state, cutscene state, and event count.

### Cutscene API

- `CutsceneFrameSource` is the re-exported `data::bink::VideoSource` trait.
- `CutscenePlayer::{new, from_source, open_intro, open_intro_from_root}`
- `CutscenePlayer::{metadata, frame_duration_ms, timestamp_ms, current_frame, events, snapshot, is_done, is_skipped}`
- `CutscenePlayer::{tick, advance, skip, handle_input}`
- `CutsceneEvent`, `CutsceneEndReason`, `CutsceneSnapshot`
- `FfmpegVideoSource::{open, open_with_program}` with `VideoSource` implementation
- `FfmpegAudioSource::{open, open_with_program, read_samples, sample_rate, channels}`
- `ffmpeg_video_args(path)` and `ffmpeg_audio_args(path)`

## Parser Details

### `flags.dat`

The parser reads `KEY=VALUE` lines. Keys match `SFX`, `MUSIC`, and `FRONTEND`
case-insensitively. A missing key or malformed integer gives `0`. `SFX` and
`MUSIC` gate playback. `audio_initialized` is true when either gate is non-zero.
Voice playback is available when the subsystem is initialized, as in the
original code. `FRONTEND` gates the intro cutscene.

### `wavs.dat`

Each non-empty line before `//` has at least four fields:

```text
<index><symbolic-id> <wavfile> <volume-float> <second-int>
```

The parser extracts the leading decimal index when present. `none`
(case-insensitive) becomes `WavFile = None` and is a silent row. Extra fields
after the integer are ignored. Malformed rows return the source line number.

Shipped file result: 783 rows, 281 `none` rows, and 3 rows with missing WAV
files (`ig_106.wav`, `m-f-ex1.wav`, `scaree.wav` at rows 2, 718, and 766).

### `wsfx.dat`

The first non-empty line is the record count. Each record has six fields:

```text
<wav> <area> <level> <freq> <mode> <volume>
```

Mode codes are `0` emitter, `1` random, and `2` ambient. `freq` is a
non-negative integer in seconds. `volume` is in `0..=100`. A count mismatch or
malformed field returns a clear error with the line number.

Shipped file result: 378 records, mode counts `0 = 111`, `1 = 237`, and
`2 = 30`. All 378 WAV names resolve in `data/wavs/`.

### WAV and voice paths

Voice files resolve to
`<game_root>/data/wavs/vo/<language>/<lineid><part>.wav`. The part letter is
`a`, then `b`, `c`, and so on up to `z`. `lang.dat` supplies the language
directory and one-letter prefix through `data::lang::load_lang_dat`.

Music files resolve under `data/wavs/music/<name>` with a `data/wavs/MUSIC/<name>`
fallback. SFX files resolve under `data/wavs/<name>`. Both lookups are
case-insensitive. The four script-referenced missing music files are
`rpg13.wav`, `rpg25.wav`, `rpg29.wav`, and `rpg32.wav`.

## Playback Model

### SFX slots

The engine owns exactly 64 slots. A new request uses the first empty slot. If
the same name is active, the engine reuses that slot, updates its target,
percent, loop flag, and duration, and restarts it. If all 64 slots are busy, the
engine picks a slot with `rng & 0x3f`, stops the old slot with
`SlotReplaced`, and starts the new request. The RNG uses a seeded deterministic
SplitMix64.

One-shot slots expire after their WAV duration when that duration is known.
The engine learns durations from `set_sfx_duration`, or by probing the resolved
WAV header when assets are configured. Looping slots remain active until they
are stopped or faded. Unknown durations keep one-shot slots active until an
explicit stop.

`StopSFX` stops matching active slots and removes matching attached entries.
`FadeSFX` marks matching slots as fading, removes matching attached entries,
and applies a linear fade over `sfx_fade_ms`.

`SamplesOff` blocks new SFX requests. It does not stop active SFX. It does not
block music or voice playback.

`NextAreaSFXRandom` sets a flag. The next SFX request with an `Area` target
consumes the flag and records `random_position = true`.

The engine stores 64 attached SFX entries. Each entry has a name, target,
percent, and loop flag. `trigger_attached` plays entries with a matching target.
Target names compare case-insensitively. Plain `AttachSFX` uses the
`CurrentCell` target. With `strict_targets = true`, unknown named targets are
silent no-ops.

Volume for an SFX slot is:

```text
clamp(percent * 0.01 * wavs_dat_file_volume * fade_factor * sfx_volume * master_volume)
```

### Music

The engine has one music stream. `PlayMusic` starts a non-looping track.
`PlayLoopedMusic` starts a looping track. `STOP!`, `0`, and `None` stop the
current stream and clear a pending track.

When a track plays while another track is active, the engine records a pending
track and starts a linear fade-out of the current track over `music_fade_ms`.
When the fade completes, the old stream stops with `Transition` and the pending
stream starts at full volume. A zero fade switches immediately.

Non-looping streams stop with `Finished` at their WAV duration. Looping streams
wrap `elapsed_ms` at their duration. A missing music file stops the current
stream with `MissingAsset` and returns `NoOp(MissingAsset)`.

### Voice

The engine has one voice stream. A new line stops the old line with `Replaced`.
Line files use `<lineid>a.wav`. `start_voice_part` selects another part letter.

`Say` starts the line and returns `WaitForVoice`. `QuickSay` starts the line and
returns `Done`. `UnimportantSay` drops the request with `AlreadySpeaking` when a
line is active. `UUSay` returns `WaitForVoice` while speaking and `Done`
otherwise. `advance(dt_ms)` stops the voice stream with `Finished` when its
duration elapses.

If assets are configured and the voice file is missing, the engine still marks
the line active with the fallback duration. It records `VoiceMissing` and sends
no backend `voice_start`. This preserves dialogue wait semantics without sound.

## Script Command Table

Command names match case-insensitively. Double-quoted arguments support names
with spaces. `//` outside quotes starts a comment.

| Command | Arguments | Result |
| --- | --- | --- |
| `PlaySFX` | `<wav>` | Listener one-shot, percent 100. |
| `PlaySFXPerson` | `<wav> <person>` | Person target. |
| `PlaySFXPosid` | `<wav> <posid>` | Posid target. |
| `PlaySFXArea` | `<wav> <area>` | Area target. |
| `PlaySFXObject` | `<wav> <object>` | Object target. |
| `PlayLoopSFX` / `...Person` / `...Posid` / `...Area` / `...Object` | Same as above | Loop flag true. |
| `AttachSFX` / `AttachLoopSFX` | `<wav> [percent]` | `CurrentCell` target, default percent 100. |
| `AttachSFXPerson` / `AttachLoopSFXPerson` | `<wav> [percent] <person>` | Person target. |
| `AttachSFXPosid` / `AttachLoopSFXPosid` | `<wav> [percent] <posid>` | Posid target. |
| `AttachSFXArea` / `AttachLoopSFXArea` | `<wav> [percent] <area>` | Area target. |
| `AttachSFXObject` / `AttachLoopSFXObject` | `<wav> [percent] <object>` | Object target. |
| `StopSFX` | `<wav>` | Stop active slots and detach matching entries. |
| `FadeSFX` | `<wav>` | Linear fade and detach matching entries. |
| `NextAreaSFXRandom` | none | Arm random area position for the next area SFX. |
| `SamplesOn` / `SamplesOff` | none | Clear or set `SamplesOff`. |
| `PlayMusic` | `<file>` | Non-looping music stream. `STOP!` stops music. |
| `PlayLoopedMusic` | `<file>` | Looping music stream. |
| `Say` / `QuickSay` / `UnimportantSay` | `<line-id> [portrait]` | Voice hook. Portrait is ignored here. |
| `UUSay` | none | Wait if voice is active. |

`ISPLAYING-<wav>` returns true when an active slot has that name. It compares
names case-insensitively. `SPEAKING` returns true while a voice line is active.
Unknown commands return `CommandError::UnsupportedCommand`. Wrong argument
counts and invalid percents return explicit errors.

The percent argument must be an integer in `0..=100`. The engine multiplies it
by `0.01`. An invalid percent, missing arguments, or extra arguments never
panics.

## Cutscene Model

`CutscenePlayer` sits over the `data::bink::VideoSource` trait. Metadata comes
from `data::bink::read_metadata`. The player computes the presentation time of
frame `n` from the rational frame rate. For `intro.bik`, frame duration is
40 ms and the movie duration is 98,440 ms.

The first `tick` emits `Started` and presents frame 0. Later ticks present each
frame when its timestamp is due. At the metadata duration, the player emits
`Finished { reason: Eof }` and clears the current frame. A source error or an
invalid frame emits `Error` and finishes with `Error`. An early source EOF
finishes with `Eof`.

Any input event calls `handle_input(true)` or `skip()`. The player emits
`Skipped` and `Finished { reason: Skipped }`, clears the current frame, and
ignores later ticks. The original game uses a process-local played/skipped flag.
`should_play_intro(flags, already_played)` models this flag.

The engine can own one `CutscenePlayer`. `AudioEngine::advance(dt_ms)` ticks the
movie timeline and records `AudioEventKind::Cutscene` events. The windowed loop
reads the current RGBA frame through `current_cutscene_frame()`.

FFmpeg decoding is optional. The video adapter starts:

```text
ffmpeg -v error -nostdin -i <path> -map 0:v:0 -an -f rawvideo -pix_fmt rgba pipe:1
```

The audio adapter starts:

```text
ffmpeg -v error -nostdin -i <path> -map 0:a:0 -vn -f s16le -acodec pcm_s16le -ac 2 -ar 44100 pipe:1
```

The video adapter starts FFmpeg on the first frame request. If `ffmpeg` is
absent, `next_frame` returns a `DataError` and the cutscene ends with `Error`.
The audio adapter reports a clean error when spawn fails. Both adapters kill
and wait for their child process on drop.

## Verified vs Simplified

Verified against original data and notes:

- `flags.dat` gates and exact lossless round-trip.
- `wavs.dat` 783 rows, 281 `none` rows, 3 missing WAV files.
- `wsfx.dat` 378 rows and mode counts 111/237/30.
- All 2,380 shipped WAV headers are PCM16 mono/stereo with valid format fields.
- `lang.dat` selects `english e` and resolves voice files under
  `data/wavs/vo/english/`.
- Four script-referenced music files are absent: `rpg13.wav`, `rpg25.wav`,
  `rpg29.wav`, `rpg32.wav`.
- Script sound file names resolve, including `hex-stone-activation.wav`,
  `IG_175.WAV`, `ig_77.wav`, `ig_253.wav`, `Kraken.wav`, and `village.wav`.
- `intro.bik` metadata matches Phase 1.6: 320x240, 25 fps, 2461 frames,
  98,440 ms, one 44.1 kHz stereo RDFT audio track, and 23,774,996 bytes.
- Script command names, argument order, attach percent placement, and target
  lookup behavior in the synthetic engine tests.

Simplified or not modeled:

- Exact DirectSound 3D attenuation, pan, listener orientation, and EAX reverb are
  not modeled. The engine records targets and the `random_position` flag.
- `wavs.dat` second numeric column is stored but has no runtime effect, as in
  the research.
- The exact original music fade accumulator is replaced with a configurable
  linear fade-out followed by the new track. There is no fade-in curve.
- The missing-music retry behavior is not reproduced. Missing music clears the
  pending track as the clean-room plan requires.
- `FadeSFX` uses a linear fade over `sfx_fade_ms`. The original state-1 consumer
  was not traced.
- `wsfx.dat` scheduling (emitters, ambient loops, random intervals) is wired
  through `WsfxScheduler` on map/cell transitions and session ticks (Wave 2,
  issue #84). Exact original probability curves and 3D attenuation remain
  polish; see `docs/notes/audio-backend.md` section 7.2.
- Voice part progression is exposed through `start_voice_part`. The dialogue
  module owns line text and part-advance policy.
- Cutscene audio is fed from `FfmpegAudioSource` through the streaming queue and
  synchronized with the video timeline (Wave 2 / #67).
- Full FFmpeg video and audio decode of real `intro.bik` was not run in tests.
  Tests cover metadata, timing, skip, argument builders, and clean failure when
  the executable is absent.

## Test Results

Commands run:

```text
cargo test audio
```

Result: 36 passed in `tests/audio.rs`, 8 passed in
`tests/audio_cutscene.rs`, and 3 ignored in `tests/audio_real_data.rs`.

Real-data command:

```text
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
cargo test --test audio_real_data -- --ignored --nocapture
```

Result: 3 passed, 0 failed.

Real-data checks passed for `flags.dat`, `wavs.dat` (783 rows), `wsfx.dat`
(378 rows), WAV headers, English voice paths, missing music files, and
`intro.bik` metadata.

## Integration Notes

### GameSession

1. Load `FlagsFile` from `<game_root>/flags.dat`.
2. Build `AudioEngineConfig::from_flags(&flags)`.
3. Create `AudioEngine::new(config)`.
4. Create `AudioAssets::new(game_root)` and call
   `engine.set_assets(assets.clone())`.
5. Load `wavs.dat` and `wsfx.dat` when present. Call
   `engine.apply_wav_table(&wavs)`.
6. Call `engine.load_voice_language()` to select the voice directory from
   `lang.dat`.
7. Call `engine.set_missing_sfx` and `engine.set_missing_music` from
   `MissingReport`, or let the asset resolver check files on request.
8. Call `engine.set_gates(flags.sfx_enabled(), flags.music_enabled())` when the
   session reloads flags.
9. For strict script target behavior, fill `mark_target_known` from the world
   target tables and set `strict_targets = true`.
10. Route audio script commands through `handle_script_line`. Use the
    `CommandOutcome::WaitForVoice` result for `Say` and `UUSay` wait loops.
    Keep dialogue text state in the dialogue module when audio is disabled.
11. Call `engine.advance(elapsed_ms)` once per session tick.
12. Pass `engine.snapshot()` to tests, HUD, or save diagnostics.
13. On area or cell transitions, call `engine.activate_area(area)` and
    `engine.activate_current_cell()`. Use `trigger_attached` for person, posid,
    and object targets when those become active.

The session must not launch the original game or open an audio device. The
null backend is sufficient for headless simulation.

### Windowed loop

1. Before the main loop, check `should_play_intro(&flags, intro_played)`.
2. When true, call `CutscenePlayer::open_intro_from_root(game_root)` or
   `engine.open_cutscene(&intro_path)`.
3. On each tick, call `engine.advance(elapsed_ms)`. If an `Error` or `Finished`
   event arrives, set `intro_played = true`. On `Skipped`, also set
   `intro_played = true`.
4. Read `engine.current_cutscene_frame()` and copy its RGBA8 pixels to the
   window surface. `intro.bik` is 320x240 with no scaling flag. Center or scale
   it in the window layer if desired.
5. On any key or mouse press during the intro, call `engine.skip_cutscene()` or
   `player.handle_input(true)`.
6. Stop any cutscene audio decoder and restore the cursor on skip or EOF.
7. When `FRONTEND=0`, do not open `intro.bik`.

### QoL volume sliders

The engine exposes four linear gain controls in `0.0..=1.0`:

- `set_master_volume`
- `set_music_volume`
- `set_sfx_volume`
- `set_voice_volume`
- `set_volumes(AudioVolumes)`

Each setter clamps NaN and out-of-range values. Each setter sends
`set_volumes` to the backend and records `VolumesChanged`. Snapshot fields show
effective SFX, music, and voice volume immediately after the change. QoL
settings can persist these four values in a user config file and apply them
after session startup.

## Remaining Gaps

- A real `SoundBackend` is not included. `NullSoundBackend` covers tests and
  headless sessions.
- Cutscene video/audio FFmpeg decoding was not exercised on real frames in the
  test suite. It remains an optional runtime path.
- The windowed renderer does not yet present cutscene frames. The windowed loop
  integration above is the contract for that work.
- World SFX ambient/emitter/random timers are wired through the deterministic
  session scheduler; exact original probability/cooldown details beyond the
  5 s ambient cooldown and `freq*1000` random range remain approximations.
- Exact 3D pan/attenuation and EAX reverb need a future real backend.

---

## Phase 6 P6.5 Update — Real Backend and FFmpeg Decode

Status: P6.5 audio backend and FFmpeg decode work complete in `src/audio/**`. The default engine, tests, and replay still use `NullSoundBackend`. Real audio is opt-in. The original game was not launched. See `docs/notes/audio-backend.md` for the full design, integration contract, and test recipe.

### New and updated files

| Path | Change |
| --- | --- |
| `src/audio/mixer.rs` | New pure 32 kHz stereo PCM16 mixer: linear resampling, `PcmClip`, 64 SFX slots, music stream, voice stream, loop wrap, linear fades, bus gains, pause, soft clip, `mix_into`. |
| `src/audio/winmm.rs` | New real Windows `waveOut` backend with raw `#[link(name = "winmm")]` FFI, 4 x 20 ms buffer queue on a background thread, clean join on drop, clear device errors, asset clip loading, `SelectedSoundBackend` fallback wrapper. Non-Windows stub returns an unsupported error. |
| `src/audio/events.rs` | `SoundBackend` gained default `reset`, `set_assets`, and `set_voice_language` methods. `NullSoundBackend` behavior is unchanged. |
| `src/audio/engine.rs` | Added `AudioEngine::with_real_backend(config) -> AudioResult<AudioEngine<WinmmSoundBackend>>` and `AudioEngine::with_real_or_null_backend(config) -> AudioEngine<SelectedSoundBackend>`. Assets and voice language forward to the backend. Added `current_cutscene_rgba()`. |
| `src/audio/cutscene.rs` | Completed FFmpeg video/audio decode error handling. Stderr capture, unexpected-exit errors, truncated-frame errors, `frame_at`, `rgba_frame_from_raw`, `read_rgba_frame`, `current_frame_rgba`, `current_frame_rgba_indexed`, `frame_count`. |
| `tests/audio_backend.rs` | New synthetic mixer, fallback, trait lifecycle, and ignored manual device smoke tests. |
| `tests/audio_ffmpeg.rs` | New raw-stream frame conversion, present-ready cutscene API, missing program, non-zero exit, and tiny synthetic Bink decode tests. |
| `tests/audio_real_data.rs` | Added ignored real-data test for `intro.bik` frames, PNG samples, and audio decode. |

### Opt-in API summary

- Default: `AudioEngine::new(config)` returns `AudioEngine<NullSoundBackend>`.
- Real only: `AudioEngine::with_real_backend(config)` returns `AudioResult<AudioEngine<WinmmSoundBackend>>`. Device open failure returns `AudioError` with the `MMRESULT` code and name.
- Real with fallback: `AudioEngine::with_real_or_null_backend(config)` returns `AudioEngine<SelectedSoundBackend>`. Check `engine.backend().is_real()`, `engine.backend().fallback_error()`, and `engine.backend().null_events()`.
- `SelectedSoundBackend::from_backend_result(result)` and `SelectedSoundBackend::fallback(error)` let tests build fallback state without touching a device.
- `WinmmSoundBackend::{open, is_device_open, buffers_written, set_paused, close}` expose device state and diagnostics.
- `Mixer`, `PcmClip`, `soft_clip_sample`, `normalize_to_i16`, `resample_to_output`, `OUTPUT_SAMPLE_RATE`, `OUTPUT_CHANNELS` are public and device-free.

### Completed FFmpeg behavior

- Video uses one long-lived child process: `ffmpeg -v error -nostdin -i <path> -map 0:v:0 -an -f rawvideo -pix_fmt rgba pipe:1`. Each frame is exactly `width * height * 4` bytes of RGBA8 (307,200 bytes for `intro.bik`). `next_frame` reads frames on demand. `seek` restarts and skips. `frame_at` returns one frame.
- Missing executables report the program name and spawn error on first frame request. Non-zero decoder exits and truncated frames report exit code, frame index/count, and captured stderr instead of clean EOF.
- Audio uses `ffmpeg -v error -nostdin -i <path> -map 0:a:0 -vn -f s16le -acodec pcm_s16le -ac 2 -ar 44100 pipe:1`. `read_samples` returns interleaved stereo `i16` PCM and reports non-zero exits with stderr.
- `CutscenePlayer::current_frame_rgba` and `AudioEngine::current_cutscene_rgba` expose tightly packed RGBA8 pixels for window presentation.
- FFmpeg child processes are killed and waited on drop or error.

### P6.5 test results

Commands and results:

```text
cargo test audio
```

Result: 9 mixer unit tests plus existing audio tests passed. Integration results: 36 in `tests/audio.rs`, 8 in `tests/audio_cutscene.rs`, 6 in `tests/audio_backend.rs` (1 ignored manual smoke), 5 in `tests/audio_ffmpeg.rs`, and 4 ignored in `tests/audio_real_data.rs`.

```text
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
cargo test --test audio_real_data -- --ignored --nocapture
```

Result: 4 passed, 0 failed. New test decoded frame 0, frame 1, frame 600, frame 601, and the full audio track. PNG samples saved and verified:

- `captures/audio/intro_frame_0000.png` (320x240 RGBA, 23,024 bytes)
- `captures/audio/intro_frame_0600.png` (320x240 RGBA, 57,550 bytes)

Real audio decoded 4,343,040 frames at 44.1 kHz stereo (about 98.48 s). `captures/` is gitignored.

```text
cargo test --test audio_backend audio_winmm_real_device_manual_smoke -- --ignored --nocapture
```

Result: passed. The real `waveOut` device opened, the background thread queued 10 buffers, pause/resume and reset worked, and drop joined the thread and closed the device.

```text
cargo test --lib --tests
```

Result: all test targets passed with 0 failures. Lib unit tests: 174 passed, 2 ignored (includes 9 new mixer tests). Integration tests: `tests/audio.rs` 36 passed, `tests/audio_cutscene.rs` 8 passed, `tests/audio_backend.rs` 6 passed and 1 ignored manual smoke, `tests/audio_ffmpeg.rs` 5 passed, and `tests/audio_real_data.rs` 4 ignored by default. All other existing library and integration tests passed.

### P6.5 remaining integration steps

1. Wire `AudioRuntime` in `src/app/common.rs` to `AudioEngine<SelectedSoundBackend>` or `AudioEngine<WinmmSoundBackend>` with fallback logging. App edits were outside the P6.5 file scope.
2. Present cutscene frames in the window layer with `current_cutscene_rgba`, handle any-input skip, and set `intro_played` on finish, skip, or error.
3. Cutscene audio is fed from `FfmpegAudioSource` through the streaming queue and synchronized against the video timeline (Wave 2 / #67).
4. Ambient and random `wsfx.dat` scheduling is wired to session area and cell transitions (Wave 2 / #84).
5. Add 3D pan/attenuation and EAX reverb if parity requires them.
6. Run an app-level focus-loss mute smoke check with the real backend.

## P8.8.3 Update — Multi-Part Dialogue Voice Audio (#113)

Status: implemented. Long dialogue lines now split into the original
200-character subtitle chunks and play every `<lineid><letter>.wav` voice part
in order.

- `src/dialogue/voice.rs` adds `VOICE_SUBTITLE_CHUNK_CHARS = 200` and
  `split_subtitle_parts` (period, then `,?!`, then space, with near-end
  snapping, matching original `0x621af4`).
- `src/dialogue/dialogue.rs` stores part chunks per active line, advances
  `voice_part`/`voice_file`/`part_text` together, exposes `LineView.part_text`
  and `sequence`, and returns the current chunk in `DialogueView.current_text`.
  Explicit `VoicePartMap` entries keep the injectable even-split path.
  `set_active_part_duration_ms` overrides the active part duration for
  windowed play.
- `src/audio/engine.rs` adds `voice_part_duration_ms` (WAV probe/cache) and
  forwards explicit `config.voice_language` to the backend at construction.
- `src/app/common.rs` routes each dialogue part with its probed WAV duration,
  arms the dialogue part timer from the same duration, and includes the line
  sequence in the route key so repeated lines restart audio.
- `src/session/mod.rs` stops the active voice on `skip_cutscene`.
- Tests: `tests/cases/core_data/dialogue.rs` splitter/chunk tests;
  `tests/cases/media_runtime/app_audio_cutscene.rs` three-part playback, skip,
  and missing-middle-part playback; ignored real-data tests in
  `tests/cases/real_data/dialogue_real_data.rs` and
  `tests/cases/real_data/app_audio_cutscene_real_data.rs` validating all 1,055
  shipped voice groups, `ah004b`/`ah004d`/`Hx0001`, real WAV durations, and
  skip cleanup. See `docs/notes/audio-backend.md` section 8 and
  `docs/notes/dialogue-implementation.md` for details.

### P6.5 verification summary

- Default headless behavior stays on `NullSoundBackend`. No default test opens a `waveOut` device.
- Device open failure is a typed error, not a panic. `SelectedSoundBackend` falls back to `NullSoundBackend` and keeps the error.
- Mixing math is pure and covered without a device.
- FFmpeg decodes real `intro.bik` frames and audio with clear errors for missing or failing FFmpeg.
- Cutscene presentation API is present-ready. Window and app wiring remain for P6.1/P6.7 integration.
