#!/usr/bin/env python3
"""Phase 6 P6.3 render-parity probe helper (read-only).

Usage:
  python ghidra/scripts/render_parity_probe.py [--game-dir DIR] [--repo DIR] [--regions]

Requires pefile. Optional Pillow + numpy for --regions. The script never
launches the original game and never writes game files. It prints:
  - runtime camera/projection constants read from SoulbringeVCnoeax.exe
  - the save-1 CAM camera and projected check points
  - eriv camera/texture/format facts
  - optional region diff stats for captures/original/map-eriv.png,
    captures/world/eriv.png, and captures/text/hud.png
"""
import argparse
import math
import pathlib
import struct
import sys

DEFAULT_GAME = r"E:\SteamLibrary\steamapps\common\Soulbringer"
DEFAULT_REPO = r"E:\Code\OpenSoulbringer"


def u32(data, off):
    return struct.unpack_from("<I", data, off)[0]


def f32(data, off):
    return struct.unpack_from("<f", data, off)[0]


def read_va(pe, va, n):
    base = pe.OPTIONAL_HEADER.ImageBase
    off = pe.get_offset_from_rva(va - base)
    return pe.__data__[off:off + n]


def height_at(map_data, spt_data, width, height, x, y):
    """Exact-ish height lookup including .spt type 0..9 plane regions."""
    x = max(0, min(x, (width - 2) * 256))
    y = max(0, min(y, (height - 2) * 256))
    tx, fx = x >> 8, x & 255
    ty, fy = y >> 8, y & 255

    def cell(cx, cy):
        i = (cy * width + cx) * 56
        return map_data[i:i + 56]

    def hc(cx, cy):
        return struct.unpack_from("<i", cell(cx, cy), 0x24)[0]

    base = cell(tx, ty)
    if base[0x2a] != 0:
        pid = struct.unpack_from("<H", base, 0x2c)[0]
        r = spt_data[pid * 40:(pid + 1) * 40]
        typ = r[0x22]
        dy = struct.unpack_from("<h", r, 0x10)[0]
        a, b = struct.unpack_from("<HH", r, 0x24)
        hit = (typ in (0, 9)
               or (typ == 1 and fy < a)
               or (typ == 2 and fx > 256 - b)
               or (typ == 3 and fy > 256 - a)
               or (typ == 4 and fx < b)
               or (typ == 5 and (fy < a or fx < b))
               or (typ == 6 and (fy < a or fx > 256 - b))
               or (typ == 7 and (fy > 256 - a or fx > 256 - b))
               or (typ == 8 and (fy > 256 - a or fx < b)))
        if hit:
            return hc(tx, ty) + dy
    h00, h10 = hc(tx, ty), hc(tx + 1, ty)
    h01, h11 = hc(tx, ty + 1), hc(tx + 1, ty + 1)
    flags = base[0x29]
    if (flags & 2) == 0:
        if fy < fx:
            v = h10 * 256 + (h00 - h10) * (256 - fx) + (h11 - h10) * fy
        else:
            v = h01 * 256 + (h00 - h01) * (256 - fy) + (h11 - h01) * fx
    else:
        if fx + fy < 257:
            v = h00 * 256 + (h10 - h00) * fx + (h01 - h00) * fy
        else:
            v = h11 * 256 + (h10 - h11) * (256 - fx) + (h01 - h11) * (256 - fy)
    return v // 256


def camera_matrix(eye, target):
    dx, dy, dz = target[0] - eye[0], target[1] - eye[1], target[2] - eye[2]
    hlen = math.hypot(dx, dy)
    if hlen < 1.0:
        dy, hlen = 1.0, 1.0
    ln = math.sqrt(hlen * hlen + dz * dz)
    a, b = dx / hlen, dy / hlen
    c, s = hlen / ln, dz / ln
    right = (b, 0.0, -a)          # basis (X, Zheight, Y)
    up = (-s * a, c, -s * b)
    fwd = (a * c, s, b * c)
    return right, up, fwd


