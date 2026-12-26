// getFormattedText().
import QtQuick
import "scripts/Html.js" as Html

Item {
    width: 300
    height: 200

    TextEdit { id: t; textFormat: TextEdit.RichText; width: 300; font.pixelSize: 16 }

    Component.onCompleted: {
        const list = "<h1 align=center>one</h1><ul><li>a<li>b</ul><p align=right>end</p>"
        const items = "<ul><li>abc<li>def</ul>"
        const table = "x<table><tr><td>ab<td>cd<tr><td>ef<td>gh</table>yz"
        for (const [html, ranges] of [[list, [[0, 3], [0, 5], [1, 5], [4, 7], [5, 9], [6, 7], [1, 2], [3, 4], [2, 2], [5, 1]]],
                                      [items, [[1, 2], [1, 5], [0, 2], [3, 5]]],
                                      [table, [[0, 16], [0, 4], [3, 6], [2, 4], [3, 9], [13, 16]]]]) {
            t.text = html
            for (const [from, to] of ranges) {
                console.log("--", from, to)
                console.log(Html.body(t.getFormattedText(from, to)))
            }
        }
        t.textFormat = TextEdit.PlainText
        t.text = "a\nb <b>"
        console.log(JSON.stringify(t.getFormattedText(0, 6)))
        t.textFormat = TextEdit.MarkdownText
        t.text = "# a\n\n- b *c*\n- d"
        console.log(JSON.stringify(t.getFormattedText(0, 99)), JSON.stringify(t.getFormattedText(4, 5)))
        for (const source of ["- abc\n- def", "# abc\n\ndef", "> abc\n\n> def", "3. abc\n4. def"]) {
            t.text = source
            console.log(JSON.stringify([[1, 2], [1, 5], [0, 2]].map(r => t.getFormattedText(r[0], r[1]))))
        }
        Qt.quit()
    }
}
