# Audio, Cutscene, and Main-Loop Notes (Phase 5.3)

Status: reverse-engineering survey of `SoulbringeVCnoeax.exe` (3,293,184 bytes, image base `0x400000`, 2000-04-20 build), `flags.dat`, `data\wsfx.dat`, `data\wavs.dat`, `data\wavs\**`, `data\eax0.dat`..`eax6.dat`, `data\eax.dat`, `data\intro.bik`, `data\script\*.s`, and the installed video/audio DLLs.

Method: Ghidra 12.2 headless against a temporary copy of the analyzed project (`vm-ghidra\sbvm`), using `ghidra/scripts/audio_Query.java` and read-only Python (`pefile`/`capstone`) checks. No game file was modified, and the original game was not launched.

Labels: **Verified** = read from code/data; **Likely** = strong inference from code shape or assets; **Open** = not proven.

---

## 1. Summary

- The game uses DirectSound directly, not Miles. It imports `DSOUND.DLL` (`DirectSoundCreate`, `DirectSoundEnumerateA`) and uses `WINMM.DLL` (`timeGetTime`).
- The executable has a built-in streaming sound library in `0x695xxx..0x69fxxx`. It mixes through DirectSound, uses 3D-style positional attenuation, and has an EAX property-set path (preset data in `data\eax0.dat`..`eax6.dat`).
- `flags.dat` is plain text. `SFX`, `MUSIC`, and `FRONTEND` gate the audio and intro paths. `SFX=0` and `MUSIC=0` skip DirectSound initialization.
- `wavs.dat` is a text table that maps 783 numeric/symbolic sound IDs to WAV files and two numeric parameters. `wsfx.dat` is a text table of 378 ambient/emitter/random world sound effects per area and level.
- Script sound commands exist in groups G4 and G6. They start SFX, loops, attached effects, music, voice lines, and global samples mute. Voice lines stream from `data\wavs\vo\<language>\<lineid><part>.wav`.
- `intro.bik` plays once from `FUN_0058b1a0`, called by `FUN_0058a100` only when `FRONTEND` (`0x0202f844`) is nonzero. `flags.dat` has `FRONTEND=1` in this install.
- Bink is loaded dynamically from `binkw32.dll` and falls back to `data\binkw32.dll`. The game calls Bink with the DirectSound sound system and copies frames into the renderer surface (`D3d7Lib` object at `0x036740b0`).
- `AviPlay.dll` and `AviPlayer.dll` both export only `CreateAviInterface`. The EXE contains no `AviPlay`, `AviPlayer`, or `.avi` string. They appear unused in this build.
- `data\eax.dat` (16 KiB, mostly zero) has no literal reference in the EXE. The referenced EAX data is `data\eax0.dat`..`eax6.dat`.

---

## 2. Configuration and Initialization

### 2.1 `flags.dat` parser (`FUN_0058c4f0`)

Path string: `flags.dat` (`0x0368f6c4`..). The parser uses the text scanner `FUN_006a936c` with keys such as `SFX=%d` (`0x0368f524`), `MUSIC=%d` (`0x0368f4e8`), and `FRONTEND=%d` (`0x0368f680`).

| Key in `flags.dat` | Global | Current value | Effect |
|---|---|---:|---|
| `SFX` | `0x0202f858` (byte) | `1` | Gates SFX requests and `wavs.dat` / DirectSound init |
| `MUSIC` | `0x0202f85c` (byte) | `1` | Gates `PlayMusic` / `PlayLoopedMusic` and music start |
| `FRONTEND` | `0x0202f844` (byte) | `1` | If nonzero, `FUN_0058a100` calls `FUN_0058b1a0` (intro Bink) at startup |
| `FULL` | `0x006b840c` | `1` | Fullscreen mode; shows `logo.bmp` splash |
| `TOMS_IN_CONTROLL` | `0x034fa720` | `64` (`0x40`) | Option bits (see main loop) |
| `EDITOR` | `0x035767e8` | `0` | Editor flag |
| `FINDCOL` | `0x0202f848` | `0` | Collision flag |
| `BPP` | `0x006b813c` | `8` | Render depth |
| `PROFILE` | `0x006b83ac` | `0` | Profiling flag |
| `AI_ON` | `0x02bb3c34` | `1` | AI and frame-time extrapolation gate |
| `SAFE_MOUSE` | not stored in a named global in this function | `1` | Mouse mode |
| `TOMS_LOCK` | `0x0202f838` | `0` | Launcher/start option |

**Verified**: required-looking keys fall back to defaults and delete the entry from the in-memory text buffer when missing. All checks are ASCII text. A clean-room loader only needs `SFX`, `MUSIC`, and `FRONTEND` for Phase 5.3 parity.

### 2.2 Sound subsystem init (`FUN_0067bb80`, `InitSFX`)

`FUN_0067bb80` runs once from startup (`FUN_0058a100` at `0x58a3f6`) and again from `FUN_00686dc0` (map/level reset). **Verified** flow:

1. If sound init is already active (`0x0200d51c != 0`), return.
2. Open `wavs.dat` (via `FUN_004551d8`). Read rows with format `%*s %s %f %d %*s` at `0x03691710`.
   - Slot capacity is 1024 entries.
   - `0x01ffdfd0`: `char[1024][32]` WAV filename table.
   - `0x02005fd0`: `float[1024]` first numeric parameter. Values are 0.5..1.0 in the shipped table; `FUN_005a5c9c` uses this float as the SFX volume scale.
   - `0x02006fd0`: `float[1024]` second numeric parameter, converted from an integer (0..1200; nonzero only on spell entries). Runtime use was not found.
