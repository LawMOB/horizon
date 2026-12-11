"""The signed application must include checked metadata and assets for linked hooks."""

import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location("native_source_install", Path(__file__).with_name("install.py"))
installer = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(installer)

REVISION = "4129c246b6875d84ecdffd05a834060f99688ffe"
MIXINS = "e59da9094f0c2fdda6c627fe9eff22dec6a906f0"


class NativeSourceInventory(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.repo = Path(self.scratch.name)
        self.root = self.repo / "native-mods"
        self.source = self.root / "waypoints"
        self.destination = self.repo / "Payload/Horizon.app/horizon-native-mods"
        self.write(self.repo / "research-lock.json", '{"minecraft":{"version":"26.3"}}')
        self.write(self.root / "sources.toml", f'''
[compatibility]
horizon_revision = "{REVISION}"
[[mod]]
path = "waypoints"
id = "horizon_waypoints"
version = "0.1.3"
''')
        self.write(self.source / "horizon-mod.toml", f'''
id = "horizon_waypoints"
name = "Horizon Waypoints"
version = "0.1.3"
api = "0.2"
side = "client"
capabilities = ["registries"]
[native]
game = "26.3"
horizon = "{REVISION}"
mixins = "{MIXINS}"
''')
        self.write(self.source / "Cargo.toml", '''
[package]
name = "mod-horizon-waypoints"
version = "0.1.3"
edition = "2024"
[dependencies]
horizon-mod-api = { path = "../../crates/horizon-mod-api" }
''')
        self.write(self.source / "src/lib.rs", "mod gui;\npub fn hooks() {}\n")
        self.write(self.source / "src/gui.rs", "// UI source\n")
        self.write(self.source / "assets/horizon_waypoints/lang/en_us.json", '{"waypoint.title":"Waypoints"}\n')
        self.write(self.source / "NOTICE-Atlas.txt", "Copyright notice\n")

    @staticmethod
    def write(path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def replace(self, path, before, after):
        path.write_text(path.read_text(encoding="utf-8").replace(before, after), encoding="utf-8")

    def test_installs_runtime_inventory_and_assets_only_for_registered_sources(self):
        self.write(self.source / "dist/old.hnmod", "old bundle")
        self.write(self.source / "mixins/horizon_waypoints/horizon-mixin.toml", "old mixin")
        self.write(self.source / "Cargo.lock", "standalone mod lock")
        self.write(self.source / ".horizon/sdk/api.rs", "cached SDK")
        self.write(self.root / "unregistered/src/lib.rs", "not linked")
        self.assertEqual(installer.install(self.destination, self.root), ["horizon_waypoints"])
        package = self.destination / "horizon_waypoints"
        self.assertEqual(
            {path.relative_to(package).as_posix() for path in package.rglob("*") if path.is_file()},
            {"Cargo.toml", "horizon-mod.toml", "src/lib.rs", "src/gui.rs",
             "assets/horizon_waypoints/lang/en_us.json", "NOTICE-Atlas.txt"},
        )
        self.assertEqual((package / "src/gui.rs").read_bytes(), b"// UI source\n")
        self.assertEqual(json.loads((package / "assets/horizon_waypoints/lang/en_us.json").read_bytes()),
                         {"waypoint.title": "Waypoints"})
        self.assertEqual([p.name for p in self.destination.iterdir()], ["horizon_waypoints"])

    def test_check_does_not_create_destination_or_modify_sources(self):
        before = {p: p.read_bytes() for p in self.root.rglob("*") if p.is_file()}
        self.assertEqual([mod_id for mod_id, _ in installer.collect(self.root)], ["horizon_waypoints"])
        self.assertFalse(self.destination.exists())
        self.assertEqual(before, {p: p.read_bytes() for p in self.root.rglob("*") if p.is_file()})

    def test_mismatched_identity_version_revision_game_and_sdk_fail_before_writing(self):
        for relative, before, after, expected in [
            ("horizon-mod.toml", 'id = "horizon_waypoints"', 'id = "other"', "identity"),
            ("horizon-mod.toml", 'version = "0.1.3"', 'version = "0.1.2"', "identity"),
            ("Cargo.toml", 'version = "0.1.3"', 'version = "0.1.2"', "Cargo version"),
            ("horizon-mod.toml", REVISION, "a" * 40, "source baseline"),
            ("horizon-mod.toml", 'game = "26.3"', 'game = "1.21"', "Minecraft version"),
            ("Cargo.toml", "../../crates/horizon-mod-api", ".horizon/sdk/api/crates/horizon-mod-api", "Cargo API path"),
        ]:
            with self.subTest(relative=relative, changed=after):
                path = self.source / relative
                original = path.read_bytes()
                self.replace(path, before, after)
                with self.assertRaisesRegex(ValueError, expected):
                    installer.install(self.destination, self.root)
                self.assertFalse(self.destination.exists())
                path.write_bytes(original)

    def test_duplicate_or_traversing_registration_is_refused(self):
        registry = self.root / "sources.toml"
        original = registry.read_text()
        registry.write_text(original + '\n[[mod]]\npath="waypoints"\nid="horizon_waypoints"\nversion="0.1.3"\n')
        with self.assertRaisesRegex(ValueError, "duplicate mod id"):
            installer.collect(self.root)
        for unsafe in ("../outside", "/tmp/outside", "waypoints/../waypoints", "waypoints\\src", "."):
            registry.write_text(original.replace('path = "waypoints"', f"path = '{unsafe}'"))
            with self.subTest(path=unsafe), self.assertRaisesRegex(ValueError, "Invalid native source path"):
                installer.collect(self.root)

    def test_symlinked_source_root_source_file_and_assets_are_refused(self):
        link = self.repo / "native-link"
        link.symlink_to(self.root, target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "not a symlink"):
            installer.collect(link)
        for relative in ("src/gui.rs", "assets/horizon_waypoints/lang/en_us.json"):
            path = self.source / relative
            original = path.read_bytes()
            outside = self.repo / "external"
            outside.write_bytes(original)
            path.unlink()
            path.symlink_to(outside)
            with self.subTest(path=relative), self.assertRaisesRegex(ValueError, "symlinks"):
                installer.install(self.destination, self.root)
            self.assertFalse(self.destination.exists())
            path.unlink()
            path.write_bytes(original)
        self.source.rename(self.root / "actual")
        self.source.symlink_to(self.root / "actual", target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "not a symlink"):
            installer.collect(self.root)

    def test_unapplied_source_injections_are_refused(self):
        path = self.source / "horizon-mod.toml"
        path.write_text(path.read_text() + '\n[[native.mixin]]\nid="patch"\n')
        with self.assertRaisesRegex(ValueError, "injections are not supported"):
            installer.collect(self.root)

    def test_existing_destination_package_is_never_overwritten(self):
        marker = self.destination / "horizon_waypoints/kept.txt"
        self.write(marker, "keep")
        with self.assertRaisesRegex(ValueError, "destination already exists"):
            installer.install(self.destination, self.root)
        self.assertEqual(marker.read_text(), "keep")


if __name__ == "__main__":
    unittest.main()
