"""Drives Qt's TextInput and TextEdit by the scripts here: python record.py [name...]

A script `name.txt` has cases. `= name` starts one, the lines after it up to an empty one are the item's QML. Then a
step a line:
  t abc          types each character
  k Left shift   presses a key, with modifiers
  e t.undo()     runs JavaScript
  w Right        moves by words up to the end
  click x y [n] [shift], drag x y x y [n]    the mouse, n clicks
  focus 0        takes the focus away, focus 1 gives it back
  ime text|caret, commit text, over from length text: the same in place of what is there, counted from the caret
A line `~ state` after a step is where the runtime differs, for its own test. The state after each step goes to `name.out`: text, cursor, selection, what can be undone, and the signals sent. `_mac` files are for macOS and recorded there."""
import glob, json, os, sys
from time import sleep
# The `_mac` ones are recorded on a Mac: only its own platform has its keys. Their windows show for a moment.
MAC = any(n.endswith("_mac") for n in sys.argv[1:])
os.environ["QT_QPA_PLATFORM"] = "cocoa" if MAC else "offscreen"
os.environ["QT_QUICK_BACKEND"] = "software"
from PySide6.QtCore import QEvent, QPointF, Qt, QUrl, qVersion
from PySide6.QtGui import QFontDatabase, QGuiApplication, QInputMethodEvent, QKeyEvent, QMouseEvent
from PySide6.QtQml import QQmlComponent, QQmlEngine
from PySide6.QtQuick import QQuickWindow

app = QGuiApplication([])
here = os.path.dirname(os.path.abspath(__file__))
for f in sorted(glob.glob(here + "/../../../../tests/conformance/fonts/*.ttf")):
    QFontDatabase.addApplicationFont(f)
MODS = {"shift": Qt.KeyboardModifier.ShiftModifier, "ctrl": Qt.KeyboardModifier.ControlModifier, "alt": Qt.KeyboardModifier.AltModifier, "meta": Qt.KeyboardModifier.MetaModifier}
SIGNALS = "text cursorPosition selectedText selectionStart selectionEnd acceptableInput displayText canUndo canRedo".split()
OTHERS = "textEdited accepted editingFinished".split()
TEXT = {"Return": "\r", "Enter": "\r", "Backspace": "\b", "Delete": "\x7f", "Escape": "\x1b", "Tab": "\t", "Space": " "}

def page(kind, props, steps):
    has = [s for s in SIGNALS if kind == "TextInput" or s not in ("acceptableInput", "displayText")]
    on = "".join(f"        on{s[0].upper()}{s[1:]}Changed: root.sent({json.dumps(s)})\n" for s in has)
    on += "".join(f"        on{s[0].upper()}{s[1:]}: root.sent({json.dumps(s)})\n" for s in OTHERS if kind == "TextInput" or s != "accepted")
    code = "".join(f"    function s{i}() {{ return {s[2:]}; }}\n" for i, s in enumerate(steps) if s.startswith("e "))
    return f"""import QtQuick
FocusScope {{
    id: root
    width: 400; height: 300; focus: true
    property var log: []
    function sent(s) {{ if (log.indexOf(s) < 0) log.push(s); }}
    function shown() {{
        if (t.textFormat !== 1) return JSON.stringify(t.text);
        const from = t.text.indexOf("<body"), zero = " margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;";
        return t.text.slice(t.text.indexOf("\\n", from), t.text.indexOf("</body>")).replace(/\\n/g, "")
            .split(zero).join("").split(" margin-top:0px; margin-bottom:0px;").join("~").replace(/margin-[a-z]+: 0px; /g, "");
    }}
    function now() {{
        const d = t.displayText !== undefined && t.displayText !== t.text ? " shows " + JSON.stringify(t.displayText) : "";
        const sel = t.selectionStart !== t.selectionEnd ? " [" + t.selectionStart + " " + t.selectionEnd + " " + JSON.stringify(t.selectedText) + "]" : "";
        const ok = t.acceptableInput === false ? " unacceptable" : "";
        const r = shown() + " " + t.cursorPosition + sel + d + ok + (t.canUndo ? " u" : "") + (t.canRedo ? " r" : "") + " | " + log.sort().join(" ");
        log = [];
        return r;
    }}
{code}    {kind} {{
        id: t
        focus: true
        font.family: "Google Sans Flex"; font.pixelSize: 13
{props}{on}    }}
}}
"""

