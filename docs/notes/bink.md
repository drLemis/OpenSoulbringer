# Bink Video (`.bik` / `.bk`) — Phase 1.6

Status: Phase 1.6 complete. `src/data/bink.rs` parses Bink 1 container metadata and exposes the Phase 5.3 video-source contract. It does not decode video or audio. Phase 5.3 owns playback.

## Sources

- FFmpeg Bink demuxer: https://github.com/FFmpeg/FFmpeg/blob/master/libavformat/bink.c
- FFmpeg Bink video decoder: https://github.com/FFmpeg/FFmpeg/blob/master/libavcodec/bink.c
- FFmpeg Bink audio decoder: https://github.com/FFmpeg/FFmpeg/blob/master/libavcodec/binkaudio.c
- FFmpeg LGPL-2.1-or-later license text: https://github.com/FFmpeg/FFmpeg/blob/master/COPYING.LGPLv2.1
- MultimediaWiki Bink Container: https://wiki.multimedia.cx/index.php/Bink_Container
- libbink (C99, LGPL-2.1-or-later): https://github.com/raynorpat/libbink
- libbink format notes: https://github.com/raynorpat/libbink/blob/main/docs/bink.md
- bink-decoder (Rust, GPL-3.0): https://github.com/centrevilletech/bink-decoder

The header layout below follows FFmpeg `libavformat/bink.c` and the MultimediaWiki description. The actual file cross-checks against FFmpeg `ffprobe` 8.1.2.

## Bink 1 Header Layout

All multi-byte fields are little-endian. Offsets are relative to the start of the file.

| Offset | Size | Type | Field | Notes |
| --- | --- | --- | --- | --- |
| `0x00` | 4 | bytes | Signature | `BIK` plus revision byte. Supported revisions: `b`, `f`, `g`, `h`, `i`, `k`. `KB2*` is Bink 2 and is rejected. |
| `0x04` | 4 | u32 | File size minus 8 | Total file size is this value plus 8. |
| `0x08` | 4 | u32 | Frame count | Must be 1 to 1,000,000 in this reader. |
| `0x0C` | 4 | u32 | Largest frame size | Size in bytes of the largest frame packet. Must not exceed the file size. |
| `0x10` | 4 | u32 | Repeated frame count | FFmpeg skips this field. The wiki calls it "number of frames again?". |
| `0x14` | 4 | u32 | Width | Pixels. Range 1 to 7680 in this reader, matching FFmpeg probe limits. |
| `0x18` | 4 | u32 | Height | Pixels. Range 1 to 4800 in this reader, matching FFmpeg probe limits. |
| `0x1C` | 4 | u32 | FPS numerator | Frame rate is `fps_num / fps_den`. |
| `0x20` | 4 | u32 | FPS denominator | Must be non-zero. |
| `0x24` | 4 | u32 | Video flags | Bits 28..31: scaling mode. Bit 20 (`0x00100000`): alpha plane. Bit 17 (`0x00020000`): grayscale. |
| `0x28` | 4 | u32 | Audio track count | 0 to 256. |
| `0x2C` | 4 | u32 | Revision `k` field | Present only for revision `k`. FFmpeg skips it. |
| after `0x28` (and any revision `k` field; `0x2C` for non-`k`, `0x30` for `k`) | `4 * N` | u32[N] | Max decoded audio size | Per track, in bytes. Present when `N > 0`. |
| next | `4 * N` | (u16, u16)[N] | Audio rate and flags | Per track: sample rate in Hz, then 16-bit flags. Present when `N > 0`. |
| next | `4 * N` | u32[N] | Audio track IDs | Per track. Present when `N > 0`. |
| next | `4 * (frames + 1)` | u32[frames + 1] | Frame index | See below. |

### Audio Flags

| Bit | Mask | Meaning |
| --- | --- | --- |
| 15 | `0x8000` | Unknown. Some files set this bit, including `intro.bik`. FFmpeg ignores it. |
| 14 | `0x4000` | Prefer 16-bit PCM output. |
| 13 | `0x2000` | Stereo when set, mono when clear. |
| 12 | `0x1000` | Bink Audio DCT when set, Bink Audio RDFT when clear. |

