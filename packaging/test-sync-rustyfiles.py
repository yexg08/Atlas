import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("upstream", Path(__file__).with_name("sync-rustyfiles.py"))
upstream = importlib.util.module_from_spec(spec)
spec.loader.exec_module(upstream)


class PolicyTests(unittest.TestCase):
    def test_translation_edits_are_eligible(self):
        self.assertTrue(upstream.low_risk([("M", "crates/rf-app/locales/es-ES.json")]))

    def test_other_changes_require_review(self):
        for status, path in [
            ("M", "Cargo.lock"),
            ("M", "crates/rf-app/src/lib.rs"),
            ("M", "crates/rf-app/locales/_source.json"),
            ("A", "crates/rf-app/locales/es-ES.json"),
            ("D", "crates/rf-app/locales/es-ES.json"),
            ("M", ".github/workflows/ci.yml"),
        ]:
            self.assertFalse(upstream.low_risk([(status, path)]))


if __name__ == "__main__":
    unittest.main()
