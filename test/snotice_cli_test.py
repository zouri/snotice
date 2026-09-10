from __future__ import annotations

import importlib.util
import pathlib
import unittest


def load_module():
    root = pathlib.Path(__file__).resolve().parent.parent
    module_path = root / "scripts" / "snotice.py"
    spec = importlib.util.spec_from_file_location("snotice", module_path)
    if spec is None or spec.loader is None:
        raise RuntimeError("Failed to load scripts/snotice.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


snotice = load_module()


class SNoticeCliTest(unittest.TestCase):
    def test_legacy_notify_args_are_mapped_to_notify_command(self) -> None:
        normalized = snotice.normalize_args(["--agent", "claude"])
        self.assertEqual(normalized, ["notify", "--agent", "claude"])

    def test_install_alias_maps_to_install_hooks(self) -> None:
        normalized = snotice.normalize_args(["install", "--agent", "claude"])
        self.assertEqual(normalized, ["install-hooks", "--agent", "claude"])


if __name__ == "__main__":
    unittest.main()
