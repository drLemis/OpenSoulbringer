"""Tests for tools/frame_diff.py."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image

TOOLS_DIR = Path(__file__).resolve().parent
SCRIPT = TOOLS_DIR / "frame_diff.py"
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import frame_diff  # noqa: E402


class FrameDiffCliTests(unittest.TestCase):
    def setUp(self) -> None:
        self._temp = tempfile.TemporaryDirectory()
        self.addCleanup(self._temp.cleanup)
        self.temp_dir = Path(self._temp.name)

    def make_image(
        self,
        name: str,
        size: tuple[int, int] = (10, 10),
        color: tuple[int, ...] = (0, 0, 0, 255),
        mode: str = "RGBA",
    ) -> Path:
        path = self.temp_dir / name
        if mode == "RGB":
            color = color[:3]
        Image.new(mode, size, color).save(path)
        return path

    def make_pair(
        self,
        size: tuple[int, int] = (10, 10),
        ref_color: tuple[int, ...] = (0, 0, 0, 255),
        act_color: tuple[int, ...] = (0, 0, 0, 255),
        mode: str = "RGBA",
    ) -> tuple[Path, Path]:
        ref = self.make_image("ref.png", size, ref_color, mode)
        act = self.make_image("act.png", size, act_color, mode)
        return ref, act

    def run_cli(self, *args: object) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(SCRIPT), *(str(arg) for arg in args)],
            capture_output=True,
            text=True,
            cwd=self.temp_dir,
        )

    def assert_clean_error(self, proc: subprocess.CompletedProcess[str]) -> None:
        self.assertEqual(proc.returncode, 2, proc.stderr)
        self.assertIn("error:", proc.stderr.lower())
        self.assertNotIn("Traceback", proc.stderr)
        self.assertEqual(proc.stdout, "")

    def test_equal_images_report_no_differences(self) -> None:
        ref, act = self.make_pair()
        proc = self.run_cli(ref, act, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stderr, "")
        data = json.loads(proc.stdout)
        self.assertEqual(data["total_pixels"], 100)
        self.assertEqual(data["differing_pixels"], 0)
        self.assertEqual(data["percentage"], 0.0)
        self.assertIsNone(data["threshold"])
        self.assertIsNone(data["passed"])
        self.assertIsNone(data["diff_out"])
        self.assertEqual(data["width"], 10)
        self.assertEqual(data["height"], 10)

    def test_json_has_exact_keys_in_order(self) -> None:
        ref, act = self.make_pair()
        proc = self.run_cli(ref, act, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(
            list(data.keys()),
            [
                "total_pixels",
                "differing_pixels",
                "percentage",
                "threshold",
                "passed",
                "diff_out",
                "width",
                "height",
            ],
        )

    def test_known_pixel_differences(self) -> None:
        size = (10, 10)
        ref = self.make_image("ref.png", size, (10, 20, 30, 255))
        actual_image = Image.new("RGBA", size, (10, 20, 30, 255))
        for xy in ((0, 0), (4, 5), (9, 9)):
            actual_image.putpixel(xy, (255, 0, 0, 255))
        act = self.temp_dir / "act.png"
        actual_image.save(act)

        proc = self.run_cli(ref, act, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(data["total_pixels"], 100)
        self.assertEqual(data["differing_pixels"], 3)
        self.assertAlmostEqual(data["percentage"], 3.0)

    def test_alpha_and_single_channel_differences_are_counted(self) -> None:
        size = (2, 2)
        ref = self.make_image("ref.png", size, (10, 20, 30, 255))
        actual_image = Image.new("RGBA", size, (10, 20, 30, 255))
        actual_image.putpixel((0, 0), (10, 20, 30, 254))
        actual_image.putpixel((1, 0), (10, 20, 31, 255))
        act = self.temp_dir / "act.png"
        actual_image.save(act)

        proc = self.run_cli(ref, act, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(data["total_pixels"], 4)
        self.assertEqual(data["differing_pixels"], 2)
        self.assertAlmostEqual(data["percentage"], 50.0)

    def test_rgb_and_rgba_are_converted_consistently(self) -> None:
        ref = self.make_image("ref.png", (3, 3), (10, 20, 30), "RGB")
        act = self.make_image("act.png", (3, 3), (10, 20, 30, 255), "RGBA")
        proc = self.run_cli(ref, act, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(data["differing_pixels"], 0)
        self.assertEqual(data["percentage"], 0.0)

    def test_tolerance_boundaries(self) -> None:
        size = (4, 4)
        ref_color = (10, 20, 30, 255)
        ref = self.make_image("ref.png", size, ref_color)
        actual_image = Image.new("RGBA", size, ref_color)
        # Channel deltas equal to tolerance 3 are ignored.
        actual_image.putpixel((0, 0), (13, 23, 33, 255))
        actual_image.putpixel((1, 0), (10, 20, 30, 252))
        # A delta of 4 in any channel counts as a difference.
        actual_image.putpixel((2, 0), (14, 20, 30, 255))
        actual_image.putpixel((3, 0), (10, 20, 30, 251))
        act = self.temp_dir / "act.png"
        actual_image.save(act)

        proc = self.run_cli(ref, act, "--tolerance", 3, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(data["total_pixels"], 16)
        self.assertEqual(data["differing_pixels"], 2)
        self.assertAlmostEqual(data["percentage"], 12.5)

        proc_zero = self.run_cli(ref, act, "--tolerance", 0, "--json")
        self.assertEqual(proc_zero.returncode, 0, proc_zero.stderr)
        self.assertEqual(json.loads(proc_zero.stdout)["differing_pixels"], 4)

        proc_default = self.run_cli(ref, act, "--json")
        self.assertEqual(
            json.loads(proc_default.stdout)["differing_pixels"], 4
        )

    def test_tolerance_negative_is_rejected(self) -> None:
        ref, act = self.make_pair()
        proc = self.run_cli(ref, act, "--tolerance", -1)
        self.assert_clean_error(proc)

    def test_threshold_equal_to_percentage_fails(self) -> None:
        size = (10, 10)
        ref = self.make_image("ref.png", size, (0, 0, 0, 255))
        actual_image = Image.new("RGBA", size, (0, 0, 0, 255))
        actual_image.putpixel((0, 0), (255, 255, 255, 255))
        actual_image.putpixel((9, 9), (255, 255, 255, 255))
        act = self.temp_dir / "act.png"
        actual_image.save(act)

        proc = self.run_cli(ref, act, "--threshold", 2, "--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertAlmostEqual(data["percentage"], 2.0)
        self.assertEqual(data["threshold"], 2.0)
        self.assertIs(data["passed"], False)

    def test_threshold_slightly_above_percentage_passes(self) -> None:
        size = (10, 10)
        ref = self.make_image("ref.png", size, (0, 0, 0, 255))
        actual_image = Image.new("RGBA", size, (0, 0, 0, 255))
        actual_image.putpixel((0, 0), (255, 255, 255, 255))
        actual_image.putpixel((9, 9), (255, 255, 255, 255))
        act = self.temp_dir / "act.png"
        actual_image.save(act)

        proc = self.run_cli(ref, act, "--threshold", 2.01, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(data["threshold"], 2.01)
        self.assertIs(data["passed"], True)

    def test_threshold_zero_fails_even_when_images_are_equal(self) -> None:
        ref, act = self.make_pair()
        proc = self.run_cli(ref, act, "--threshold", 0, "--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertAlmostEqual(data["percentage"], 0.0)
        self.assertIs(data["passed"], False)

    def test_no_threshold_exits_zero_with_differences(self) -> None:
        ref, act = self.make_pair(
            ref_color=(0, 0, 0, 255), act_color=(255, 255, 255, 255)
        )
        proc = self.run_cli(ref, act, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        data = json.loads(proc.stdout)
        self.assertEqual(data["differing_pixels"], 100)
        self.assertAlmostEqual(data["percentage"], 100.0)
        self.assertIsNone(data["threshold"])
        self.assertIsNone(data["passed"])

    def test_invalid_threshold_values_are_rejected(self) -> None:
        ref, act = self.make_pair()
        for value in ("-1", "nan", "inf"):
            with self.subTest(value=value):
                proc = self.run_cli(ref, act, "--threshold", value)
                self.assert_clean_error(proc)

    def test_dimension_mismatch_is_clear_error(self) -> None:
        ref = self.make_image("ref.png", (10, 10))
        act = self.make_image("act.png", (10, 9))
        diff_path = self.temp_dir / "should_not_exist.png"
        proc = self.run_cli(
            ref, act, "--threshold", 2, "--diff-out", diff_path, "--json"
        )
        self.assert_clean_error(proc)
        self.assertIn("dimension", proc.stderr.lower())
        self.assertIn("10x10", proc.stderr)
        self.assertIn("10x9", proc.stderr)
        self.assertFalse(diff_path.exists())

    def test_missing_file_is_clear_error(self) -> None:
        ref = self.make_image("ref.png")
        missing = self.temp_dir / "missing.png"
        proc = self.run_cli(ref, missing)
        self.assert_clean_error(proc)
        self.assertIn("cannot read image", proc.stderr.lower())
        self.assertNotIn("Traceback", proc.stderr)

    def test_corrupt_file_is_clear_error(self) -> None:
        ref = self.make_image("ref.png")
        bad = self.temp_dir / "bad.png"
        bad.write_bytes(b"this is not an image")
        proc = self.run_cli(ref, bad)
        self.assert_clean_error(proc)
        self.assertIn("cannot read image", proc.stderr.lower())
        self.assertNotIn("Traceback", proc.stderr)

    def test_truncated_png_is_clear_error(self) -> None:
        ref = self.make_image("ref.png")
        good = self.make_image("good.png", (32, 32), (10, 20, 30, 255))
        truncated = self.temp_dir / "truncated.png"
        truncated.write_bytes(good.read_bytes()[:40])
        proc = self.run_cli(ref, truncated)
        self.assert_clean_error(proc)
        self.assertIn("cannot read image", proc.stderr.lower())
        self.assertNotIn("Traceback", proc.stderr)

    def test_diff_image_generation(self) -> None:
        size = (8, 8)
        ref = self.make_image("ref.png", size, (0, 0, 0, 255))
        actual_image = Image.new("RGBA", size, (0, 0, 0, 255))
        changed = [(0, 0), (2, 5), (7, 7), (4, 1), (6, 3)]
        for xy in changed:
            actual_image.putpixel(xy, (200, 200, 200, 255))
        act = self.temp_dir / "act.png"
        actual_image.save(act)
        diff_path = self.temp_dir / "diff.png"

        proc = self.run_cli(ref, act, "--diff-out", diff_path, "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertTrue(diff_path.exists())
        data = json.loads(proc.stdout)
        self.assertEqual(data["diff_out"], str(diff_path))
        self.assertEqual(data["differing_pixels"], len(changed))

        with Image.open(diff_path) as diff_image:
            self.assertEqual(diff_image.size, size)
            diff_rgb = diff_image.convert("RGB")
            for x in range(size[0]):
                for y in range(size[1]):
                    expected = (255, 0, 0) if (x, y) in changed else (0, 0, 0)
                    self.assertEqual(diff_rgb.getpixel((x, y)), expected)

    def test_diff_out_write_error_is_clear(self) -> None:
        ref, act = self.make_pair()
        diff_path = self.temp_dir / "missing_dir" / "diff.png"
        proc = self.run_cli(ref, act, "--diff-out", diff_path)
        self.assert_clean_error(proc)
        self.assertIn("cannot write diff image", proc.stderr.lower())
        self.assertNotIn("Traceback", proc.stderr)

    def test_human_output_pass_and_fail(self) -> None:
        size = (10, 10)
        ref = self.make_image("ref.png", size, (0, 0, 0, 255))
        actual_image = Image.new("RGBA", size, (0, 0, 0, 255))
        actual_image.putpixel((0, 0), (255, 255, 255, 255))
        act = self.temp_dir / "act.png"
        actual_image.save(act)
        diff_path = self.temp_dir / "diff.png"

        fail_proc = self.run_cli(
            ref, act, "--threshold", 1, "--diff-out", diff_path
        )
        self.assertEqual(fail_proc.returncode, 1, fail_proc.stderr)
        self.assertEqual(fail_proc.stderr, "")
        self.assertIn("FAIL", fail_proc.stdout)
        self.assertIn("1 (1.0000%)", fail_proc.stdout)
        self.assertIn(str(diff_path), fail_proc.stdout)

        pass_proc = self.run_cli(ref, act, "--threshold", 2)
        self.assertEqual(pass_proc.returncode, 0, pass_proc.stderr)
        self.assertEqual(pass_proc.stderr, "")
        self.assertIn("PASS", pass_proc.stdout)

        no_threshold_proc = self.run_cli(ref, act)
        self.assertEqual(no_threshold_proc.returncode, 0)
        self.assertIn("no threshold", no_threshold_proc.stdout)

    def test_compare_frames_function(self) -> None:
        ref = Image.new("RGBA", (2, 2), (10, 10, 10, 255))
        act = Image.new("RGBA", (2, 2), (10, 10, 10, 255))
        act.putpixel((1, 1), (10, 10, 10, 250))
        result, mask = frame_diff.compare_frames(ref, act, tolerance=0)
        self.assertEqual(result.total_pixels, 4)
        self.assertEqual(result.differing_pixels, 1)
        self.assertAlmostEqual(result.percentage, 25.0)
        self.assertTrue(bool(mask[1, 1]))
        self.assertFalse(bool(mask[0, 0]))


if __name__ == "__main__":
    unittest.main()
