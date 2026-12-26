// What HTML says of first lines, the height of lines, the space between letters and words, capitals, and names of places.
import QtQuick

Item {
    id: root
    component T: Text { width: 150; wrapMode: Text.Wrap; textFormat: Text.RichText; font { family: "Google Sans Flex"; pixelSize: 16 } }
    component E: TextEdit { width: 150; wrapMode: Text.Wrap; textFormat: Text.RichText; font { family: "Google Sans Flex"; pixelSize: 16 } }

    function body(s) {
        const from = s.indexOf("<body"), to = s.indexOf("</body>")
        return s.slice(s.indexOf("\n", from) + 1, to)
            .replace(/ margin-top:0px; margin-bottom:0px; margin-left:0px; margin-right:0px; -qt-block-indent:0;/g, "~")
            .replace(/margin-left:0px; margin-right:0px; -qt-block-indent:0;/g, "")
            .replace(/margin-top: 0px; margin-bottom: 0px; margin-left: 0px; margin-right: 0px; /g, "")
    }

    readonly property string words: "The quick brown fox jumps over the lazy dog"
    property Component text: Component { T {} }
    property Component edit: Component { E {} }

    Component.onCompleted: {
        const styles = ["text-indent:30px", "text-indent:-10px; margin-left:20px", "text-indent:30", "text-indent:300px",
            "text-indent:30px; text-align:right", "text-indent:30px; text-align:center", "text-indent:30px; text-align:justify",
            "line-height:150%", "line-height:1.5", "line-height:80%", "line-height:30px", "line-height:10px", "line-height:15pt", "line-height:normal",
            "line-height:30; -qt-line-height-type: fixed", "line-height:12; -qt-line-height-type: fixed", "line-height:30; -qt-line-height-type: minimum",
            "line-height:5; -qt-line-height-type: line-distance", "line-height:120; -qt-line-height-type: proportional",
            "letter-spacing:3px", "letter-spacing:-1px", "letter-spacing:3", "word-spacing:10px", "word-spacing:2pt"]
        for (const style of styles) {
            const html = `<p style="${style}">${words}</p>after`
            const t = text.createObject(root, { text: html }), e = edit.createObject(root, { text: html })
            console.log(style, t.implicitWidth.toFixed(2), t.contentWidth.toFixed(2), t.contentHeight, t.baselineOffset,
                "|", e.implicitWidth.toFixed(2), e.contentHeight, [0, 1, 20, 42, 45].map(i => { const r = e.positionToRectangle(i); return `${r.x.toFixed(1)},${r.y},${r.height}` }).join(" "))
            if (!style.startsWith("letter")) console.log("  ", body(e.text))
        }
        const texts = [
            '<div style="line-height:200%; text-indent:9px"><p>a</p><p style="line-height:100%">b</p>c</div>d',
            '<div style="text-indent:20px">x<p>a</p></div>c', '<ul style="line-height:200%"><li>a</li><li style="text-indent:7px">b</li></ul>',
            '<table><tr><td style="line-height:150%">a</td><td>b</td></tr></table>', '<span style="line-height:200%;text-indent:20px">a</span>',
            '<h1 style="line-height:30px;text-indent:5px">a</h1>',
            'a<span style="word-spacing:3px">b c</span><span style="text-transform:uppercase">aB</span><span style="text-transform:lowercase">aB</span>',
            'x<a name="n">ab</a>b', 'x<a name="n"></a>b', 'x<a name="n" href="u">a</a>b', '<a name="n"><b>b</b></a>', '<p id="q">b c</p><span id="r">x</span>',
            '<a name="n"></a><p>t</p>', '<a name="n"><img src="images/red.png">x</a>', 'ab<a name="n"></a>']
        for (const html of texts) {
            const e = edit.createObject(root, { text: html })
            console.log(html, e.implicitWidth.toFixed(2), e.contentHeight, "\n", body(e.text))
        }
        const e = edit.createObject(root, { text: 'one <a name="n"></a>two three<p style="line-height:200%; text-indent:9px">x</p>' })
        console.log(body(e.getFormattedText(0, 7))); e.insert(2, "zz"); console.log(body(e.text)); e.remove(5, 9); console.log(body(e.text)); e.undo(); console.log(body(e.text))
        Qt.quit()
    }
}
