#!/usr/bin/env python3
"""Validate and unpack native .hnmod bundles for the iOS build.

The iOS job applies the extracted legacy native mixin layout with the exact
horizon-mixins revision named by each bundle. This helper performs all checks
that can be done before running horizon-mixins and writes a small env file for
later workflow steps.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import zipfile
from pathlib import Path, PurePosixPath

REVISION = re.compile(r"[0-9a-f]{40}\Z")
MOD_ID = re.compile(r"[a-z0-9_]{1,64}\Z")


class ValidationError(Exception):
    pass


def fail(message: str) -> None:
    raise ValidationError(message)


def safe_name(name: str) -> bool:
    path = PurePosixPath(name)
    return (
        name
        and not name.startswith("/")
        and "\\" not in name
        and ":" not in name
        and all(part not in ("", ".", "..") for part in path.parts)
    )


def text_field(data: dict, key: str) -> str:
    value = data.get(key)
    if not isinstance(value, str) or not value:
        fail(f"horizon-native.json: {key!r} must be a non-empty string")
    return value


def read_bundle(path: Path, expected_game: str) -> dict:
    try:
        archive = zipfile.ZipFile(path)
    except (OSError, zipfile.BadZipFile) as exc:
        fail(f"{path.name}: not a readable .hnmod archive: {exc}")

    with archive:
        entries = archive.infolist()
        names = [entry.filename for entry in entries]
        if len(names) != len(set(names)):
            fail(f"{path.name}: duplicate ZIP entry")
        for entry in entries:
            if not safe_name(entry.filename):
                fail(f"{path.name}: unsafe ZIP path {entry.filename!r}")
            if entry.filename == "horizon-native.json":
                continue
            if not entry.filename.startswith("mixins/"):
                fail(f"{path.name}: unexpected top-level entry {entry.filename!r}")

        try:
            raw = archive.read("horizon-native.json")
        except KeyError:
            fail(f"{path.name}: missing horizon-native.json")
        try:
            manifest = json.loads(raw.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            fail(f"{path.name}: invalid horizon-native.json: {exc}")
        if not isinstance(manifest, dict):
            fail(f"{path.name}: horizon-native.json must be an object")
        if manifest.get("schema") != 1:
            fail(f"{path.name}: unsupported native manifest schema {manifest.get('schema')!r}")

        mod_id = text_field(manifest, "id")
        version = text_field(manifest, "version")
        game = text_field(manifest, "game")
        horizon = text_field(manifest, "horizon")
        mixins = text_field(manifest, "mixins")
        if not MOD_ID.fullmatch(mod_id):
            fail(f"{path.name}: invalid mod id {mod_id!r}")
        if game != expected_game:
            fail(f"{path.name}: targets game {game}, but this iOS build is {expected_game}")
        if not REVISION.fullmatch(horizon):
            fail(f"{path.name}: horizon must be a 40-character lowercase revision")
        if not REVISION.fullmatch(mixins):
            fail(f"{path.name}: mixins must be a 40-character lowercase revision")
        hooks = manifest.get("hooks")
        if hooks is not None and (not isinstance(hooks, int) or hooks <= 0):
            fail(f"{path.name}: hooks must be a positive integer")

        prefix = f"mixins/{mod_id}/"
        mixin_name = prefix + "horizon-mixin.toml"
        try:
            mixin_raw = archive.read(mixin_name).decode("utf-8")
        except KeyError:
            fail(f"{path.name}: missing {mixin_name}")
        except UnicodeDecodeError as exc:
            fail(f"{path.name}: {mixin_name} is not UTF-8: {exc}")
        try:
            mixin = tomllib.loads(mixin_raw)
        except tomllib.TOMLDecodeError as exc:
            fail(f"{path.name}: invalid {mixin_name}: {exc}")
        mod_table = mixin.get("mod")
        compatibility = mixin.get("compatibility")
        if not isinstance(mod_table, dict) or mod_table.get("id") != mod_id:
            fail(f"{path.name}: mixin manifest id does not match {mod_id}")
        if mod_table.get("version") != version:
            fail(f"{path.name}: mixin version does not match {version}")
        if not isinstance(compatibility, dict) or compatibility.get("horizon_revision") != horizon:
            fail(f"{path.name}: mixin Horizon revision does not match horizon-native.json")

        return {
            "path": path,
            "id": mod_id,
            "version": version,
            "game": game,
            "horizon": horizon,
            "mixins": mixins,
            "prefix": prefix,
        }


def checkout_revision(root: Path) -> str:
    try:
        return subprocess.check_output(
            ["git", "-C", str(root), "rev-parse", "HEAD"], text=True
        ).strip()
    except (OSError, subprocess.CalledProcessError) as exc:
        fail(f"cannot read the Horizon checkout revision: {exc}")


def write_env(path: Path, values: dict[str, str]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(f"{key}={value}\n" for key, value in values.items()), encoding="utf-8")


def prepare(args: argparse.Namespace) -> int:
    root = Path(args.root).resolve()
    mod_dir = root / "native-mods"
    out = Path(args.out).resolve()
    env_path = Path(args.env).resolve()
    bundles = sorted(mod_dir.glob("*.hnmod")) if mod_dir.is_dir() else []
    if not bundles:
        shutil.rmtree(out, ignore_errors=True)
        write_env(env_path, {"NATIVE_MODS_PRESENT": "0"})
        print("No native .hnmod files found in native-mods/; building without native mods.")
        return 0

    # The iOS fork may be republished or receive commits that only add build
    # files/mod bundles. Its Git HEAD is therefore not necessarily the Horizon
    # source revision against which native mods were built. The workflow passes
    # the known upstream source baseline explicitly; direct invocations retain
    # the old HEAD-based fallback.
    source_revision = args.source_revision or checkout_revision(root)
    if not REVISION.fullmatch(source_revision):
        fail(f"invalid configured Horizon source revision {source_revision!r}")
    parsed = [read_bundle(path, args.game) for path in bundles]
    expected_horizon = parsed[0]["horizon"]
    expected_mixins = parsed[0]["mixins"]
    seen_ids: set[str] = set()
    for bundle in parsed:
        mod_id = bundle["id"]
        if mod_id in seen_ids:
            fail(f"duplicate native mod id {mod_id!r}")
        seen_ids.add(mod_id)
        if bundle["horizon"] != expected_horizon:
            fail(
                f"{bundle['path'].name}: pins Horizon {bundle['horizon']}, "
                f"but another bundle pins {expected_horizon}"
            )
        if bundle["mixins"] != expected_mixins:
            fail(
                f"{bundle['path'].name}: pins horizon-mixins {bundle['mixins']}, "
                f"but another bundle pins {expected_mixins}"
            )

    if source_revision != expected_horizon:
        names = ", ".join(bundle["path"].name for bundle in parsed)
        fail(
            f"native mod compatibility check failed for {names}: require Horizon "
            f"{expected_horizon}, but this iOS build targets {source_revision}. "
            "Rebuild/port the mod for this exact Horizon revision; changing only "
            "horizon-native.json would not update its internal hook targets."
        )

    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    for bundle in parsed:
        destination = out / bundle["id"]
        destination.mkdir()
        with zipfile.ZipFile(bundle["path"]) as archive:
            for entry in archive.infolist():
                if not entry.filename.startswith(bundle["prefix"]) or entry.is_dir():
                    continue
                relative = PurePosixPath(entry.filename[len(bundle["prefix"]):])
                target = destination.joinpath(*relative.parts)
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(archive.read(entry))

    write_env(
        env_path,
        {
            "NATIVE_MODS_PRESENT": "1",
            "NATIVE_MODS_HORIZON": expected_horizon,
            "NATIVE_MODS_MIXINS": expected_mixins,
            "NATIVE_MODS_IDS": ",".join(bundle["id"] for bundle in parsed),
        },
    )
    print(
        f"Validated {len(parsed)} native mod(s): {', '.join(bundle['id'] for bundle in parsed)}"
    )
    print(f"Horizon revision: {expected_horizon}")
    print(f"horizon-mixins revision: {expected_mixins}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command", required=True)
    prepare_parser = subparsers.add_parser("prepare")
    prepare_parser.add_argument("--root", required=True)
    prepare_parser.add_argument(
        "--source-revision",
        help="upstream Horizon source revision represented by this iOS checkout",
    )
    prepare_parser.add_argument("--out", required=True)
    prepare_parser.add_argument("--env", required=True)
    prepare_parser.add_argument("--game", default="26.3")
    args = parser.parse_args()
    try:
        return prepare(args)
    except ValidationError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
