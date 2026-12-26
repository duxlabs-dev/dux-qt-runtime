"""Records what Qt lays out, for `../tests.rs`. Needs PySide6-Essentials and dux-qml-common's fonts.

    DUX_TEST_FONTS=.../DCommon/assets/fonts python record.py {all|var|static|lines|installed} > qt-{set}.tsv

The same on macOS, for mac-{set}.tsv. Two more sets are for it only: `system` has the system's font and what stands in
for others, and `pixels` where glyphs land and how much they cover, at scales 1 and 2, on a Mac that
looks dark.

`installed` also takes DejaVu Sans and Noto Color Emoji from /usr/share/fonts.
"""
import os, subprocess, sys
if sys.argv[1] == "pixels" and "QT_SCALE_FACTOR" not in os.environ:
    for scale in "12":
        out = subprocess.run([sys.executable, *sys.argv], env=os.environ | {"QT_SCALE_FACTOR": scale}, check=True, stdout=subprocess.PIPE).stdout
        sys.stdout.buffer.write(out if scale == "1" else b"".join(l for l in out.splitlines(True) if l.startswith(b"G")))
        # Without its theme for macOS, Qt takes the look for light. Only native text changes with it.
        out = subprocess.run([sys.executable, *sys.argv], env=os.environ | {"QT_SCALE_FACTOR": scale, "QT_QPA_PLATFORMTHEME": "none"}, check=True, stdout=subprocess.PIPE).stdout
        sys.stdout.buffer.write(b"".join(b"L" + l[1:] for l in out.splitlines(True) if l.startswith(b"G") and b"\tNative\t" in l))
    sys.exit()
# On macOS only the real platform has the system's font. Nothing shows: the windows stay hidden.
MAC = sys.platform == "darwin"
os.environ["QT_QPA_PLATFORM"] = "cocoa" if MAC else "offscreen"
os.environ["QT_MAC_DISABLE_FOREGROUND_APPLICATION_TRANSFORM"] = "1"
from PySide6.QtCore import Q_ARG, Q_RETURN_ARG, QMetaObject, QRectF, QUrl, Qt, qVersion
from PySide6.QtGui import QFont, QFontDatabase, QFontInfo, QFontMetricsF, QGuiApplication
from PySide6.QtQml import QQmlComponent, QQmlEngine
from PySide6.QtQuick import QQuickWindow, QSGRendererInterface

which = sys.argv[1]
if which != "pixels":
    QQuickWindow.setGraphicsApi(QSGRendererInterface.Software)
app = QGuiApplication(sys.argv)
fonts = os.path.expanduser(os.environ.get("DUX_TEST_FONTS", "~/dux-rune/ref/dux-qml-common/DCommon/assets/fonts"))
flex = "google-sans-flex/GoogleSansFlex"
static = [f"{flex}-{w}.ttf" for w in (100, 200, 300, 500, 600, 700, 800, 900)]
other = ["material-design-icons/variablefont/MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf",
         "nerd-fonts/FiraCodeNerdFont-Regular.ttf", "notable/Notable-Regular.ttf",
         "gochi-hand/GochiHand-Regular.ttf", "dm-serif-display/DMSerifDisplay-Regular.ttf"]
every = [flex + ".ttf"] + static + other
installed = ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"]
files = {"all": every, "var": [flex + ".ttf"], "static": static, "lines": every, "installed": [flex + ".ttf"] + installed,
         "system": every, "pixels": every}[which]

def esc(s): return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t")
def row(*c): print("\t".join(str(x) for x in c))
def num(*v): return " ".join(format(float(x), ".10g") for x in v)

print("# Qt", qVersion(), "cocoa, macOS, CoreText." if MAC else "offscreen, Linux, FreeType.", "Written by record.py", which)
for f in files:
    names = QFontDatabase.applicationFontFamilies(QFontDatabase.addApplicationFont(os.path.join(fonts, f)))
    row("F", f, "|".join(dict.fromkeys(names)))