3. Close `wavs.dat`. Load `eax0.dat`..`eax6.dat` from `data\` into seven 15-field records at `0x034fa15c` (stride `0x3c`). The format string is `"%d\n%f\n%f\n%d\n%d\n%f\n%f\n%d\n%f\n%d\n%f\n%f\n%f\n%d\n%d"` at `0x0367e5c0`.
4. If both `SFX` and `MUSIC` are zero, return without DirectSound init.
5. Call `FUN_006959b0` with a config record:
   - `device = 0`, `hwnd = DAT_036736e8`, option word `0x8000`, max voices `0x18` (24), extra value `3`.
6. Apply output format and listener configuration:
   - `FUN_0069a730` sets output format to 32000 Hz, 16-bit, 2 channels at `0x67bf25`, plus master volume `1000` (computed as `0x6b86c4 * 0x36a84b0` = `10.0 * 100.0`).
   - `FUN_00699a40` sets 3D listener properties (`0x43`, 1.0, 5.0).
7. Set `0x0200d51c = 1`.

`FUN_0054b350` and `FUN_00686dc0` tear down slots and sound objects, clear the 64 SFX slots, close stream objects, and call `FUN_00695380` (shutdown); `FUN_00686dc0` then calls `FUN_0067bb80` again.

### 2.3 Device, buffer, and EAX setup (`FUN_006959b0`)

**Verified**:

- DirectSound object: `DirectSoundCreate` (through import thunk at `0x0069d500`, or internal `FUN_00697fd0` path when option bits allow).
- Cooperative level: `IDirectSound::SetCooperativeLevel(hwnd, 2)` (`DSSCL_PRIORITY`-style value 2).
- Primary buffer: created with `DSBUFFERDESC` size `0x24`, flags `0x11`, format from `FUN_0069a730` (PCM 22050 Hz 16-bit stereo initially at `0x6959b0`, then 32000 Hz stereo from `0x67bb80`).
- 3D listener: `QueryInterface` with the 3D-listener interface and `SetDistanceFactor`.
- Low-level voice pool: 31 slots at `0x03672168`, stride `0x30` (`0x5d0 / 0x30 = 31`). `0x67bb80` requests `0x18` (24) usable voices.
- Stream refill thread: `FUN_0069c070` creates a Win32 thread at `FUN_0069be90` and sets priority `0xf` (time critical). The thread loops every 400 ms (`GetTickCount` + `Sleep`), enters critical section `0x03672110`, updates active streamed buffers, and leaves the section. `FUN_0069cb90` starts stream management.
- EAX: `FUN_00698090` writes 15 region fields to an `IKsPropertySet`-style interface at `0x03672758` (`0x80000000`..`0x8000000f`), then commits when field 14 is nonzero. GUID at `0x036aa4a4`. `FUN_00491464` clamps the requested region index to 0..6 and applies the matching `eaxN.dat` record. `FUN_00491400` disables EAX when `DAT_0357db9c` is nonzero, otherwise applies the current region.
- `FUN_005a5c9c` uses `wavs.dat` ID in EDX and a position pointer in EAX. It reads the volume float from `0x02005fd0[id]`, gets the filename from `0x01ffdfd0 + id*32`, and calls `FUN_005a6f40`.

EAX region presets (`data\eax*.dat`, 15 values each):

| File | Values (first 6 shown) |
|---|---|
| `eax0.dat` | `19, 75.0, -999999, -999999, -2000, -999999` |
| `eax1.dat` | `15, 7.5, 0.6, -1549, -1127, 0.66` |
| `eax2.dat` | `4, -999999, -999999, -999999, -999999, -999999` |
| `eax3.dat` | `13, 13.5, 0.97, -1549, -423, 2.34` |
| `eax4.dat` | `18, 10.76, 1.0, -986, -1690, 2.06` |
| `eax5.dat` | `5, -999999, -999999, -999999, -845, 1.78` |
| `eax6.dat` | `8, -999999, -999999, -999999, -2000, -999999` |

**Likely**: these are seven reverb/environment presets (EAX environment IDs and property values). The `noeax` executable still contains the EAX code and data; no compile-time removal was seen.

### 2.4 EAX / debug hooks

- `loadeax` (`0x0367f0c0`) is referenced inside the large map/level loader `FUN_00496ea8` at `0x497958`; it appears to be a debug/cheat path that calls EAX region loading.
- `opteax` (`0x036a240c`) is referenced inside `FUN_0064f040` at `0x65571b` (script/console command table).
- `stopmusic` (`0x0367f388`) at `0x49726f` and `musicloop` (`0x0367eedc`) at `0x49880d` are also console/map-loader debug commands.
- `EAX Region = ` (`0x03681860`) at `0x4cdb24` is part of the `lookdoor` debug command output.

---

## 3. Data File Formats

### 3.1 `wavs.dat` (`data\wavs.dat`, 29,421 bytes)

Text format. **Verified** parser in `FUN_0067bb80`:

```text
%*s %s %f %d %*s
```

Each non-empty line has this logical row:

```text
<index><WAV_ID>    <wavfile>    <float volume>    <int second>    // comment
```

- The first token is `<decimal index><symbolic ID>` (for example `0WAV_DOORLOCKED`).
- `<wavfile>` is a WAV basename in `data\wavs\` (or `none`).
- `<float volume>` is 1.0 for most rows and 0.5..0.9 on some rows.
- `<int second>` is 0 for most rows and 50..1200 on spell/combat rows.
- Comments after `//` are unused.
- Shipped count: 783 rows, indices `0..782`.
- 281 rows have `none` as the file. Three non-`none` files are absent from `data\wavs\`: `ig_106.wav` (row 2), `m-f-ex1.wav` (row 718), `scaree.wav` (row 766).
- The symbolic names match gameplay sound IDs such as `WAV_DOORLOCKED`, `WAV_FIREBALLSTART`, `WAV_PLAYEROUCH`, `WAV_BOWFIRE`, `WAV_WS_RAIN*`, `WAV_SA*`, `WAV_DA*`.

**Open**: the second numeric column has no runtime reader found. It may be a legacy range, priority, or attenuation value.

### 3.2 `wsfx.dat` (`data\wsfx.dat`, 12,564 bytes)

Text format loaded by `CNewSoundFXEditor::LoadSetup` at `FUN_005fd3f0`, with per-record reader `FUN_005fd630`. **Verified**:

```text
<header count>
<wav> <area> <level> <freq> <mode> <volume>
...
```

- Header count: `378`.
- 378 records. Fields are 3 strings then 3 integers (`m_lpszWav`, `m_lpszArea`, `m_lpszLevel` per the loader's own error strings).
- `mode`: `0 = emitter`, `1 = random`, `2 = ambient` (verified from report formatting at `0x5fc7d7..0x5fc852` and runtime checks in `FUN_0061e034` / `FUN_005848c4`).
  - Counts in shipped file: mode 0 = 111, mode 1 = 237, mode 2 = 30.
- `<freq>` in seconds (used by random mode: `rand() * freq * 1000`).
- `<volume>` is 0..100 percent.
- `<area>` values include `bell`, `tower`, `water`, `fire`, `river1`, `all`; `<level>` values include `hadesrim`, `blood`, `emoors`, `constep`, `eriv`, `ash`, `newshad`.
- Loader initializes missing fields to `freq=10`, `vol=100`.

**Default record** (`FUN_005fd600`): `[wav, area, level] = 0`, `freq = 10`, `mode = 0`, `volume = 100`, runtime fields `0`.

### 3.3 Runtime world SFX (`FUN_005848c4`, `FUN_00584764`, `FUN_0061e034`, `FUN_0061e624`)

- `FUN_005848c4` is called from the game frame loop (`0x5ee5ed` or via linked area record). It processes active area sound lists:
  - `FUN_0061e034`: handles mode `2` (ambient). It checks the player's current cell/area and triggers the sound at the listener's cell position with a 5000 ms cooldown. It stops the sound when the player leaves the cell.
  - `FUN_0061e624`: handles mode `0` (emitter). It triggers when the player enters the cell or area (map/cell id at `0x4ed0b8`).
  - Inline loop in `FUN_005848c4`: handles mode `1` (random). It uses `timeGetTime` and `_rand()` to wait for a random interval between 0 and `freq*1000` ms, then plays the sound through `FUN_005a2cd0`.
- `FUN_00584764` runs each frame and removes one-shot SFX entries whose sound has finished (`FUN_006962d0`).
- `NextAreaSFXRandom` (`0x5c0513`) sets `0x034fac1c = 1`. In `FUN_005a2cd0`, a nonzero flag makes the area sound use `FUN_00486b2c` to choose a random point instead of the nearest point in the area.

**Likely**: ambient world SFX are loaded from `wsfx.dat` during level/area load. The editor code uses the same `CSoundFX` loader; the exact loader call site per level was not fully traced.

### 3.4 WAV assets (`data\wavs\**`, 2,380 files)

**Verified** by header inspection:

- All files are RIFF/WAVE PCM 16-bit (`fmt tag 1`).
- Root `data\wavs\`: 593 files, mostly 22050 Hz mono; 15 are 44100 Hz mono; 8 are 22050 Hz stereo; 1 is 11025 Hz mono.
- `data\wavs\music\`: 19 files, all 22050 Hz stereo 16-bit. Sizes range from ~1.7 MB to ~17.2 MB.
- `data\wavs\screams\`: 494 files under 43 two-letter group folders (`AM`, `AS`, ...), with `death`, `long`, `short` subfolders; 494 files are mono 22050 Hz except 9 at 44100 Hz.
- `data\wavs\vo\`: 6 language folders (`dutch`, `english`, `french`, `german`, `italian`, `spanish`). `english` has 1,265 files, all 22050 Hz mono 16-bit, named `<lineid><letter>.wav` (for example `ad0001a.wav`, `ad0011a.wav`/`b`/`c`).
- Script-referenced SFX WAVs: 62 distinct filenames, all present in `data\wavs\`.
- Script-referenced music WAVs: four are absent from `data\wavs\music\`: `rpg13.wav`, `rpg25.wav`, `rpg29.wav`, `rpg32.wav`. `PlayMusic 0` also appears in scripts as a stop sentinel.

### 3.5 Voice path and language selection

`FUN_006871a0` builds the path globals at startup:

- `0x03559130` = `<exe_dir>\data` (used to restore the working directory).
- `0x0347a34c` = `<exe_dir>\data\wavs`.
- `0x03559230` = `<exe_dir>\data\wavs\vo\<language>` (after `FUN_00686c00`).
- `0x0347a54c` = `<exe_dir>\data\wavs\music`.
- `lang.dat` (`data\lang.dat`) contains `english e`. `FUN_00686c00` parses it, selects the language directory name (`english` in this install), and appends it to `0x03559230`.
- If the local voice path is not found, `FUN_006871a0` scans drive letters with `GetDriveTypeA` and builds a fallback CD layout path `X:\data\wavs\vo\<language>`.
- `FUN_006871a0` also loads `paths.dat` area/level names into tables at `0x035376fc`.

Voice playback (`FUN_0054b1b8`, called by `Say`/`QuickSay`/`UnimportantSay` handlers):

1. If `0x0200d51c == 0` (sound engine off), return 0.
2. Stop the previous voice stream with `FUN_0067f910`.
3. Temporarily change the process working directory to `0x03559230` with `FUN_004d8944` (`SetCurrentDirectoryA` wrapper at `0x006b54f6`). This explains why the request contains only `<lineid><letter>.wav`.
4. Copy `<lineid + part-letter>.wav` into the voice request object at `0x020081e0` (size `0x210`). Set flags/volume field `0x02008308 = 4`.
5. Call `FUN_00696900` to open and parse the WAV stream, then `FUN_00697270` to start playback.
6. Restore the working directory to `0x03559130` (`<exe_dir>\data`).

**Verified**: voice request object `0x020081e0`, music object `0x02007fd0`.

Clean-room note: do not copy the process-wide `chdir` pattern. Build the full path directly from `lang.dat` and the line ID.

---

## 4. Sound Playback Engine

### 4.1 Two playback modes

**Verified**:

1. **Streamed WAV objects** (`FUN_00696900` open, `FUN_00697270` start, `FUN_00697ad0` stop/release, `FUN_00697c80` playing query, `FUN_00697e30` stop all, `FUN_00697f20` close/release):
   - Used for voice (`0x020081e0`) and music (`0x02007fd0`).
   - `FUN_00696900` parses the RIFF header manually: reads `0x24` bytes, checks `fmt` chunk size, seeks to `0x14 + fmt_size`, scans chunks for `data` (`0x036aa560`), stores sample rate/channels/bits/data offset/data size, and allocates a streaming buffer. All shipped files use PCM format tag 1; the special `0x2219` branch was not triggered.
   - `FUN_00697270` starts playback from disk using the streaming buffer and the shared 400 ms refill thread `FUN_0069be90`.
   - `FUN_00697e30` stops all streamed objects and is called by slot teardown.
2. **Cached game SFX slots** (`0x5a6f40`, `0x5a7b88`, `0x698eb0`, `0x699c30`):
   - `FUN_005a6f40` handles game/script SFX requests. It checks abort/menu flags, `0x0200d51c`, `SFX` flag, and `SamplesOff` (`0x0200d524`).
   - It searches 64 game slots at `0x020083f0` (stride `0x130` = 304 bytes per slot). If the same filename is already active, it reuses that slot (and can update its spatial position). Otherwise it picks an empty slot. If all 64 are busy, it picks a random slot (`_rand() & 0x3f`) and restarts it.
   - `FUN_005a7b88` clears a slot, stores the filename, sets `state = 12` and volume/envelope fields, and calls `FUN_00698eb0`.
   - `FUN_00698eb0` opens the WAV, parses the header, reads the entire file into a heap buffer (`malloc(data_size)`), and registers the slot with `FUN_0069c1f0`.
   - `FUN_00699c30` allocates or reuses a low-level DirectSound voice slot (`FUN_0069cbb0`) with loop flag (`0x10`), volume, pan, frequency, and buffer data, then starts it with `DSBPLAY_LOOPING` when the loop bit is set.
   - `FUN_0069a670` updates a playing slot's 3D position/volume (`FUN_0069a4dc`). `FUN_0069a6c0` sets playback.

### 4.2 Volume, pan, and spatialization

- Default script handler volumes are `1.0f` (`0x03693f94`..`0x03693fb8` and `0x03694010`..`0x03694020`).
- `Attach*` volume is `<percent> * 0.01` (double constants at `0x03693fc0`..`0x03694008`, all `0.01`).
- The positional wrappers (`FUN_005a3b6c`, `0x5a2610`, `0x5a2cd0`, `0x5a35a0`, `0x5a2070`, `0x5a4220`) compute attenuation and left/right balance from the source position and listener position/screen tile data:
  - Map/screen coordinates are fixed-point units of 256 per tile.
  - Distances are clamped to the visible window bounds `(DAT_03559124 - 2)*256`, `(DAT_03559128 - 2)*256`.
  - The result is an 8-bit pan value (0..255) and volume scale passed to `FUN_005a6f40` in `EDX`/`EAX`/`ECX`/`ST0`.
- `FUN_005a6f40` stores `local_dc = 0x24` for one-shot playback and `0x34` when the loop byte (`CL`) is nonzero. Bit `0x10` maps to `DSBPLAY_LOOPING`.
- Global master scale globals: `0x006b86b8`, `0x006b86bc`, `0x006b86c0` are `10.0f`; `0x0368b8b8`, `0x03691760`, `0x036a84b0` are `100.0f`. Stream volume is computed as their product (`1000` at defaults).

### 4.3 Object and slot globals

| VA | Role |
|---|---|
| `0x020083f0` | 64 game SFX slots, stride `0x130`; first 260 bytes hold filename |
| `0x0200d0f0` | 64 slot state/volume parameter pairs (8 bytes per slot) |
| `0x0200cff0` | 64-byte slot release/stop flags |
| `0x0200d528` | 64-entry attached-SFX name array (stride `0x14`) |
| `0x0200d568` | Attached-SFX data array (stride `0x50`): type byte, `u16` target, float volume, loop flag |
| `0x0200e928` | Attached-SFX count (max 64) |
| `0x020081e0` | Voice stream object (`0x210` bytes) |
| `0x02007fd0` | Music stream object (`0x210` bytes) |
| `0x0200d40c` | Pending/current music filename buffer |
| `0x0200d3fc` | Music start pending flag (byte) |
| `0x0200d50c` | Music loop flag (byte; 1 for `PlayLoopedMusic`) |
| `0x0200d3f8` | Music fade accumulator (float) |
| `0x0200d524` | `SamplesOff` flag (byte; 1 = block new game SFX) |
| `0x0200d51c` | Sound subsystem initialized flag (byte) |

### 4.4 Music state machine

**Verified**:

- `PlayMusic <file>` handler `0x5ed848` (in G4 `0x5eb490`):
  - Requires token count 2.
  - If `0x0200d51c == 0`, return.
  - Copy `<file>` to `0x0200d40c`, set `0x0200d3fc = 1`, set `0x0200d50c = 0`.
- `PlayLoopedMusic <file>` handler `0x5c0a99` (in G6 `0x5beb90`):
  - Same buffer copy, sets `0x0200d3fc = 1` and `0x0200d50c = 1`.
- Per-frame music update `FUN_00423f50` (called from `FUN_005edbd4` at `0x5ee5f2`):
  - Returns if sound init is off or `MUSIC` flag is zero.
  - Calls `FUN_005a6ba0` to handle the fallback timer.
  - If `0x0200d3fc != 0`, advances `0x0200d3f8` by `DAT_0355912c * 0.02`, clamped to the threshold from `0x03677d90`/`0x03677d94`.
  - If the current music object is still playing, fades its volume via `FUN_00696430`.
  - Once the accumulator reaches `0x03677da8`, calls `FUN_005a6c28` to close the old stream and open the new track.
- `FUN_005a6c28` (music start helper):
  - Checks sound init, `MUSIC` flag, and non-null filename.
  - If a music stream is playing, closes it with `FUN_00697f20`.
  - Copies the filename to `0x0200d2f8`; if the filename equals `"None"` (`0x03691758`), returns without opening a new track.
  - Builds primary path `<exe_dir>\data\wavs\music\<file>` and fallback `<exe_dir>\data\wavs\MUSIC\<file>`.
  - Opens with mode `"rb"`. If open fails, returns without clearing `0x0200d3fc` (so a missing track leaves the pending flag set; `PlayMusic STOP!` and `PlayMusic 0` therefore stop current music and then retry a missing file each frame unless the state changes).
  - On open success: copies the path into `0x02007fd0`, sets flags `4`, ORs `0x10` when loop flag is nonzero, calls `FUN_00696900` and `FUN_00697270`, clears `0x0200d3f8` and `0x0200d3fc`.
- `PlayMusic STOP!`: scripts use `PlayMusic STOP!` (5 occurrences) and one `PlayMusic 0`. No special string handling exists in the handler. The string becomes a nonexistent filename. `FUN_005a6c28` stops the current stream first and then fails to open the track. Thus it behaves as "stop current music".
- `FUN_00686d80` sets `0x0200d514 = GetTickCount() + seconds*1000` and `0x0200d518 = 1`. `FUN_005a6ba0` switches the pending track to `"None"` (`0x0369173c`) after that deadline. Caller: `FUN_00496ea8` (map/level load). **Likely** a timed fallback to silence when entering a map with no music.

### 4.5 Stop, fade, samples mute, and attach

- `StopSFX <wav>` handler `0x5c04a9` -> `0x5c2e48` -> `FUN_00679430(argv[1])`:
  - `FUN_00679390` searches active game slots by name and calls `FUN_00696630` on matches (stops playback immediately).
  - Then removes matching names from the 64-entry attached list at `0x0200d528`.
- `FadeSFX <wav>` handler `0x5c04dc` -> `FUN_005a6554`:
  - Searches active slot names and marks slot state `= 1` in the slot state array.
  - Removes matching attached entries from `0x0200d528`.
  - **Open**: exact fade curve and state `1` consumer were not traced; it is treated separately from `StopSFX`.
- `SamplesOn` / `SamplesOff` handlers `0x5c2732` / `0x5c26f9`:
  - Set `0x0200d524 = 0` / `1`.
  - `SamplesOff` blocks new one-shot/game SFX in `FUN_005a6f40` and `FUN_005a3b6c`. It does not gate `PlayMusic` (`FUN_005a6c28`) or voice (`FUN_0054b1b8`). Already playing SFX continue.
- Attach runtime:
  - `FUN_005a6b10` appends an attached sound record (name, type byte, `u16` target/cell, volume float, loop byte) to the 64-entry table at `0x0200d528`/`0x0200d568`.
  - `FUN_0061e034` / `FUN_0061e624` process attached area/object/emitter entries on area or cell change; `FUN_0061ef3c` handles the area variant.
  - `AttachSFX*` uses loop flag 0. `AttachLoopSFX*` uses loop flag 1. Both accept an optional volume percent.

---

## 5. Script Commands (Sound, Music, Voice)

All command names compare case-insensitively (`FUN_006aa3d0`). `G6` is `0x005beb90`; `G4` is `0x005eb490`.

### 5.1 SFX commands (G6)

| Command | Args | Handler VA(s) | Notes |
|---|---|---|---|
| `PlaySFX` | `<wav>` | `0x5bf7da` | Calls `0x5a3b6c(wav, loop=0, vol=1.0)`. Default one-shot at listener/zero position. |
| `PlaySFXPerson` | `<wav> <person>` | `0x5bf819` | Calls `0x5a2610`; looks up character name in `0x0365ad2c`/count `0x03575f3c`; unknown name = no sound. |
| `PlaySFXPosid` | `<wav> <posid>` | `0x5bf85b` | Calls `0x5a35a0`; positional sound at posid location. |
| `PlaySFXArea` | `<wav> <area>` | `0x5bf89d` | Calls `0x5a2cd0`; nearest point in named area. |
| `PlaySFXObject` | `<wav> <object>` | `0x5bf8df` | Calls `0x5a2070`; object lookup. |
| `PlayLoopSFX` | `<wav>` | `0x5bf921` | `0x5a3b6c` with loop=1. |
| `PlayLoopSFXPerson` | `<wav> <person>` | `0x5bf963` | `0x5a2610` with loop=1. |
| `PlayLoopSFXPosid` | `<wav> <posid>` | `0x5bf9a8` | `0x5a35a0` with loop=1. |
| `PlayLoopSFXArea` | `<wav> <area>` | `0x5bf9ed` | `0x5a2cd0` with loop=1. |
| `PlayLoopSFXObject` | `<wav> <object>` | `0x5bfa32` | `0x5a2070` with loop=1. |
| `AttachSFX` | `<wav> [percent]` | `0x5bfa77` (4-token form), `0x5bfe40` (2-token form), `0x5c00db` | Default percent 100. Registers a one-shot when target area/cell becomes active. |
| `AttachSFXPerson` | `<wav> [percent] <person>` | `0x5bfadd`, `0x5bfe89`, `0x5c0141` | Person target lookup. |
| `AttachSFXPosid` | `<wav> [percent] <posid>` | `0x5bfb3c`, `0x5bfecb`, `0x5c01a0` | Posid target lookup. |
| `AttachSFXArea` | `<wav> [percent] <area>` | `0x5bfb9b`, `0x5bff0d`, `0x5c01ff` | Area target lookup. |
| `AttachSFXObject` | `<wav> [percent] <object>` | `0x5bfbf8`, `0x5bff47`, `0x5c025c` | Object target lookup. |
| `AttachLoopSFX` | `<wav> [percent]` | `0x5bfc57`, `0x5bff89`, `0x5c02bb` | Same as `AttachSFX` with loop=1. |
| `AttachLoopSFXPerson` | `<wav> [percent] <person>` | `0x5bfcbd`, `0x5bffd2`, `0x5c0321` | Loop=1. |
| `AttachLoopSFXPosid` | `<wav> [percent] <posid>` | `0x5bfd1f`, `0x5c0017`, `0x5c0383` | Loop=1. |
| `AttachLoopSFXArea` | `<wav> [percent] <area>` | `0x5bfd81`, `0x5c005c`, `0x5c03e5` | Loop=1. Corpus uses this form: `AttachLoopSFXArea ig_253.wav 50 fire1` (9 uses). |
| `AttachLoopSFXObject` | `<wav> [percent] <object>` | `0x5bfdde`, `0x5c0096`, `0x5c0447` | Loop=1. |
| `StopSFX` | `<wav>` | `0x5c04a9` | Immediate stop by name and detach matching entries. |
| `FadeSFX` | `<wav>` | `0x5c04dc` | Fade/stop request by name and detach matching entries. |
| `NextAreaSFXRandom` | none | `0x5c0513` | Sets `0x034fac1c = 1`. |
| `SamplesOn` / `SamplesOff` | none | `0x5c2732` / `0x5c26f9` | Clear/set `0x0200d524`. 11 uses of each in scripts. |

**Note on triple handler VAs**: the same attach command name appears in three compare chains inside G6 with different token-count checks. The two-count forms omit the optional percent argument and use volume `1.0`. The third chain repeats the three/four-token form with the same 0.01 multiplier. For clean-room purposes, support `<wav> [percent] [target]` with default percent 100.

**Important argument order**: for attach commands with a target, the percent argument is between `<wav>` and `<target>`: `<wav> <percent> <target>`. `PlaySFX*` variants do not take a volume argument.

### 5.2 Music and voice commands

| Command | Group / handler VA | Behavior |
|---|---|---|
| `PlayMusic` | G4 / `0x5ed848` | Set filename, loop flag 0, pending flag 1. `STOP!` stops current music by failed open. |
| `PlayLoopedMusic` | G6 / `0x5c0a99` | Set filename, loop flag 1, pending flag 1. |
| `Say` | G4 / `0x5eda10`, `0x5ed998` | Start voice line `<lineid>a.wav` with important=1, then block until speaking flag clears. See `dialogue.md`. |
| `QuickSay` | G4 / `0x5ed96d`, `0x5ed941` | Start line, do not wait. |
| `UnimportantSay` | G4 / `0x5ed919`, `0x5ed8f0` | Ignore if already speaking. |
| `UUSay` | G4 / `0x5ed893` | Wait until current line ends. |

Voice part advance (`FUN_00454e34`) increments the part letter (`a`, `b`, `c`, ...) and calls `FUN_0054b1b8` again for `<lineid><letter>.wav`. The completion duration is derived from audio timing and text layout. Script parsing ignores line continuations in the line-based VM (multiline-looking `PlaySFXPosid` hits are line-continuation artifacts in text inspection, not extra arguments).

### 5.3 Sound-related predicates

| Predicate | Handler VA | Behavior |
|---|---|---|
| `ISPLAYING-<wav>` | `0x5c3350` | Strips prefix, then `FUN_00517b04(name)` searches active game slots (`0x020083f0`) with `FUN_006962d0` and returns 1 if any active match exists. |
| `SPEAKING` | `0x5f1520` | Reads `0x0213f46c` (voice/dialogue active). |

---

## 6. Cutscene / Bink Handling

### 6.1 Intro trigger and control flow

`FUN_0058b1a0` (`0x0058b1a0`) is the intro player.

- Called only by `FUN_0058a100` at `0x58a14e` when `DAT_0202f844` (`FRONTEND`) is nonzero. `flags.dat` has `FRONTEND=1`.
- First call in `FUN_0058a100`, before most UI/game setup calls and before the final main loop.
- Loads `binkw32.dll` with `LoadLibraryA`:
  - First try `"binkw32.dll"` (`0x0368f41c`); on failure try `"data\\binkw32.dll"` (`0x0368f3f0`). If both fail, return silently.
  - Installed files: root `BINKW32.DLL` (199,680 bytes) and `data\bink32.dll` (167,936 bytes). Root `BINKW32.DLL` is found by the first name; `data\binkw32.dll` is absent in this install. Both DLLs export the decorated Bink 1 API (`_BinkOpen@8`, `_BinkOpenDirectSound@4`, `_BinkCopyToBuffer@28`, etc.).
- Resolves these ten exports with `GetProcAddress` into globals `0x01e4cf90..0x01e4cfb4`:

| Global | Export | Use |
|---|---|---|
| `0x01e4cf90` | `_BinkOpenDirectSound@4` | Passed to `_BinkSetSoundSystem` |
| `0x01e4cf94` | `_BinkSetSoundSystem@8` | Called immediately with `(BinkOpenDirectSound, 0)` |
| `0x01e4cf98` | `_BinkOpen@8` | Opens movie path with flags 0 |
| `0x01e4cf9c` | `_BinkWait@4` | Frame readiness/pacing |
| `0x01e4cfa0` | `_BinkClose@4` | Closes movie |
| `0x01e4cfa4` | `_BinkDoFrame@4` | Decodes current frame |
| `0x01e4cfa8` | `_BinkPause@8` | Resolved, never called in `0x58b1a0` |
| `0x01e4cfac` | `_BinkCopyToBuffer@28` | Copies frame to video surface |
| `0x01e4cfb0` | `_BinkDDSurfaceType@4` | Gets surface type |
| `0x01e4cfb4` | `_BinkNextFrame@4` | Advances to next frame |

- Calls `FUN_006288d0` before opening. It calls `_BinkDDSurfaceType(renderer_surface)` and rejects result `-1` or `7` with an error dialog. Otherwise stores `type | 0x40000000` in `0x01e4cf88`.
- Opens the movie:
  - First tries `"intro.bik"` (`0x0368f340`) when `0x01e4cfb8 == 0`.
  - If that fails, tries `"data\\intro.bik"` (`0x0368f330`) when `0x01e4cfb8 == 0`.
  - If `0x01e4cfb8 != 0`, returns immediately. This global is a process-local "already skipped" flag; it is not in `flags.dat` and resets on every process launch.
- Skips one frame of playback if `_BinkWait` returns 0:
  1. Call `_BinkDoFrame`.
  2. Zero a 0x6c-byte `DDSURFACEDESC2` (27 dwords), set `dwSize = 0x6c`.
  3. Hide cursor (`SetCursor(0)`).
  4. Lock the renderer surface through `DAT_036740b0` vtable slot `+0x64` (`Lock`/`GetSurface`), retrying while the call returns `0x8876021C` (`DDERR_WASSTILLDRAWING`).
  5. Call `_BinkCopyToBuffer(bink, surface_ptr, pitch, height, x, y, surface_type | 0x40000000)`.
  6. Unlock the surface through vtable slot `+0x80`.
  7. If `bink->field_0x0c == bink->field_0x08` (current frame equals frame count), set done flag `0x01e4cf78 = 1`; else call `_BinkNextFrame`.
- Message/input pump each loop iteration:
  - `FUN_0069e7a0` processes Win32 messages (`PeekMessageA`, `GetMessageA`, `TranslateMessage`, `DispatchMessageA`) and waits with `WaitMessage` until `DAT_0367369c` is set by `FUN_0069e8d0`/window input path.
  - After the pump, `FUN_0069daf0` returns `DAT_03673618 != DAT_03673614` (input event ring buffer has unread events). `FUN_0069d880` fills that 4-entry ring from DirectInput device data; `FUN_0069db10` sets `DAT_03673614 = DAT_03673618`.
  - If any input event is pending: call `FUN_0069db10`, set `0x01e4cfb8 = 1` (skip flag), set `0x01e4cf78 = 1` (done).
  - No specific key filter was identified. **Verified**: any unread input event skips.
- Optional `Sleep(1)` after each loop when `DAT_01e4cf8c != 0`. This BSS global has no writer in the EXE; it is zero in normal execution.
- End of playback: close movie (`_BinkClose`), `ShowCursor(1)`, `FreeLibrary`.
- Copy coordinates `DAT_01e4cf7c` and `DAT_01e4cf80` are BSS globals with only read references; they are zero unless written by a path not found. So the copy destination is (0,0) in the locked surface.
- The loop is duplicated for the relative and `data\` paths; both copies are functionally identical.
- Alternate player `FUN_00628930(path)` takes a caller-supplied path. It has no static callers and no data-pointer references found. It uses the same frame loop, `FUN_00628a00` copy helper, and `0x01e4cfb8` check. **Likely** dead/unused code.

### 6.2 Bink file and audio facts

From `docs/notes/bink.md` and `src/data/bink.rs` (metadata verified):

- File: `data\intro.bik`, 23,774,996 bytes, `BIKh` (Bink 1 revision h).
- 320x240, 25/1 fps, 2461 frames, 98.44 s.
- Video flags 0 (no alpha, no grayscale, scaling 0), packed YUV420p in file.
- One audio track: 44,100 Hz stereo, flags `0xe000` (prefer 16-bit, stereo, RDFT), track ID 0, max decoded chunk 138,240 bytes.
- Only frame 0 is a keyframe.
- No other `.bik` or `.bk` files exist in `data\`.

### 6.3 Cutscene audio handling

- The game installs Bink's DirectSound sound system with `_BinkSetSoundSystem(_BinkOpenDirectSound, 0)` before `_BinkOpen`.
- Bink handles its own audio track and synchronization inside `_BinkWait`/`_BinkDoFrame`. The EXE has no separate mixing, volume, or mute path for intro audio in `FUN_0058b1a0`.
- `SFX`/`MUSIC` flags are not checked in `FUN_0058b1a0`. **Open**: how a disabled/no-DirectSound configuration affects intro audio. Bink's `BinkOpenDirectSound` may fail or play silently.
- No `_BinkPause` call, no seek call, no Bink track selection call, no Bink buffer/scaling API call in the EXE.

### 6.4 Other video paths

- `AviPlay.dll` and `AviPlayer.dll` both export `CreateAviInterface`. The EXE contains no reference to either name or `.avi`.
- `data\intro.exe` (23,916,032 bytes) exists but is not referenced by the EXE strings surveyed. **Likely** a standalone intro/bink player or leftover tool, not used by the game loop.
- `BINKW32.DLL` at root is the one loaded by `LoadLibraryA("binkw32.dll")` on a normal install.

---

## 7. Main Loop and Performance Findings

### 7.1 Startup and main loop structure

- `FUN_0058a100` main entry:
  - If `FRONTEND != 0`, calls `FUN_0058b1a0` (intro).
  - Initializes renderer, UI, fonts, scripts, `InitSFX` (`FUN_0067bb80` at `0x58a3f6`), dialogue, level.
  - Enters an infinite loop:
    ```text
    do {
        FUN_0058a820();   // input/controls
        FUN_0058ac70();   // timer atoms, VIG polling, FUN_005edbd4()
    } while (true);
    ```
- `FUN_0058ac70`:
  - Calls `timeGetTime()`, computes elapsed ms since `0x01e4cff0`, clamps negative deltas to 0.
  - Updates six timer accumulators (`TENTHSEC` 100 ms, `HALFSEC` 500 ms, `ONESEC` 1000 ms, `FIVESEC` 5000 ms, `TENSEC` 10000 ms, `ONEMIN` 60000 ms).
  - Polls VIG blocks.
  - Calls `FUN_005edbd4()` once.
  - Clears timer flags.
- `FUN_00589de0` (frame timing, called inside `FUN_005edbd4` at `0x5ee4eb`):
  - Reads `GetTickCount()`.
  - When `DAT_034fa720 & 4 == 0` (normal flags.dat value `0x40`), stores `DAT_0355912c = elapsed_ms / 30`, clamped to `1..4`.
  - When bit 4 is set, enters a `GetTickCount()` busy-wait loop until `DAT_006b85f4` ms pass.
  - Updates day/night/time globals `_DAT_00709bf0` and `DAT_006b83c8` per frame.
  - No `Sleep` in the normal main-loop path.
- `FUN_005edbd4`:
  - Large update/render routine, called once per frame and also invoked inside blocking script waits (`Wait`, `Say`, `UUSay`, `GetChoice`, `UUComplete`, dialogue pumps).
  - Uses `RDTSC` timing blocks at many points (`rdtsc` at `0x5edbeb` and many later checkpoints), storing counts in profiler buffers. Per-frame labels include `Script` (`0x3697758`) and others.
  - Calls per-frame systems including frame timing `0x589de0`, music update `0x423f50`, area/world SFX `0x5848c4` / `0x584764`, script messages, UI, and renderer scene end.
- `FUN_0058a820` is input/controller handling; it does not pace frames.
- Presentation cadence is therefore driven by the renderer present/vsync path and CPU speed. The game loop has no fixed 30/60 Hz limiter in the shipped flags configuration; the fixed-rate branch requires `DAT_034fa720 & 4`.

### 7.2 Audio thread and caching costs

- Sound init starts a time-critical thread at `FUN_0069be90`:
  - Sleeps until `400 ms` pass between scans (`Sleep(400 - elapsed)`).
  - Scans active streamed buffers under critical section `0x03672110`, updates DirectSound play positions and refills buffers.
  - Stops when `DAT_03672160` is set.
- Main thread sound calls lock critical sections (`0x03672110`, `0x03672128`) around active-stream operations.
- Game SFX first use loads the complete WAV into heap (`FUN_00698eb0`) and caches it in one of 64 slots. There is no separate persistent bank cache. Repeated plays of the same active name reuse the slot. Playing more than 64 simultaneous names causes random slot replacement.
- Voice and music use streaming objects (`0x020081e0`, `0x02007fd0`) and do not stay in the 64 game slots.
- All 2,380 WAV files are uncompressed PCM 16-bit, so no decoding library is needed for SFX/music/voice in a clean-room build.

### 7.3 Headless and determinism notes

- If `SFX=0` and `MUSIC=0`, `FUN_0067bb80` returns before DirectSound initialization and leaves `0x0200d51c = 0`. All sound/music/voice APIs then no-op and return 0.
- `SamplesOff` affects only new game SFX requests, not music or voice.
- `_rand()` is used for free-slot choice, random ambient sound timing, and random area position. This randomness is confined to audio and does not change gameplay state.
- The voice `chdir` pattern mutates process-global state. A headless or multithreaded clean-room implementation must avoid it.

---

## 8. Clean-Room Implementation Requirements (Phase 5.1 / 5.3)

### 8.1 Minimum parsing

1. **`flags.dat`**: parse line-oriented `KEY=VALUE` ASCII. Read `SFX`, `MUSIC`, `FRONTEND`. Treat missing audio flags as 0.
2. **`wavs.dat`**: split each line before `//`; skip the first token; read token 2 as WAV basename, token 3 as volume float, token 4 as integer. Preserve table index order (`0..782`) if gameplay sound IDs are needed. Missing file or `none` means silent no-op.
3. **`wsfx.dat`**: read first line count, then `<wav> <area> <level> <freq> <mode> <volume>`. Mode constants: `0` emitter, `1` random, `2` ambient. Store records by `(level, area)`.
4. **Voice paths**: read `lang.dat` (`<language_dir> <prefix>`), compose `<data>/wavs/vo/<language_dir>/<lineid><part>.wav`. Do not use `chdir`. Use `part = a`, then `b`, `c`, ... for multipart lines.
5. **Music paths**: `<data>/wavs/music/<name>` with fallback `<data>/wavs/MUSIC/<name>` for case-sensitive filesystems. Treat `STOP!`, `0`, and `None` as stop/clear pending track. Missing files are silent and should clear the pending start flag in the clean-room implementation to avoid repeated open attempts.
6. **WAV**: support PCM 16-bit little-endian at 11025/22050/44100 Hz, mono or stereo. All shipped files are PCM16.
7. **Bink**: reuse `src/data/bink.rs` metadata reader. No Bink DLL is needed.

