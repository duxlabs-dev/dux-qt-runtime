#!/usr/bin/env python3
"""Record or check isolated QML console transcripts with real Qt."""
import argparse
import ctypes
import difflib
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parent


class Input:
    """Plays the steps of a root's `input`, each on its own turn of the event loop. README.md lists them."""

    BUTTONS = {"left": 1, "right": 2, "middle": 4, "back": 8, "forward": 16}
    MODIFIERS = {"shift": 0x02000000, "ctrl": 0x04000000, "alt": 0x08000000, "meta": 0x10000000,
                 "keypad": 0x20000000}

    def __init__(self, root, end):
        from PySide6.QtGui import QInputDevice
        from PySide6.QtTest import QTest
        steps = root.property("input")
        self.steps = steps.toVariant() if hasattr(steps, "toVariant") else list(steps)
        self.root, self.end = root, end
        self.clock, self.at, self.held, self.last = 1000, (0, 0), 0, None
        self.keys = 0
        self.touches = {}
        touch = any(s.startswith("touch") for s in self.steps)
        if touch:
            self.screen = QTest.createTouchDevice(QInputDevice.DeviceType.TouchScreen)
            self.sequence = QTest.touchEvent(root, self.screen, False)

    def next(self):
        from PySide6.QtCore import QTimer
        if not self.steps:
            self.end()
            return
        words = self.steps.pop(0).split()
        pause = getattr(self, words[0])(*words[1:]) or 0
        self.clock += 10
        QTimer.singleShot(pause, self.next)

    def split(self, words):
        numbers, button, modifiers = [], 1, self.keys
        for w in words:
            if w in self.BUTTONS:
                button = self.BUTTONS[w]
            elif all(m in self.MODIFIERS for m in w.split("+")):
                modifiers |= sum(self.MODIFIERS[m] for m in w.split("+"))
            else:
                numbers.append(float(w))
        return numbers, button, modifiers

    def send(self, event):
        from PySide6.QtCore import QCoreApplication
        event.setTimestamp(self.clock)
        QCoreApplication.sendEvent(self.root, event)

    def mouse(self, kind, button, modifiers):
        from PySide6.QtCore import QEvent, QPointF, Qt
        from PySide6.QtGui import QMouseEvent
        p = QPointF(*self.at)
        self.send(QMouseEvent(getattr(QEvent.Type, kind), p, self.root.position().toPointF() + p,
                              Qt.MouseButton(button), Qt.MouseButton(self.held), Qt.KeyboardModifier(modifiers)))

    def move(self, *words):
        self.at, _, modifiers = self.split(words)
        self.mouse("MouseMove", 0, modifiers)

    def press(self, *words):
        at, button, modifiers = self.split(words)
        self.at = at or self.at
        again = self.last and self.last[0] == button and self.clock - self.last[1] < 400
        again = again and all(abs(a - b) <= 5 for a, b in zip(self.at, self.last[2]))
        self.held |= button
        self.mouse("MouseButtonPress", button, modifiers)
        if again:
            self.mouse("MouseButtonDblClick", button, modifiers)
        self.last = None if again else (button, self.clock, self.at)

    def release(self, *words):
        at, button, modifiers = self.split(words)
        self.at = at or self.at
        self.held &= ~button
        self.mouse("MouseButtonRelease", button, modifiers)

    def click(self, *words):
        self.press(*words)
        self.clock += 10
        self.release(*words)

    def leave(self):
        from PySide6.QtCore import QEvent
        self.send_plain(QEvent(QEvent.Type.Leave))

    def send_plain(self, event):
        from PySide6.QtCore import QCoreApplication
        QCoreApplication.sendEvent(self.root, event)

    def wheel(self, *words):
        from PySide6.QtCore import QPoint, QPointF, Qt
        from PySide6.QtGui import QInputDevice, QPointingDevice, QWheelEvent
        phases = {"begin": Qt.ScrollPhase.ScrollBegin, "update": Qt.ScrollPhase.ScrollUpdate,
                  "end": Qt.ScrollPhase.ScrollEnd, "momentum": Qt.ScrollPhase.ScrollMomentum}
        phase = Qt.ScrollPhase.NoScrollPhase
        if words[-1] in phases:
            phase, words = phases[words[-1]], words[:-1]
        inverted = words[-1] == "inverted"
        (x, y, *delta), _, modifiers = self.split(words[:-1] if inverted else words)
        self.at = (x, y)
        angle, pixels = delta[:2], delta[2:] or (0, 0)
        p = QPointF(x, y)
        device = QPointingDevice.primaryPointingDevice()
        if sys.platform == "darwin" and phase != Qt.ScrollPhase.NoScrollPhase:
            # As Qt's plugin for macOS has it. On Linux a touchpad's events are a mouse's.
            self.scroller = getattr(self, "scroller", None) or QPointingDevice(
                "touchpad", 2, QInputDevice.DeviceType.TouchPad, QPointingDevice.PointerType.Finger,
                QInputDevice.Capability.Position | QInputDevice.Capability.Scroll | QInputDevice.Capability.PixelScroll, 2, 0)
            device = self.scroller
        self.send(QWheelEvent(p, self.root.position().toPointF() + p, QPoint(*map(int, pixels)),
                              QPoint(*map(int, angle)), Qt.MouseButton(self.held), Qt.KeyboardModifier(modifiers),
                              phase, inverted, Qt.MouseEventSource.MouseEventSynthesizedBySystem if delta[2:]
                              else Qt.MouseEventSource.MouseEventNotSynthesized, device))

    def touch(self, *words):
        from PySide6.QtCore import QPoint
        changes = {}
        for n in range(0, len(words), 4):
            kind, number, x, y = [*words[n:n + 4], "0", "0"][:4]
            changes[int(number)] = (kind, QPoint(int(x), int(y)))
        for other, where in self.touches.items():
            if other not in changes:
                self.sequence.move(other, where, self.root)
        for number, (kind, at) in changes.items():
            getattr(self.sequence, kind)(number, at, self.root)
            self.touches[number] = at
            if kind == "release":
                del self.touches[number]
        self.sequence.commit()

    def pinch(self, kind, x, y, scale="1", rotation="0"):
        from PySide6.QtCore import QPointF, Qt
        from PySide6.QtGui import QInputDevice, QNativeGestureEvent, QPointingDevice
        if not hasattr(self, "pad"):
            kinds, can = QPointingDevice.PointerType, QInputDevice.Capability
            self.pad = QPointingDevice("trackpad", 7, QInputDevice.DeviceType.TouchPad, kinds.Finger,
                                       can.Position | can.Scroll, 2, 0)
        p, how = QPointF(float(x), float(y)), Qt.NativeGestureType
        kinds = {"begin": [(how.BeginNativeGesture, 0)], "end": [(how.EndNativeGesture, 0)],
                 "update": [(how.ZoomNativeGesture, float(scale) - 1), (how.RotateNativeGesture, float(rotation))]}
        for gesture, value in kinds[kind]:
            if value or kind != "update":
                self.send(QNativeGestureEvent(gesture, self.pad, 2, p, p, self.root.position().toPointF() + p, value,
                                              QPointF()))

    def key(self, *words):
        self.keydown(*words)
        self.keyup(*words)

    def keydown(self, *words):
        self.key_event("keyPress", *words)

    def keyup(self, *words):
        self.key_event("keyRelease", *words)

    def key_event(self, how, name, modifiers=""):
        from PySide6.QtCore import Qt
        from PySide6.QtGui import QGuiApplication
        from PySide6.QtTest import QTest
        held = sum(self.MODIFIERS[m] for m in modifiers.split("+") if m)
        getattr(QTest, how)(QGuiApplication.focusWindow() or self.root, getattr(Qt.Key, "Key_" + name), Qt.KeyboardModifier(held))

    def after(self, ms):
        self.clock += int(ms)

    def wait(self, ms):
        self.clock += int(ms)
        return int(ms)

    def call(self, name):
        from PySide6.QtCore import QMetaObject
        QMetaObject.invokeMethod(self.root, name)

    def cursor(self):
        print("cursor", self.root.cursor().shape().value, flush=True)

    def close(self):
        from PySide6.QtGui import QCloseEvent
        self.send_plain(QCloseEvent())

    def activate(self, on="true"):
        from PySide6.QtGui import QFocusEvent
        from PySide6.QtCore import QEvent
        self.send_plain(QFocusEvent(QEvent.Type.FocusIn if on == "true" else QEvent.Type.FocusOut))


