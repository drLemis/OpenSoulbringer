"""Build the CPU reference image for examples/render_scene.rs.

This mirrors the fixed synthetic scene in the Rust example with plain Pillow
operations, so the GPU frame can be checked by tools/frame_diff.py without
sharing renderer code.

Usage:
    python tools/render_reference.py <output.png>
"""

from __future__ import annotations

import sys
from pathlib import Path

from PIL import Image

WIDTH = 640
HEIGHT = 480
BACKGROUND = (18, 22, 30, 255)


def blend(dst: tuple[int, int, int, int], src: tuple[int, int, int, int]) -> tuple[int, int, int, int]:
    """Straight-alpha source-over blend of one straight RGBA pixel."""
    sa = src[3]
    da = dst[3]
    if sa == 255:
        return src
    if da == 0:
        return (src[0], src[1], src[2], sa)
    out_a = sa + da * (255 - sa) // 255
    if out_a == 0:
        return (0, 0, 0, 0)
    channels = []
    for sc, dc in zip(src[:3], dst[:3]):
        value = (sc * sa + dc * da * (255 - sa) // 255) // out_a
        channels.append(max(0, min(255, value)))
    return (channels[0], channels[1], channels[2], out_a)


def fill_rect(
    image: Image.Image,
    x: int,
    y: int,
    width: int,
    height: int,
    color: tuple[int, int, int, int],
) -> None:
    """Composite a straight-alpha rectangle over the image in place."""
    pixels = image.load()
    if color[3] == 255:
        for py in range(max(0, y), min(HEIGHT, y + height)):
            for px in range(max(0, x), min(WIDTH, x + width)):
                pixels[px, py] = color
        return
    for py in range(max(0, y), min(HEIGHT, y + height)):
        for px in range(max(0, x), min(WIDTH, x + width)):
            pixels[px, py] = blend(pixels[px, py], color)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: render_reference.py <output.png>", file=sys.stderr)
        return 2
    output = Path(argv[1])
    image = Image.new("RGBA", (WIDTH, HEIGHT), BACKGROUND)

    # World layer, in draw order.
    fill_rect(image, 352, 64, 224, 224, (20, 120, 220, 255))

    # Top-left quadrant texture: opaque red, green, blue; bottom-right transparent.
    fill_rect(image, 48, 48, 128, 128, (255, 0, 0, 255))
    fill_rect(image, 176, 48, 128, 128, (0, 255, 0, 255))
    fill_rect(image, 48, 176, 128, 128, (0, 0, 255, 255))

    fill_rect(image, 448, 160, 120, 90, (240, 180, 40, 255))

    # Clipped flat layer: only the intersection with (48, 320, 160, 80) shows.
    fill_rect(image, 48, 320, 160, 80, (230, 70, 180, 255))

    # UI canvas layer.
    fill_rect(image, 0, 400, 640, 80, (40, 80, 160, 200))
    fill_rect(image, 20, 418, 200, 44, (200, 60, 60, 220))
    fill_rect(image, 400, 398, 64, 64, (255, 0, 0, 255))

    output.parent.mkdir(parents=True, exist_ok=True)
    image.save(output)
    print(f"wrote {output}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
