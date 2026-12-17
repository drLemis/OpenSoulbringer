# Noesis Soulbringer `.b16` Script Reference

Reference notes for the Noesis Python script by Bartlomiej Duda that loads Soulbringer `.b16` and `.bin` textures. The notes come from the script source and the Noesis raw-image format documentation. No check against real game files exists yet.

## Source and revision

| Field | Value |
|---|---|
| Repository | `bartlomiejduda/Tools` |
| Script path | `NEW Tools/Soulbringer/Soulbringer_b16_bin_Noesis_script.py` |
| Source URL | https://github.com/bartlomiejduda/Tools/blob/master/NEW%20Tools/Soulbringer/Soulbringer_b16_bin_Noesis_script.py |
| Raw URL | https://raw.githubusercontent.com/bartlomiejduda/Tools/master/NEW%20Tools/Soulbringer/Soulbringer_b16_bin_Noesis_script.py |
| Script header | `Soulbringer .B16 / .BIN`, version `v0.1`, dated `24.01.2022`, author Bartlomiej Duda (Ikskoks) |
| File blob SHA | `4c7b01eb5f07ec262b06a9b6c329d1235dc233f2` |
| Path revision | Commit `724a39456d29d124abba351dae899615477e092d` (2022-01-24, "Added Noesis script for Soulbringer B16/BIN files") |
| Path history | One commit touches this path. |
| Repository revision at access | `master` HEAD `7f7ce0095177186f61635c70153d746dac9f23d5` (2026-11-16) |
| Access date | 2026-12-17 |

The repository folder `NEW Tools/Soulbringer/` contains only this script. It contains no sample textures, format notes, or tests.

## Registered formats

Both formats use the same loader structure. Each loader reads one fixed-size raw bitmap from offset 0 and passes it to `rapi.imageDecodeRaw`.

| Extension | Loader | Writer | Dimensions | Bytes read | Pixel format string | Output |
|---|---|---|---|---|---|---|
| `.b16` | `texLoadRGBA_B16` → `SOUL_Texture.parseTexture_B16` | `texWriteRGBA_B16` | 256 × 256 | 131,072 (0x20000) | `"b5 g5 r5 a1"` | `NOESISTEX_RGBA32` |
| `.bin` | `texLoadRGBA_BIN` → `SOUL_Texture.parseTexture_BIN` | `texWriteRGB_BIN` | 256 × 256 | 65,536 (0x10000) | `"r3 g3 b2"` | `NOESISTEX_RGBA32` |

The type check returns `1` for every input. The extension is the only dispatch signal. The loaders return one `NoeTexture` each and use the fixed names `"b16"` and `"bin"`.

## `.b16` binary layout

| Offset | Size | Field | Notes |
|---|---|---|---|
| `0x00000` | 131,072 bytes | Pixel data | 256 × 256 pixels, 2 bytes per pixel, row-major from the first pixel |

| Property | Implied layout |
|---|---|
| Magic or signature | None. Pixel data starts at byte 0. |
| Header | None. The file contains no dimensions, format tag, flags, palette, mip count, checksum, or footer. |
| Dimensions | Fixed at 256 × 256 by the loader. The file does not store dimensions. |
| Pixel count | 65,536 |
| Bits per pixel | 16 |
| Pixel format | `"b5 g5 r5 a1"` (spaces are optional in Noesis format strings) |
| Bit order within the 16-bit value | B in bits 0–4, G in bits 5–9, R in bits 10–14, A in bit 15 |
| Byte order | Little-endian 16-bit word per pixel |
| Common format name | `A1R5G5B5` in Direct3D naming, or `B5G5R5A1` in memory-order naming |
| Alpha | 1-bit binary alpha. After Noesis scaling, `a = 0` gives alpha 0 and `a = 1` gives alpha 255. |
| Palette | None |
| Compression | None. The file stores uncompressed bit-packed pixels. |
| Row order | Row-major. The first 512 bytes hold row 0 (256 pixels × 2 bytes). The script does not flip the image. |
| Mipmaps, frames, cubemaps | None. One 256 × 256 image. |
| Expected data size | `256 * 256 * 2 = 131,072` bytes |
| Trailing data | Ignored by the script. It reads only the first 131,072 bytes. |
| Short files | No explicit length check. Behavior depends on `NoeBitStream.readBytes` when fewer bytes remain. |

Let `b`, `g`, and `r` be 5-bit values (`0..31`) and let `a` be a 1-bit value (`0..1`). The script and Noesis format string imply this 16-bit value:

```text
V = (a << 15) | (r << 10) | (g << 5) | b
```

The file stores `V` in little-endian order:

```text
byte 0 = ((g & 0x07) << 5) | b
byte 1 = (a << 7) | (r << 2) | (g >> 3)
```

The script sets no bitstream endianness and calls no swap or flip function. The bit-level layout follows the Noesis raw decoder: format-string components run from low bits to high bits, and Noesis assembles packed pixels in little-endian order. Noesis `__NPReadMe.txt` states that component ordering in the string defines the source order and that spaces are optional. An independent Noesis-compatible reimplementation (`atrzaska/noesis_py`) uses the same low-bit-first and little-endian interpretation.

## `.bin` variant

The script also registers `.bin` as a Soulbringer texture. It is a direct 8-bit packed RGB format, not a palette format.