engine = QQmlEngine()
def item(qml):
    c = QQmlComponent(engine)
    c.setData(("import QtQuick\n" + qml).encode(), QUrl())
    o = c.create()
    if o is None: raise SystemExit(c.errorString() + qml)
    o.keep = c
    return o

GSF, SYM, FIRA, NOT, GOCHI, DM = ("Google Sans Flex", "DCommon Material Symbols Rounded", "FiraCode Nerd Font", "Notable", "Gochi Hand", "DM Serif Display")
HINT = {"none": "PreferNoHinting", "full": "PreferFullHinting", "vertical": "PreferVerticalHinting"}

def font_qml(f):
    """`f` is `key:value;...`, as the tests parse it."""
    out = []
    for kv in f.split(";"):
        k, v = kv.split(":", 1)
        tags = lambda: "({" + ",".join('"%s":%s' % tuple(t.split("=")) for t in v.split(",")) + "})"
        out.append({"family": lambda: f'font.family:"{v}"', "size": lambda: f"font.pixelSize:{v}",
                    "weight": lambda: f"font.weight:{v}", "italic": lambda: "font.italic:true",
                    "ls": lambda: f"font.letterSpacing:{v}", "ws": lambda: f"font.wordSpacing:{v}",
                    "caps": lambda: f"font.capitalization:Font.{v}", "kern": lambda: "font.kerning:false",
                    "feat": lambda: f"font.features:{tags()}", "axes": lambda: f"font.variableAxes:{tags()}",
                    "hint": lambda: f"font.hintingPreference:Font.{HINT[v]}"}[k]())
    return ";".join(out)

OPTIONS = {"width": lambda v, k: f"width:{v}", "height": lambda v, k: f"height:{v}", "wrap": lambda v, k: f"wrapMode:{k}.{v}",
           "align": lambda v, k: f"horizontalAlignment:{k}.Align{v}", "elide": lambda v, k: f"elide:{k}.Elide{v}",
           "lh": lambda v, k: f"lineHeight:{v}", "fixed": lambda v, k: f"lineHeightMode:{k}.FixedHeight;lineHeight:{v}",
           "max": lambda v, k: f"maximumLineCount:{v}"}

def options(p, kind="Text"): return ";".join(OPTIONS[k](v, kind) for k, v in p.items())
def options_text(p): return ";".join(f"{k}:{v}" for k, v in p.items())
def quoted(t): return t.replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t").replace('"', '\\"')
SIZES = ("implicitWidth", "implicitHeight", "contentWidth", "contentHeight", "baselineOffset", "lineCount")

def text(f, t, **p):
    """T font options text: implicit size, content size, baseline, line count, then y, width of each line."""
    qml = 'Text{property var ls:[]; textFormat:Text.PlainText; %s\n%s\n%s\ntext:"%s"}'
    # The handler gives the lines but changes the layout: Qt then moves them by the line height.
    o = item(qml % ("", font_qml(f), options(p), quoted(t)))
    seen = item(qml % ("onLineLaidOut:l=>{ls.push(l.y,l.implicitWidth)}", font_qml(f), options(p), quoted(t)))
    ls = seen.property("ls").toVariant() if hasattr(seen.property("ls"), "toVariant") else seen.property("ls")
    row("T", f, options_text(p), esc(t), num(*(o.property(n) for n in SIZES)), num(*ls))

def styled(t, spans, tags):
    """HTML for `spans`, which are (from, to, font) in characters, as elements with a style or, if `tags`, <b>."""
    out, at = "", 0
    for a, b, f in spans:
        kv = dict(x.split(":") for x in f.split(";"))
        css = ";".join({"size": "font-size:%spx", "weight": "font-weight:%s", "family": "font-family:%s", "italic": "font-style:italic;/*%s*/"}[k] % v for k, v in kv.items())
        assert not tags or f == "weight:700"
        out += t[at:a] + (f"<b>{t[a:b]}</b>" if tags else f"<span style='{css}'>{t[a:b]}</span>")
        at = b
    return out + t[at:]