def run(paths, marked):
    """Plays a case, or several one after the other. `marked` puts a line `\x1e` after each."""
    path = paths[0]
    # Qt's offscreen platform on macOS spaces the fonts of other scripts unlike its windows.
    windows = sys.platform == "darwin" and "// macOS: cocoa" in path.read_text()
    os.environ.update(QT_QPA_PLATFORM="cocoa" if windows else "offscreen",
                      QT_MAC_DISABLE_FOREGROUND_APPLICATION_TRANSFORM="1", QT_QUICK_CONTROLS_STYLE="Basic",
                      QSG_RHI_BACKEND="software", QT_QUICK_BACKEND="software",
                      QT_SCALE_FACTOR="1", QML_DISABLE_DISK_CACHE="1", TZ="UTC",
                      LC_ALL="C.UTF-8", QT_HASH_SEED="0")
    from PySide6.QtCore import QTimer, QUrl, QtMsgType, qInstallMessageHandler
    from PySide6.QtGui import QFontDatabase, QGuiApplication
    from PySide6.QtQml import QQmlComponent, QQmlEngine, QQmlIncubationController
    import shiboken6

    app = QGuiApplication([])
    app.setQuitOnLastWindowClosed(False)
    for font in sorted(ROOT.glob("fonts/*.ttf")):
        QFontDatabase.addApplicationFont(str(font))
    if os.environ.get("DUX_OTHER_FONT"):
        from PySide6.QtGui import QFont
        other = QFont("DM Serif Display")
        other.setPixelSize(23)
        app.setFont(other)
    def play(path):
        engine = QQmlEngine()
        controller = QQmlIncubationController()
        engine.setIncubationController(controller)
        pump = QTimer()
        pump.timeout.connect(lambda: controller.incubateFor(10))
        pump.start(1)
        ended = False

        def quit_case():
            nonlocal ended
            ended = True
            app.quit()

        def message(kind, context, text):
            if text == "This plugin does not support propagateSizeHints()" or text.startswith("Populating font family"):
                return
            # Of Qt's own types, not of the case.
            if re.match(r"Member \w+ of the object QQuick\w+ overrides a member of the base object", text):
                return
            # Of Qt.labs.platform, which has nothing native offscreen.
            if "Qt Labs Platform requires Qt Widgets on this setup" in text:
                return
            # Its count is off once a component was asked for within its own creation.
            if "in the process of being created at engine destruction" in text:
                return
            # Qt's own slip with each engine of a WorkerScript.
            if text.startswith("QObject::connect(QJSEngine"):
                return
            text = re.sub(r'\b(\w+)\(0x[0-9a-fA-F]+', r'\1(0xN', text)
            text = text.replace(str(ROOT) + "/", "/conformance/")
            prefix = "" if kind in (QtMsgType.QtDebugMsg, QtMsgType.QtInfoMsg) else "W "
            print(prefix + text, flush=True)

        engine.quit.connect(quit_case)
        qInstallMessageHandler(message)
        component = QQmlComponent(engine, QUrl.fromLocalFile(str(path)))
        if component.isError():
            raise RuntimeError(component.errorString())
        root = component.create()
        if root is None:
            raise RuntimeError(component.errorString() or "creation failed")
        if not ended and root.property("done") is not True:
            if root.metaObject().indexOfSignal("doneChanged()") >= 0:
                def changed():
                    if root.property("done") is True:
                        quit_case()
                root.doneChanged.connect(changed)
            if root.property("testKey"):
                from PySide6.QtTest import QTest
                from PySide6.QtCore import Qt
                key = getattr(Qt.Key, "Key_" + root.property("testKey"))
                root.requestActivate()
                QTimer.singleShot(30, lambda: QTest.keyClick(root, key))
            if root.property("input"):
                steps = Input(root, quit_case)
                root.requestActivate()
                QTimer.singleShot(30, steps.next)
            limit = QTimer()
            limit.setSingleShot(True)
            limit.timeout.connect(app.quit)
            limit.start((root.property("seconds") or 4) * 1000)
            app.exec()
            limit.stop()
            if not ended:
                raise RuntimeError("no Qt.quit() or done")
        shiboken6.delete(root)
        shiboken6.delete(engine)
        qInstallMessageHandler(None)

    if not marked:
        play(path)
    else:
        for path in paths:
            try:
                play(path)
            except RuntimeError as error:
                qInstallMessageHandler(None)
                print("!", error)
            print("\x1e", flush=True)
    # PySide6 6.8 crashes when Python tears it down.
    sys.stdout.flush()
    os._exit(0)


