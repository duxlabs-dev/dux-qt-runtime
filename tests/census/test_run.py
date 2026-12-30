import tempfile
import unittest
from pathlib import Path

from run import prepare, running


class Startup(unittest.TestCase):
    def test_closed_output_is_not_a_loaded_config(self):
        with tempfile.TemporaryDirectory() as folder:
            binary = Path(folder) / "launcher"
            binary.write_text("#!/bin/sh\nexec 1>&- 2>&-\nexec sleep 10\n")
            binary.chmod(0o700)
            with self.assertRaisesRegex(RuntimeError, "load failed"):
                with running(binary, ".", Path(folder) / "log", "startup", seconds=2):
                    self.fail("started without a load message")

    def test_uninitialized_common_uses_the_shared_checkout(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "dux-files/quickshell/DCommon").mkdir(parents=True)
            (root / "dux-files-recursive/quickshell/DCommon").mkdir(parents=True)
            (root / "dux-qml-common/DCommon/Common").mkdir(parents=True)
            prepare(root, root / "work", "files")
            self.assertTrue((root / "work/files/DCommon/Common").is_dir())