def cut(f, t, spans=(), **p):
    """E font options text spans: the sizes and line count, and whether it is truncated."""
    shown, form = (styled(t, spans, True), "StyledText") if spans else (t, "PlainText")
    o = item('Text{textFormat:Text.%s; %s\n%s\ntext:"%s"}' % (form, font_qml(f), options(p), quoted(shown)))
    row("E", f, options_text(p), esc(t), span_text(t, spans), num(*(o.property(n) for n in SIZES + ("truncated",))))

def span_text(t, spans):
    return "|".join(f"{len(t[:a].encode())}-{len(t[:b].encode())}/{f}" for a, b, f in spans)

def edit(f, t, spans=(), hits=True, **p):
    """C font options text spans: content size and baseline, then for each character and the end: its byte and the caret's x,
    y and height, then x, y and the byte hit there."""
    o = item('TextEdit{textFormat:TextEdit.%s; %s\n%s\ntext:"%s"}' % ("RichText" if spans else "PlainText", font_qml(f), options(p, "TextEdit"),
             quoted(styled(t, spans, False) if spans else t)))
    units, bytes_, u, b = [], {}, 0, 0
    for c in t + "\0":
        units.append((u, b))
        bytes_[u] = b
        u, b = u + len(c.encode("utf-16-le")) // 2, b + len(c.encode())
    carets, at = [], []
    for u, b in units:
        r = QMetaObject.invokeMethod(o, "positionToRectangle", Qt.DirectConnection, Q_RETURN_ARG("QRectF"), Q_ARG("int", u))
        carets += [b, r.x(), r.y(), r.height()]
    size = [o.property(n) for n in ("contentWidth", "contentHeight", "baselineOffset")]
    if hits:
        # The middle of each line, and above and below the text.
        ys = sorted({r + h / 2 for r, h in zip(carets[2::4], carets[3::4])} | {-5, size[1] + 5})
        width = max(size[0], p.get("width", 0))
        for y in ys:
            for x in range(-4, int(width) + 8, 3):
                u = QMetaObject.invokeMethod(o, "positionAt", Qt.DirectConnection, Q_RETURN_ARG("int"), Q_ARG("double", float(x)), Q_ARG("double", float(y)))
                at += [x, y, bytes_.get(u, -1)]
    row("C", f, options_text(p), esc(t), span_text(t, spans), num(*size), num(*carets), num(*at))

def boxes(im, pred):
    """The rectangles of the pixels `pred` takes, rows of the same runs put together."""
    out, last, start = [], [], 0
    for y in range(im.height() + 1):
        runs = []
        for x in range(im.width()) if y < im.height() else ():
            if pred(im.pixelColor(x, y)):
                if runs and runs[-1][1] == x: runs[-1][1] = x + 1
                else: runs.append([x, x + 1])
        if runs != last:
            for a, b in last: out += [a - 10, start - 10, b - a, y - start]
            last, start = runs, y
    return out

def grab(qml):
    r = item("Rectangle{width:320;height:160;%s}" % qml)
    w = QQuickWindow()
    w.resize(320, 160)
    r.setParentItem(w.contentItem())
    if not MAC:
        w.show()
    app.processEvents()
    im = w.grabWindow()
    r.w = w
    return im

lime = lambda c: c.green() > 200 and c.red() < 80 and c.blue() < 80

def select(f, t, a, b, **p):
    """S font options text from to: the boxes of the selection, in whole pixels. Of characters in the BMP."""
    im = grab('TextEdit{x:10;y:10;color:"transparent";selectedTextColor:"transparent";selectionColor:"#00ff00";%s\n%s\ntext:"%s"\nComponent.onCompleted:select(%d,%d)}'
              % (font_qml(f), options(p, "TextEdit"), quoted(t), a, b))
    row("S", f, options_text(p), esc(t), len(t[:a].encode()), len(t[:b].encode()), num(*boxes(im, lime)))