### Frame Index and Frame Packets

The frame index starts after the header and audio tables. It has `frame_count + 1` entries of `u32`.

- Bit 0 of each frame entry is the keyframe flag.
- Bits 1..31 are the absolute byte offset of the frame packet.
- The final entry is a sentinel equal to the file size. FFmpeg reads `frame_count` entries and uses its header file size for the end of the last frame.

`src/data/bink.rs` validates all frame offsets. Each masked offset must be at or after the end of the index, less than the file size, and strictly greater than the previous offset. The sentinel must equal the declared file size.

Each frame packet contains one audio chunk per track, then the video payload:

```
for each audio track:
    u32 chunk_size
    chunk_size bytes of audio data
video payload (runs to the next frame offset)
```

An audio chunk starts with a `u32` that gives the decompressed PCM size in bytes. Revision `i` also puts `u32` plane size words before the alpha and luma planes. Revisions `f`, `g`, and `h` have no plane size words. Revision `h` swaps the coded U and V planes when stored into the output frame. The FFmpeg decoder handles these differences.

## Actual `intro.bik` Metadata

Path: `E:\SteamLibrary\steamapps\common\Soulbringer\data\intro.bik`

File length: 23,774,996 bytes. This is the only `.bik` or `.bk` file in the game `data/` tree. The game plan calls the format `.bk`, so `format_kind` in `src/data/mod.rs` accepts both `.bk` and `.bik`.

| Offset | Raw field | Value | Interpretation |
| --- | --- | --- | --- |
| `0x00` | `42 49 4b 68` | `BIKh` | Bink 1, revision `h`. |
| `0x04` | `0x016ac70c` | 23,774,988 | File size minus 8. Plus 8 gives 23,774,996, equal to the actual file length. |
| `0x08` | `0x0000099d` | 2461 | Frame count. |
| `0x0C` | `0x00009d08` | 40,200 | Largest frame size in bytes. |
| `0x10` | `0x0000099d` | 2461 | Repeated frame count field. |
| `0x14` | `0x00000140` | 320 | Width in pixels. |
| `0x18` | `0x000000f0` | 240 | Height in pixels. |
| `0x1C` | `0x00000019` | 25 | FPS numerator. |
| `0x20` | `0x00000001` | 1 | FPS denominator. Frame rate is 25/1 = 25.000 fps. |
| `0x24` | `0x00000000` | 0 | No alpha plane, not grayscale, scaling mode 0. |
| `0x28` | `0x00000001` | 1 | One audio track. |
| `0x2C` | `0x00021c00` | 138,240 | Track 0 maximum decoded PCM size in bytes. |
| `0x30` | `0xac44` | 44,100 | Track 0 sample rate in Hz. |
| `0x32` | `0xe000` | `0x8000 \| 0x4000 \| 0x2000` | Unknown bit 15, prefer 16-bit output, stereo, DCT bit clear so codec is Bink Audio RDFT. |
| `0x34` | `0x00000000` | 0 | Track 0 ID. |
| `0x38` | `0x000026b1` | 9904 with bit 0 set | Frame 0 index entry: offset 9904 (`0x26b0`), keyframe flag set. |
| `0x26AC` | `0x016ac714` | 23,774,996 | Final index sentinel, equal to file size. |

Derived values:

- Duration: 2461 frames / 25 fps = 98.44 s = 98,440 ms.
- Frame index offset: 56 (`0x38`). Entry count: 2462 (2461 frames plus sentinel).
- First frame offset: 9904 (`0x26b0`). The index ends at 9904, so frame data starts directly after the index.
- Keyframes: 1 entry. Only frame 0 has the keyframe flag. Every seek lands at frame 0.
- First frame packet: 28,608 bytes. The first audio chunk has size 11,808 bytes and starts with decompressed size 138,240. The remaining video payload is 16,796 bytes. The FFmpeg `ffprobe` frame 0 packet size is also 16,796 bytes.

### `ffprobe` Cross-Check

