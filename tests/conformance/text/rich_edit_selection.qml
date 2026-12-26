// cursorSelection, in rich and in plain text.
import QtQuick
import "scripts/Html.js" as Html

Item {
    width: 300
    height: 200

    TextEdit { id: t; textFormat: TextEdit.RichText; width: 300; font { family: "Google Sans Flex"; pixelSize: 16 } }
    TextEdit { id: p; width: 300; font { family: "Google Sans Flex"; pixelSize: 16 } text: "plain text\nsecond"; onTextChanged: console.log("p text changed") }

    function show(what) { console.log("--", what, t.cursorPosition, t.length, t.canUndo); console.log(Html.body(t.text)) }
    function told(e) {
        const s = e.cursorSelection
        return [JSON.stringify(s.text), s.color, s.alignment, s.font.family, s.font.pixelSize, s.font.bold, s.font.italic, s.font.underline].join(" ")
    }

    Component.onCompleted: {
        console.log(p.cursorSelection === p.cursorSelection)
        t.text = "Hello <b>bold</b> <font color=red size=5>red</font><p align=center>right <a href=x>link</a></p>"
        for (const r of [[0, 0], [3, 3], [6, 6], [7, 7], [10, 10], [6, 10], [0, 8], [8, 0], [12, 14], [15, 20], [12, 22], [24, 24]]) {
            t.select(r[0], r[1])
            console.log("at", r, told(t))
        }
        t.select(0, 6); t.cursorSelection.font.italic = true; show("italic"); console.log(told(t)); t.undo()
        t.cursorPosition = 7; t.cursorSelection.color = "green"; show("green")
        t.cursorSelection.alignment = Qt.AlignHCenter; show("center"); console.log(told(t))
        t.cursorSelection.font = Qt.font({ family: "Arial", pixelSize: 30 }); show("font")
        t.cursorPosition = 6
        t.cursorSelection.text = "zz"; show("text")
        t.cursorSelection.text = "<i>zz</i>"; show("no markup")
        t.select(0, 0); t.cursorSelection.color = "blue"; t.insert(0, "new"); show("inserted")
        t.text = "<p>one two</p>"
        t.cursorPosition = 5; t.cursorSelection.font.bold = true; show("word"); console.log(told(t), t.selectionStart)
        t.cursorPosition = 3; t.cursorSelection.color = "red"; show("word's end")
        t.text = "<p>a&nbsp;&nbsp; - b</p>"; t.cursorPosition = 3; t.cursorSelection.color = "red"; show("no word")

        console.log(told(p)); p.select(2, 5); console.log(told(p))
        p.cursorSelection.font.bold = true; console.log(told(p), p.canUndo, JSON.stringify(p.text))
        p.cursorSelection.color = "red"; console.log(told(p))
        p.cursorSelection.text = "Q\nR"; console.log(told(p), JSON.stringify(p.text))
        p.undo(); p.undo(); p.undo(); console.log(told(p), JSON.stringify(p.text), p.canUndo)
        Qt.quit()
    }
}
