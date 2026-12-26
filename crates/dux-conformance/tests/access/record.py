#!/usr/bin/env python3
"""Writes the accessibility tree Qt gives for each window here, and what actions on it do.

    python3 record.py [name ...]    with PySide6 6.12.1

Lines that start with `//! ` in a window are steps: `press Name` and other actions on the node of that name, identifier
or role, `value Name 5`, `text Name abc`, and `e` with JavaScript. Lines of the tree that a step changed follow it. Hidden items are
left out: Qt keeps them, marked invisible, for its platforms to skip.
"""
import glob
import os
import re
import subprocess
import sys
import time
from collections import Counter

HERE = os.path.dirname(os.path.abspath(__file__))
ACTIONS = {
    "press": "Press", "toggle": "Toggle", "increase": "Increase", "decrease": "Decrease", "focus": "Set Focus",
    "up": "Scroll Up", "down": "Scroll Down", "left": "Scroll Left", "right": "Scroll Right",
    "next": "Next Page", "previous": "Previous Page", "show": "Show on Screen",
}


def take(counted, line):
    counted[line] -= 1
    return counted[line] >= 0


def play(path):
    os.environ.update(QT_QPA_PLATFORM="offscreen", QT_QUICK_BACKEND="software", QT_QUICK_CONTROLS_STYLE="Basic")
    from PySide6.QtCore import QUrl, qInstallMessageHandler
    from PySide6.QtGui import QAccessible, QFontDatabase, QGuiApplication
    from PySide6.QtQml import QQmlComponent, QQmlEngine

    app = QGuiApplication([])
    for f in sorted(glob.glob(HERE + "/../../../../tests/conformance/fonts/*.ttf")):
        QFontDatabase.addApplicationFont(f)
    app.setFont(app.font().__class__("Google Sans Flex", 10))
    out = []
    qInstallMessageHandler(lambda _, __, text: out.append("  > " + text.replace("file:///case.qml", "")))
    QAccessible.setActive(True)
    source = open(path).read()
    steps = re.findall(r"^//! (.*)$", source, re.M)
    code = "".join(f"    function s{i}() {{ {s[2:]} }}\n" for i, s in enumerate(steps) if s.startswith("e "))
    end = source.rstrip().rindex("}")
    engine = QQmlEngine()
    component = QQmlComponent(engine)
    component.setData((source[:end] + code + "}\n").encode(), QUrl("file:///case.qml"))
    window = component.create()
    if not window:
        raise SystemExit(component.errorString())

    def settle():
        # Views fill themselves with their frames.
        for _ in range(12):
            app.processEvents()
            time.sleep(0.008)

    def root():
        return QAccessible.queryAccessibleInterface(window)

    def walk(i, depth=0):
        yield i, depth
        for k in range(i.childCount()):
            if not i.child(k).state().invisible:
                yield from walk(i.child(k), depth + 1)

    def number(v):
        return "-" if v is None else f"{float(v):g}"

    def line(i, depth, origin):
        t = QAccessible.Text
        texts = [n + "=" + repr(i.text(getattr(t, n))) for n in ("Name", "Description", "Value", "Identifier") if i.text(getattr(t, n))]
        r = i.rect()
        state = i.state()
        states = [n for n in dir(state) if not n.startswith("_") and isinstance(getattr(state, n), int) and getattr(state, n)]
        v = i.valueInterface()
        a = i.actionInterface()
        words = ["  " * depth + str(i.role()).split(".")[-1], *texts,
                 f"[{r.x() - origin.x()} {r.y() - origin.y()} {r.width()} {r.height()}]", *states]
        if v:
            words.append("range " + " ".join(map(number, (v.currentValue(), v.minimumValue(), v.maximumValue(), v.minimumStepSize()))))
        if a and a.actionNames():
            words.append("does " + ", ".join(dict.fromkeys(a.actionNames())))
        return " ".join(words)

    def tree():
        top = root()
        lines = [line(i, d, top.rect()) for i, d in walk(top)]
        f = top.focusChild()
        name = f and (f.text(QAccessible.Text.Name) or str(f.role()).split(".")[-1])
        return lines + [f"focus {name or '-'}"]

    def find(name):
        for i, _ in walk(root()):
            if name in (i.text(QAccessible.Text.Name), i.text(QAccessible.Text.Identifier), str(i.role()).split(".")[-1]):
                return i
        raise SystemExit(f"{path}: no {name}")

    settle()
    last = tree()
    result = out + last
    for n, step in enumerate(steps):
        out.clear()
        what, _, rest = step.partition(" ")
        if what == "e":
            getattr(window, f"s{n}")()
        elif what == "value":
            name, value = rest.rsplit(" ", 1)
            find(name).valueInterface().setCurrentValue(float(value))
        elif what == "text":
            name, value = rest.split(" ", 1)
            find(name).setText(QAccessible.Text.Value, value)
        else:
            find(rest).actionInterface().doAction(ACTIONS[what])
        settle()
        now = tree()
        # Alike lines count as often as they are there.
        gone, new = Counter(last) - Counter(now), Counter(now) - Counter(last)
        result += ["", "! " + step] + out
        result += ["- " + t for t in last if take(gone, t)] + ["+ " + t for t in now if take(new, t)]
        last = now
    open(path[:-4] + ".out", "w").write("\n".join(result) + "\n")
    sys.stdout.flush()
    os._exit(0)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--one"]:
        play(sys.argv[2])
    names = sys.argv[1:] or [os.path.basename(p)[:-4] for p in sorted(glob.glob(HERE + "/*.qml"))]
    running = [(n, subprocess.Popen([sys.executable, __file__, "--one", f"{HERE}/{n}.qml"])) for n in names]
    failed = [n for n, p in running if p.wait()]
    sys.exit(f"not recorded: {failed}" if failed else 0)