def die_quietly():
    """Has a crash of Qt end the process with the signal's number, as macOS would show a dialog about each."""
    if sys.platform == "win32":
        return
    libc = ctypes.CDLL(None)
    libc.signal.argtypes = [ctypes.c_int, ctypes.c_void_p]
    libc.signal.restype = ctypes.c_void_p
    for s in (signal.SIGSEGV, signal.SIGBUS, signal.SIGABRT, signal.SIGILL, signal.SIGTRAP):
        libc.signal(s, ctypes.cast(libc._exit, ctypes.c_void_p))


def expected(path):
    """The transcript of a case. macOS has its own where Qt behaves differently there."""
    macos = path.with_suffix(".macos.out")
    return macos if sys.platform == "darwin" and macos.exists() else path.with_suffix(".out")


def python(path):
    """The apps ship with Qt 6.8, whose behaviour counts in the cases that say so."""
    if "// Qt 6.8" not in path.read_text():
        return sys.executable
    return os.environ.get("QT_6_8_PYTHON", Path(sys.executable).parents[2] / "venv-6.8/bin/python")


def check(path, args):
    output = expected(path)
    for index in range(args.repeat):
        try:
            p = subprocess.run([python(path), __file__, "--one", str(path)],
                               capture_output=True, timeout=12)
        except subprocess.TimeoutExpired:
            return f"{path}: timeout"
        if p.returncode or p.stderr or not p.stdout:
            return f"{path}: exit {p.returncode}\n{(p.stderr + p.stdout).decode(errors='replace')}"
        if index and first != p.stdout:
            return f"{path}: unstable\n{first!r}\n{p.stdout!r}"
        first = p.stdout
    if args.write:
        listed = (ROOT / "default_font.txt").read_text().split("\n")
        if str(path.relative_to(ROOT).with_suffix("")) not in listed:
            p = subprocess.run([python(path), __file__, "--one", str(path)], capture_output=True, timeout=12,
                               env=os.environ | {"DUX_OTHER_FONT": "1"})
            if p.stdout != first:
                changes = difflib.unified_diff(first.decode().splitlines(True),
                                               p.stdout.decode(errors="replace").splitlines(True), "Qt", "other font")
                return f"{path}: measures the default font, name one of `fonts` instead\n{''.join(changes)}"
        shared = path.with_suffix(".out")
        if sys.platform == "darwin" and shared.exists():
            macos = path.with_suffix(".macos.out")
            if shared.read_bytes() == first:
                macos.unlink(missing_ok=True)
            else:
                macos.write_bytes(first)
            return
        output.write_bytes(first)
    elif not output.exists() or output.read_bytes() != first:
        old = output.read_text() if output.exists() else ""
        return "".join(difflib.unified_diff(old.splitlines(True), first.decode().splitlines(True),
                                           str(output), "Qt"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="*", help="groups or individual cases relative to this directory")
    parser.add_argument("--write", action="store_true", help="update stable .out files")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--jobs", type=int, choices=range(1, 7), default=4)
    parser.add_argument("--one", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--each", type=Path, nargs="+", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.one or args.each:
        die_quietly()
        run([p.resolve() for p in args.each or [args.one]], bool(args.each))
        return
    if args.repeat < 2:
        parser.error("at least two runs required")
    paths = set()
    for name in args.paths or ["*"]:
        p = ROOT / name
        if name == "*":
            paths.update(ROOT.glob("*/*.qml"))
        elif p.is_dir():
            paths.update(p.glob("*.qml"))
        elif p.is_file() and p.suffix == ".qml":
            paths.add(p)
        else:
            parser.error(f"unknown case or group {name}")
    if not paths:
        parser.error("no cases")
    failed = 0
    with ThreadPoolExecutor(args.jobs) as pool:
        for error in pool.map(lambda path: check(path, args), sorted(paths)):
            if error:
                print(error, flush=True)
                failed += 1
    print(f"{len(paths) - failed}/{len(paths)} stable cases, {args.repeat} runs each")
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
