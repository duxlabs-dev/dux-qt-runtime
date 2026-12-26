// Where the letters of formatted text are.
import QtQuick

Item {
    width: 300
    height: 400

    component T: TextEdit {
        textFormat: TextEdit.RichText
        font { family: "Google Sans Flex"; pixelSize: 16 }
    }
    T { id: t }
    T { id: w; width: 120; wrapMode: TextEdit.Wrap; textMargin: 3; leftPadding: 5 }

    function r(x) { return Math.round(x * 1000) / 1000 }
    function rect(q) { return [r(q.x), r(q.y), r(q.width), r(q.height)].join(",") }

    Component.onCompleted: {
        for (const e of [t, w])
            for (const html of [
                "plain", "a <b>bold</b> word and <big>big</big> ones too", "<p>one</p><p>two</p>",
                "<h1>head</h1><p>text</p>", "<ul><li>a<li>b<ul><li>c</ul></ul>end", "<ol><li>a<li>b</ol>",
                "<p align=right>right</p><p align=center>mid</p>", "x<table border=1 cellpadding=3><tr><td>ab<td>cd e<tr><td>ef<td>gh</table>yz",
                "a<hr>b", "x<sup>2</sup> <a href='u'>link</a>",
            ]) {
                e.text = html
                console.log(JSON.stringify(html), r(e.implicitWidth), r(e.implicitHeight), r(e.contentWidth), r(e.contentHeight), e.lineCount, r(e.baselineOffset))
                const all = []
                for (let i = 0; i <= e.length; i++)
                    all.push(rect(e.positionToRectangle(i)))
                console.log(all.join(" "))
                const hits = []
                let last = -1
                for (let i = 0; i <= e.length; i++) {
                    const q = e.positionToRectangle(i), y = q.y + q.height / 2
                    if (y !== last)
                        hits.push([0, 13, 40, 90, 200].map(x => e.positionAt(x, y)).join(","))
                    last = y
                }
                console.log(hits.join(" "), e.positionAt(5, e.contentHeight + 5))
            }
        w.text = "x<sup>2</sup> <a href='u'>link</a> <a href='v'>other one</a>"
        console.log([0, 30, 42, 70, 110].map(x => JSON.stringify([w.linkAt(x, 10), w.linkAt(x, 35)])).join(" "))
        Qt.quit()
    }
}
