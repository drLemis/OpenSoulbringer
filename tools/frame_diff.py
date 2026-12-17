"""Compare two captured frames and report pixel differences.

Exit codes:
    0 - Comparison completed. Passed the threshold when one was given.
    1 - Comparison completed and the differing percentage is greater than or
        equal to the --threshold value.
    2 - Input, decode, or output error.
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Sequence

import numpy as np
from PIL import Image


class FrameDiffError(Exception):
    """Expected user-facing error. The CLI reports it without a traceback."""


@dataclass(frozen=True)
class DiffResult:
    width: int
    height: int
    total_pixels: int
    differing_pixels: int
    percentage: float


def load_rgba(path: Path) -> Image.Image:
    """Load an image from path and convert it to RGBA."""
    try:
        with Image.open(path) as image:
            image.load()
            return image.convert("RGBA")
    except FrameDiffError:
        raise
    except Exception as exc:
        reason = str(exc) or type(exc).__name__
        raise FrameDiffError(f"cannot read image '{path}': {reason}") from exc


def compare_frames(
    reference: Image.Image, actual: Image.Image, tolerance: int = 0
) -> tuple[DiffResult, np.ndarray]:
    """Compare two same-sized images.

    A pixel differs when any channel differs from the reference by more than
    tolerance. Returns the result summary and a boolean difference mask.
    """
    if reference.size != actual.size:
        ref_w, ref_h = reference.size
        act_w, act_h = actual.size
        raise FrameDiffError(
            f"image dimensions differ: reference is {ref_w}x{ref_h}, "
            f"actual is {act_w}x{act_h}"
        )
    if tolerance < 0:
        raise FrameDiffError("--tolerance must be a non-negative integer")

    width, height = reference.size
    ref_array = np.asarray(reference, dtype=np.int16)
    act_array = np.asarray(actual, dtype=np.int16)
    if ref_array.ndim == 2:
        ref_array = ref_array[:, :, np.newaxis]
    if act_array.ndim == 2:
        act_array = act_array[:, :, np.newaxis]
    if ref_array.shape[-1] != act_array.shape[-1]:
        channels = min(ref_array.shape[-1], act_array.shape[-1])
        ref_array = ref_array[:, :, :channels]
        act_array = act_array[:, :, :channels]

    mask = np.any(np.abs(ref_array - act_array) > tolerance, axis=2)
    total_pixels = int(width * height)
    differing_pixels = int(np.count_nonzero(mask))
    if total_pixels == 0:
        percentage = 0.0
    else:
        percentage = differing_pixels / total_pixels * 100.0
    result = DiffResult(
        width=width,
        height=height,
        total_pixels=total_pixels,
        differing_pixels=differing_pixels,
        percentage=percentage,
    )
    return result, mask


def build_diff_image(result: DiffResult, mask: np.ndarray) -> Image.Image:
    """Build a diff image: unchanged pixels black, differing pixels red."""
    pixels = np.zeros((result.height, result.width, 3), dtype=np.uint8)
    pixels[mask] = (255, 0, 0)
    return Image.fromarray(pixels)


def save_diff_image(diff_image: Image.Image, path: Path) -> None:
    try:
        diff_image.save(path)
    except Exception as exc:
        reason = str(exc) or type(exc).__name__
        raise FrameDiffError(f"cannot write diff image '{path}': {reason}") from exc


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="frame_diff.py",
        description="Compare two images and report the percentage of differing pixels.",
    )
    parser.add_argument("reference", help="Reference image path.")
    parser.add_argument("actual", help="Actual image path.")
    parser.add_argument(
        "--threshold",
        type=float,
        metavar="PERCENT",
        help=(
            "Pass when the differing percentage is strictly below PERCENT. "
            "Otherwise exit 1."
        ),
    )
    parser.add_argument(
        "--tolerance",
        type=int,
        default=0,
        metavar="N",
        help=(
            "Largest per-channel difference that is not counted as a difference. "
            "Default: 0."
        ),
    )
    parser.add_argument(
        "--diff-out",
        metavar="PATH",
        help=(
            "Write a diff image to PATH. Unchanged pixels are black. "
            "Differing pixels are red."
        ),
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print the result as a JSON object.",
    )
    return parser


def format_report(
    result: DiffResult,
    threshold: float | None,
    passed: bool | None,
    diff_out: str | None,
) -> str:
    lines = [
        f"Dimensions: {result.width}x{result.height}",
        f"Total pixels: {result.total_pixels}",
        (
            f"Differing pixels: {result.differing_pixels} "
            f"({result.percentage:.4f}%)"
        ),
    ]
    if threshold is None:
        lines.append("Result: no threshold")
    else:
        verdict = "PASS" if passed else "FAIL"
        relation = "<" if passed else ">="
        lines.append(
            f"Result: {verdict} "
            f"({result.percentage:.4f}% {relation} {threshold:g}% threshold)"
        )
    if diff_out is not None:
        lines.append(f"Diff image: {diff_out}")
    return "\n".join(lines)


def run(args: argparse.Namespace) -> int:
    if args.tolerance < 0:
        raise FrameDiffError("--tolerance must be a non-negative integer")
    if args.threshold is not None and (
        not math.isfinite(args.threshold) or args.threshold < 0
    ):
        raise FrameDiffError("--threshold must be a finite non-negative number")

    reference = load_rgba(Path(args.reference))
    actual = load_rgba(Path(args.actual))
    result, mask = compare_frames(reference, actual, args.tolerance)

    threshold = args.threshold
    passed: bool | None = None
    if threshold is not None:
        passed = result.percentage < threshold

    diff_out: str | None = args.diff_out
    if diff_out is not None:
        save_diff_image(build_diff_image(result, mask), Path(diff_out))

    if args.json:
        payload = {
            "total_pixels": result.total_pixels,
            "differing_pixels": result.differing_pixels,
            "percentage": result.percentage,
            "threshold": threshold,
            "passed": passed,
            "diff_out": diff_out,
            "width": result.width,
            "height": result.height,
        }
        print(json.dumps(payload))
    else:
        print(format_report(result, threshold, passed, diff_out))

    return 1 if passed is False else 0


def main(argv: Sequence[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        return run(args)
    except FrameDiffError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    except Exception as exc:
        reason = str(exc) or type(exc).__name__
        print(f"error: {reason}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
