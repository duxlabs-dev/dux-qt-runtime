"""Generate the small Files home that the step lists use."""

import os
import subprocess
import sys
import tarfile
from types import SimpleNamespace

import imageio_ffmpeg
from PIL import Image, ImageDraw

from run import SHOW, TOOLS

sys.path.insert(0, str(SHOW / "tools"))
import fixture as source


def render(cmd, **kwargs):
    if cmd[0] == "ffmpeg":
        return original(
            [imageio_ffmpeg.get_ffmpeg_exe(), "-threads", "1", *cmd[1:]], **kwargs
        )
    if cmd[0] != "magick":
        return original(cmd, **kwargs)
    if str(cmd[-1]).endswith(".pdf"):
        page = Image.new("RGB", (600, 800), "white")
        ImageDraw.Draw(page).text((80, 200), "Page", fill="black", font_size=60)
        return page.save(cmd[-1])
    return original(["convert", *cmd[1:]], **kwargs)


if __name__ == "__main__":
    root = TOOLS / "fixture"
    root.mkdir()
    original = subprocess.run
    source.subprocess = SimpleNamespace(run=render)
    source.build(root)

    def anonymous(info):
        info.uid = info.gid = 1000
        info.uname = info.gname = "alex"
        return info

    with tarfile.open(root / "Downloads/files.tar.gz", "w:gz") as archive:
        archive.add(root / "Documents/Work", "Work", filter=anonymous)
    for i, p in enumerate(sorted(root.rglob("*"), reverse=True)):
        os.utime(p, (1750000000 + i * 86400 % 40000000,) * 2, follow_symlinks=False)