def lines(f, t, **p):
    """U font options text: the boxes of an underline, where no letter crosses it."""
    im = grab('Text{x:10;y:10;color:"#00ff00";font.underline:true;%s\n%s\ntext:"%s"}' % (font_qml(f), options(p), quoted(t)))
    row("U", f, options_text(p), esc(t), num(*[v for i in [boxes(im, lime)] for k in range(0, len(i), 4) if i[k + 2] > 20 for v in i[k:k + 4]]))

def ink(f, t, **p):
    """I font options text: the left and right edge of the black pixels of each line."""
    im = grab('Text{x:110;y:10;%s\n%s\ntext:"%s"}' % (font_qml(f), options(p), quoted(t)))
    b, out = boxes(im, lambda c: c.lightness() < 128), {}
    height = int(item('Text{%s\ntext:"x"}' % font_qml(f)).property("implicitHeight"))
    for x, y, w, h in zip(b[0::4], b[1::4], b[2::4], b[3::4]):
        l = out.setdefault(y // height, [999, -999])
        l[0], l[1] = min(l[0], x - 100), max(l[1], x - 100 + w)
    row("I", f, options_text(p), esc(t), num(*[v for k in sorted(out) for v in out[k]]))

def metrics(f):
    m = QFontMetricsF(item("Text{%s}" % font_qml(f)).property("font"))
    row("M", f, "", "", num(m.ascent(), m.descent(), m.leading(), m.height(), m.lineSpacing(), m.xHeight(), m.capHeight(), m.averageCharWidth(), m.maxWidth(),
        m.minLeftBearing(), m.minRightBearing(), m.underlinePos(), m.overlinePos(), m.strikeOutPos(), m.lineWidth()))

def family(f):
    """N font: the family Qt resolves it to."""
    row("N", f, QFontInfo(item("Text{%s}" % font_qml(f)).property("font")).family())

def info(f):
    """I font: family, style name, weight, bold and italic of the face Qt says it found."""
    i = QFontInfo(item("Text{%s}" % font_qml(f)).property("font"))
    row("I", f, i.family(), i.styleName(), i.weight(), int(i.bold()), int(i.italic()))

def bounds(f, t):
    """B font text: FontMetrics.boundingRect."""
    r = QFontMetricsF(item("Text{%s}" % font_qml(f)).property("font")).boundingRect(t)
    row("B", f, esc(t), num(r.x(), r.y(), r.width(), r.height()))

def pixels(f, t, renders=("Qt", "Native")):
    """G font render text scale: the box of the pixels whose green is at least a quarter covered, from the text's left top,
    and the sum of green's coverage. In device pixels."""
    k = int(os.environ["QT_SCALE_FACTOR"])
    for render in renders:
        im = grab('Text{x:20;y:20;textFormat:Text.PlainText;renderType:Text.%sRendering;%s\ntext:"%s"}' % (render, font_qml(f), quoted(t)))
        assert im.width() == 320 * k
        b, ink = [999, 999, -999, -999], 0
        for y in range(im.height()):
            for x in range(im.width()):
                g = 255 - im.pixelColor(x, y).green()
                ink += g / 255
                if g >= 64:
                    b = [min(b[0], x), min(b[1], y), max(b[2], x + 1), max(b[3], y + 1)]
        row("G", f, render, esc(t), k, num(*(v - 20 * k for v in b)), num(round(ink, 2)))

def advance(f, t):
    m = QFontMetricsF(item("Text{%s}" % font_qml(f)).property("font"))
    r = m.tightBoundingRect(t)
    row("A", f, "", esc(t), num(m.horizontalAdvance(t)), num(r.x(), r.y(), r.width(), r.height()))

HELLO = "Hello, World! AVA fi"
HAM = "Hamburgefonstiv"
LONG = "The quick brown fox jumps over the lazy dog, and verylongwordindeedthatdoesnotfit goes  on   trailing     spaces here    "
if which == "lines":
    g, dm = f"family:{GSF};size:13", f"family:{DM};size:17"
    P = "The quick brown fox jumps over the lazy dog"
    for w in [3, 9, 10, 15] + [20 + 7.3 * i for i in range(34)] + [258, 259, 300]:
        for mode in ("Left", "Middle", "Right"):
            cut(g, P, width=round(w, 1), elide=mode)
            cut(dm, P, width=round(w, 1), elide=mode)
    for t in ("fififififi", "AVAVAVAV", "cafe\u0301 cafe\u0301s au lait", "ab  ", "    ab", "W W W W W"):
        for w in (18, 25, 31.5, 40, 52):
            for mode in ("Left", "Middle", "Right"):
                cut(g, t, width=w, elide=mode)
    B = [(4, 15, "weight:700")]
    for w in [20 + 6.1 * i for i in range(28)]:
        for mode in ("Left", "Middle", "Right"):
            cut(g, "The quick brown fox jumps", B, width=round(w, 1), elide=mode)
    texts = (P, "ab\n" + P, P + "\nab", "ab\ncd\nef", "ab\n\ncd", "nnnnnnnnnnnn\nnn", "nnnnnnnnnnn\nnn", "nn nnnnnnnnnnnn", "ab\ncd\nnnnnnnnnnnnnnnnnnnnn", P + " " + P)
    for t in texts:
        for wrap in ("NoWrap", "WordWrap", "WrapAnywhere", "Wrap"):
            for w in (60, 100):
                for mode in ("None", "Right", "Middle"):
                    cut(g, t, width=w, wrap=wrap, elide=mode, max=1)
                    cut(g, t, width=w, wrap=wrap, elide=mode, max=2)
                    cut(g, t, width=w, wrap=wrap, elide=mode, height=16)
                    cut(g, t, width=w, wrap=wrap, elide=mode, height=40)
                cut(dm, t, width=w, wrap=wrap, elide="Right", max=2)
                cut(g, t, width=w, wrap=wrap, elide="Right", height=60, max=2)
                cut(g, t, width=w, wrap=wrap, elide="Right", height=51, lh=1.5)
                cut(g, t, width=w, wrap=wrap, elide="Right", height=25, lh=0.7)
                cut(g, t, width=w, wrap=wrap, elide="Right", height=41, fixed=20)
    for t in ("a\n", "a\n\n", "\n", "\n\n", "a\nb\n", "a\u2028b"):
        cut(g, t)
        cut(g, t, max=1)
    for w in (60, 100, 140):
        cut(g, "The quick brown fox jumps over", B, width=w, wrap="WordWrap", elide="Right", max=1)
        cut(g, "The quick brown fox jumps over", B, width=w, wrap="WordWrap", elide="Right", height=20)
        cut(g, "The quick brown fox jumps over", B, width=w, wrap="WordWrap")

    for t in ("a\tb", "ab\tcd", "abc\tdefgh", "\tabcdefgh", "ab\tcdefghijkl"):
        advance(g, t)
        for w in (30, 50, 60, 70, 90, 100, 110, 120, 130):
            for mode in ("Left", "Middle", "Right"):
                cut(g, t, width=w, elide=mode)
    for fam in (FIRA, NOT, GOCHI, DM):
        for size in (10, 11, 12, 13, 14, 16, 20, 24, 33, 35, 36, 37, 60):
            for t in (HAM, "W", "f"):
                text(f"family:{fam};size:{size};weight:700", t)

    L = "abc def ghi jkl mno pqrs"
    edit(g, "Hello fi AVA")
    edit(f"family:{GSF};size:20", "Hello fi AVA")
    edit(g, "ab\ncd\n\nef")
    edit(g, "ab\n")
    edit(g, "")
    edit(g, "cafe\u0301 x")
    edit(g, "a\tb\tc")
    for w in (30, 50, 75):
        for wrap in ("WordWrap", "WrapAnywhere", "Wrap"):
            for align in ("Left", "Right", "HCenter", "Justify"):
                edit(g, L, width=w, wrap=wrap, align=align)
                edit(g, "a  b c dd eeeeee ffffffffff", width=w, wrap=wrap, align=align)
    for t in ("abc \u202edef\u202c ghi", "\u202eabc\u202c", "\u200f\u202eabc def\u202c ghi"):
        edit(g, t)
        edit(g, t, width=100)
        edit(g, t, width=30, wrap="Wrap")
    for spans in ([(4, 9, "size:30")], [(4, 9, "size:8")], [(4, 9, "weight:700")], [(4, 9, "family:FiraCode Nerd Font;size:20")], [(0, 3, "italic:1"), (4, 9, "weight:700;size:24")]):
        edit(g, "The quick brown fox", spans)
        edit(g, "The quick brown fox", spans, width=70, wrap="Wrap")

    W = "The quick brown fox jumps over"
    select(g, "Hello fi AVA", 2, 9)
    for a, b in ((2, 25), (2, 10), (0, 9), (9, 10), (12, 20)):
        for align in ("Left", "Right", "HCenter", "Justify"):
            select(g, W, a, b, width=70, wrap="Wrap", align=align)
    for a, b in ((1, 8), (1, 3), (2, 3), (3, 7)):
        select(g, "ab\ncd\n\nef", a, b)
    select(g, "abc \u202edef\u202c ghi", 2, 7)

    for t in ("nnn", "ab ", "Hello", "W ", "nnn nn nnnnn"):
        lines(f"family:{GSF};size:20", t)
        lines(f"family:{GSF};size:20", t, width=60, wrap="WordWrap")
        lines(f"family:{GSF};size:20", t, width=90, wrap="WordWrap", align="Right")
    for w in (10, 20, 24, 60):
        for align in ("Left", "Right", "HCenter"):
            ink(g, "HHH", width=w, align=align)
            ink(g, "HHHHHH\nHH", width=w, align=align)
    for align in ("Left", "Right", "HCenter"):
        ink(g, "HHHHHH\nHH", align=align)
        ink(g, "HHHHHHHHHHHHHHHH", width=60, elide="Right", align=align)
        ink(g, "HHH HH HHHH H HHH", width=60, wrap="WordWrap", align=align)
if which == "installed":
    d, g = "family:DejaVu Sans;size:13", f"family:{GSF};size:20"
    H = "\u05e9\u05dc\u05d5\u05dd"
    for t in (H, f"abc {H} def", f"{H} abc {H}", f"{H} 123 {H}", f"abc {H}", f"{H} abc", f"a {H}\u05d0\u05d1 {H}", f"abc\n{H}", f"{H}\nabc", f"{H} {H} {H}"):
        edit(d, t)
        for align in ("Left", "Right", "HCenter", "Justify"):
            edit(d, t, width=60, wrap="Wrap", align=align)
        edit(d, t, width=60, wrap="Wrap")
        edit(d, t, width=150)
        for a, b in ((0, 2), (2, 6), (1, len(t)), (4, 5)):
            if b <= len(t):
                select(d, t, a, b)
                select(d, t, a, b, width=60, wrap="Wrap")
    for t in (H * 5, f"abc {H} def {H}"):
        for w in (40, 60):
            for mode in ("Left", "Middle", "Right"):
                cut(d, t, width=w, elide=mode)
            cut(d, t + " " + t, width=w, wrap="Wrap", elide="Right", max=2)
    for t in ("\u0633\u0644\u0627\u0645", "\u0633\u0644\u0627\u0645 123", "123 \u0633\u0644\u0627\u0645", "a \u0633\u0644\u0627\u0645 b.", "\u0633\u064e\u0644\u0627\u0645", "\u200f\u0633\u0644\u0627\u0645"):
        for spacing in ("ls:3", "ls:-0.5"):
            text(f"{d};{spacing}", t)
    for t in ("\U0001f600", "hi \U0001f600", "\U0001f600\U0001f600 \U0001f1e9\U0001f1ea"):
        for size in (13, 20, 32):
            text(f"family:{GSF};size:{size}", t)
            edit(f"family:{GSF};size:{size}", t, hits=False)
if which in ("var", "static", "all"):
    for w in range(100, 1000, 100):
        text(f"family:{GSF};size:20;weight:{w}", HAM)
    for a in ("wght=700", "wght=100", "wdth=50", "opsz=100", "wght=650,wdth=120,ROND=100"):
        text(f"family:{GSF};size:20;axes:{a}", HAM)
if which == "all":
    for fam in (GSF, FIRA, NOT, GOCHI, DM):
        for size in (10, 11, 12, 13, 14, 15, 16, 18, 20, 24, 32):
            metrics(f"family:{fam};size:{size}")
            advance(f"family:{fam};size:{size}", HELLO)
            text(f"family:{fam};size:{size}", HELLO)
        for st in ("italic:1", "weight:700", "weight:700;italic:1"):
            text(f"family:{fam};size:20;{st}", HAM)
    metrics(f"family:{GSF};size:13;hint:full")
    metrics(f"family:{SYM};size:24")
    for h in ("none", "vertical"):
        text(f"family:{GSF};size:13;hint:{h}", HELLO)
    for size in (16, 20, 24, 48):
        for t in ("home", "settings", "arrow_back", "home settings", "check_circle"):
            text(f"family:{SYM};size:{size}", t)
            text(f"family:{SYM};size:{size};axes:FILL=1,wght=700,GRAD=0,opsz=24", t)
            text(f"family:{SYM};size:{size};ls:1", t)
    g = f"family:{GSF};size:20"
    for st in ("ls:2", "ls:-1", "ws:5", "caps:AllUppercase", "caps:AllLowercase", "caps:SmallCaps", "caps:Capitalize", "kern:0", "feat:tnum=1"):
        for t in ("AVA Hello 1111 wörld", "fi", "a   b"):
            text(f"{g};{st}", t)
            advance(f"{g};{st}", t)
    text(f"family:{FIRA};size:20", "-> != fi")
    g = f"family:{GSF};size:13"
    for wrap in ("NoWrap", "WordWrap", "WrapAnywhere", "Wrap"):
        for w in (30, 60.5, 100, 150, 333, 800):
            text(g, LONG, width=w, wrap=wrap)
            text(f"family:{DM};size:17", LONG, width=w, wrap=wrap)
    for t in ("one two\nthree four five\n\nsix", "a-b/c well-known http://example.com/path?q=1&r=2 (paren) \u201cquoted\u201d", "tab\there and\tthere", "日本語のテキスト、折り返し。", "non\u00a0breaking\u00a0space zero\u200bwidth soft\u00adhyphen"):
        for wrap in ("WordWrap", "WrapAnywhere", "Wrap"):
            for w in (50, 90, 200):
                text(g, t, width=w, wrap=wrap)
    for lh in (0.7, 1.2, 1.5):
        text(g, "Hello\nsecond\nthird", lh=lh)
    for lh in (10.5, 20, 20.3):
        text(g, "Hello\nsecond\nthird", fixed=lh)
    text(g, LONG, width=100, wrap="WordWrap", lh=1.2)
    text(g, LONG, width=100, wrap="WordWrap", max=2)
    for t in ("", " ", "ab", "ab  ", "  ab", "a\n", "\n", "a\tb", "\ta", "\n\na", "W", "f"):
        text(g, t)
    for t in ("日本語", "😀", "→", "abc 日本", "שלום", "مرحبا", "hi 😀"):
        text(f"family:{GSF};size:20", t)
SF = ".AppleSystemUIFont"
if which == "system":
    a = QFont(app.font())
    row("N", "application", a.family(), num(a.pointSizeF(), a.pixelSize(), a.weight()))
    for fam in (SF, "No Such Family", "Inter", "sans-serif", GSF):
        family(f"family:{fam};size:13")
    metrics("family:No Such Family;size:13")
    for size in (10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 24, 26, 28, 32):
        for st in ("", ";weight:500", ";weight:600", ";weight:700", ";italic:1"):
            f = f"family:{SF};size:{size}{st}"
            metrics(f)
            text(f, HELLO)
        advance(f"family:{SF};size:{size}", HAM)
        for st in ("weight:500", "weight:700", "weight:700;italic:1", "ls:0.5", "ls:-0.3;weight:500"):
            text(f"family:{GSF};size:{size};{st}", HELLO)
        text(f"family:{FIRA};size:{size};ls:0.5", HELLO)
        text(f"family:{SYM};size:{size};axes:FILL=1,wght=500,GRAD=0,opsz=24", "settings")
    for size in (13, 20):
        f = f"family:{SF};size:{size}"
        for st in ("ls:0.5", "ls:-0.3", "ws:3", "caps:AllUppercase", "kern:0", "feat:tnum=1"):
            text(f"{f};{st}", "AVA Hello 1111 fi")
        for w in (40, 90.5, 160):
            for wrap in ("WordWrap", "WrapAnywhere", "Wrap"):
                text(f, LONG, width=w, wrap=wrap)
            for mode in ("Left", "Middle", "Right"):
                cut(f, LONG.strip(), width=w, elide=mode)
                cut(f + ";weight:600", LONG.strip(), width=w, elide=mode)
            cut(f, LONG, width=w, wrap="WordWrap", elide="Right", max=2)
        for lh in (0.8, 1.2, 1.5):
            text(f, "Hello\nsecond\nthird", lh=lh)
        text(f, "Hello\nsecond\nthird", fixed=18.5)
        edit(f, "Hello fi AVA 12:30", hits=False)
        edit(f, "ab cd ef gh ij kl", width=40, wrap="Wrap", hits=False)
    for fam in (SF, "No Such Family", GSF, DM, FIRA):
        for w in range(100, 1000, 100):
            for it in ("", ";italic:1"):
                info(f"family:{fam};size:16;weight:{w}{it}")
    # Of an installed family Rune takes the nearest weight as CSS does, Qt the nearest number.
    for w in (100, 200, 300, 400, 500, 700, 900):
        info(f"family:Helvetica Neue;size:16;weight:{w}")
    for f in (f"family:{SF};size:13", f"family:{GSF};size:13", f"family:{GSF};size:20;weight:700;italic:1", f"family:{DM};size:30", f"family:{DM};size:30;italic:1", f"family:{FIRA};size:14;ls:0.5"):
        for t in ("Hello", "fi", "gjpqy", "Hello ", " ", " a", "a ", "jH", "Hj", "AV", "Tj ", "Hello World", "(x)", "\u00e9", "f", "two\nlines", "o\n"):
            bounds(f, t)
    # Of the fonts that stand in for others, those that Qt and Rune agree on.
    for f in (f"family:{SF};size:13", f"family:{SF};size:20", f"family:{GSF};size:13", f"family:{GSF};size:20"):
        for t in ("日本", "abc 日本", "→", "\U0001f600", "hi \U0001f600"):
            text(f, t)
if which == "pixels":
    for f in (f"family:{GSF};size:10", f"family:{GSF};size:13", f"family:{GSF};size:14;weight:500", f"family:{GSF};size:20", f"family:{GSF};size:24;weight:700",
              f"family:{SF};size:13", f"family:{SF};size:13;weight:600", f"family:{SF};size:20", f"family:{FIRA};size:13", f"family:{NOT};size:16"):
        for t in ("HI", "Hamburg 28"):
            pixels(f, t)
    for f in (f"family:{GSF};size:13;italic:1", f"family:{GSF};size:20;weight:700;italic:1"):
        pixels(f, "Hamburg 28")
    for f in (f"family:{SYM};size:16", f"family:{SYM};size:24", f"family:{SYM};size:24;axes:FILL=1,wght=700,GRAD=0,opsz=24",
              f"family:{SYM};size:18;axes:FILL=0,GRAD=-25,opsz=24,wght=400"):
        pixels(f, "settings")
    # Filled ones whose contours overlap, some turned the other way. Qt's own distance fields leave gaps there.
    for t in ("\ue3aa", "\uec0f", "mail", "home"):
        pixels(f"family:{SYM};size:22;axes:FILL=1", t, ["Native"])
sys.stdout.flush()
os._exit(0)