def project(p, eye, target, width=640, height=480, roll=0.0,
            scale_x=0.8, scale_y=-0.8, zoom=640.0):
    """Return screen (x, y, w) for world (X, Y, Zheight)."""
    right, up, fwd = camera_matrix(eye, target)
    rx, rz, ry = p[0] - eye[0], p[2] - eye[2], p[1] - eye[1]
    vx = right[0] * rx + right[1] * rz + right[2] * ry
    vy = up[0] * rx + up[1] * rz + up[2] * ry
    w = fwd[0] * rx + fwd[1] * rz + fwd[2] * ry
    if roll:
        cr, sr = math.cos(roll), math.sin(roll)
        vx, vy = vx * cr - vy * sr, vx * sr + vy * cr
    cx = width // 2 - width // 12
    cy = height // 2 - height // 16
    sx = cx + (scale_x * vx) * (-zoom) / w
    sy = cy + (scale_y * vy) * (-zoom) / w
    return sx, height - sy, w


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--game-dir", default=DEFAULT_GAME)
    ap.add_argument("--repo", default=DEFAULT_REPO)
    ap.add_argument("--regions", action="store_true")
    args = ap.parse_args()
    game = pathlib.Path(args.game_dir)
    repo = pathlib.Path(args.repo)

    try:
        import pefile
    except ImportError:
        print("pefile is required for EXE inspection", file=sys.stderr)
        return 2
    pe = pefile.PE(str(game / "SoulbringeVCnoeax.exe"))

    print("== 640x480 projection globals ==")
    for name, va, fmt in [
        ("zoom factor _006b83f4", 0x006B83F4, "f32"),
        ("X scale factor _006b83fc", 0x006B83FC, "f32"),
        ("Y scale factor _006b83f8", 0x006B83F8, "f32"),
        ("z_scale", 0x03688460, "f32"),
    ]:
        b = read_va(pe, va, 4)
        print(f"  {name}: 0x{va:08x} = {f32(b, 0)!r}")

    # save-1 CAM payload starts after HEADERSTART/HEADER...; use saved values
    s_main = (game / "data/save/save-1/s_main.sav").read_bytes()
    pos = s_main.find(b"CAMSTART") + 8
    cam = s_main[pos:pos + 80]
    eye = struct.unpack_from("<3f", cam, 0)
    eye2 = struct.unpack_from("<3f", cam, 12)
    target = struct.unpack_from("<3f", cam, 24)
    target2 = struct.unpack_from("<3f", cam, 36)
    roll = struct.unpack_from("<f", cam, 48)[0]
    print("== save-1 CAM ==")
    print("  eye", eye, "eye2", eye2)
    print("  target", target, "target2", target2, "roll", roll)
    for label, p in [
        ("target", target),
        ("target ground-100", (target[0], target[1], target[2] - 100)),
        ("pP_START", (20070, 4432, 240)),
        ("ER_JETTY", (19200, 4352, 128)),
    ]:
        sx, sy, w = project(p, eye, target, roll=roll)
        print(f"  {label}: {p} -> ({sx:.2f}, {sy:.2f}) w={w:.1f}")

    level = game / "levels/eriv"
    mapb = (level / "EAST.map").read_bytes()
    spt = (level / "EAST.spt").read_bytes()
    print("== eriv defaults/facts ==")
    hc = height_at(mapb, spt, 128, 128, 16384, 16384)
    print("  default camera target/eye at map centre:",
          (16384, 16384, hc), (16384, 18432, hc + 2048), "roll 0 zoom 640")
    print("  pP_START terrain height:", height_at(mapb, spt, 128, 128, 20070, 4432))
    print("  target terrain height:", height_at(mapb, spt, 128, 128, int(target[0]), int(target[1])))
    b16 = (level / "ER1/b16s.b16").read_bytes()
    print("  ER1 b16s pages:", (len(b16) - 129) // 131072,
          "slots:", [(i, v) for i, v in enumerate(b16[1:129]) if v != 0xFF][:20])
    print("  HUD pages: 0x49=tpage73.b16 0x4A=tpage74.b16 0x4B=tpage75.b16 "
          "0x4C=tpage76.b16 0x4D=tpage77.b16 0x59=tpage89.b16 cursor=0x52/tpage82.bin")

    if args.regions:
        try:
            import numpy as np
            from PIL import Image
        except ImportError:
            print("Pillow+numpy required for --regions", file=sys.stderr)
            return 2
        o = np.array(Image.open(repo / "captures/original/map-eriv.png").convert("RGB")).astype(int)
        wimg = np.array(Image.open(repo / "captures/world/eriv.png").convert("RGB")).astype(int)
        m = np.array(Image.open(repo / "captures/text/hud.png").convert("RGB")).astype(int)
        print("== baseline region diffs (tolerance max-channel > 2) ==")
        for label, img in [("world preview", wimg), ("HUD mock", m)]:
            for name, (x0, y0, x1, y1) in [
                ("world", (0, 0, 536, 420)),
                ("right column", (536, 0, 640, 420)),
                ("bottom bar", (0, 420, 640, 480)),
                ("full", (0, 0, 640, 480)),
            ]:
                a, b = o[y0:y1, x0:x1], img[y0:y1, x0:x1]
                d = (np.abs(a - b).max(axis=2) > 2)
                print(f"  {label:13s} {name:12s}: {100.0 * d.mean():6.2f}% ({int(d.sum())}/{d.size})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
