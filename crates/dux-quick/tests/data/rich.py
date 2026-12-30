"""What QTextDocument makes of rich text and Markdown: python rich.py > rich.txt

D format source: a document, at 13 px and 120 px wide.
B text | top bottom left right margin, text indent, indent, alignment, preformatted | list mark | y height x of the first line
F text | size weight italic underline strikeout overline fixed | colour | background | link | above or below
Of a block's fragments only those that aren't plain are listed."""
import glob, os, sys
os.environ["QT_QPA_PLATFORM"] = "offscreen"
from PySide6.QtCore import Qt, qVersion
from PySide6.QtGui import QFont, QFontDatabase, QGuiApplication, QTextCharFormat, QTextDocument
app = QGuiApplication([])
here = os.path.dirname(os.path.abspath(__file__))
for f in sorted(glob.glob(here + "/../../../../tests/conformance/fonts/*.ttf")):
    QFontDatabase.addApplicationFont(f)

def esc(s): return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t").replace("\u2028", "\\l").replace("\u00a0", "\\s")
def num(*v): return " ".join(format(round(float(x), 2), ".10g") for x in v)
def color(b): return "-" if b.style() == Qt.BrushStyle.NoBrush else b.color().name(b.color().NameFormat.HexArgb)

def doc(fmt, source):
    d = QTextDocument()
    f = QFont("Google Sans Flex"); f.setPixelSize(13)
    d.setDefaultFont(f)
    d.setDocumentMargin(0)
    d.setHtml(source) if fmt == "html" else d.setMarkdown(source)
    d.setTextWidth(120)
    print("D", fmt, esc(source), sep="\t")
    b = d.begin()
    while b.isValid():
        o, l = b.blockFormat(), b.textList()
        mark = "-"
        if l:
            s = l.format().style().value
            mark = {-1: "disc", -2: "circle", -3: "square"}.get(s) or l.itemText(b)
            if o.marker() != o.MarkerType.NoMarker: mark = str(o.marker()).split(".")[-1].lower()
        r = d.documentLayout().blockBoundingRect(b)
        x = b.layout().position().x() + (b.layout().lineAt(0).x() if b.layout().lineCount() else 0)
        indent = o.indent() + (l.format().indent() if l else 0)
        align = {1: "left", 2: "right", 4: "center", 8: "justify"}.get(int(o.alignment().value) & 15, "-")
        print("B", esc(b.text()), num(o.topMargin(), o.bottomMargin(), o.leftMargin(), o.rightMargin(), o.textIndent(), indent) + " " + align + " " + str(int(o.nonBreakableLines())), mark, num(r.y(), r.height(), x), sep="\t")
        it = b.begin()
        while not it.atEnd():
            t = it.fragment(); c = t.charFormat(); f = c.font()
            size = f.pixelSize() if f.pixelSize() > 0 else f.pointSizeF() / .75
            adjust = c.property(QTextCharFormat.Property.FontSizeAdjustment)
            if adjust is not None: size = 13 * [.7, .8, 1, 1.2, 1.5, 2, 2.4][adjust + 2]
            v = c.verticalAlignment()
            rise = {QTextCharFormat.VerticalAlignment.AlignSuperScript: "super", QTextCharFormat.VerticalAlignment.AlignSubScript: "sub"}.get(v, "-")
            row = [num(size, f.weight(), f.italic(), c.fontUnderline(), f.strikeOut(), f.overline(), c.fontFixedPitch()), color(c.foreground()), color(c.background()), esc(c.anchorHref()) or "-", rise]
            if row != ["13 400 0 0 0 0 0", "-", "-", "-", "-"]:
                print("F", esc(t.text()), *row, sep="\t")
            it += 1
        b = b.next()

