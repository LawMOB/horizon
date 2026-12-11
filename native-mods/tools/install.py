#!/usr/bin/env python3
"""Validate linked native source packages and copy their inventory beside the game.

This does not compile or download mods. Cargo compiles the registered source modules; these
files let Horizon validate their identities, load translations and list them in
Mods. Run --check before Cargo, then --destination APP/horizon-native-mods before
signing an iOS app (or use the same directory beside a desktop executable).
"""

import argparse
import json
from pathlib import Path
import re
import shutil
import tempfile
import tomllib

ROOT = Path(__file__).absolute().parents[1]
REVISION = re.compile(r"[0-9a-f]{40}\Z")
MOD_ID = re.compile(r"[a-z0-9_]{1,64}\Z")
RESERVED = {"con", "prn", "aux", "nul"} | {
    f"{prefix}{number}" for prefix in ("com", "lpt") for number in range(1, 10)
}


def regular_file(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"{path}: expected a regular file, not a symlink")
    return path.read_bytes()


def read_toml(path):
    return tomllib.loads(regular_file(path).decode("utf-8"))


def table(document, key, owner):
    value = document.get(key, {})
    if not isinstance(value, dict):
        raise ValueError(f"{owner}: {key} must be a table")
    return value


def source_directory(root, relative):
    if not isinstance(relative, str) or not relative or "\\" in relative:
        raise ValueError(f"Invalid native source path: {relative!r}")
    parts = relative.split("/")
    if any(part in ("", ".", "..") or ":" in part for part in parts):
        raise ValueError(f"Invalid native source path: {relative!r}")
    cursor = root
    for part in parts:
        cursor /= part
        if cursor.is_symlink() or not cursor.is_dir():
            raise ValueError(f"{cursor}: expected a source directory, not a symlink")
    return cursor


def tree_files(folder, prefix):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError(f"{folder}: expected a directory, not a symlink")
    files = {}
    for entry in sorted(folder.iterdir()):
        relative = f"{prefix}/{entry.name}"
        if entry.is_symlink():
            raise ValueError(f"{entry}: symlinks are not supported in native sources")
        if entry.is_dir():
            files.update(tree_files(entry, relative))
        else:
            if prefix == "src" or prefix.startswith("src/"):
                if entry.suffix not in (".rs", ".toml"):
                    raise ValueError(f"{entry}: unsupported file in native source tree")
            files[relative] = regular_file(entry)
    return files