`ffprobe` 8.1.2 (Gyan full build, installed by WinGet) reports these values for `intro.bik`:

- Format: `bink`, size 23,774,996, duration 98.440000 s, bit rate 1,932,141, probe score 100.
- Video stream: codec `binkvideo`, tag `BIKh`, 320x240, `yuv420p`, 25/1 fps, 2461 frames, duration 98.440000 s. Frame 0 packet size is 16,796 bytes. The last frame PTS is 98.400000 s.
- Audio stream: codec `binkaudio_rdft`, 44,100 Hz, 2 channels (stereo).

The parsed container metadata matches `ffprobe`.

### `inspect_file` Output for `intro.bik`

`bink::inspect_file` returns these stable lines. The lines do not include the file path.

```text
magic: BIKh (Bink 1 revision h)
file_size: 23774996 bytes
frame_count: 2461
frame_count_repeat: 2461
largest_frame_size: 40200 bytes
dimensions: 320x240
frame_rate: 25/1 (25.000 fps)
duration: 98.440 s (98440 ms)
video_flags: 0x00000000 (alpha=no, grayscale=no, scaling=0)
audio_tracks: 1
audio_track[0]: track_id=0, sample_rate=44100 Hz, channels=2, stereo=yes, codec=binkaudio_rdft, prefer_16bit=yes, flags=0xe000, max_decoded_size=138240
frame_index_offset: 56
frame_index_entries: 2462
first_frame_offset: 9904
keyframes: 1
```

## Decoder Evaluation and Choice

The chosen decoder must decode Bink 1 revision `h` video and Bink Audio RDFT stereo 44.1 kHz audio for `intro.bik`.

| Option | Source | License | Bink 1 video + audio support | Assessment |
| --- | --- | --- | --- | --- |
| FFmpeg (`libavformat/bink.c`, `libavcodec/bink.c`, `libavcodec/binkaudio.c`) | https://github.com/FFmpeg/FFmpeg | LGPL-2.1-or-later for the Bink files | Bink 1 video revisions `b`, `f`, `g`, `h`, `i`, `k`. Bink Audio DCT and RDFT. | **Chosen.** Mature and widely tested. The local machine already has `ffmpeg` and `ffprobe` 8.1.2. `ffprobe` confirms both `intro.bik` streams. |
| libbink | https://github.com/raynorpat/libbink | LGPL-2.1-or-later | Bink 1 revisions `f`, `g`, `h`, `i`. Bink Audio DCT and RDFT. `BIKb` and `BIKk` are rejected. | Viable fallback. C99 port of FFmpeg's decoders with a small decode/seek API. It needs a CMake build or vendoring. It is a young project and is not installed on this machine. |
| bink-decoder (Rust crate) | https://github.com/centrevilletech/bink-decoder | GPL-3.0 | Bink 1 video. Bink Audio DCT only. RDFT audio is not supported. | Rejected. It cannot decode the RDFT audio stream in `intro.bik`, and GPL-3.0 imposes copyleft terms on linked code. |

### Chosen Decoder: FFmpeg

- Source URL: https://github.com/FFmpeg/FFmpeg
- License: The Bink demuxer and codec files are LGPL-2.1-or-later.
- Local tool: `ffmpeg` and `ffprobe` 8.1.2-full_build-www.gyan.dev, installed through WinGet.
- Local path: `C:\Users\Lemis\AppData\Local\Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-8.1.2-full_build\bin\ffmpeg.exe`
- Phase 5.3 should call `ffmpeg` as an external process and should not commit a binary. The local Gyan build enables GPL components, so process invocation also keeps the engine separate from that build's license.

Phase 5.3 can also choose libbink, or dynamic linking of `libavformat`/`libavcodec`/`libavutil`, behind the same contract. The metadata reader and the trait do not change.

## Playback Contract for Phase 5.3

`src/data/bink.rs` exposes these public items:

- `BinkMetadata` and `BinkAudioTrack`: parsed container data.
- `BinkAudioCodec`: `Dct` or `Rdft`, with FFmpeg codec names.
- `read_metadata(path)`: parse and validate container metadata.
- `inspect_file(path)`: return stable summary lines.
- `VideoFrame`: one RGBA8 frame with a presentation timestamp in milliseconds.
- `VideoSource`: the playback backend trait.

```rust
pub struct VideoFrame {
    pub index: u32,
    pub timestamp_ms: u64,
    pub rgba8: Vec<u8>,
}

pub trait VideoSource {
    fn metadata(&self) -> &BinkMetadata;
    fn next_frame(&mut self) -> DataResult<Option<VideoFrame>>;
    fn seek(&mut self, frame_index: u32) -> DataResult<()>;
}
```

### How FFmpeg Fits Behind `VideoSource`

Phase 5.3 starts one FFmpeg process for video and reads raw RGBA frames from its stdout pipe:

```text
ffmpeg -v error -nostdin -i <path-to-intro.bik> -map 0:v:0 -an -f rawvideo -pix_fmt rgba pipe:1
```

- Each frame is `width * height * 4` bytes. For `intro.bik`, each frame is 320 * 240 * 4 = 307,200 bytes.
- The backend reads one full frame per call to `next_frame`, sets `index`, and sets `timestamp_ms = round(index * 1000 * fps_den / fps_num)`.
- `Ok(None)` means EOF. A short read after a full number of frames is a decode error.
- On Windows, Rust `Command` pipes pass binary data without newline translation. Pass `-nostdin` so FFmpeg does not read console input.

Phase 5.3 decodes the single audio track in a second process and writes interleaved signed 16-bit little-endian PCM:

```text
ffmpeg -v error -nostdin -i <path-to-intro.bik> -map 0:a:0 -vn -f s16le -acodec pcm_s16le -ac 2 -ar 44100 pipe:1
```

A single FFmpeg process can also write video to stdout and audio to a temporary file when Phase 5.3 needs one decode pass. The video and audio backends share `BinkMetadata` so the cutscene player can schedule both streams against the same timeline.

### Seeking

`intro.bik` marks only frame 0 as a keyframe. `seek(frame_index)` therefore restarts decoding at frame 0 and decodes forward to `frame_index`. Both the FFmpeg CLI and libbink's `bink_seek_keyframe` have this keyframe-only behavior for this file.

## Validation

`src/data/bink.rs` parses metadata with strict bounds checks:

- Non-Bink signatures, Bink 2 (`KB2*`), and unsupported revisions return clear errors.
- Empty files and files that end before the signature, main header, audio tables, or frame index return truncated-file errors.
- The file size field must equal actual length plus 8.
- Frame count, width, height, frame rate denominator, and audio track count have range checks.
- Audio sample rate must be non-zero.
- Every frame index offset must be inside the file and must increase strictly. The sentinel must match the file size.

Synthetic header tests and malformed-input tests run with `cargo test data::bink`. The actual `intro.bik` metadata was validated against a temporary test run and against `ffprobe` 8.1.2.

## Open Questions

- What event triggers `intro.bik` in the original game? Only one video file exists in the `data/` tree, so the trigger likely lives in the EXE or a script command. Phase 5.3 must find the trigger and any skip behavior.
- How does the original game handle audio and video synchronization? The first frame audio chunk decodes to 138,240 bytes, which is more than one 40 ms video frame. Observe the original cutscene with a window and sound disabled rules from `AGENTS.md` before Phase 5.3 locks the scheduling policy.
- Should shipped builds depend on an external `ffmpeg` executable, link a Bink library, or vendor libbink source? This affects packaging and license notices. The `VideoSource` contract keeps this choice open.
- Does the original BINKW32.DLL playback path use any Bink flags that this file does not show, such as scaling or double buffering? Video flags are zero in `intro.bik`, so the answer needs a Ghidra check of the EXE or renderer call site.
- Are `.bk` files present in other game releases or mods? `format_kind` accepts both `.bk` and `.bik`, and this parser accepts Bink 1 revisions `b`, `f`, `g`, `h`, `i`, `k`. Revision `k` has an extra 4-byte field after the audio track count. Only revision `h` exists in this install.
