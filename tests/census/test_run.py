import tempfile
import unittest
from pathlib import Path

from run import prepare


class Startup(unittest.TestCase):
    def test_uninitialized_common_uses_the_shared_checkout(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "dux-files/quickshell/DCommon").mkdir(parents=True)
            (root / "dux-files-recursive/quickshell/DCommon").mkdir(parents=True)
            (root / "dux-qml-common/DCommon/Common").mkdir(parents=True)
            prepare(root, root / "work", "files")
            self.assertTrue((root / "work/files/DCommon/Common").is_dir())
