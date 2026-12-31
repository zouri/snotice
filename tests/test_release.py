"""Run from the repository root with python3 tests/test_release.py."""

import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.version = self.run_script().stdout.strip()
        self.files = []
        for platform, name in [
            ("mac", f"SNotice-{self.version}-macos-arm64.dmg"),
            ("mac", f"SNotice-{self.version}-macos-arm64.zip"),
            ("windows", f"SNotice-{self.version}-windows-x64-setup.exe"),
            ("windows", f"SNotice-{self.version}-windows-x64.zip"),
            ("linux", f"snotice_{self.version}_amd64.deb"),
        ]:
            asset = self.root / "packages" / platform / name
            asset.parent.mkdir(parents=True, exist_ok=True)
            asset.write_bytes(name.encode())
            digest = hashlib.sha256(asset.read_bytes()).hexdigest()
            newline = "\r\n" if platform == "windows" else "\n"
            asset.with_name(name + ".sha256").write_bytes(f"{digest}  {name}{newline}".encode())
            self.files.append(asset)

    def run_script(self, *args):
        return subprocess.run([sys.executable, "packaging/release.py", *args],
                              text=True, capture_output=True)

    def collect(self):
        return self.run_script("--tag", "v" + self.version, "--collect",
                               self.root / "packages", self.root / "release")

    def test_complete_release(self):
        result = self.collect()
        self.assertEqual(result.returncode, 0, result.stderr)
        output = self.root / "release"
        self.assertEqual(len(list(output.iterdir())), 11)
        for line in (output / "SHA256SUMS").read_text().splitlines():
            digest, name = line.split("  ")
            self.assertEqual(hashlib.sha256((output / name).read_bytes()).hexdigest(), digest)

    def test_wrong_tag(self):
        self.assertNotEqual(self.run_script("--tag", "v" + self.version + ".1").returncode, 0)

    def test_missing_asset(self):
        self.files[0].unlink()
        self.assertNotEqual(self.collect().returncode, 0)

    def test_tampered_installer(self):
        self.files[2].write_bytes(b"changed")
        self.assertNotEqual(self.collect().returncode, 0)
        self.assertFalse((self.root / "release").exists())

    def test_duplicate_asset(self):
        (self.files[0].parent / self.files[-1].name).write_bytes(b"duplicate")
        self.assertNotEqual(self.collect().returncode, 0)


if __name__ == "__main__":
    unittest.main()
