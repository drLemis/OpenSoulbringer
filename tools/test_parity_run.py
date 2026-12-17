"""Tests for tools/parity_run.py."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image

TOOLS_DIR = Path(__file__).resolve().parent
SCRIPT = TOOLS_DIR / "parity_run.py"
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

import parity_run  # noqa: E402


class ParityRunCliTests(unittest.TestCase):
    def setUp(self) -> None:
        self._temp = tempfile.TemporaryDirectory()
        self.addCleanup(self._temp.cleanup)
        self.temp_dir = Path(self._temp.name)
        self.manifest_path = self.temp_dir / "parity" / "checkpoints.toml"
        self.inputs_dir = self.manifest_path.parent / "inputs"
        self.parity_dir = self.temp_dir / "captures" / "parity"
        self.inputs_dir.mkdir(parents=True, exist_ok=True)
        self.parity_dir.mkdir(parents=True, exist_ok=True)

    # ---------------------------------------------------------------- helpers

    def write_input(self, name: str) -> None:
        path = self.inputs_dir / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if not path.exists():
            path.write_text("0 capture\n", encoding="utf-8")

    def checkpoint(
        self,
        checkpoint_id: str = "main-menu",
        *,
        capture_tick: int = 0,
        state_comparator: str = "none",
        part: str = "P6.1",
        category: str = "menu",
        reimpl_command: str | None = None,
        replay_ticks: int | None = None,
        input_script: str | None = None,
    ) -> dict[str, Any]:
        entry: dict[str, Any] = {
            "id": checkpoint_id,
            "title": f"{checkpoint_id} title",
            "part": part,
            "category": category,
            "setup": f"{checkpoint_id} setup",
            "input_script": input_script or f"{checkpoint_id}.txt",
            "seed": 0,
            "capture_tick": capture_tick,
            "expected_frames": [f"frame_{capture_tick}.png"],
            "state_comparator": state_comparator,
            "capture_mode": "replay",
            "notes": f"{checkpoint_id} notes",
        }
        if reimpl_command is not None:
            entry["reimpl_command"] = reimpl_command
        if replay_ticks is not None:
            entry["replay_ticks"] = replay_ticks
        return entry

    def write_manifest(
        self,
        checkpoints: list[dict[str, Any]],
        *,
        schema_version: int = 1,
        path: Path | None = None,
    ) -> Path:
        target = path or self.manifest_path
        target.parent.mkdir(parents=True, exist_ok=True)
        lines = [
            f"schema_version = {schema_version}",
            "gate_threshold = 2.0",
            "gate_tolerance = 2",
            "",
        ]
        for entry in checkpoints:
            self.write_input(entry["input_script"])
            lines.append("[[checkpoints]]")
            for key in (
                "id",
                "title",
                "part",
                "category",
                "setup",
                "input_script",
                "state_comparator",
                "capture_mode",
                "notes",
            ):
                if key in entry:
                    lines.append(f"{key} = {json.dumps(entry[key])}")
            lines.append(f"seed = {entry.get('seed', 0)}")
            lines.append(f"capture_tick = {entry.get('capture_tick', 0)}")
            lines.append(
                f"expected_frames = {json.dumps(entry.get('expected_frames', []))}"
            )
            if entry.get("replay_ticks") is not None:
                lines.append(f"replay_ticks = {entry['replay_ticks']}")
            if entry.get("reimpl_command") is not None:
                lines.append(
                    f"reimpl_command = {json.dumps(entry['reimpl_command'])}"
                )
            lines.append("")
        target.write_text("\n".join(lines), encoding="utf-8")
        return target

    def default_meta(
        self,
        *,
        seed: int = 0,
        tick: int = 0,
        profile: str = "default",
        parity_affecting: list[str] | None = None,
        width: int = 640,
        height: int = 480,
        nested: bool = False,
        checkpoint: str | None = None,
        ticks: int | None = None,
    ) -> dict[str, Any]:
        if parity_affecting is None:
            parity_affecting = []
        if nested:
            meta: dict[str, Any] = {
                "settings_snapshot": {
                    "schema_version": 1,
                    "profile": profile,
                    "parity_affecting": parity_affecting,
                    "effective": {
                        "profile": profile,
                        "render": {"width": width, "height": height},
                    },
                },
                "capture": {
                    "dimensions": {"width": width, "height": height},
                    "seed": seed,
                    "tick": tick,
                },
                "replay": {"seed": seed, "tick": tick, "ticks": tick if ticks is None else ticks},
            }
            if checkpoint is not None:
                meta["checkpoint"] = checkpoint
            return meta
        meta = {
            "schema_version": 1,
            "profile": profile,
            "parity_affecting": parity_affecting,
            "width": width,
            "height": height,
            "seed": seed,
            "tick": tick,
            "capture_method": "synthetic-test",
        }
        if checkpoint is not None:
            meta["checkpoint"] = checkpoint
        if ticks is not None:
            meta["ticks"] = ticks
        return meta

    def make_frame(
        self,
        path: Path,
        *,
        color: tuple[int, int, int, int] = (10, 20, 30, 255),
        dims: tuple[int, int] = (640, 480),
        diff_pixels: int = 0,
        diff_color: tuple[int, int, int, int] = (255, 0, 0, 255),
    ) -> None:
        width, height = dims
        array = np.empty((height, width, 4), dtype=np.uint8)
        array[:, :] = color
        if diff_pixels:
            if diff_pixels > width * height:
                raise ValueError("diff_pixels exceeds frame size")
            flat = array.reshape(-1, 4)
            flat[:diff_pixels] = diff_color
        path.parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray(array, "RGBA").save(path)

    def stage_checkpoint(
        self,
        checkpoint_id: str = "main-menu",
        *,
        tick: int = 0,
        frame: str | None = None,
        diff_pixels: int = 0,
        original_dims: tuple[int, int] = (640, 480),
        reimpl_dims: tuple[int, int] | None = None,
        meta: dict[str, Any] | None = None,
        write_meta: bool = True,
        write_original: bool = True,
        write_reimpl: bool = True,
        original_state: Any = None,
        reimpl_state: Any = None,
        write_original_state: bool = True,
        write_reimpl_state: bool = True,
        bug_ids: str | None = None,
        extra_meta: dict[str, Any] | None = None,
    ) -> Path:
        frame = frame or f"frame_{tick}.png"
        base = self.parity_dir / checkpoint_id
        original = base / "original" / frame
        reimpl = base / "reimpl" / frame
        if write_original:
            self.make_frame(original, dims=original_dims)
        if write_reimpl:
            self.make_frame(
                reimpl,
                dims=reimpl_dims or original_dims,
                diff_pixels=diff_pixels,
            )
        if write_meta:
            meta_data = (
                meta
                if meta is not None
                else self.default_meta(tick=tick)
            )
            if extra_meta:
                meta_data = {**meta_data, **extra_meta}
            (base / "meta.json").write_text(
                json.dumps(meta_data), encoding="utf-8"
            )
        if original_state is not None:
            if write_original_state:
                (base / "original" / "state.json").write_text(
                    json.dumps(original_state), encoding="utf-8"
                )
        elif write_original_state and (base / "original").is_dir():
            pass
        if reimpl_state is not None and write_reimpl_state:
            (base / "reimpl" / "state.json").write_text(
                json.dumps(reimpl_state), encoding="utf-8"
            )
        if bug_ids is not None:
            (base / "bug-ids.txt").write_text(bug_ids, encoding="utf-8")
        return base

    def run_cli(
        self,
        *args: object,
        env: dict[str, str] | None = None,
        include_manifest: bool = True,
        include_parity_dir: bool = True,
    ) -> subprocess.CompletedProcess[str]:
        command: list[str] = [sys.executable, str(SCRIPT)]
        if include_manifest:
            command.extend(["--manifest", str(self.manifest_path)])
        if include_parity_dir:
            command.extend(["--parity-dir", str(self.parity_dir)])
        command.extend(str(arg) for arg in args)
        run_env = os.environ.copy()
        run_env.pop("OPENSOULBRINGER_PARITY_DIR", None)
        if env:
            run_env.update(env)
        return subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            cwd=self.temp_dir,
            env=run_env,
        )

    def assert_clean_error(self, proc: subprocess.CompletedProcess[str]) -> None:
        self.assertEqual(proc.returncode, 2, proc.stderr)
        self.assertIn("error:", proc.stderr.lower())
        self.assertNotIn("Traceback", proc.stderr)
        self.assertEqual(proc.stdout, "")

    # ------------------------------------------------------- synthetic gate

    def test_passing_synthetic_checkpoint_identical(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu")
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stderr, "")
        report = json.loads(proc.stdout)
        self.assertEqual(report["mode"], "run")
        self.assertTrue(report["summary"]["ok"])
        self.assertEqual(report["summary"]["passed"], 1)
        entry = report["checkpoints"][0]
        self.assertTrue(entry["passed"])
        self.assertEqual(entry["status"], "pass")
        self.assertTrue(entry["meta"]["passed"])
        self.assertEqual(entry["meta"]["profile"], "default")
        self.assertEqual(entry["meta"]["parity_affecting"], [])
        self.assertEqual(entry["frames"][0]["percentage"], 0.0)
        self.assertEqual(entry["frames"][0]["differing_pixels"], 0)
        self.assertEqual(entry["frames"][0]["total_pixels"], 307200)
        self.assertIsNone(entry["frames"][0]["diff_out"])

    def test_small_diff_below_two_percent_passes(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu", diff_pixels=100)
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(entry["passed"])
        self.assertEqual(entry["frames"][0]["differing_pixels"], 100)
        self.assertAlmostEqual(
            entry["frames"][0]["percentage"], 100 / 307200 * 100
        )

    def test_gate_fails_at_exactly_two_percent(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu", diff_pixels=6144)
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        report = json.loads(proc.stdout)
        entry = report["checkpoints"][0]
        self.assertFalse(entry["passed"])
        self.assertFalse(entry["frames"][0]["passed"])
        self.assertAlmostEqual(entry["frames"][0]["percentage"], 2.0)
        self.assertIn("2.0000%", entry["frames"][0]["error"])
        self.assertEqual(report["summary"]["failed"], 1)

    def test_gate_fails_above_two_percent(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu", diff_pixels=7000)
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["frames"][0]["passed"])
        self.assertGreater(entry["frames"][0]["percentage"], 2.0)

    def test_threshold_override(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu", diff_pixels=3000)  # 0.9766%
        pass_proc = self.run_cli("--json")
        self.assertEqual(pass_proc.returncode, 0, pass_proc.stderr)
        fail_proc = self.run_cli("--threshold", "0.5", "--json")
        self.assertEqual(fail_proc.returncode, 1, fail_proc.stderr)
        self.assertFalse(json.loads(fail_proc.stdout)["checkpoints"][0]["passed"])

    def test_tolerance_two_boundaries(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        base = self.parity_dir / "main-menu"
        original = base / "original" / "frame_0.png"
        reimpl = base / "reimpl" / "frame_0.png"
        self.make_frame(original, color=(10, 20, 30, 255))
        # Every channel at delta 2 must be ignored at tolerance 2.
        self.make_frame(reimpl, color=(12, 22, 32, 255))
        (base / "meta.json").write_text(
            json.dumps(self.default_meta()), encoding="utf-8"
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertEqual(entry["frames"][0]["differing_pixels"], 0)

        # Channel delta 3 on 7000 pixels (2.2786%) must fail.
        array = np.empty((480, 640, 4), dtype=np.uint8)
        array[:, :] = (10, 20, 30, 255)
        flat = array.reshape(-1, 4)
        flat[:7000] = (13, 20, 30, 255)
        Image.fromarray(array, "RGBA").save(reimpl)
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertEqual(entry["frames"][0]["differing_pixels"], 7000)
        self.assertFalse(entry["passed"])

        # The same delta 3 image passes with an explicit larger tolerance.
        proc = self.run_cli("--tolerance", "3", "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(
            json.loads(proc.stdout)["checkpoints"][0]["frames"][0][
                "differing_pixels"
            ],
            0,
        )

    def test_dimension_mismatch_rejected(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint(
            "main-menu", meta=self.default_meta(width=800, height=600)
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["meta"]["passed"])
        self.assertTrue(
            any("800x600" in error for error in entry["meta"]["errors"]),
            entry["meta"]["errors"],
        )

        # Frame-file dimension mismatch is also a gate failure.
        self.stage_checkpoint(
            "main-menu", original_dims=(320, 240), reimpl_dims=(320, 240)
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertIn("320x240", entry["frames"][0]["error"])

        # Nested metadata dimension mismatch is rejected too.
        self.stage_checkpoint(
            "main-menu",
            meta=self.default_meta(nested=True, width=640, height=480),
        )
        meta = self.default_meta(nested=True)
        meta["capture"]["dimensions"] = {"width": 640, "height": 479}
        (self.parity_dir / "main-menu" / "meta.json").write_text(
            json.dumps(meta), encoding="utf-8"
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(
            any("640x479" in error for error in entry["meta"]["errors"]),
            entry["meta"]["errors"],
        )

    def test_missing_capture_and_meta_fail(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint(
            "main-menu", write_reimpl=False, write_meta=False
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["passed"])
        joined = "\n".join(entry["errors"])
        self.assertIn("missing reimplementation capture", joined)
        self.assertIn("missing meta.json", joined)

    def test_missing_input_script_fails(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu")
        (self.inputs_dir / "main-menu.txt").unlink()
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(
            any("missing input script" in error for error in entry["errors"]),
            entry["errors"],
        )

    def test_parity_affecting_rejected(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint(
            "main-menu",
            meta=self.default_meta(
                parity_affecting=["qol.dialogue_log=true"]
            ),
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["meta"]["passed"])
        self.assertTrue(
            any(
                "qol.dialogue_log=true" in error
                for error in entry["meta"]["errors"]
            ),
            entry["meta"]["errors"],
        )
        # Nested snapshot rejection as well.
        self.stage_checkpoint(
            "main-menu",
            meta=self.default_meta(
                nested=True, parity_affecting=["display.keep_aspect=true"]
            ),
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(
            any(
                "display.keep_aspect=true" in error
                for error in entry["meta"]["errors"]
            ),
            entry["meta"]["errors"],
        )

    def test_non_default_profile_rejected(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint(
            "main-menu", meta=self.default_meta(profile="speedrun")
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["meta"]["passed"])
        self.assertTrue(
            any("speedrun" in error for error in entry["meta"]["errors"]),
            entry["meta"]["errors"],
        )
        # Nested snapshot profile rejection.
        self.stage_checkpoint(
            "main-menu",
            meta=self.default_meta(nested=True, profile="speedrun"),
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["meta"]["passed"])

    def test_nested_meta_shape_passes(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint(
            "main-menu",
            meta=self.default_meta(nested=True, checkpoint="main-menu"),
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(entry["passed"])
        self.assertTrue(entry["meta"]["passed"])
        self.assertTrue(
            any(
                dim["width"] == 640 and dim["height"] == 480
                for dim in entry["meta"]["dimensions"]
            )
        )

    def test_meta_missing_required_fields_rejected(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        meta = self.default_meta()
        del meta["profile"]
        self.stage_checkpoint("main-menu", meta=meta)
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["meta"]["passed"])
        self.assertTrue(
            any("profile" in error for error in entry["meta"]["errors"])
        )

        meta = self.default_meta()
        del meta["parity_affecting"]
        self.stage_checkpoint("main-menu", meta=meta)
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["meta"]["passed"])

        # Mismatched seed in metadata is rejected.
        self.stage_checkpoint(
            "main-menu", meta=self.default_meta(seed=99)
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["meta"]["passed"])

    # ------------------------------------------------------- state compare

    def test_state_exact_passes_and_fails(self) -> None:
        self.write_manifest(
            [self.checkpoint("save-roundtrip", state_comparator="exact")]
        )
        state = {"flags": {"a": 1}, "inventory": [{"id": "x", "count": 2}]}
        self.stage_checkpoint(
            "save-roundtrip",
            original_state=state,
            reimpl_state=state,
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(entry["passed"])
        self.assertTrue(entry["state"]["passed"])

        mutated = {"flags": {"a": 2}, "inventory": state["inventory"]}
        self.stage_checkpoint(
            "save-roundtrip",
            original_state=state,
            reimpl_state=mutated,
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["passed"])
        self.assertFalse(entry["state"]["passed"])
        self.assertIn("state.json values differ", entry["state"]["error"])

    def test_state_missing_or_invalid_fails(self) -> None:
        self.write_manifest(
            [self.checkpoint("save-roundtrip", state_comparator="exact")]
        )
        self.stage_checkpoint("save-roundtrip")
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["state"]["passed"])
        self.assertTrue(
            any("missing state file" in error for error in entry["errors"])
        )

        self.stage_checkpoint(
            "save-roundtrip",
            original_state={"a": 1},
            reimpl_state={"a": 1},
        )
        (self.parity_dir / "save-roundtrip" / "reimpl" / "state.json").write_text(
            "{not json", encoding="utf-8"
        )
        proc = self.run_cli("--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["state"]["passed"])
        self.assertIn("invalid JSON", entry["state"]["error"])

    # ------------------------------------------------------------ output

    def test_bug_ids_and_text_output(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint(
            "main-menu",
            bug_ids="# opened against capture\nP6-BUG-002\nP6-BUG-001, P6-BUG-003\n",
        )
        json_proc = self.run_cli("--json")
        self.assertEqual(json_proc.returncode, 0, json_proc.stderr)
        entry = json.loads(json_proc.stdout)["checkpoints"][0]
        self.assertEqual(
            entry["bug_ids"], ["P6-BUG-002", "P6-BUG-001", "P6-BUG-003"]
        )

        text_proc = self.run_cli()
        self.assertEqual(text_proc.returncode, 0, text_proc.stderr)
        self.assertIn("Parity run:", text_proc.stdout)
        self.assertIn("main-menu", text_proc.stdout)
        self.assertIn("PASS", text_proc.stdout)
        self.assertIn("P6-BUG-002", text_proc.stdout)
        self.assertIn("1 passed, 0 failed", text_proc.stdout)

    def test_text_failure_output_and_json_clean(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu", diff_pixels=7000)
        proc = self.run_cli()
        self.assertEqual(proc.returncode, 1, proc.stderr)
        self.assertEqual(proc.stderr, "")
        self.assertIn("FAIL", proc.stdout)
        self.assertIn("Failures:", proc.stdout)
        self.assertIn("main-menu", proc.stdout)
        self.assertIn("1 failed", proc.stdout)

        json_proc = self.run_cli("--json")
        self.assertEqual(json_proc.returncode, 1, json_proc.stderr)
        self.assertEqual(json_proc.stderr, "")
        report = json.loads(json_proc.stdout)
        self.assertFalse(report["checkpoints"][0]["passed"])
        self.assertFalse(report["summary"]["ok"])

    def test_write_diff_and_report_out(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu", diff_pixels=7000)
        report_path = self.parity_dir / "reports" / "report.json"
        proc = self.run_cli(
            "--write-diff",
            "--report-out",
            report_path,
            "--json",
        )
        self.assertEqual(proc.returncode, 1, proc.stderr)
        diff_path = self.parity_dir / "main-menu" / "diff" / "frame_0.png"
        self.assertTrue(diff_path.is_file())
        with Image.open(diff_path) as diff_image:
            self.assertEqual(diff_image.size, (640, 480))
        report = json.loads(report_path.read_text(encoding="utf-8"))
        self.assertEqual(report["summary"]["failed"], 1)
        frame = report["checkpoints"][0]["frames"][0]
        self.assertEqual(frame["diff_out"], str(diff_path))

    # ------------------------------------------------- list/filter/dry-run

    def test_list_dry_run_and_env_parity_dir(self) -> None:
        self.write_manifest(
            [
                self.checkpoint("main-menu", part="P6.1"),
                self.checkpoint(
                    "eriv-arrival",
                    part="P6.3",
                    category="world",
                    capture_tick=100,
                ),
            ]
        )
        list_proc = self.run_cli("--list")
        self.assertEqual(list_proc.returncode, 0, list_proc.stderr)
        self.assertIn("main-menu", list_proc.stdout)
        self.assertIn("eriv-arrival", list_proc.stdout)
        self.assertIn("missing", list_proc.stdout)

        list_json = self.run_cli("--list", "--json")
        self.assertEqual(list_json.returncode, 0, list_json.stderr)
        payload = json.loads(list_json.stdout)
        self.assertEqual(payload["mode"], "list")
        self.assertEqual(payload["summary"]["total"], 2)
        self.assertEqual(payload["summary"]["missing"], 2)
        self.assertEqual(
            [entry["id"] for entry in payload["checkpoints"]],
            ["main-menu", "eriv-arrival"],
        )

        dry_proc = self.run_cli("--dry-run", "--only", "main-menu")
        self.assertEqual(dry_proc.returncode, 0, dry_proc.stderr)
        self.assertEqual(dry_proc.stderr, "")
        self.assertIn("dry-run", dry_proc.stdout)

        # Once a capture is staged, list reports it as ready.
        self.stage_checkpoint("main-menu")
        list_json = self.run_cli("--list", "--json")
        payload = json.loads(list_json.stdout)
        statuses = {entry["id"]: entry["status"] for entry in payload["checkpoints"]}
        self.assertEqual(statuses["main-menu"], "ready")
        self.assertEqual(statuses["eriv-arrival"], "missing")

        # Environment parity dir is used when --parity-dir is omitted.
        env_proc = self.run_cli(
            "--only",
            "main-menu",
            "--json",
            include_parity_dir=False,
            env={"OPENSOULBRINGER_PARITY_DIR": str(self.parity_dir)},
        )
        self.assertEqual(env_proc.returncode, 0, env_proc.stderr)
        self.assertEqual(
            json.loads(env_proc.stdout)["checkpoints"][0]["id"], "main-menu"
        )

    def test_only_and_part_filters(self) -> None:
        self.write_manifest(
            [
                self.checkpoint("main-menu", part="P6.1"),
                self.checkpoint(
                    "eriv-arrival",
                    part="P6.3",
                    category="world",
                ),
                self.checkpoint("options-menu", part="P6.1", capture_tick=10),
            ]
        )
        self.stage_checkpoint("main-menu")
        self.stage_checkpoint("eriv-arrival", diff_pixels=7000)
        self.stage_checkpoint("options-menu", tick=10)

        proc = self.run_cli("--only", "main-menu", "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(
            [e["id"] for e in json.loads(proc.stdout)["checkpoints"]],
            ["main-menu"],
        )

        proc = self.run_cli("--only", "eriv-arrival", "--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        self.assertEqual(
            [e["id"] for e in json.loads(proc.stdout)["checkpoints"]],
            ["eriv-arrival"],
        )

        proc = self.run_cli("--only", "main-menu,options-menu", "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(
            [e["id"] for e in json.loads(proc.stdout)["checkpoints"]],
            ["main-menu", "options-menu"],
        )

        proc = self.run_cli("--part", "P6.1", "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(
            [e["id"] for e in json.loads(proc.stdout)["checkpoints"]],
            ["main-menu", "options-menu"],
        )

        proc = self.run_cli("--part", "P6.3", "--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        self.assertEqual(
            [e["id"] for e in json.loads(proc.stdout)["checkpoints"]],
            ["eriv-arrival"],
        )

    # ---------------------------------------------------------- replay

    def write_replay_stub(self, *, nondeterministic: bool = False) -> Path:
        stub = self.temp_dir / "replay_stub.py"
        stub.write_text(
            "\n".join(
                [
                    "import argparse, json, sys",
                    "from pathlib import Path",
                    "from PIL import Image",
                    "parser = argparse.ArgumentParser()",
                    "parser.add_argument('--out', required=True)",
                    "parser.add_argument('--frame', default='frame_0.png')",
                    "parser.add_argument('--seed', default='0')",
                    "parser.add_argument('--tick', default='0')",
                    "parser.add_argument('--ticks', default='0')",
                    "parser.add_argument('--checkpoint', default='')",
                    "parser.add_argument('--state', action='store_true')",
                    "parser.add_argument('--checkpoint-json', action='store_true')",
                    "parser.add_argument('--replay-meta', action='store_true')",
                    "args = parser.parse_args()",
                    "out = Path(args.out)",
                    "out.mkdir(parents=True, exist_ok=True)",
                    "counter_path = Path(__file__).with_name('calls.txt')",
                    "count = int(counter_path.read_text()) if counter_path.exists() else 0",
                    "count += 1",
                    "counter_path.write_text(str(count))",
                    "Image.new('RGBA', (640, 480), (10, 20, 30, 255)).save(out / args.frame)",
                    "if args.replay_meta:",
                    "    meta = {",
                    "      'mode': 'replay',",
                    "      'snapshot': {",
                    "        'schema_version': 1,",
                    "        'profile': 'default',",
                    "        'config_path': '',",
                    "        'config_sha256': '',",
                    "        'effective': {'profile': 'default', 'render': {'width': 640, 'height': 480}},",
                    "        'parity_affecting': [],",
                    "      },",
                    "      'seed': int(args.seed),",
                    "      'map': 'eriv',",
                    "      'tick': int(args.tick),",
                    "      'dimensions': {'width': 640, 'height': 480},",
                    "      'commands': ['opensoulbringer', 'replay'],",
                    "      'replay': {'requested_ticks': int(args.ticks), 'checkpoint_ticks': [int(args.tick)]},",
                    "      'parity_affecting': [],",
                    "    }",
                    "else:",
                    "    meta = {",
                    "      'schema_version': 1,",
                    "      'profile': 'default',",
                    "      'parity_affecting': [],",
                    "      'width': 640,",
                    "      'height': 480,",
                    "      'seed': int(args.seed),",
                    "      'tick': int(args.tick),",
                    "      'ticks': int(args.ticks),",
                    "      'checkpoint': args.checkpoint,",
                    f"      'nonce': count if {nondeterministic!r} else 0,",
                    "    }",
                    "(out / 'meta.json').write_text(json.dumps(meta), encoding='utf-8')",
                    "if args.state:",
                    "    state = {'flags': {'a': 1}, 'tick': int(args.tick)}",
                    "    if args.checkpoint_json:",
                    "        (out / f'checkpoint_{int(args.tick)}.json').write_text(json.dumps(state), encoding='utf-8')",
                    "    else:",
                    "        (out / 'state.json').write_text(json.dumps(state), encoding='utf-8')",
                ]
            )
            + "\n",
            encoding="utf-8",
        )
        return stub

    def replay_template(self, stub: Path, *, state: bool = False) -> str:
        state_flag = " --state" if state else ""
        return (
            f'"{sys.executable}" "{stub}" --out "{{out_dir}}" '
            f"--seed {{seed}} --tick {{tick}} --ticks {{ticks}} "
            f"--checkpoint {{checkpoint}}{state_flag}"
        )

    def test_replay_determinism_staging_with_stub(self) -> None:
        stub = self.write_replay_stub()
        checkpoint = self.checkpoint(
            "save-roundtrip",
            state_comparator="exact",
        )
        self.write_manifest([checkpoint])
        self.stage_checkpoint(
            "save-roundtrip",
            original_state={"flags": {"a": 1}, "tick": 0},
            write_meta=False,
        )
        proc = self.run_cli(
            "--run-replay",
            "--verify-determinism",
            "--replay-cmd",
            self.replay_template(stub, state=True),
            "--json",
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(entry["passed"], entry["errors"])
        self.assertEqual(entry["replay"]["runs"], 2)
        self.assertTrue(entry["replay"]["deterministic"])
        self.assertTrue(entry["state"]["passed"])
        self.assertTrue(
            (self.parity_dir / "save-roundtrip" / "reimpl" / "frame_0.png").is_file()
        )
        self.assertTrue(
            (self.parity_dir / "save-roundtrip" / "reimpl" / "state.json").is_file()
        )
        self.assertTrue(
            (self.parity_dir / "save-roundtrip" / "meta.json").is_file()
        )
        calls = (self.temp_dir / "calls.txt").read_text().strip()
        self.assertEqual(calls, "2")

    def test_replay_uses_manifest_reimpl_command(self) -> None:
        stub = self.write_replay_stub()
        exe = sys.executable.replace("\\", "/")
        stub_posix = stub.as_posix()
        command = (
            f'"{exe}" "{stub_posix}" --out "{{out_dir}}" '
            "--seed {seed} --tick {tick} --ticks {ticks} --checkpoint {checkpoint}"
        )
        self.write_manifest(
            [self.checkpoint("main-menu", reimpl_command=command)]
        )
        self.stage_checkpoint("main-menu", write_meta=False)
        proc = self.run_cli("--run-replay", "--json")
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(entry["passed"], entry["errors"])
        self.assertTrue(entry["replay"]["ran"])
        self.assertEqual(entry["replay"]["runs"], 1)
        self.assertIsNone(entry["replay"]["deterministic"])

    def test_replay_nondeterministic_output_rejected(self) -> None:
        stub = self.write_replay_stub(nondeterministic=True)
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint(
            "main-menu", write_reimpl=False, write_meta=False
        )
        proc = self.run_cli(
            "--run-replay",
            "--verify-determinism",
            "--replay-cmd",
            self.replay_template(stub),
            "--json",
        )
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["passed"])
        self.assertFalse(entry["replay"]["deterministic"])
        self.assertTrue(
            any("nondeterministic" in error for error in entry["errors"])
        )
        self.assertFalse(
            (self.parity_dir / "main-menu" / "reimpl" / "frame_0.png").is_file()
        )
        self.assertFalse((self.parity_dir / "main-menu" / "meta.json").is_file())

        # Without --verify-determinism only one run is required.
        proc = self.run_cli(
            "--run-replay",
            "--replay-cmd",
            self.replay_template(stub),
            "--json",
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(entry["passed"], entry["errors"])
        self.assertEqual(entry["replay"]["runs"], 1)

    def test_replay_missing_command_fails_clearly(self) -> None:
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu")
        proc = self.run_cli("--run-replay", "--json")
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertFalse(entry["passed"])
        self.assertTrue(
            any("no replay command" in error for error in entry["errors"]),
            entry["errors"],
        )

    def test_replay_meta_shape_and_checkpoint_json_state(self) -> None:
        stub = self.write_replay_stub()
        self.write_manifest(
            [self.checkpoint("save-roundtrip", state_comparator="exact")]
        )
        self.stage_checkpoint(
            "save-roundtrip",
            original_state={"flags": {"a": 1}, "tick": 0},
            write_meta=False,
        )
        template = (
            self.replay_template(stub, state=True)
            + " --checkpoint-json --replay-meta"
        )
        proc = self.run_cli(
            "--run-replay",
            "--verify-determinism",
            "--replay-cmd",
            template,
            "--json",
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(entry["passed"], entry["errors"])
        self.assertTrue(entry["meta"]["passed"], entry["meta"]["errors"])
        self.assertEqual(entry["meta"]["profile"], "default")
        self.assertTrue(entry["state"]["passed"])
        self.assertTrue(
            (self.parity_dir / "save-roundtrip" / "reimpl" / "state.json").is_file()
        )

    def test_replay_command_failure_and_missing_frame(self) -> None:
        stub = self.write_replay_stub()
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu", write_meta=False)
        failing = (
            f'"{sys.executable}" -c "import sys; sys.stderr.write(\'boom\'); sys.exit(3)"'
        )
        proc = self.run_cli(
            "--run-replay", "--replay-cmd", failing, "--json"
        )
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(
            any("exited 3" in error and "boom" in error for error in entry["errors"]),
            entry["errors"],
        )

        # Command that exits 0 without writing expected frame/meta.
        noop = f'"{sys.executable}" -c "pass"'
        proc = self.run_cli(
            "--run-replay", "--replay-cmd", noop, "--json"
        )
        self.assertEqual(proc.returncode, 1, proc.stderr)
        entry = json.loads(proc.stdout)["checkpoints"][0]
        self.assertTrue(
            any("did not write expected frame" in error for error in entry["errors"]),
            entry["errors"],
        )

    # ------------------------------------------------------- usage errors

    def test_usage_and_config_errors_exit_two(self) -> None:
        # Missing manifest.
        proc = self.run_cli(
            "--manifest",
            str(self.temp_dir / "missing.toml"),
            include_manifest=False,
        )
        self.assert_clean_error(proc)

        # Malformed manifest TOML.
        self.manifest_path.parent.mkdir(parents=True, exist_ok=True)
        self.manifest_path.write_text("schema_version = [", encoding="utf-8")
        proc = self.run_cli()
        self.assert_clean_error(proc)

        # Unsupported schema.
        self.write_manifest([self.checkpoint("main-menu")], schema_version=2)
        proc = self.run_cli()
        self.assert_clean_error(proc)

        # Missing required checkpoint field.
        bad = self.checkpoint("main-menu")
        del bad["setup"]
        self.manifest_path.write_text(
            "schema_version = 1\n[[checkpoints]]\n"
            + "\n".join(
                f"{k} = {json.dumps(v)}"
                for k, v in bad.items()
            ),
            encoding="utf-8",
        )
        proc = self.run_cli()
        self.assert_clean_error(proc)

        # Valid manifest for selection/usage errors.
        self.write_manifest([self.checkpoint("main-menu")])
        self.stage_checkpoint("main-menu")
        for args in (
            ("--only", "missing-id"),
            ("--threshold", "nan"),
            ("--threshold", "-1"),
            ("--tolerance", "-1"),
            ("--verify-determinism",),
            ("--part", "P9.9"),
            ("--replay-cmd", ""),
        ):
            with self.subTest(args=args):
                proc = self.run_cli(*args)
                self.assert_clean_error(proc)

        # Malformed replay template quoting is a usage error.
        proc = self.run_cli("--run-replay", "--replay-cmd", '"unterminated')
        self.assert_clean_error(proc)

        # Unknown placeholder is a usage error when the replay runs.
        proc = self.run_cli(
            "--run-replay", "--replay-cmd", "echo {unknown_placeholder}"
        )
        self.assert_clean_error(proc)

    def test_missing_manifest_file_direct_main(self) -> None:
        code = parity_run.main(
            [
                "--manifest",
                str(self.temp_dir / "nope.toml"),
                "--parity-dir",
                str(self.parity_dir),
            ]
        )
        self.assertEqual(code, 2)


if __name__ == "__main__":
    unittest.main()