### 8.2 Playback behavior

- **SFX**: support one-shot and looping requests with optional volume percent (`0..100`), optional positional pan/attenuation from map coordinates, and 64-slot replacement semantics. Cache decoded PCM per active slot. `StopSFX` stops matching active loops and removes attached entries. `FadeSFX` may share stop behavior in parity mode; exact fade curve is polish. `ISPLAYING-<wav>` checks active slot names.
- **Music**: one active stream object. `PlayMusic` sets loop=false; `PlayLoopedMusic` sets loop=true. Implement stop on `STOP!`/`0`/`None` and missing file. Crossfade can be a short linear fade; exact 0.02-per-frame curve is polish.
- **Voice**: single voice stream object; starting a new line stops the previous one. `Say` waits until line completion; `QuickSay` starts without waiting; `UnimportantSay` drops when already speaking; `UUSay` waits if speaking. Completion duration must come from decoded audio length or a text timer so script wait loops advance.
- **Ambient/attached**: attached effects trigger on area/cell transitions. Ambient mode 2 loops/retriggers on cell entry with 5 s cooldown, random mode 1 uses random delay from `freq`, emitter mode 0 triggers on cell entry. `NextAreaSFXRandom` forces random position for the next area SFX.
- **Headless**: provide a null audio backend that updates the same slot/music/voice state machines without a sound device. Set `SFX/MUSIC` gates explicitly in test configuration.

