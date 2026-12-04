#!/usr/bin/env python3
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

import ios_native_mods


class StartupCoordinationTests(unittest.TestCase):
    def test_combines_native_startup_overwrites(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            out = Path(temporary)
            bundles = [
                {"id": "horizon_waypoints", "version": "0.1.2", "path": Path("waypoints.hnmod")},
                {"id": "overtone_lyrics", "version": "1.0.1", "path": Path("lyrics.hnmod")},
            ]
            module_names = ("waypoints_builtin", "overtone_lyrics_builtin")
            for bundle, module_name in zip(bundles, module_names, strict=True):
                directory = out / bundle["id"]
                (directory / "data").mkdir(parents=True)
                (directory / "horizon-mixin.toml").write_text(
                    f'[mod]\nid = "{bundle["id"]}"\nversion = "{bundle["version"]}"\n\n'
                    '[compatibility]\nhorizon_revision = "5b03907f8377206a4a750769c43d71ed97a546af"\n\n'
                    '[[module]]\nid = "registration"\n'
                    'file = "crates/horizon-mod-host/src/lib.rs"\n'
                    f'name = "{module_name}"\nsource = "registration.rs"\n\n'
                    '[[injection]]\nid = "startup"\ntarget = "horizon_game::main"\n'
                    'kind = "OVERWRITE"\nhelper = "bootstrap.rs"\nbindings = []\n',
                    encoding="utf-8",
                )
                (directory / "bootstrap.rs").write_text(
                    "horizon_guest_stack::prepare_main();\n"
                    "horizon_mod_host::exit_if_compile_child();\n"
                    "let startup = horizon_client::entry::prepare();\n"
                    "horizon_mod_host::main_with(\n"
                    f"horizon_mod_host::{module_name}::entries(),\n"
                    "&[],\n"
                    f"horizon_mod_host::{module_name}::BUILT,\n",
                    encoding="utf-8",
                )
                (directory / "data" / "horizon-mod.toml").write_text(
                    f'id = "{bundle["id"]}"\nversion = "{bundle["version"]}"\nside = "client"\n',
                    encoding="utf-8",
                )

            ios_native_mods.combine_startup_overwrites(
                bundles, out, "5b03907f8377206a4a750769c43d71ed97a546af"
            )

            remaining = [
                (out / bundle["id"] / "horizon-mixin.toml").read_text(encoding="utf-8")
                for bundle in bundles
            ]
            self.assertTrue(all('target = "horizon_game::main"' not in text for text in remaining))
            coordinator = out / ios_native_mods.STARTUP_MOD_ID
            manifest = (coordinator / "horizon-mixin.toml").read_text(encoding="utf-8")
            registration = (coordinator / "registration.rs").read_text(encoding="utf-8")
            bootstrap = (coordinator / "bootstrap.rs").read_text(encoding="utf-8")
            self.assertEqual(manifest.count('kind = "OVERWRITE"'), 1)
            self.assertIn("super::waypoints_builtin::entries()", registration)
            self.assertIn("super::overtone_lyrics_builtin::entries()", registration)
            self.assertIn('id: "horizon_waypoints", version: "0.1.2"', registration)
            self.assertIn('id: "overtone_lyrics", version: "1.0.1"', registration)
            self.assertIn("ios_native_builtin::entries()", bootstrap)


if __name__ == "__main__":
    unittest.main()
