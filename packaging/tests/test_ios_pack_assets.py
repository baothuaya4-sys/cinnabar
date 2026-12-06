"""Pack local carriers into the zip the iOS import screen reads, as packaging/ios/pack-assets.py."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "packaging/ios/pack-assets.py"
CACHE = json.loads((ROOT / "assets/vanilla-source.json").read_text())["cache_dir"]
PACK = f"{CACHE.removeprefix('.local/')}/resource_pack"


class PackAssetsTests(unittest.TestCase):
    def setUp(self):
        self.temp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.temp)
        self.local = self.temp / ".local"
        self.out = self.temp / "Cinnabar-assets.zip"

    def write_local(self, relative, content):
        path = self.local / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    def run_script(self, *args):
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--local", str(self.local), "--out", str(self.out), *args],
            capture_output=True,
            text=True,
        )

    def test_zip_mirrors_the_local_paths_the_import_screen_unpacks(self):
        self.write_local("assets/compiled/terrain/atlas.bin", b"atlas")
        self.write_local(f"{PACK}/ui/_global_variables.json", b"{}")
        self.write_local("assets/unrelated.txt", b"not packed")

        result = self.run_script()

        self.assertEqual(result.returncode, 0, result.stderr)
        with zipfile.ZipFile(self.out) as archive:
            self.assertEqual(
                sorted(archive.namelist()),
                sorted(["assets/compiled/terrain/atlas.bin", f"{PACK}/ui/_global_variables.json"]),
            )
            self.assertEqual(archive.read("assets/compiled/terrain/atlas.bin"), b"atlas")

    def test_missing_pack_is_reported_with_the_rebuild_command(self):
        self.write_local("assets/compiled/terrain/atlas.bin", b"atlas")

        result = self.run_script()

        self.assertEqual(result.returncode, 1)
        self.assertIn("make assets", result.stderr)
        self.assertFalse(self.out.exists())

    def test_existing_output_is_kept_unless_forced(self):
        self.write_local("assets/compiled/a.bin", b"a")
        self.write_local(f"{PACK}/b.json", b"b")
        self.out.write_bytes(b"previous")

        refused = self.run_script()
        self.assertEqual(refused.returncode, 1)
        self.assertEqual(self.out.read_bytes(), b"previous")

        forced = self.run_script("--force")
        self.assertEqual(forced.returncode, 0, forced.stderr)
        self.assertTrue(zipfile.is_zipfile(self.out))
        self.assertEqual(list(self.out.parent.glob("*.tmp")), [])


if __name__ == "__main__":
    unittest.main()