### 8.3 Cutscene playback in a windowed Rust loop

- At startup, if `FRONTEND` is true and the session has not played the intro, open `data/intro.bik`.
- Decode video with FFmpeg to RGBA8 at 320x240, 25 fps:
  ```text
  ffmpeg -v error -nostdin -i data/intro.bik -map 0:v:0 -an -f rawvideo -pix_fmt rgba pipe:1
  ```
- Decode audio with FFmpeg to signed 16-bit PCM (44.1 kHz stereo) and feed the audio backend:
  ```text
  ffmpeg -v error -nostdin -i data/intro.bik -map 0:a:0 -vn -f s16le -acodec pcm_s16le -ac 2 -ar 44100 pipe:1
  ```
- Present frames on the movie timeline (25 fps, 40 ms per frame, 2,461 frames). Scale or center 320x240 to the window. The original copies to surface (0,0) with no scaling flags in the Bink call.
- Skip on any relevant key or mouse press. Stop audio, close the decoder process, and restore the cursor on skip or EOF.
- The original plays the intro once per process and records a skip flag in memory only. If `FRONTEND=0`, skip the intro entirely.

### 8.4 Parity requirements vs polish

**Required for parity tests**:

- Exact command names, argument counts, default volume 1.0, attach percent scaling `percent * 0.01`, and target lookup failure behavior (silent no-op).
- `SFX`, `MUSIC`, `FRONTEND` gating. `SamplesOff` blocks new SFX only. `StopSFX` stops named SFX and detaches. `PlayLoopedMusic` sets loop flag. `PlayMusic STOP!`/`0` stops current music. Missing files do not crash.
- Voice naming `<lineid><letter>.wav`, language directory from `lang.dat`, single active voice, and `Say`/`QuickSay`/`UnimportantSay`/`UUSay` waiting state.
- `wsfx.dat` parse: 378 records, fields and mode values. `wavs.dat` parse: 783 rows, volume float and integer fields.
- Intro: trigger when `FRONTEND=1`, 23,774,996-byte file, 320x240, 25 fps, 2,461 frames, 98.44 s duration, 44.1 kHz stereo RDFT audio, skip on input, EOF closes cleanly.
- No audio device required in headless tests; no game launch for unit tests.

