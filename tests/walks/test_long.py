# SPDX-License-Identifier: LGPL-3.0-only
"""Run after setup with WALK_DIR pointing at the copied fixtures."""
import unittest
from unittest.mock import patch

import long


class Scripted(unittest.TestCase):
    def test_skip_warmup_and_missing_measurements(self):
        rows = [{"at": 0, "objects": 0}, {"at": 10, "objects": 3},
                {"at": 100, "objects": 400, "partial": 5}, {"at": 200, "objects": 407},
                {"at": 350, "objects": 417.5}]
        self.assertEqual(long.slopes(rows), {"objects": 7})

    def test_short_run_uses_observed_intervals(self):
        rows = [{"at": i, "threads": 10, "handles": {}} for i in [0, 10, 25, 50]]
        self.assertEqual(long.slopes(rows), {"threads": 0})
        self.assertEqual(long.slopes(rows[:2]), {})

    def test_guard_before_fixture(self):
        with patch.object(long, "require_guard", side_effect=RuntimeError("no guard")), patch.object(long, "App") as app:
            with self.assertRaisesRegex(RuntimeError, "no guard"):
                long.scripted("ours", "month", 500)
            app.assert_not_called()


if __name__ == "__main__":
    unittest.main()