HTML = r"""plain
one <b>two</b> <i>three</i> <u>u</u> <s>s</s> <strong>st</strong> <em>em</em> <del>d</del> <strike>k</strike>
<p>one</p><p>two</p>
<p>one</p>two<p>three</p>
a<br/>b<br><br>c
<p>a<br></p>b
a<br>
<br>a
<h1>A</h1>text<h2>B</h2><h3>C</h3><h4>D</h4><h5>E</h5><h6>F</h6>
<ul><li>one</li><li>two</li></ul>
before<ul><li>one</li><li>two</li></ul>after
<p>before</p><ol><li>one</li><li>two</li></ol><p>after</p>
<ul><li>a<ul><li>b</li><li>c</li></ul></li><li>d</li></ul>
<ul><li>a</li><ul><li>b<ul><li>c</li></ul></li></ul></ul>x
<ol type="a"><li>x</li><li>y</li></ol><ol type="I"><li>x</li></ol><ul type="square"><li>x</li></ul>
<ol start="4"><li>x</li><li>y</li></ol>
<ol type="i" start="4999"><li>x</li><li>y</li></ol><ol type="I" start="9999999999999"><li>x</li></ol>
<ul><li><p>one</p></li><li><p>two</p><p>three</p></li></ul>
<ul><li></li><li>x</li></ul>
<a href="x">link</a> after
<a href="x?a=1&amp;b" style="text-decoration:none; color:#ff0000;">link</a> after
<a name="x">anchor</a>
<span style="color:red">c</span><span style="font-weight:bold">b</span><span style="font-weight:600">w</span><span style="font-style:italic">i</span>
<span style="font-size:22px">px</span><span style="font-size:15pt">pt</span><span style="font-size:large">l</span><span style="font-size:x-small">s</span>
<span style="text-decoration:underline">u</span><span style="text-decoration:line-through">s</span><span style="background-color:#ffff00">bg</span>
<span style="font-family:'DM Serif Display'">f</span><font face="DM Serif Display">g</font>
<font color="#00ff00" size="5">big</font><font size="+1">p</font><font size="1">s</font><font size=2>two</font>
<div>a</div><div>b</div>
<div>a<div>b</div>c</div>
<div><p>a</p></div><div>b</div>
  a   b  
<b> a </b> b
a<b> b </b>c
<p> a </p> <p> b </p>
<p></p>
a<p></p>b
<p>&nbsp;</p>x
<pre>a  b\nc</pre>
x<pre>a\n</pre>y
<code>a</code> <tt>b</tt> <kbd>c</kbd>
a<hr>b
<hr>
<blockquote>q</blockquote>
a<blockquote>q<p>r</p></blockquote>b
<center>c</center><p align="right">r</p><p style="text-align:center">s</p><div align="center">d</div>
x<sup>2</sup><sub>3</sub>
<big>b</big><small>s</small>
&lt;tag&gt; &amp; &quot;q&quot; &copy; &hellip; &#65; &unknown; &euro; AT&T a & b
a<!-- c -->b
<foo>x</foo><script>no</script><style>p{color:red}</style>y
<html><head><title>t</title></head><body>x</body></html>
<p style="margin-top:0px;margin-bottom:5px;margin-left:10px">a</p><p style="margin:2px">b</p>
<dl><dt>t</dt><dd>d</dd></dl>
<b>unclosed <i>both</b> x</i> y
<p>one<p>two
<li>x</li>
<h1>a <a href="u">b</a></h1>
a\nb
a&#10;b
<a href="x"><b>l</b></a>
<b>x<p>y</p></b>z
<p>The quick brown fox jumps over</p><p>the lazy dog</p>
<ul><li>The quick brown fox jumps over</li></ul>
<span>a</span> <span>b</span>
<p>a</p>\n\n<p>b</p>
<br/><p>x</p>
<u>a <a href="q" style="text-decoration:none">b</a></u>
<table><tr><td>a</td><td>b</td></tr></table>
<span style="color:rgb(255, 0, 0)">r</span><span style="color:rgba(0,0,255,0.5)">a</span><span style="COLOR:Blue">b</span>
<p style="line-height:150%">x</p>
<img src="x.png" width="20" height="10">y""".split("\n")
MARKDOWN = [
    "plain", "one **two** *three* _four_ __five__ ***six*** ~~seven~~", "one\n\ntwo", "one\ntwo", "one  \ntwo", "one\\\ntwo",
    "# A\ntext\n## B\n### C\n#### D\n##### E\n###### F", "Head\n===\ntext\n\nSub\n---\nx", "- one\n- two", "before\n- one\n- two\n\nafter",
    "* a\n  * b\n    * c\n* d", "1. one\n2. two", "3) x\n4) y", "- a\n\n- b", "`code` x", "a ``b`c`` d", "[link](http://x) after", "[t](x \"title\")",
    "<http://a.b> x", "http://a.b x", "http://localhost:8080 and https://kde.org", "xhttp://a.b http://c.d", "![alt](x.png)", "![`x`](x.png)", "> quote", "> a\n> b\n\nc", "```\na\nb\n```", "```rust\nlet a;\n```\nx", "    code\n    b",
    "a\n\n---\n\nb", "a \\* b \\_ c", "2 * 3 * 4", "a_b_c", "a * b", "**a *b* c**", "&amp; &lt; &copy;", "- [ ] a\n- [x] b", "a <b>x</b> c", "<b>x</b>",
    "# **a** b", "- a\n  b", "- a\nb", "1. a\n   - b\n2. c", "a\n\n\n\nb", "", "[a][b]\n\n[b]: http://c", "**a**b", "~a~", "a\tb", "The quick brown fox jumps over\n\nthe lazy dog",
    "|a|b|\n|-|-|\n|1|2|"]
print(f"# Qt {qVersion()}, offscreen. Written by rich.py")
for s in HTML: doc("html", s.replace("\\n", "\n"))
for s in MARKDOWN: doc("md", s)
sys.stdout.flush()
os._exit(0)
