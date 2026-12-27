"""Synthetic checks for capture and log triage. No compositor required."""

import csv
import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from compare import compare, cv, report, warnings
from confirm import classify
from run import configure


class Compare(unittest.TestCase):
    def test_edge_tolerance(self):
        page = np.zeros((220, 640, 3), dtype=np.uint8)
        page[50:100, 60:400] = 200
        self.assertEqual(compare(page, np.roll(page, 1, axis=1)), [])
        self.assertTrue(compare(page, np.roll(page, 30, axis=1)))
        self.assertTrue(compare(page, page // 2))

    def test_replay(self):
        a = np.zeros((220, 640, 3), dtype=np.uint8)
        b = a.copy()
        b[60:160, 100:400] = 255
        self.assertTrue(compare(a, b, prior=(a, b)))
        self.assertFalse(compare(a, b, prior=(b, a)))
        self.assertFalse(compare(a, b, prior=(a, a)))

    def test_service_and_settling(self):
        ok = {"area": "200", "Qt observation": "", "Rune observation": ""}
        for note, status in [
            ("SERVICE_NOT_AVAILABLE", "unavailable"),
            ("UNSETTLED", "unsettled"),
        ]:
            self.assertEqual(classify(ok, ok | {"Qt observation": note}, [1]), status)

    def test_missing_card(self):
        before = np.zeros((220, 640, 3), dtype=np.uint8)
        after = before.copy()
        after[60:160, 100:400] = 255
        (region,) = compare(before, after)
        x, y, w, h = map(int, region[2].split())
        self.assertLessEqual(
            abs(x - 100) + abs(y - 60) + abs(w - 300) + abs(h - 100), 16
        )

    def test_mixed_outputs(self):
        with tempfile.TemporaryDirectory() as root:
            out = Path(root)
            group = out / "outputs"
            group.mkdir()
            (group / "selected.txt").write_text("open\nunplug\n")
            for side in ["qt", "rune"]:
                folder = group / side
                folder.mkdir()
                (folder / "0.log").write_text("@@ open\n@@ unplug\n")
                cv.imwrite(
                    str(folder / "open.png"), np.zeros((256, 640, 3), dtype=np.uint8)
                )
                width = 320 if side == "qt" else 640
                cv.imwrite(
                    str(folder / "unplug.png"),
                    np.zeros((256, width, 3), dtype=np.uint8),
                )
            report(out, [])
            with (out / "pairs.csv").open() as f:
                rows = {r["step"]: r["candidate"] for r in csv.DictReader(f)}
            self.assertEqual(rows, {"open": "close", "unplug": "output geometry"})

    def test_calendar_options_are_independent(self):
        for variant, expected in [
            ("monday", {"firstDayOfWeek": 1}),
            ("sunday", {"firstDayOfWeek": 0}),
            ("12h", {"timeFormat": "12h"}),
            ("24h", {"timeFormat": "24h"}),
        ]:
            with tempfile.TemporaryDirectory() as root:
                configure(Path(root), "calendar", variant, "cal")
                settings = Path(root) / ".config/dankcal/ui-settings.json"
                self.assertEqual(json.loads(settings.read_text()), expected)

    def test_warning_counts(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            (folder / "0.log").write_text(
                "@@ foo\n WARN scene: object 0x1234\n WARN scene: object 0x5678\n"
                "@@ bar\n WARN qml: object 0x9999\n"
            )
            self.assertEqual(warnings(folder)["WARN object <id>"], {"foo": 2, "bar": 1})


if __name__ == "__main__":
    unittest.main()