**Polish / non-blocking differences**:

- Exact DirectSound 3D attenuation/pan formulas and listener orientation.
- EAX region presets and `IKsPropertySet` reverb.
- Exact music fade accumulator, fallback "None" timer, and missing-track retry bug.
- Exact ambient/random probability and cell tracking.
- 400 ms streaming refill granularity and time-critical thread behavior.
- Bink surface flags, cursor hide/show timing, and original `WaitMessage` pump behavior.
- Missing music assets (`rpg13.wav`, `rpg25.wav`, `rpg29.wav`, `rpg32.wav`) and missing/misnamed `wavs.dat` assets: reproduce as silent no-ops, do not fabricate audio.

---

## 9. Open Questions

1. **`wavs.dat` second numeric column**: stored as float at `0x02006fd0` but no runtime reader was located. Determine if it is unused or reached through a computed table index.
2. **`FadeSFX` curve**: `FUN_005a6554` marks slots with state 1; the code that consumes state 1 and the fade duration were not traced.
3. **Area/world SFX loader**: exact call site that loads `wsfx.dat` into per-level area records during map load is not fully traced (the editor loader is `FUN_005fd3f0`; runtime consumers are `0x5848c4`, `0x61e034`, `0x61e624`).
4. **Bink skip input source**: `FUN_0069daf0` detects any input event in the 4-entry ring buffer, but the exact DirectInput device types and whether mouse motion or only buttons/keys qualify need a runtime check. The original game was not launched for this survey.
5. **Bink audio under `SFX=0`/`MUSIC=0`**: `FUN_0058b1a0` does not check these flags; behavior with a failing `BinkOpenDirectSound` is unknown.
6. **Bink placement/scaling**: `DAT_01e4cf7c`/`DAT_01e4cf80` are read-only BSS globals (zero), and no `_BinkBuffer*` or scaling API is called. Confirm whether the intro always draws top-left unscaled at 320x240.
7. **`FUN_00628930` alternate player**: no callers or data pointers found. Confirm it is dead code or an export/callback target.
8. **EAX on `noeax` build**: EAX code and `eax0..6.dat` still exist in `SoulbringeVCnoeax.exe`. Determine whether the `noeax` launcher disables EAX through a flag, missing DLL, or a different direct-sound path.
9. **`data\eax.dat`**: 16 KiB file with no literal EXE reference. Its purpose is unknown.
10. **Voice completion timing**: `Say` clears `0x0213f46c` after audio/text completion; the exact sound-duration source that clears it needs a focused trace of the dialogue completion path if exact text timing parity is required.
11. **Missing assets**: `rpg13.wav`, `rpg25.wav`, `rpg29.wav`, `rpg32.wav`, `ig_106.wav`, `m-f-ex1.wav`, and `scaree.wav` are referenced but absent. Confirm whether these are intentional retail omissions or localization/packaging gaps.
