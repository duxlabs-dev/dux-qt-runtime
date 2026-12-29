import subprocess
import tempfile
import unittest
from pathlib import Path

from walk import MAGICK, pixels


class Screenshots(unittest.TestCase):
    def test_equal_alpha_keeps_color_differences(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            for runtime, color in (("qt", "black"), ("ours", "white")):
                subprocess.run([MAGICK, "-size", "160x80", "xc:black", "-fill", color, "-draw", "rectangle 40,16 79,55",
                                f"PNG32:{folder}/000-{runtime}.png"], check=True)
            self.assertEqual(pixels(folder, 0), "pixels 25 tiles in 40,16 40x40")

    def test_a_missing_picture_is_told(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            subprocess.run([MAGICK, "-size", "160x80", "xc:black", f"PNG32:{folder}/000-qt.png"], check=True)
            self.assertTrue(pixels(folder, 0).startswith("pixels not compared: "))
