"""Capture Qt and Rune on white, in physical pixels at each device scale."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PySide6.QtCore import QEventLoop, QTimer, QUrl
from PySide6.QtGui import QGuiApplication, QImage, QPainter
from PySide6.QtQuick import QQuickView

ROOT = Path(__file__).resolve().parents[2]


def stub_blur():
    # A QML singleton cannot stand in for an attached property on a closed popup.
    from PySide6.QtCore import QObject, Property
    from PySide6.QtQml import QmlAttached, qmlRegisterType

    class Blur(QObject):
        blurRegion = Property(QObject, lambda self: None, lambda self, region: None)

    @QmlAttached(Blur)
    class BackgroundEffect(QObject):
        @staticmethod
        def qmlAttachedProperties(owner):
            return Blur(owner)

    qmlRegisterType(BackgroundEffect, "Quickshell.Wayland", 1, 0, "BackgroundEffect")


def capture(path, args, scale):
    view = QQuickView()
    if args.imports:
        view.engine().addImportPath(str(args.imports.resolve()))
    view.setSource(QUrl.fromLocalFile(str(path)))
    if not view.rootObject():
        raise ValueError("Qt failed to load")
    view.show()
    loop = QEventLoop()
    QTimer.singleShot(args.wait, loop.quit)
    loop.exec()
    qt = view.grabWindow()
    view.close()
    if qt.isNull() or view.devicePixelRatio() != scale:
        raise ValueError("Qt capture or scale failed")
    qt.setDevicePixelRatio(1)
    return qt.convertToFormat(QImage.Format_RGB32)


def compare(path, args, scale):
    base = args.out / f"{path.stem}@{scale}x"
    # A failed rerun must not leave the previous result behind.
    for suffix in ("qt", "rune", "diff"):
        Path(f"{base}.{suffix}.png").unlink(missing_ok=True)
    # Qt remembers the first style import for the lifetime of the application.
    # Run each reference in its own process, just as we do for Rune.
    command = [sys.executable, __file__, "--capture", f"{base}.qt.png",
               "--scale", str(scale), "--wait", str(args.wait), path]
    if args.imports:
        command.extend(["-I", args.imports])
    if args.widget_stubs:
        command.append("--widget-stubs")
    timeout = 15 + args.wait / 1000
    result = subprocess.run(command, timeout=timeout)
    if result.returncode:
        raise ValueError(f"Qt exit {result.returncode}")
    qt = QImage(f"{base}.qt.png").convertToFormat(QImage.Format_RGB32)
    # QImage infers a device scale from the @2x in the filename. Compare physical pixels.
    qt.setDevicePixelRatio(1)
    if qt.isNull():
        raise ValueError("cannot read Qt image")
    with tempfile.TemporaryDirectory() as tmp:
        raw = Path(tmp) / "pixels"
        process = subprocess.run([args.renderer, path, raw, str(scale), str(args.wait)],
                                 stdout=subprocess.PIPE, timeout=timeout, check=True)
        w, h = map(int, process.stdout.split())
        data = raw.read_bytes()
        if len(data) != 4 * w * h:
            raise ValueError("incomplete Rune image")
        rune = QImage(data, w, h, QImage.Format_RGBA8888).convertToFormat(QImage.Format_RGB32)
    if not rune.save(f"{base}.rune.png"):
        raise OSError("cannot write Rune image")
    if qt.size() != rune.size():
        raise ValueError(f"Qt {qt.width()}x{qt.height()}, Rune {w}x{h}")
    # Difference on opaque RGB is abs(a-b) per channel. Discard row padding and alpha.
    diff = qt.copy()
    painter = QPainter(diff)
    painter.setCompositionMode(QPainter.CompositionMode_Difference)
    painter.drawImage(0, 0, rune)
    painter.end()
    if not diff.save(f"{base}.diff.png"):
        raise OSError("cannot write diff image")
    rgba = diff.convertToFormat(QImage.Format_RGBA8888)
    rgb = bytes(rgba.constBits())
    channels = [rgb[c::4] for c in range(3)]
    largest = max(map(max, channels))
    mean = sum(map(sum, channels)) / (w*h*3)
    samples = bytes(qt.constBits())
    note = "\tuniform Qt image" if samples == samples[:4] * (w * h) else ""
    print(f"{base.name}\tmax {largest}\tmean {mean:.4f}{note}", flush=True)
    return bool(note)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", nargs="+", type=Path)
    parser.add_argument("--out", type=Path, default=Path("pixels"))
    parser.add_argument("--capture", help=argparse.SUPPRESS)
    parser.add_argument("--widget-stubs", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--renderer", type=Path, default=ROOT / "target/debug/examples/pixels")
    parser.add_argument("-I", "--imports", type=Path)
    parser.add_argument("--wait", type=int, default=100, help="milliseconds to settle before capture")
    parser.add_argument("--scale", type=int, choices=[1, 2])
    args = parser.parse_args()
    if args.wait < 0:
        parser.error("--wait must be nonnegative")
    os.environ.setdefault("QSG_RENDER_LOOP", "basic")
    os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
    os.environ.setdefault("QT_QUICK_BACKEND", "software")
    if args.capture:
        os.environ["QT_SCALE_FACTOR"] = str(args.scale)
        app = QGuiApplication([])
        app.setQuitOnLastWindowClosed(False)
        if args.widget_stubs:
            stub_blur()
        try:
            qt = capture(args.files[0], args, args.scale)
        except ValueError as err:
            sys.exit(str(err))
        return not qt.save(args.capture)
    args.out.mkdir(parents=True, exist_ok=True)
    if args.imports:
        os.environ["PIXEL_IMPORT"] = str(args.imports.resolve())
    if args.widget_stubs:
        os.environ["PIXEL_WIDGET_STUBS"] = "1"
    if len({p.stem for p in args.files}) != len(args.files):
        parser.error("input file stems must be unique in one output directory")
    results = [run_scale(args, scale) for scale in ([args.scale] if args.scale else [1, 2])]
    return any(results)


def run_scale(args, scale):
    failed = uniform = 0
    for path in args.files:
        try:
            uniform += compare(path.resolve(), args, scale)
        except subprocess.CalledProcessError as err:
            print(f"{path.stem}@{scale}x\tFAIL Rune exit {err.returncode}", flush=True)
            failed += 1
        except (ValueError, OSError, subprocess.SubprocessError) as err:
            print(f"{path.stem}@{scale}x\tFAIL {err}", flush=True)
            failed += 1
    print(f"{scale}x {len(args.files)-failed-uniform} nonuniform, {uniform} uniform Qt, {failed} failed")
    return failed != 0


if __name__ == "__main__":
    sys.exit(main())
