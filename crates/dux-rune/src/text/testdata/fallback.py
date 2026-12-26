"""Paired Linux font probe. Pass the release dux-rune unit test binary as argv[1]."""
import os
import statistics
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

google = Path(os.environ["DUX_TEST_FONTS"]) / "google-sans-flex/GoogleSansFlex.ttf"
mono = google.parents[1] / "nerd-fonts/FiraCodeNerdFont-Regular.ttf"
cases = {
    "ar_EG": ["الأماكن", "الأخيرة", "السَّلَامُ", "A العربية 12. B", "أب.ج", (600, "الأماكن"), ("mono", "10 ص"), ("mono","الأماكن")],
    "he_IL": ["שלום", "A שלום 12."],
    "hi_IN": ["नमस्ते", "हिन्दी.123", "न A"],
    "th_TH": ["ไทย", "ไทย.123"],
    "ja_JP": ["日本語", "漢字かな", ("mono", "日本語"), "骨.12", (700, "骨"), "（", "漢字、かな。"],
    "zh_CN": ["日本語", "你好", "你好，世界！", "骨.12", (700, "骨")],
    "ko_KR": ["日本語", "한국어", "骨.12", (700, "骨")],
    "en_US": ["😀", "😀.txt", "😀...", "😀 A", "😀,1.2", "♥︎", "♥️", "⌚︎", "⌚️", "☀", "☞∫∞", "A日本語 😀.txt"],
}


def fingerprint(table):
    h = 0
    for b in table:
        h = (h * 31 + b) & 0xffffffff
    return str(h)


def catalog():
    names = {}
    fonts = subprocess.check_output(["fc-list", "-f", "%{file}\\n"], text=True)
    for path in sorted(set(fonts.splitlines()) | {str(google),str(mono)}):
        data = Path(path).read_bytes()
        if data[:4] == b"ttcf":
            n, = struct.unpack_from(">I", data, 8)
            faces = struct.unpack_from(f">{n}I", data, 12)
        elif data[:4] in (b"OTTO", b"true", b"\0\1\0\0"):
            faces = [0]
        else:
            continue
        for i, base in enumerate(faces):
            count, = struct.unpack_from(">H", data, base+4)
            for j in range(count):
                tag, _, pos, size = struct.unpack_from(">4sIII", data, base+12+j*16)
                if tag == b"name":
                    label = Path(path).name + (f"#{i}" if len(faces)>1 else "")
                    names.setdefault(fingerprint(data[pos:pos+size]), set()).add(label)
    return names


def qt():
    from PySide6.QtGui import QGuiApplication, QFontDatabase, QFont, QTextLayout
    from PySide6.QtCore import qVersion
    app = QGuiApplication([])
    assert qVersion() == "6.12.1"
    assert QFontDatabase.addApplicationFont(str(google)) >= 0
    assert QFontDatabase.addApplicationFont(str(mono)) >= 0
    for line in Path(os.environ["PROBE"]).read_text().splitlines():
        w, s = line.split("\t")
        font = QFont("FiraCode Nerd Font" if w=="mono" else os.getenv("PROBE_FAMILY", "Google Sans Flex"))
        font.setPixelSize(11 if w=="mono" else 14)
        if w!="mono":
            font.setWeight(QFont.Weight(int(w)))
        t = QTextLayout(s, font)
        t.beginLayout()
        l = t.createLine()
        t.endLayout()
        runs = sorted(l.glyphRuns(), key=lambda r: min(p.x() for p in r.positions()))
        files = [fingerprint(bytes(r.rawFont().fontTable("name"))) for r in runs
                 if any(not r.rawFont().boundingRect(g).isEmpty() for g in r.glyphIndexes())]
        print(",".join(dict.fromkeys(files)), l.ascent(), l.descent(), l.height(), l.horizontalAdvance(), sep="\t")


def compare(test):
    names = catalog()
    def label(ids):
        return " + ".join("/".join(sorted(names[i])) for i in sorted(set(ids.split(",")),key=lambda i:sorted(names[i])))

    print("| Locale | Text | Qt file | Rune file | Qt A/D/H | Rune A/D/H | Qt / Rune advance |")
    print("|---|---|---|---|---|---|---|")
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "cases"
        for locale, strings in cases.items():
            seq = [x if isinstance(x,tuple) else (400,x) for x in strings]
            path.write_text("".join(f"{w}\t{s}\n" for w,s in seq))
            env = dict(os.environ, PROBE=str(path), QT_QPA_PLATFORM="offscreen", LC_ALL=locale+".UTF-8")
            oracle = subprocess.check_output([sys.executable, __file__, "qt"], env=env, text=True).splitlines()
            runs, indexes = [], []
            for _ in range(5):
                result = subprocess.check_output([test,"probe_fallback","--ignored","--nocapture"], env=env, text=True)
                rune = [r[4:] for r in result.splitlines() if r.startswith("RUN\t")]
                indexes.append(int(result.split("INDEX\t")[-1].splitlines()[0])/1e6)
                runs.append(int(rune[0].split("\t")[-1])/1e6)
            print(locale, statistics.median(runs), statistics.median(indexes), [r for r in result.splitlines() if r.startswith("PREFER")], file=sys.stderr)
            for (w,s), a, b in zip(seq,oracle,rune,strict=True):
                q, r = a.split("\t"), b.split("\t")
                weight = f" ({w})" if w!=400 else ""
                def metrics(row):
                    return "/".join(f"{float(v):.3f}" for v in row[1:4])
                print(f"| {locale} | `{s}`{weight} | {label(q[0])} | {label(r[0])} | {metrics(q)} | {metrics(r)} | {float(q[4]):.3f} / {float(r[4]):.3f} |")


if __name__ == "__main__":
    qt() if sys.argv[1] == "qt" else compare(sys.argv[1])
