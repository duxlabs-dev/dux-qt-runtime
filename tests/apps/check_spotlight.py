"""Check the empty search field's focus ring on a 1920 x 1200 dark desktop."""

import sys
from pathlib import Path

import cv2
import numpy as np


def outline(path):
    frame = cv2.imread(str(path))
    if frame is None or frame.shape[:2] != (1200, 1920):
        raise ValueError(f"Expected a full size frame in {path}")
    # Qt draws two long, bright lines. Only sample the straight portions,
    # clear of the corners, placeholder, icon and caret.
    bright = frame[360:432, 635:1285].min(axis=2) > 100
    return np.flatnonzero(bright.mean(axis=1) > 0.9) + 360


def check(root):
    qt, rune = (
        outline(root / "modes" / side / "spotlight-bar-all.png")
        for side in ("qt", "rune")
    )
    for y in (372, 419):
        if not any(abs(qt - y) <= 2):
            raise ValueError(f"Reference field missing its focus ring near y={y}")
        if not any(abs(rune - y) <= 2):
            raise ValueError(f"Rune field missing its focus ring near y={y}")
    print("Spotlight Bar outline rows", qt, rune)


if __name__ == "__main__":
    check(Path(sys.argv[1]))