| Property | Implied layout |
|---|---|
| Offset and size | Pixel data starts at byte 0. Expected size is 65,536 bytes (`256 * 256 * 1`). |
| Magic, header, palette | None |
| Dimensions | Fixed at 256 × 256 by the loader |
| Bits per pixel | 8 |
| Pixel format | `"r3 g3 b2"` |
| Bit order | R in bits 0–2, G in bits 3–5, B in bits 6–7 |
| Byte value | `((b & 0x03) << 6) | ((g & 0x07) << 3) | r` |
| Alpha | None in the file. Noesis sets omitted alpha to 255 (opaque). |
| Color precision | 3-bit red, 3-bit green, 2-bit blue |
| Compression | None |
| Row order | Row-major from row 0. The script does not flip the image. |
| Trailing data | Ignored by the script. It reads only the first 65,536 bytes. |

## Branches and variants

| Branch | Behavior |
|---|---|
| Extension dispatch | `.b16` selects `parseTexture_B16`. `.bin` selects `parseTexture_BIN`. |
| Format variants inside `.b16` | None. The loader always uses `"b5 g5 r5 a1"`. |
| Format variants inside `.bin` | None. The loader always uses `"r3 g3 b2"`. |
| Header or version branches | None. The script does not read a header. |
| Dimension branches | None. Both loaders hard-code 256 × 256. |
| Alpha or palette branches | None. `.b16` always has 1-bit alpha. `.bin` is always opaque RGB332. |
| Export writers | Both writers emit only pixel bytes with no header. They use the caller-supplied `width` and `height`, not the fixed 256 × 256 loader size. The `.bin` writer uses the name `texWriteRGB_BIN`, but the script registers it as an RGBA writer and discards alpha. |

## Caveats and open questions

Check each item against real `.b16` files in the game.

| # | Question | Why it matters | Check |
|---|---|---|---|
| 1 | Are all `.b16` files exactly 131,072 bytes? | The script assumes a headerless 256 × 256 image. Any header, different dimension, or mip chain breaks the layout. | Record the size of every `.b16` file in `data/`. |
| 2 | Do any files have a header, magic, or footer? | The script accepts every file and treats byte 0 as pixel data. A header would shift the image and add non-pixel data. | Compare first bytes across many files. Look for repeated signatures or a fixed prefix. |
| 3 | Is bit 15 always alpha? | Some 16-bit formats use `X1R5G5B5` and ignore the top bit. The script treats it as 1-bit alpha. | Count pixels with bit 15 clear. Check sprite and UI cutouts for transparency. |
| 4 | Do the channel order and byte order match the layout above? | The script delegates all bit handling to Noesis. A byte-order or R/B swap error produces wrong colors while the image still decodes without an error. | Decode a file with known colors and compare it with the in-game texture or a screenshot. |
| 5 | Is row 0 the top row? | The script performs no vertical flip. Noesis outputs rows in stored order. A bottom-up file appears upside down. | Check a texture with clear text or known orientation. Flip vertically if needed. |
| 6 | Is 1-bit alpha used as alpha test, blend, or ignored? | The format stores only a 1-bit flag. The renderer decides how to apply it. | Check `D3d7Lib` texture states and compare transparent edges in game. |
| 7 | What 5-bit to 8-bit expansion does Noesis use? | The script does not define the expansion formula. Bit replication and linear scaling differ by up to 1 LSB and affect pixel-exact comparisons. | Compare Noesis output with candidate formulas when color parity matters. |
| 8 | Are `.bin` files present in the game? | The script labels every `.bin` file as a Soulbringer RGB332 texture. Unrelated `.bin` files would be misdecoded. | List `.bin` files under `data/`. Check whether they are 65,536 bytes and view them as RGB332. |
| 9 | Do any `.b16` files hold more than one image or mip level? | The loader reads one image and ignores trailing bytes. Extra data would be invisible to the script. | Inspect files larger than 131,072 bytes and check for mip-like trailing data. |
| 10 | How does the loader handle short files? | There is no validation before `readBytes` or `imageDecodeRaw`. Malformed files may crash or produce truncated output. | Test the intended loader behavior on files shorter than 131,072 bytes. |
| 11 | Do exported `.b16` files reload with non-256 dimensions? | The writer uses arbitrary dimensions, while the loader always reads 256 × 256. Export and re-import are asymmetric. | Treat exports as raw payloads. Do not assume round-trip support outside 256 × 256. |
| 12 | Does the script match engine behavior in all cases? | The script is version `v0.1` with one commit and no samples or tests in the repository. | Check decoded output against the original renderer on several asset classes: world, character, UI, and effects. |

## References

| Source | URL |
|---|---|
| Soulbringer Noesis script (blob) | https://github.com/bartlomiejduda/Tools/blob/master/NEW%20Tools/Soulbringer/Soulbringer_b16_bin_Noesis_script.py |
| Soulbringer Noesis script (raw) | https://raw.githubusercontent.com/bartlomiejduda/Tools/master/NEW%20Tools/Soulbringer/Soulbringer_b16_bin_Noesis_script.py |
| File commit history | https://api.github.com/repos/bartlomiejduda/Tools/commits?path=NEW%20Tools/Soulbringer/Soulbringer_b16_bin_Noesis_script.py |
| Noesis readme (official) | http://richwhitehouse.com/noesis/nms/index.php?content=readme |
| Noesis `__NPReadMe.txt` (mirror) | https://github.com/lethalarms23/Metin2-Remastered-UE4/blob/main/metin2-source-files/Noesis/plugins/python/__NPReadMe.txt |
| Noesis-compatible raw decoder implementation | https://github.com/atrzaska/noesis_py/blob/553d687d94c6aefcc2cfdc2257526835f27a1d8e/lib/rapi/image.py |
