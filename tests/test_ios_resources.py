"""The iOS resource artifact must work offline, including all indexed sounds."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "ios_resources", Path(__file__).resolve().parents[1] / "tools/ci/ios_resources.py"
)
ios_resources = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ios_resources)


class PreparedSounds(unittest.TestCase):
    def test_artifact_requires_every_indexed_sound_intact(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            files = {
                "minecraft/sounds.json": b'{"click":{"sounds":["ui/click"]}}',
                "minecraft/sounds/ui/click.ogg": b"OggS-fixture",
            }
            objects = {}
            for name, data in files.items():
                path = root / "assets" / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
                objects[name] = {"hash": hashlib.sha1(data).hexdigest(), "size": len(data)}
            (root / "asset-index.json").write_text(json.dumps({"objects": objects}))
            self.assertEqual(ios_resources.verify_sounds(root), (2, 45))

            sound = root / "assets/minecraft/sounds/ui/click.ogg"
            sound.unlink()
            with self.assertRaisesRegex(ValueError, "Missing or corrupt prepared sound"):
                ios_resources.verify_sounds(root)
            # Same-sized corruption must also fail, rather than silently playing nothing.
            sound.write_bytes(b"XggS-fixture")
            with self.assertRaisesRegex(ValueError, "Missing or corrupt prepared sound"):
                ios_resources.verify_sounds(root)


if __name__ == "__main__":
    unittest.main()