def run(kind, name, props, steps, out):
    engine = QQmlEngine(); c = QQmlComponent(engine)
    c.setData(page(kind, props, steps).encode(), QUrl("file:///case.qml"))
    root = c.create()
    if not root: sys.exit(f"{name}: {c.errorString()}")
    w = QQuickWindow(); w.resize(400, 300); root.setParentItem(w.contentItem()); w.show(); w.requestActivate()
    for _ in range(20): app.processEvents()
    QGuiApplication.clipboard().setText("")
    def call(f): return getattr(root, f)()
    out.append(f"= {name}")
    call("now")
    time = [1000]
    def key(code, mods, text):
        for t in (QEvent.Type.KeyPress, QEvent.Type.KeyRelease):
            e = QKeyEvent(t, code, mods, text); app.sendEvent(w, e)
            if t == QEvent.Type.KeyPress: used = e.isAccepted()
        return used
    def mouse(t, x, y, b, bs, mods):
        time[0] += 10
        e = QMouseEvent(t, QPointF(x, y), QPointF(x, y), b, bs, mods); e.setTimestamp(time[0]); app.sendEvent(w, e)
    left, none = Qt.MouseButton.LeftButton, Qt.MouseButton.NoButton
    P, R, M, D = QEvent.Type.MouseButtonPress, QEvent.Type.MouseButtonRelease, QEvent.Type.MouseMove, QEvent.Type.MouseButtonDblClick
    for i, s in enumerate(steps):
        what, _, rest = s.partition(" ")
        extra = ""
        if what == "t":
            for ch in rest:
                k = ord(ch.upper()) if ch.isascii() else 0
                key(k, MODS["shift"] if ch.isupper() else Qt.KeyboardModifier.NoModifier, ch)
        elif what == "k":
            k, *m = rest.split()
            mods = Qt.KeyboardModifier.NoModifier
            for x in m: mods |= MODS[x]
            text = TEXT.get(k, (k.lower() if "shift" not in m else k) if len(k) == 1 else "")
            if len(k) == 1 and ("ctrl" in m or "meta" in m): text = chr(ord(k) & 31)
            if not key(getattr(Qt.Key, "Key_" + k), mods, text): extra = " ignored"
        elif what == "w":
            at = []
            t = root.childItems()[0]
            while True:
                p = t.property("cursorPosition"); key(getattr(Qt.Key, "Key_" + rest), MODS["ctrl"], "")
                if t.property("cursorPosition") == p: break
                at.append(str(t.property("cursorPosition")))
            extra = " by " + " ".join(at)
        elif what == "e":
            r = call(f"s{i}")
            if r is not None and "=" not in rest: extra = " -> " + json.dumps(r, ensure_ascii=False)
        elif what in ("click", "drag"):
            sleep(.45)  # Qt counts clicks by the real clock too
            a = rest.split(); mods = Qt.KeyboardModifier.NoModifier
            if a[-1] == "shift": mods = MODS["shift"]; a.pop()
            a = [float(v) for v in a]; time[0] += 2000
            n = int(a[4 if what == "drag" else 2]) if len(a) > (4 if what == "drag" else 2) else 1
            x, y = a[:2]
            for k in range(n):
                mouse(P, x, y, left, left, mods)
                if k == 1: mouse(D, x, y, left, left, mods)
                if k + 1 < n or what == "click": mouse(R, x, y, left, none, mods)
            if what == "drag":
                x1, y1 = a[2:4]
                for j in range(1, 5): mouse(M, x + (x1 - x) * j / 4, y + (y1 - y) * j / 4, none, left, mods)
                mouse(R, x1, y1, left, none, mods)
        elif what == "focus":
            t = root.childItems()[0]
            t.setFocus(rest == "1")
        elif what == "ime":
            text, _, caret = rest.partition("|")
            at = [QInputMethodEvent.Attribute(QInputMethodEvent.AttributeType.Cursor, int(caret or len(text)), 1, None)]
            app.sendEvent(root.childItems()[0], QInputMethodEvent(text, at))
        elif what == "over":
            at, n, text = rest.split(" ", 2); e = QInputMethodEvent("", []); e.setCommitString(text, int(at), int(n)); app.sendEvent(root.childItems()[0], e)
        elif what == "commit":
            e = QInputMethodEvent("", []); e.setCommitString(rest); app.sendEvent(root.childItems()[0], e)
        else: sys.exit(f"{name}: what is {s!r}")
        app.processEvents()
        out.append(f"{s}\n    " + call('now') + extra)
    w.close(); root.setParentItem(None)

for f in sorted(glob.glob(here + "/*.txt")):
    name = os.path.basename(f)[:-4]
    if name not in sys.argv[1:] if len(sys.argv) > 1 else name.endswith("_mac"): continue
    kind = "TextEdit" if name.startswith("edit") else "TextInput"
    out = [f"# Qt {qVersion()}, {os.environ['QT_QPA_PLATFORM']}. Written by record.py"]
    for case in open(f).read().split("\n= ")[1:]:
        head, _, steps = case.partition("\n\n")
        title, *props = head.split("\n")
        run(kind, title, "".join("        " + p + "\n" for p in props), [s for s in steps.split("\n") if s and s[0] not in "#~"], out)
    open(f[:-4] + ".out", "w").write("\n".join(out) + "\n")
sys.stdout.flush()
os._exit(0)
