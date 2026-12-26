"""Run with the same Python as compare.py after building the pixels example."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from PySide6.QtGui import QImage


class CaptureTest(unittest.TestCase):
    def test_imports_do_not_set_the_next_files_style(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            fusion = folder / "first.qml"
            default = folder / "second.qml"
            document = """import QtQuick
import QtQuick.Controls
Rectangle {
    width: 40; height: 24
    color: button.font.weight === Font.Medium ? "blue" : "red"
    Button { id: button; visible: false }
}
"""
            fusion.write_text(document.replace("QtQuick.Controls", "QtQuick.Controls.Fusion"))
            default.write_text(document)
            args = [sys.executable, Path(__file__).with_name("compare.py"), "--out", folder,
                    "--scale", "1", fusion, default]
            report = subprocess.check_output(args, text=True,
                                             env=dict(os.environ, QT_QUICK_CONTROLS_STYLE="Material"))
            self.assertEqual(report.count("max 0"), 2)
            for name, color in [("first", "#ff0000"), ("second", "#0000ff")]:
                image = QImage(str(folder / f"{name}@1x.qt.png"))
                self.assertEqual(image.pixelColor(0, 0).name(), color)

    def test_scales_and_failed_rerun(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            qml = folder / "test.qml"
            qml.write_text('''import QtQuick
Rectangle {
    width: 32; height: 24; color: "red"
    Rectangle { width: 16; height: 12; color: Window.window && Window.window.width === 32 ? "blue" : "green" }
}
''')
            args = [sys.executable, Path(__file__).with_name("compare.py"), "--out", folder, qml]
            report = subprocess.check_output(args, text=True)
            for scale in (1, 2):
                self.assertIn(f"test@{scale}x\tmax 0\tmean 0.0000", report)
                for name in ("qt", "rune", "diff"):
                    img = QImage(str(folder / f"test@{scale}x.{name}.png"))
                    self.assertEqual((img.width(), img.height()), (32 * scale, 24 * scale))
                    self.assertEqual(img.pixelColor(0, 0).blue(), 0 if name == "diff" else 255)
            qml.write_text("import QtQuick\nNoSuchType {}\n")
            result = subprocess.run([*args, "--scale", "1"], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(list(folder.glob("test@1x.*.png")))
            self.assertTrue((folder / "test@2x.diff.png").exists())


if __name__ == "__main__":
    unittest.main()