def collect(root=ROOT):
    """Read and validate all inputs before a destination is created or changed."""
    root = Path(root)
    if root.is_symlink() or not root.is_dir():
        raise ValueError(f"{root}: expected the native-mods directory, not a symlink")
    registry = read_toml(root / "sources.toml")
    revision = table(registry, "compatibility", "sources.toml").get("horizon_revision")
    if not isinstance(revision, str) or REVISION.fullmatch(revision) is None:
        raise ValueError("sources.toml: compatibility.horizon_revision must be an exact revision")
    game = json.loads(regular_file(root.parent / "research-lock.json"))["minecraft"]["version"]
    rows = registry.get("mod", [])
    if not isinstance(rows, list):
        raise ValueError("sources.toml: mod must be an array of tables")
    seen_ids, seen_paths, packages = set(), set(), []
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError("sources.toml: invalid mod entry")
        mod_id, version = row.get("id"), row.get("version")
        if (not isinstance(mod_id, str) or MOD_ID.fullmatch(mod_id) is None
                or mod_id in RESERVED or mod_id in seen_ids):
            raise ValueError(f"sources.toml: invalid or duplicate mod id {mod_id!r}")
        if not isinstance(version, str) or not version:
            raise ValueError(f"{mod_id}: missing version")
        source = source_directory(root, row.get("path"))
        if source in seen_paths:
            raise ValueError(f"{mod_id}: duplicate source path {source}")
        seen_ids.add(mod_id)
        seen_paths.add(source)
        manifest_bytes = regular_file(source / "horizon-mod.toml")
        cargo_bytes = regular_file(source / "Cargo.toml")
        manifest = tomllib.loads(manifest_bytes.decode("utf-8"))
        cargo = tomllib.loads(cargo_bytes.decode("utf-8"))
        if manifest.get("id") != mod_id or manifest.get("version") != version:
            raise ValueError(f"{mod_id}: source manifest identity differs from sources.toml")
        if table(cargo, "package", mod_id).get("version") != version:
            raise ValueError(f"{mod_id}: Cargo version differs from sources.toml")
        if manifest.get("side") != "client":
            raise ValueError(f"{mod_id}: the linked source registry currently supports client mods")
        native = table(manifest, "native", mod_id)
        if native.get("horizon") != revision:
            raise ValueError(f"{mod_id}: native.horizon must match source baseline {revision}")
        if native.get("game") != game:
            raise ValueError(f"{mod_id}: Minecraft version differs from research-lock.json ({game})")
        if not isinstance(native.get("mixins"), str) or REVISION.fullmatch(native["mixins"]) is None:
            raise ValueError(f"{mod_id}: native.mixins must be an exact revision for Horizon's manifest")
        # Linked modules implement Hooks. They do not run a source-mixin compiler.
        if any(native.get(key) for key in ("mixin", "module", "bridge", "state", "loop")) or manifest.get("internals"):
            raise ValueError(f"{mod_id}: game source injections are not supported by the linked source build")
        api = table(cargo, "dependencies", mod_id).get("horizon-mod-api", {})
        if not isinstance(api, dict) or not isinstance(api.get("path"), str):
            raise ValueError(f"{mod_id}: Cargo must depend on this checkout's horizon-mod-api by path")
        expected_api = root.parent / "crates/horizon-mod-api"
        if (source / api["path"]).resolve() != expected_api.resolve():
            raise ValueError(f"{mod_id}: Cargo API path must point to this checkout's crates/horizon-mod-api")
        files = {"horizon-mod.toml": manifest_bytes, "Cargo.toml": cargo_bytes}
        files.update(tree_files(source / "src", "src"))
        if "src/lib.rs" not in files:
            raise ValueError(f"{mod_id}: src/lib.rs is required")
        for folder in ("assets", "data"):
            if (source / folder).exists() or (source / folder).is_symlink():
                files.update(tree_files(source / folder, folder))
        for entry in sorted(source.iterdir()):
            if entry.name == "icon.png" or entry.name.startswith(("README", "LICENSE", "LICENCE", "COPYING", "NOTICE")):
                files[entry.name] = regular_file(entry)
        packages.append((mod_id, files))
    return packages


def install(destination, root=ROOT):
    packages = collect(root)
    destination = Path(destination)
    if destination.is_symlink() or (destination.exists() and not destination.is_dir()):
        raise ValueError(f"{destination}: expected an inventory directory, not a symlink")
    for mod_id, _ in packages:
        target = destination / mod_id
        if target.exists() or target.is_symlink():
            raise ValueError(f"{target}: destination already exists; use a fresh package directory")
    destination.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".native-sources-", dir=destination) as scratch:
        stage = Path(scratch)
        for mod_id, files in packages:
            for relative, content in files.items():
                target = stage / mod_id / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(content)
        for mod_id, _ in packages:
            shutil.move(str(stage / mod_id), str(destination / mod_id))
    return [mod_id for mod_id, _ in packages]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="validate sources without writing files")
    parser.add_argument("--destination", type=Path, help="horizon-native-mods directory beside the packaged executable")
    args = parser.parse_args(argv)
    if not args.check and args.destination is None:
        parser.error("--destination is required unless --check is used")
    try:
        ids = ([mod_id for mod_id, _ in collect()] if args.check else install(args.destination))
    except (OSError, ValueError, KeyError) as error:
        parser.exit(1, f"ERROR: native source packages: {error}\n")
    print(f"{'Validated' if args.check else 'Installed'} native source packages: {', '.join(ids) or '(none)'}")


if __name__ == "__main__":
    main()
