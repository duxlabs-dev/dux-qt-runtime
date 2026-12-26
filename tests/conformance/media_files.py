"""Generate temporary loader cases with PySide and compare statuses with Rune."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PySide6.QtGui import QImage

HERE = Path(__file__).resolve().parent
FRAMES = HERE / "sprites/frames"


def generate(folder):
    image = QImage(8, 8, QImage.Format_ARGB32)
    image.fill(0xff00ff00)
    for ext in ("png", "jpg", "gif", "webp", "ico", "bmp", "svg"):
        path = folder / f"ok.{ext}"
        if ext == "svg":
            path.write_text('<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">'
                            '<rect width="8" height="8"/></svg>')
        elif ext == "gif":
            path.write_bytes((FRAMES / "colors.gif").read_bytes())
        elif not image.save(str(path)):
            raise RuntimeError(f"cannot write {ext}")
        (folder / f"short.{ext}").write_bytes(path.read_bytes()[:6])
        (folder / f"wrong.{ext}").write_bytes(b"unfinished")
    for ext in ("gif", "png", "webp"):
        data = (FRAMES / f"colors.{ext}").read_bytes()
        (folder / f"partial.{ext}").write_bytes(data[:len(data) * 3 // 4])
    for ext in ("ttf", "otf", "ttc"):
        (folder / f"bad.{ext}").write_bytes(b"unfinished")
    # Qt rejects a circular reference even if there is another drawable shape.
    (folder / "cycle.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="8" height="8">'
        '<defs><g id="self"><use xlink:href="#self"/></g></defs>'
        '<rect width="8" height="8"/><use xlink:href="#self"/></svg>')


def status(command, path):
    env = dict(os.environ, HOME=str(path.parent), QT_QPA_PLATFORM="offscreen")
    result = subprocess.run([*command, "--one", path], env=env, text=True, timeout=8,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=True)
    for line in result.stdout.splitlines():
        if line.startswith("status "):
            if line == "status 3" and "W " not in result.stdout:
                raise RuntimeError(f"{path.name} failed without a warning")
            return int(line.split()[1])
    raise RuntimeError(result.stdout)


def compare(folder):
    generate(folder)
    for path in sorted(folder.iterdir()):
        kind = "FontLoader" if path.stem == "bad" else "AnimatedImage" if path.stem == "partial" else "Image"
        case = folder / (path.name + ".qml")
        case.write_text('''import QtQuick
Item {
    property bool done: false
    %s { id: img; source: "%s" }
    Timer {
        interval: 20; running: true; repeat: true
        onTriggered: if (img.status === 1 || img.status === 3) {
            console.log("status", img.status)
            parent.done = true
        }
    }
}''' % (kind, path.name))
        qt = status([sys.executable, HERE / "record.py"], case)
        rune = status([Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug/dux-conformance"], case)
        print(f"{path.name} Qt {qt} Rune {rune}")
        if rune != qt or rune != (1 if path.stem == "ok" or path.name in ("partial.gif", "partial.png") else 3):
            raise RuntimeError(path.name)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as home:
        compare(Path(home))
