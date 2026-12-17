#!/usr/bin/env python3
"""Parity harness runner for OpenSoulbringer.

Evaluates committed checkpoint definitions against local original and
reimplementation captures.

Exit codes:
    0 - Every selected checkpoint passed, or --list / --dry-run completed.
    1 - A selected checkpoint failed: missing capture/meta/state file, metadata
        rejected, frame diff failed, state mismatch, replay error, or
        nondeterministic replay output.
    2 - Usage or configuration error (bad arguments, missing/malformed manifest,
        invalid template, unknown checkpoint, report write error).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Iterable, Sequence

from PIL import Image

TOOLS_DIR = Path(__file__).resolve().parent
FRAME_DIFF_SCRIPT = TOOLS_DIR / "frame_diff.py"

DEFAULT_MANIFEST = Path("parity/checkpoints.toml")
DEFAULT_PARITY_DIR = Path("captures/parity")
DEFAULT_THRESHOLD = 2.0
DEFAULT_TOLERANCE = 2
EXPECTED_WIDTH = 640
EXPECTED_HEIGHT = 480

SCHEMA_VERSION = 1
ALLOWED_STATE_COMPARATORS = {"none", "exact"}
ID_PATTERN = re.compile(r"^[a-z0-9][a-z0-9_-]*$")
FRAME_PATTERN = re.compile(r"^frame_\d+\.png$")
PLACEHOLDER_PATTERN = re.compile(r"\{([A-Za-z0-9_]+)\}")


class ParityError(Exception):
    """Expected user-facing configuration or usage error (exit code 2)."""


@dataclass(frozen=True)
class Checkpoint:
    id: str
    title: str
    part: str
    category: str
    setup: str
    input_script: str
    seed: int
    capture_tick: int
    expected_frames: tuple[str, ...]
    state_comparator: str
    capture_mode: str
    reimpl_command: str | None
    notes: str
    replay_ticks: int


@dataclass(frozen=True)
class Manifest:
    path: Path
    checkpoints: tuple[Checkpoint, ...]
    gate_threshold: float
    gate_tolerance: int
    inputs_dir: Path


# ---------------------------------------------------------------------------
# Manifest loading and validation
# ---------------------------------------------------------------------------


def _require_string(table: dict[str, Any], key: str, where: str) -> str:
    value = table.get(key)
    if not isinstance(value, str) or not value.strip():
        raise ParityError(f"{where}: '{key}' must be a non-empty string")
    return value


def _require_int(
    table: dict[str, Any], key: str, where: str, minimum: int | None = None
) -> int:
    value = table.get(key)
    if isinstance(value, bool) or not isinstance(value, int):
        raise ParityError(f"{where}: '{key}' must be an integer")
    if minimum is not None and value < minimum:
        raise ParityError(f"{where}: '{key}' must be >= {minimum}")
    return value


def _validate_relative_script_path(raw: str, where: str) -> str:
    path = Path(raw)
    if path.is_absolute() or raw.startswith(("/", "\\")):
        raise ParityError(
            f"{where}: 'input_script' must be relative to parity/inputs/"
        )
    if any(part == ".." for part in path.parts):
        raise ParityError(f"{where}: 'input_script' must not contain '..'")
    return raw


def load_manifest(path: Path) -> Manifest:
    try:
        raw = path.read_bytes()
    except FileNotFoundError as exc:
        raise ParityError(f"manifest not found: {path}") from exc
    except OSError as exc:
        reason = str(exc) or type(exc).__name__
        raise ParityError(f"cannot read manifest '{path}': {reason}") from exc
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ParityError(f"manifest '{path}' is not valid UTF-8: {exc}") from exc
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError as exc:
        raise ParityError(f"invalid TOML in manifest '{path}': {exc}") from exc

    if not isinstance(data, dict):
        raise ParityError(f"manifest '{path}' must contain a TOML table")

    schema = data.get("schema_version")
    if isinstance(schema, bool) or not isinstance(schema, int):
        raise ParityError(
            f"manifest '{path}': 'schema_version' must be integer {SCHEMA_VERSION}"
        )
    if schema != SCHEMA_VERSION:
        raise ParityError(
            f"manifest '{path}': unsupported schema_version {schema} "
            f"(expected {SCHEMA_VERSION})"
        )

    threshold = data.get("gate_threshold", DEFAULT_THRESHOLD)
    if isinstance(threshold, bool) or not isinstance(threshold, (int, float)):
        raise ParityError(
            f"manifest '{path}': 'gate_threshold' must be a number"
        )
    threshold = float(threshold)
    if not math.isfinite(threshold) or threshold < 0:
        raise ParityError(
            f"manifest '{path}': 'gate_threshold' must be finite and non-negative"
        )

    tolerance = data.get("gate_tolerance", DEFAULT_TOLERANCE)
    if isinstance(tolerance, bool) or not isinstance(tolerance, int):
        raise ParityError(
            f"manifest '{path}': 'gate_tolerance' must be an integer"
        )
    if tolerance < 0:
        raise ParityError(
            f"manifest '{path}': 'gate_tolerance' must be non-negative"
        )

    raw_checkpoints = data.get("checkpoints")
    if not isinstance(raw_checkpoints, list) or not raw_checkpoints:
        raise ParityError(
            f"manifest '{path}': 'checkpoints' must be a non-empty array of tables"
        )

    checkpoints: list[Checkpoint] = []
    seen_ids: set[str] = set()
    for index, entry in enumerate(raw_checkpoints):
        where = f"{path}: checkpoints[{index}]"
        if not isinstance(entry, dict):
            raise ParityError(f"{where} must be a table")

        checkpoint_id = _require_string(entry, "id", where)
        if not ID_PATTERN.match(checkpoint_id):
            raise ParityError(
                f"{where}: id '{checkpoint_id}' must match [a-z0-9][a-z0-9_-]*"
            )
        if checkpoint_id in seen_ids:
            raise ParityError(f"{where}: duplicate checkpoint id '{checkpoint_id}'")
        seen_ids.add(checkpoint_id)
        where = f"{path}: checkpoint '{checkpoint_id}'"

        title = _require_string(entry, "title", where)
        part = _require_string(entry, "part", where)
        category = _require_string(entry, "category", where)
        setup = _require_string(entry, "setup", where)
        input_script = _validate_relative_script_path(
            _require_string(entry, "input_script", where), where
        )
        seed = _require_int(entry, "seed", where)
        capture_tick = _require_int(entry, "capture_tick", where, minimum=0)

        raw_frames = entry.get("expected_frames")
        if (
            not isinstance(raw_frames, list)
            or not raw_frames
            or any(not isinstance(item, str) or not item for item in raw_frames)
        ):
            raise ParityError(
                f"{where}: 'expected_frames' must be a non-empty list of strings"
            )
        frames: list[str] = []
        for frame in raw_frames:
            if not FRAME_PATTERN.match(frame):
                raise ParityError(
                    f"{where}: expected frame '{frame}' must match frame_<tick>.png"
                )
            if frame in frames:
                raise ParityError(f"{where}: duplicate expected frame '{frame}'")
            frames.append(frame)

        state_comparator = entry.get("state_comparator", "none")
        if (
            not isinstance(state_comparator, str)
            or state_comparator not in ALLOWED_STATE_COMPARATORS
        ):
            allowed = ", ".join(sorted(ALLOWED_STATE_COMPARATORS))
            raise ParityError(
                f"{where}: 'state_comparator' must be one of: {allowed}"
            )

        capture_mode = entry.get("capture_mode", "replay")
        if not isinstance(capture_mode, str) or not capture_mode.strip():
            raise ParityError(f"{where}: 'capture_mode' must be a non-empty string")

        reimpl_command = entry.get("reimpl_command")
        if reimpl_command is not None:
            if not isinstance(reimpl_command, str):
                raise ParityError(f"{where}: 'reimpl_command' must be a string")
            if not reimpl_command.strip():
                raise ParityError(f"{where}: 'reimpl_command' must not be empty")

        notes = entry.get("notes", "")
        if not isinstance(notes, str):
            raise ParityError(f"{where}: 'notes' must be a string")

        replay_ticks = entry.get("replay_ticks", capture_tick)
        if isinstance(replay_ticks, bool) or not isinstance(replay_ticks, int):
            raise ParityError(f"{where}: 'replay_ticks' must be an integer")
        if replay_ticks < 0:
            raise ParityError(f"{where}: 'replay_ticks' must be non-negative")

        checkpoints.append(
            Checkpoint(
                id=checkpoint_id,
                title=title,
                part=part,
                category=category,
                setup=setup,
                input_script=input_script,
                seed=seed,
                capture_tick=capture_tick,
                expected_frames=tuple(frames),
                state_comparator=state_comparator,
                capture_mode=capture_mode,
                reimpl_command=reimpl_command,
                notes=notes,
                replay_ticks=replay_ticks,
            )
        )

    return Manifest(
        path=path,
        checkpoints=tuple(checkpoints),
        gate_threshold=threshold,
        gate_tolerance=tolerance,
        inputs_dir=path.parent / "inputs",
    )


def _split_filter_values(values: Sequence[str], flag: str) -> list[str]:
    result: list[str] = []
    for value in values:
        for item in value.split(","):
            item = item.strip()
            if not item:
                raise ParityError(f"{flag} contains an empty value")
            result.append(item)
    return result


def select_checkpoints(
    manifest: Manifest, only_values: Sequence[str], part_values: Sequence[str]
) -> list[Checkpoint]:
    only_ids = _split_filter_values(only_values, "--only")
    parts = _split_filter_values(part_values, "--part")

    known_ids = {checkpoint.id for checkpoint in manifest.checkpoints}
    unknown = [item for item in only_ids if item not in known_ids]
    if unknown:
        raise ParityError(
            "unknown checkpoint id(s): "
            + ", ".join(unknown)
            + " (known: "
            + ", ".join(sorted(known_ids))
            + ")"
        )

    only_set = set(only_ids)
    part_set = {part.lower() for part in parts}
    selected = [
        checkpoint
        for checkpoint in manifest.checkpoints
        if (not only_set or checkpoint.id in only_set)
        and (not part_set or checkpoint.part.lower() in part_set)
    ]
    if not selected:
        raise ParityError("no checkpoints matched the selection")
    return selected


# ---------------------------------------------------------------------------
# Capture and metadata helpers
# ---------------------------------------------------------------------------


def checkpoint_dir(parity_dir: Path, checkpoint_id: str) -> Path:
    return parity_dir / checkpoint_id


def input_script_path(manifest: Manifest, checkpoint: Checkpoint) -> Path:
    return manifest.inputs_dir / checkpoint.input_script


def required_capture_paths(
    parity_dir: Path, checkpoint: Checkpoint
) -> list[tuple[str, Path]]:
    base = checkpoint_dir(parity_dir, checkpoint.id)
    paths: list[tuple[str, Path]] = []
    for frame in checkpoint.expected_frames:
        paths.append((f"original/{frame}", base / "original" / frame))
        paths.append((f"reimpl/{frame}", base / "reimpl" / frame))
    paths.append(("meta.json", base / "meta.json"))
    if checkpoint.state_comparator == "exact":
        paths.append(("original/state.json", base / "original" / "state.json"))
        paths.append(("reimpl/state.json", base / "reimpl" / "state.json"))
    return paths


def missing_capture_paths(
    parity_dir: Path, manifest: Manifest, checkpoint: Checkpoint
) -> list[str]:
    missing: list[str] = []
    script = input_script_path(manifest, checkpoint)
    if not script.is_file():
        missing.append(f"input_script:{script}")
    for label, path in required_capture_paths(parity_dir, checkpoint):
        if not path.is_file():
            missing.append(label)
    return missing


def _parse_dimension_value(
    value: Any, label: str, errors: list[str], pairs: list[tuple[str, int, int]]
) -> None:
    if isinstance(value, dict):
        width = value.get("width", value.get("w"))
        height = value.get("height", value.get("h"))
        if (
            isinstance(width, int)
            and not isinstance(width, bool)
            and isinstance(height, int)
            and not isinstance(height, bool)
        ):
            pairs.append((label, width, height))
        else:
            errors.append(
                f"metadata {label} must declare integer width and height"
            )
        return
    if isinstance(value, (list, tuple)) and len(value) == 2:
        width, height = value
        if (
            isinstance(width, int)
            and not isinstance(width, bool)
            and isinstance(height, int)
            and not isinstance(height, bool)
        ):
            pairs.append((label, width, height))
        else:
            errors.append(f"metadata {label} must contain two integers")
        return
    if isinstance(value, str):
        match = re.match(r"^\s*(\d+)\s*[xX\u00d7]\s*(\d+)\s*$", value)
        if match:
            pairs.append((label, int(match.group(1)), int(match.group(2))))
            return
    errors.append(
        f"metadata {label} must be {{width, height}}, [width, height], or 'WxH'"
    )


def _collect_dimensions(
    obj: dict[str, Any], label: str, errors: list[str], pairs: list[tuple[str, int, int]]
) -> None:
    has_width = "width" in obj
    has_height = "height" in obj
    if has_width and has_height:
        width, height = obj["width"], obj["height"]
        if (
            isinstance(width, int)
            and not isinstance(width, bool)
            and isinstance(height, int)
            and not isinstance(height, bool)
        ):
            pairs.append((label, width, height))
        else:
            errors.append(
                f"metadata {label}.width/height must be integers"
            )
    elif has_width or has_height:
        errors.append(
            f"metadata {label} declares only one of width/height"
        )
    for key in (
        "dimensions",
        "resolution",
        "frame_size",
        "frame_dimensions",
        "capture_size",
    ):
        if key in obj:
            _parse_dimension_value(
                obj[key], f"{label}.{key}", errors, pairs
            )


def _find_int_values(obj: Any, key: str) -> list[Any]:
    """Find values for key in a metadata object and one nested capture/replay level."""
    found: list[Any] = []
    if isinstance(obj, dict):
        if key in obj:
            found.append(obj[key])
        for container in (
            "capture",
            "replay",
            "frame",
            "frames",
            "output",
            "settings_snapshot",
            "snapshot",
        ):
            nested = obj.get(container)
            if isinstance(nested, dict):
                if key in nested:
                    found.append(nested[key])
            elif isinstance(nested, list):
                for item in nested:
                    if isinstance(item, dict) and key in item:
                        found.append(item[key])
    return found


def validate_meta(
    meta: Any, checkpoint: Checkpoint
) -> tuple[list[str], dict[str, Any]]:
    errors: list[str] = []
    info: dict[str, Any] = {
        "profile": None,
        "parity_affecting": None,
        "dimensions": [],
    }
    if not isinstance(meta, dict):
        return ["meta.json must contain a JSON object"], info

    profiles: list[tuple[str, Any]] = []
    parity_lists: list[tuple[str, Any]] = []
    pairs: list[tuple[str, int, int]] = []

    def inspect_snapshot(obj: dict[str, Any], label: str) -> None:
        for key in ("profile", "active_profile", "config_profile"):
            if key in obj:
                profiles.append((f"{label}.{key}", obj[key]))
        for key in ("parity_affecting", "active_parity_affecting"):
            if key in obj:
                parity_lists.append((f"{label}.{key}", obj[key]))
        effective = obj.get("effective")
        if isinstance(effective, dict):
            if "profile" in effective:
                profiles.append((f"{label}.effective.profile", effective["profile"]))
            render = effective.get("render")
            if isinstance(render, dict):
                _collect_dimensions(
                    render, f"{label}.effective.render", errors, pairs
                )

    inspect_snapshot(meta, "meta")
    for key in ("settings_snapshot", "snapshot", "config_snapshot", "settings"):
        if key in meta:
            nested = meta[key]
            if not isinstance(nested, dict):
                errors.append(f"metadata '{key}' must be a JSON object")
            else:
                inspect_snapshot(nested, key)

    _collect_dimensions(meta, "meta", errors, pairs)
    for key in (
        "capture",
        "frame",
        "replay",
        "output",
        "video",
        "original",
        "reimpl",
        "recording",
    ):
        nested = meta.get(key)
        if isinstance(nested, dict):
            _collect_dimensions(nested, f"meta.{key}", errors, pairs)
    frames = meta.get("frames")
    if isinstance(frames, list):
        for index, item in enumerate(frames):
            if isinstance(item, dict):
                _collect_dimensions(
                    item, f"meta.frames[{index}]", errors, pairs
                )

    if not profiles:
        errors.append(
            "metadata does not declare a profile (expected 'default')"
        )
    else:
        for label, value in profiles:
            if not isinstance(value, str):
                errors.append(f"metadata {label} must be a string")
            elif value != "default":
                errors.append(
                    f"metadata {label} is {value!r}, expected 'default' parity profile"
                )
        info["profile"] = profiles[0][1]

    if not parity_lists:
        errors.append(
            "metadata does not declare parity_affecting (expected [])"
        )
    else:
        for label, value in parity_lists:
            if not isinstance(value, list):
                errors.append(f"metadata {label} must be a list")
            elif value:
                rendered = ", ".join(
                    str(item) if isinstance(item, str) else repr(item)
                    for item in value
                )
                errors.append(
                    f"metadata {label} lists active parity-affecting options: {rendered}"
                )
        info["parity_affecting"] = parity_lists[0][1]

    if not pairs:
        errors.append(
            "metadata does not declare frame dimensions (expected 640x480)"
        )
    else:
        for label, width, height in pairs:
            info["dimensions"].append({"source": label, "width": width, "height": height})
            if (width, height) != (EXPECTED_WIDTH, EXPECTED_HEIGHT):
                errors.append(
                    f"metadata {label} dimensions are {width}x{height}, "
                    f"expected {EXPECTED_WIDTH}x{EXPECTED_HEIGHT}"
                )

    checks: list[tuple[tuple[str, ...], Any, str]] = [
        (("seed",), checkpoint.seed, "seed"),
        (("ticks", "replay_ticks", "requested_ticks"), checkpoint.replay_ticks, "replay ticks"),
        (("checkpoint", "checkpoint_id"), checkpoint.id, "checkpoint"),
    ]
    for keys, expected, label in checks:
        for key in keys:
            for value in _find_int_values(meta, key):
                if key in ("checkpoint", "checkpoint_id"):
                    if value != expected:
                        errors.append(
                            f"metadata {key} is {value!r}, expected {expected!r}"
                        )
                elif isinstance(value, bool) or not isinstance(value, int):
                    errors.append(f"metadata {key} must be an integer")
                elif value != expected:
                    errors.append(
                        f"metadata {key} is {value}, expected {label} {expected}"
                    )
    for key in ("tick", "capture_tick"):
        for value in _find_int_values(meta, key):
            if isinstance(value, bool) or not isinstance(value, int):
                errors.append(f"metadata {key} must be an integer")
            elif value not in (checkpoint.capture_tick, checkpoint.replay_ticks):
                errors.append(
                    f"metadata {key} is {value}, expected capture tick "
                    f"{checkpoint.capture_tick}"
                )

    return errors, info


def read_bug_ids(path: Path) -> list[str]:
    if not path.is_file():
        return []
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        return []
    ids: list[str] = []
    for line in text.splitlines():
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        for token in line.replace(",", " ").split():
            if token not in ids:
                ids.append(token)
    return ids


def image_dimensions(path: Path) -> tuple[int, int]:
    try:
        with Image.open(path) as image:
            image.load()
            return image.size
    except Exception as exc:
        reason = str(exc) or type(exc).__name__
        raise RuntimeError(f"cannot read image '{path}': {reason}") from exc


def _load_json_file(path: Path) -> Any:
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        reason = str(exc) or type(exc).__name__
        raise RuntimeError(f"cannot read '{path}': {reason}") from exc
    try:
        return json.loads(text)
    except json.JSONDecodeError as exc:
        raise RuntimeError(f"invalid JSON in '{path}': {exc}") from exc


def compare_state_json(original_path: Path, reimpl_path: Path) -> tuple[bool, str | None]:
    try:
        original = _load_json_file(original_path)
        reimpl = _load_json_file(reimpl_path)
    except RuntimeError as exc:
        return False, str(exc)
    if original != reimpl:
        return False, "state.json values differ between original and reimplementation"
    return True, None


# ---------------------------------------------------------------------------
# Frame diff and replay execution
# ---------------------------------------------------------------------------


def run_frame_diff(
    original: Path,
    reimpl: Path,
    threshold: float,
    tolerance: int,
    diff_out: Path | None,
) -> tuple[dict[str, Any], str | None]:
    command = [
        sys.executable,
        str(FRAME_DIFF_SCRIPT),
        str(original),
        str(reimpl),
        "--threshold",
        f"{threshold:g}",
        "--tolerance",
        str(tolerance),
        "--json",
    ]
    if diff_out is not None:
        try:
            diff_out.parent.mkdir(parents=True, exist_ok=True)
        except OSError as exc:
            return {}, f"cannot create diff directory '{diff_out.parent}': {exc}"
        command.extend(["--diff-out", str(diff_out)])

    try:
        proc = subprocess.run(
            command,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    except OSError as exc:
        return {}, f"cannot run frame_diff.py: {exc}"

    if proc.returncode == 2:
        detail = proc.stderr.strip() or proc.stdout.strip() or "unknown error"
        return {}, f"frame_diff error: {detail}"
    if proc.returncode not in (0, 1):
        detail = proc.stderr.strip() or proc.stdout.strip() or "unknown error"
        return {}, f"frame_diff exited {proc.returncode}: {detail}"

    try:
        payload = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        return {}, f"frame_diff returned invalid JSON: {exc}"
    if not isinstance(payload, dict):
        return {}, "frame_diff returned a non-object JSON value"

    frame_result: dict[str, Any] = {
        "frame": original.name,
        "original": str(original),
        "reimpl": str(reimpl),
        "passed": proc.returncode == 0 and bool(payload.get("passed")),
        "percentage": payload.get("percentage"),
        "differing_pixels": payload.get("differing_pixels"),
        "total_pixels": payload.get("total_pixels"),
        "width": payload.get("width"),
        "height": payload.get("height"),
        "diff_out": str(diff_out) if diff_out is not None else None,
        "error": None,
    }
    if proc.returncode == 1 and frame_result["passed"]:
        frame_result["passed"] = False
    if not frame_result["passed"]:
        percentage = frame_result["percentage"]
        if isinstance(percentage, (int, float)):
            frame_result["error"] = (
                f"{percentage:.4f}% differing pixels >= {threshold:g}% threshold "
                f"(frame_diff exit {proc.returncode})"
            )
        else:
            frame_result["error"] = f"frame_diff exit {proc.returncode}"
    return frame_result, None


def split_command_template(template: str) -> list[str]:
    if not template or not template.strip():
        raise ParityError("replay command template is empty")
    try:
        raw_tokens = shlex.split(template, posix=False)
    except ValueError as exc:
        raise ParityError(f"invalid replay command template: {exc}") from exc
    tokens: list[str] = []
    for token in raw_tokens:
        if (
            len(token) >= 2
            and token[0] == token[-1]
            and token[0] in ("'", '"')
        ):
            token = token[1:-1]
        tokens.append(token)
    if not tokens:
        raise ParityError("replay command template is empty")
    return tokens


def format_command(
    token_template: Sequence[str], values: dict[str, str]
) -> list[str]:
    def replace(match: re.Match[str]) -> str:
        name = match.group(1)
        if name not in values:
            raise ParityError(f"unknown placeholder '{{{name}}}' in replay command")
        return values[name]

    return [PLACEHOLDER_PATTERN.sub(replace, token) for token in token_template]


def _hash_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(65536), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _staging_state_path(out_dir: Path, checkpoint: Checkpoint) -> Path | None:
    direct = out_dir / "state.json"
    if direct.is_file():
        return direct
    named = out_dir / f"checkpoint_{checkpoint.capture_tick}.json"
    if named.is_file():
        return named
    candidates = sorted(out_dir.glob("checkpoint_*.json"))
    if len(candidates) == 1:
        return candidates[0]
    return None


def _run_replay(
    checkpoint: Checkpoint,
    manifest: Manifest,
    parity_dir: Path,
    manifest_replay_cmd: str | None,
    verify_determinism: bool,
) -> tuple[dict[str, Any], list[str]]:
    result: dict[str, Any] = {
        "ran": False,
        "runs": 0,
        "deterministic": None,
        "template": None,
        "command": None,
        "errors": [],
    }
    errors: list[str] = []
    template_text = manifest_replay_cmd
    if template_text is None:
        template_text = checkpoint.reimpl_command
    if not template_text:
        message = (
            "no replay command configured for checkpoint "
            f"'{checkpoint.id}' (set reimpl_command or pass --replay-cmd)"
        )
        errors.append(message)
        result["errors"] = [message]
        return result, errors

    result["template"] = template_text
    tokens = split_command_template(template_text)
    input_path = input_script_path(manifest, checkpoint).resolve()
    base_checkpoint_dir = checkpoint_dir(parity_dir, checkpoint.id).resolve()
    runs_needed = 2 if verify_determinism else 1
    run_hashes: list[dict[str, str]] = []
    staging_root: Path | None = None

    try:
        staging_root = Path(
            tempfile.mkdtemp(prefix=f"opensoulbringer-parity-{checkpoint.id}-")
        )
        run_dirs: list[Path] = []
        for run_index in range(runs_needed):
            out_dir = staging_root / f"run{run_index + 1}"
            out_dir.mkdir(parents=True, exist_ok=True)
            values = {
                "checkpoint": checkpoint.id,
                "seed": str(checkpoint.seed),
                "ticks": str(checkpoint.replay_ticks),
                "tick": str(checkpoint.capture_tick),
                "out_dir": str(out_dir.resolve()),
                "input_script": str(input_path),
                "parity_dir": str(parity_dir.resolve()),
                "checkpoint_dir": str(base_checkpoint_dir),
                "frames_dir": str(out_dir.resolve()),
                "manifest": str(manifest.path.resolve()),
            }
            command = format_command(tokens, values)
            if run_index == 0:
                result["command"] = command
            result["ran"] = True
            env = os.environ.copy()
            env.update(
                {
                    "OPENSOULBRINGER_PARITY_DIR": str(parity_dir.resolve()),
                    "OPENSOULBRINGER_CHECKPOINT_ID": checkpoint.id,
                    "OPENSOULBRINGER_CHECKPOINT_DIR": str(base_checkpoint_dir),
                    "OPENSOULBRINGER_INPUT_SCRIPT": str(input_path),
                    "OPENSOULBRINGER_OUT_DIR": str(out_dir.resolve()),
                    "OPENSOULBRINGER_REPLAY_SEED": str(checkpoint.seed),
                    "OPENSOULBRINGER_REPLAY_TICKS": str(checkpoint.replay_ticks),
                }
            )
            try:
                proc = subprocess.run(
                    command,
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    env=env,
                )
            except OSError as exc:
                message = f"cannot run replay command for '{checkpoint.id}': {exc}"
                errors.append(message)
                result["errors"] = [message]
                return result, errors
            result["runs"] = run_index + 1
            if proc.returncode != 0:
                detail = (proc.stderr or "").strip() or (proc.stdout or "").strip()
                if detail:
                    detail = f": {detail}"
                message = (
                    f"replay command for '{checkpoint.id}' exited "
                    f"{proc.returncode}{detail}"
                )
                errors.append(message)
                result["errors"] = [message]
                return result, errors

            run_hashes_entry: dict[str, str] = {}
            for frame in checkpoint.expected_frames:
                frame_path = out_dir / frame
                if not frame_path.is_file():
                    message = (
                        f"replay command did not write expected frame "
                        f"'{frame}' to {out_dir}"
                    )
                    errors.append(message)
                    result["errors"] = [message]
                    return result, errors
                run_hashes_entry[frame] = _hash_file(frame_path)

            staging_meta = out_dir / "meta.json"
            root_meta = checkpoint_dir(parity_dir, checkpoint.id) / "meta.json"
            if staging_meta.is_file():
                run_hashes_entry["meta.json"] = _hash_file(staging_meta)
            elif root_meta.is_file():
                run_hashes_entry["meta.json"] = _hash_file(root_meta)
            else:
                message = (
                    "replay command did not write meta.json and no checkpoint "
                    f"meta.json exists at {root_meta}"
                )
                errors.append(message)
                result["errors"] = [message]
                return result, errors

            staging_state = _staging_state_path(out_dir, checkpoint)
            if checkpoint.state_comparator == "exact":
                if staging_state is None:
                    message = (
                        "replay command did not write required state.json "
                        f"(or checkpoint_{checkpoint.capture_tick}.json) to {out_dir}"
                    )
                    errors.append(message)
                    result["errors"] = [message]
                    return result, errors
                run_hashes_entry["state.json"] = _hash_file(staging_state)

            run_hashes.append(run_hashes_entry)
            run_dirs.append(out_dir)

        if verify_determinism:
            if run_hashes[0] != run_hashes[1]:
                differing = sorted(
                    key
                    for key in set(run_hashes[0]) | set(run_hashes[1])
                    if run_hashes[0].get(key) != run_hashes[1].get(key)
                )
                message = (
                    "nondeterministic replay output for "
                    f"'{checkpoint.id}': differing files between repeated runs: "
                    + ", ".join(differing)
                )
                errors.append(message)
                result["errors"] = [message]
                result["deterministic"] = False
                return result, errors
            result["deterministic"] = True

        source_dir = run_dirs[0]
        reimpl_dir = checkpoint_dir(parity_dir, checkpoint.id) / "reimpl"
        reimpl_dir.mkdir(parents=True, exist_ok=True)
        for frame in checkpoint.expected_frames:
            shutil.copy2(source_dir / frame, reimpl_dir / frame)
        if checkpoint.state_comparator == "exact":
            staging_state = _staging_state_path(source_dir, checkpoint)
            if staging_state is not None:
                shutil.copy2(staging_state, reimpl_dir / "state.json")
        staging_meta = source_dir / "meta.json"
        root_meta = checkpoint_dir(parity_dir, checkpoint.id) / "meta.json"
        if staging_meta.is_file():
            root_meta.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(staging_meta, root_meta)
    except OSError as exc:
        message = f"cannot stage replay output for '{checkpoint.id}': {exc}"
        errors.append(message)
        result["errors"] = [message]
        return result, errors
    finally:
        if staging_root is not None:
            shutil.rmtree(staging_root, ignore_errors=True)

    return result, errors


# ---------------------------------------------------------------------------
# Checkpoint evaluation
# ---------------------------------------------------------------------------


def evaluate_checkpoint(
    checkpoint: Checkpoint,
    manifest: Manifest,
    parity_dir: Path,
    threshold: float,
    tolerance: int,
    *,
    write_diff: bool,
    run_replay: bool,
    replay_cmd: str | None,
    verify_determinism: bool,
) -> dict[str, Any]:
    base = checkpoint_dir(parity_dir, checkpoint.id)
    result: dict[str, Any] = {
        "id": checkpoint.id,
        "title": checkpoint.title,
        "part": checkpoint.part,
        "category": checkpoint.category,
        "setup": checkpoint.setup,
        "input_script": checkpoint.input_script,
        "seed": checkpoint.seed,
        "capture_tick": checkpoint.capture_tick,
        "expected_frames": list(checkpoint.expected_frames),
        "state_comparator": checkpoint.state_comparator,
        "capture_mode": checkpoint.capture_mode,
        "status": "fail",
        "passed": False,
        "meta": {"passed": False, "errors": [], "profile": None, "parity_affecting": None, "dimensions": []},
        "frames": [],
        "state": {"comparator": checkpoint.state_comparator, "passed": None, "error": None},
        "bug_ids": read_bug_ids(base / "bug-ids.txt"),
        "replay": {"ran": False, "runs": 0, "deterministic": None, "template": None, "command": None, "errors": []},
        "errors": [],
    }
    errors: list[str] = result["errors"]

    script_path = input_script_path(manifest, checkpoint)
    if not script_path.is_file():
        errors.append(f"missing input script: {script_path}")

    if run_replay:
        replay_result, replay_errors = _run_replay(
            checkpoint,
            manifest,
            parity_dir,
            replay_cmd,
            verify_determinism,
        )
        result["replay"] = replay_result
        errors.extend(replay_errors)

    meta_path = base / "meta.json"
    if not meta_path.is_file():
        message = f"missing meta.json: {meta_path}"
        errors.append(message)
        result["meta"]["errors"].append(message)
    else:
        try:
            meta = _load_json_file(meta_path)
        except RuntimeError as exc:
            message = str(exc)
            errors.append(message)
            result["meta"]["errors"].append(message)
        else:
            meta_errors, meta_info = validate_meta(meta, checkpoint)
            result["meta"]["errors"] = meta_errors
            result["meta"]["profile"] = meta_info.get("profile")
            result["meta"]["parity_affecting"] = meta_info.get("parity_affecting")
            result["meta"]["dimensions"] = meta_info.get("dimensions", [])
            result["meta"]["passed"] = not meta_errors
            errors.extend(meta_errors)

    if checkpoint.state_comparator == "exact":
        original_state = base / "original" / "state.json"
        reimpl_state = base / "reimpl" / "state.json"
        missing_state = False
        if not original_state.is_file():
            errors.append(f"missing state file: {original_state}")
            missing_state = True
        if not reimpl_state.is_file():
            errors.append(f"missing state file: {reimpl_state}")
            missing_state = True
        if missing_state:
            result["state"]["passed"] = False
            result["state"]["error"] = "missing state.json"
        else:
            state_ok, state_error = compare_state_json(original_state, reimpl_state)
            result["state"]["passed"] = state_ok
            result["state"]["error"] = state_error
            if not state_ok and state_error:
                errors.append(state_error)
    else:
        result["state"]["passed"] = None

    for frame in checkpoint.expected_frames:
        original = base / "original" / frame
        reimpl = base / "reimpl" / frame
        diff_out = (
            base / "diff" / frame if write_diff else None
        )
        frame_result: dict[str, Any] = {
            "frame": frame,
            "original": str(original),
            "reimpl": str(reimpl),
            "passed": False,
            "percentage": None,
            "differing_pixels": None,
            "total_pixels": None,
            "width": None,
            "height": None,
            "diff_out": str(diff_out) if diff_out is not None else None,
            "error": None,
        }
        missing_any = False
        if not original.is_file():
            message = f"missing original capture: {original}"
            errors.append(message)
            frame_result["error"] = message
            missing_any = True
        if not reimpl.is_file():
            message = f"missing reimplementation capture: {reimpl}"
            errors.append(message)
            frame_result["error"] = message
            missing_any = True
        if missing_any:
            result["frames"].append(frame_result)
            continue

        try:
            original_dims = image_dimensions(original)
            reimpl_dims = image_dimensions(reimpl)
        except RuntimeError as exc:
            message = str(exc)
            errors.append(message)
            frame_result["error"] = message
            result["frames"].append(frame_result)
            continue

        if original_dims != (EXPECTED_WIDTH, EXPECTED_HEIGHT):
            message = (
                f"original capture dimensions are {original_dims[0]}x{original_dims[1]}, "
                f"expected {EXPECTED_WIDTH}x{EXPECTED_HEIGHT}: {original}"
            )
            errors.append(message)
            frame_result["error"] = message
            result["frames"].append(frame_result)
            continue
        if reimpl_dims != (EXPECTED_WIDTH, EXPECTED_HEIGHT):
            message = (
                f"reimplementation capture dimensions are {reimpl_dims[0]}x{reimpl_dims[1]}, "
                f"expected {EXPECTED_WIDTH}x{EXPECTED_HEIGHT}: {reimpl}"
            )
            errors.append(message)
            frame_result["error"] = message
            result["frames"].append(frame_result)
            continue

        diff_result, diff_error = run_frame_diff(
            original, reimpl, threshold, tolerance, diff_out
        )
        if diff_error is not None:
            errors.append(diff_error)
            frame_result["error"] = diff_error
            result["frames"].append(frame_result)
            continue
        frame_result.update(diff_result)
        if frame_result.get("error"):
            errors.append(f"{frame}: {frame_result['error']}")
        result["frames"].append(frame_result)

    frames_present = len(result["frames"]) == len(checkpoint.expected_frames)
    all_frames_passed = frames_present and all(
        frame.get("passed") for frame in result["frames"]
    )
    state_ok = (
        True
        if checkpoint.state_comparator == "none"
        else bool(result["state"]["passed"])
    )
    result["passed"] = (
        not errors and bool(result["meta"]["passed"]) and all_frames_passed and state_ok
    )
    result["status"] = "pass" if result["passed"] else "fail"
    return result


# ---------------------------------------------------------------------------
# Reporting
# ---------------------------------------------------------------------------


def _format_percentage(frames: Iterable[dict[str, Any]]) -> str:
    percentages = [
        frame.get("percentage")
        for frame in frames
        if isinstance(frame.get("percentage"), (int, float))
    ]
    if not percentages:
        return "-"
    return f"{max(percentages):.4f}%"


def _state_label(result: dict[str, Any]) -> str:
    comparator = result.get("state_comparator")
    if comparator == "none":
        return "n/a"
    return "pass" if result.get("state", {}).get("passed") else "fail"


def _meta_label(result: dict[str, Any]) -> str:
    return "ok" if result.get("meta", {}).get("passed") else "fail"


def format_run_text(report: dict[str, Any]) -> str:
    lines: list[str] = []
    if report.get("mode") != "run":
        lines.append(
            f"Parity {report['mode']}: manifest={report['manifest']} "
            f"parity_dir={report['parity_dir']}"
        )
        header = f"{'ID':<20} {'PART':<7} {'CATEGORY':<12} {'STATUS':<9} DETAIL"
        lines.append(header)
        for entry in report["checkpoints"]:
            if report["mode"] == "list":
                status = entry.get("status", "")
                detail = (
                    ", ".join(entry.get("missing", []))
                    if entry.get("missing")
                    else "captures present"
                )
            else:
                status = entry.get("status", "planned")
                detail = (
                    f"tick={entry.get('capture_tick')} "
                    f"frames={','.join(entry.get('expected_frames', []))} "
                    f"reimpl_command={'yes' if entry.get('has_reimpl_command') else 'no'}"
                )
            lines.append(
                f"{entry['id']:<20} {entry['part']:<7} {entry['category']:<12} "
                f"{status:<9} {detail}"
            )
        summary = report["summary"]
        lines.append(
            f"Total: {summary['total']} checkpoint(s) "
            f"(ready: {summary.get('ready', 0)}, missing: {summary.get('missing', 0)})"
        )
        return "\n".join(lines)

    lines.append(
        f"Parity run: manifest={report['manifest']} parity_dir={report['parity_dir']} "
        f"threshold={report['threshold']:g}% tolerance={report['tolerance']}"
    )
    header = (
        f"{'ID':<20} {'PART':<7} {'RESULT':<6} {'DIFF':<11} "
        f"{'STATE':<6} {'META':<5} BUGS"
    )
    lines.append(header)
    for entry in report["checkpoints"]:
        diffs = _format_percentage(entry.get("frames", []))
        bugs = ",".join(entry.get("bug_ids", [])) or "-"
        lines.append(
            f"{entry['id']:<20} {entry['part']:<7} "
            f"{'PASS' if entry['passed'] else 'FAIL':<6} {diffs:<11} "
            f"{_state_label(entry):<6} {_meta_label(entry):<5} {bugs}"
        )
    failed = [entry for entry in report["checkpoints"] if not entry["passed"]]
    if failed:
        lines.append("")
        lines.append("Failures:")
        for entry in failed:
            entry_errors = entry.get("errors", [])
            for error in entry_errors:
                lines.append(f"  {entry['id']}: {error}")
            for frame in entry.get("frames", []):
                frame_error = frame.get("error")
                if not frame_error:
                    continue
                if any(frame_error in error for error in entry_errors):
                    continue
                lines.append(
                    f"  {entry['id']}: {frame['frame']}: {frame_error}"
                )
    summary = report["summary"]
    lines.append("")
    lines.append(
        f"Summary: {summary['passed']} passed, {summary['failed']} failed, "
        f"{summary['total']} total "
        f"(threshold < {report['threshold']:g}%, tolerance {report['tolerance']})"
    )
    return "\n".join(lines)


def build_list_report(
    manifest: Manifest,
    manifest_path: Path,
    parity_dir: Path,
    selected: Sequence[Checkpoint],
    mode: str,
) -> dict[str, Any]:
    entries: list[dict[str, Any]] = []
    ready = 0
    missing_count = 0
    for checkpoint in selected:
        missing = missing_capture_paths(parity_dir, manifest, checkpoint)
        status = "ready" if not missing else "missing"
        if missing:
            missing_count += 1
        else:
            ready += 1
        entries.append(
            {
                "id": checkpoint.id,
                "title": checkpoint.title,
                "part": checkpoint.part,
                "category": checkpoint.category,
                "capture_mode": checkpoint.capture_mode,
                "state_comparator": checkpoint.state_comparator,
                "seed": checkpoint.seed,
                "capture_tick": checkpoint.capture_tick,
                "expected_frames": list(checkpoint.expected_frames),
                "has_reimpl_command": checkpoint.reimpl_command is not None,
                "reimpl_command": checkpoint.reimpl_command,
                "input_script": str(input_script_path(manifest, checkpoint)),
                "status": status,
                "missing": missing,
                "notes": checkpoint.notes,
            }
        )
    return {
        "schema_version": 1,
        "mode": mode,
        "manifest": str(manifest_path),
        "parity_dir": str(parity_dir),
        "threshold": manifest.gate_threshold,
        "tolerance": manifest.gate_tolerance,
        "summary": {
            "total": len(selected),
            "ready": ready,
            "missing": missing_count,
            "ok": True,
        },
        "checkpoints": entries,
    }


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="parity_run.py",
        description=(
            "Evaluate OpenSoulbringer parity checkpoints against local original "
            "and reimplementation captures."
        ),
    )
    parser.add_argument(
        "--manifest",
        default=str(DEFAULT_MANIFEST),
        metavar="PATH",
        help="Checkpoint manifest path (default: parity/checkpoints.toml).",
    )
    parser.add_argument(
        "--parity-dir",
        default=None,
        metavar="DIR",
        help=(
            "Local parity capture root (default: $OPENSOULBRINGER_PARITY_DIR "
            "or captures/parity)."
        ),
    )
    parser.add_argument(
        "--only",
        action="append",
        default=[],
        metavar="ID[,ID...]",
        help="Run only these checkpoint IDs (repeatable, comma-separated).",
    )
    parser.add_argument(
        "--part",
        action="append",
        default=[],
        metavar="PART",
        help="Run only checkpoints owned by this part (repeatable).",
    )
    parser.add_argument(
        "--threshold",
        type=float,
        default=None,
        metavar="PERCENT",
        help="Fail when differing pixels are >= PERCENT (default: 2).",
    )
    parser.add_argument(
        "--tolerance",
        type=int,
        default=None,
        metavar="N",
        help="Ignore per-channel deltas <= N (default: 2).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print the report as JSON instead of a text table.",
    )
    parser.add_argument(
        "--report-out",
        default=None,
        metavar="PATH",
        help="Write the JSON report to PATH.",
    )
    parser.add_argument(
        "--list",
        action="store_true",
        dest="list_mode",
        help="List checkpoints and capture readiness; always exits 0.",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Show the selected checkpoints without requiring captures; exits 0.",
    )
    parser.add_argument(
        "--write-diff",
        action="store_true",
        help="Write diff images to <parity-dir>/<id>/diff/<frame>.",
    )
    parser.add_argument(
        "--run-replay",
        action="store_true",
        help="Run reimpl_command / --replay-cmd and stage reimpl captures.",
    )
    parser.add_argument(
        "--replay-cmd",
        default=None,
        metavar="TEMPLATE",
        help=(
            "Replay command template overriding checkpoint reimpl_command. "
            "Placeholders: {checkpoint} {seed} {ticks} {tick} {out_dir} "
            "{input_script} {parity_dir}."
        ),
    )
    parser.add_argument(
        "--verify-determinism",
        action="store_true",
        help="Run the replay twice and require byte-identical frames/meta/state.",
    )
    return parser


def run(args: argparse.Namespace) -> int:
    manifest_path = Path(args.manifest)
    manifest = load_manifest(manifest_path)

    threshold = args.threshold
    if threshold is None:
        threshold = manifest.gate_threshold
    if not math.isfinite(threshold) or threshold < 0:
        raise ParityError("--threshold must be a finite non-negative number")
    tolerance = args.tolerance
    if tolerance is None:
        tolerance = manifest.gate_tolerance
    if tolerance < 0:
        raise ParityError("--tolerance must be a non-negative integer")

    if args.verify_determinism and not args.run_replay:
        raise ParityError("--verify-determinism requires --run-replay")
    if args.replay_cmd is not None and not args.replay_cmd.strip():
        raise ParityError("--replay-cmd must not be empty")
    if args.replay_cmd is not None and args.run_replay:
        # Validate template syntax early; placeholder validation happens per run.
        split_command_template(args.replay_cmd)

    if args.parity_dir is not None:
        parity_dir = Path(args.parity_dir)
    else:
        env_dir = os.environ.get("OPENSOULBRINGER_PARITY_DIR")
        parity_dir = Path(env_dir) if env_dir else DEFAULT_PARITY_DIR

    selected = select_checkpoints(manifest, args.only, args.part)

    if args.list_mode or args.dry_run:
        mode = "list" if args.list_mode else "dry-run"
        report = build_list_report(
            manifest, manifest_path, parity_dir, selected, mode
        )
    else:
        results: list[dict[str, Any]] = []
        for checkpoint in selected:
            result = evaluate_checkpoint(
                checkpoint,
                manifest,
                parity_dir,
                threshold,
                tolerance,
                write_diff=args.write_diff,
                run_replay=args.run_replay,
                replay_cmd=args.replay_cmd,
                verify_determinism=args.verify_determinism,
            )
            results.append(result)
        passed_count = sum(1 for item in results if item["passed"])
        report = {
            "schema_version": 1,
            "mode": "run",
            "manifest": str(manifest_path),
            "parity_dir": str(parity_dir),
            "threshold": threshold,
            "tolerance": tolerance,
            "summary": {
                "total": len(results),
                "passed": passed_count,
                "failed": len(results) - passed_count,
                "ok": passed_count == len(results),
            },
            "checkpoints": results,
        }

    if args.report_out is not None:
        report_path = Path(args.report_out)
        try:
            report_path.parent.mkdir(parents=True, exist_ok=True)
            report_path.write_text(
                json.dumps(report, indent=2) + "\n", encoding="utf-8"
            )
        except OSError as exc:
            reason = str(exc) or type(exc).__name__
            raise ParityError(
                f"cannot write report '{report_path}': {reason}"
            ) from exc

    if args.json:
        print(json.dumps(report))
    else:
        print(format_run_text(report))

    if report["mode"] == "run":
        return 0 if report["summary"]["ok"] else 1
    return 0


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return run(args)
    except ParityError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    except Exception as exc:  # Keep expected failures free of tracebacks.
        reason = str(exc) or type(exc).__name__
        print(f"error: {reason}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
