// What a TextEdit makes of HTML, and how `text` writes it.
import QtQuick
import "scripts/Html.js" as Html

Item {
    width: 300
    height: 200

    TextEdit { id: t; textFormat: TextEdit.RichText; font.pixelSize: 16 }

    Component.onCompleted: {
        const head = t.text.slice(0, t.text.indexOf("<body"))
        console.log(JSON.stringify(head))
        for (const html of [
            "<h1>one</h1><h3>three</h3><h6>six</h6>",
            "a<sup>b</sup><sub>c</sub> <big>d</big><small>e</small> <font size=5>f</font><font size=1 color=red face='Arial, X'>g</font>",
            "<ul><li>a<li>b<ul><li>c</ul></ul><ol type=a start=3><li>x</ol>after",
            "<ul type=square><li>s</ul><ul type=circle><li>s</ul><ol type=I><li>s</ol>",
            "<pre>a  b\n c</pre>",
            "<blockquote>q</blockquote>",
            "<hr>x",
            "x<br>y",
            "x<br><br>",
            "a &lt; b &amp; \"q\" &nbsp;z  k",
            "<span style='background-color:#80ff0000; color:rgba(1,2,3,0.5); font-size:20px'>x</span><span style='font-size:15pt'>y</span>",
            "<s>a</s><u>b</u><span style='text-decoration:overline'>c</span><span style='text-decoration:underline line-through'>d</span>",
            "<center>c</center><div align=right>r</div><p align=justify>j</p>",
            "<p style='margin-left:10px; margin-right:7px; margin-top:3px'>m</p><p></p><p>&nbsp;</p>",
            "<b>b<i>bi</i></b><b><u>q</u></b>",
            "<p>a</p><p>b</p>tail",
            "<table align=center style='border-collapse:collapse' width=100><tr><td valign=middle style='padding:4px'>a</table>z",
            "<dl><dt>a<dd>b</dl>",
            "<p style='white-space:pre-wrap'> a  b </p>",
            "<p style='white-space:pre-wrap'>a\nb</p>",
            "<span style='white-space:pre-wrap'>a  b\nc</span>",
            "<html><head><meta name=\"qrichtext\" content=\"1\" /><style type=\"text/css\">\np, li { white-space: pre-wrap; }\n</style></head><body>\n<p> a  b </p>\n<ul><li>x  y\n<ul><li>z</li></ul></li></ul></body></html>",
            "<p style='white-space:pre'>a  b\nc</p>",
            "<p style='-qt-paragraph-type:empty'><br /></p><p>x</p>",
            "<!--StartFragment--><b>a</b> <!--EndFragment-->",
            "<ul><li class=checked>a<li class=unchecked>b</ul>",
            "x<table><tr><td></td><td>b</td></tr></table>y",
            "<table><tr><td><table><tr><td>in</table></table>",
            "<p align=left>x</p>",
            "<a href=u>l<b>k</b></a>",
            "<sup><font color=red style='background-color:blue'>x</font></sup>",
            "<ul><li>a</li></ul><p>p</p><ul><li>b</li></ul>",
            "<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>",
        ]) {
            t.text = html
            console.log("IN", JSON.stringify(html), t.length, JSON.stringify(t.getText(0, 99)))
            console.log(Html.body(t.text))
        }
        Qt.quit()
    }
}
