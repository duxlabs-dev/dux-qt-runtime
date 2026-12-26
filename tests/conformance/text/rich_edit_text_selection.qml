// A TextSelection of one's own on formatted text, and its way through a table.
import QtQuick

Item {
    TextEdit {
        id: t
        width: 400
        textFormat: TextEdit.RichText
        font { family: "Google Sans Flex"; pixelSize: 16 }
        text: "one <b>two</b> <font color=red>red</font><p align=center>mid</p>"
            + "<table><tr><td>a</td><td>bb</td></tr><tr><td>c</td><td>dd</td></tr></table><p>end</p>"
    }
    TextSelection { id: s; document: t.textDocument }

    function show(n) {
        console.log(n, s.selectionStart, s.selectionEnd, JSON.stringify(s.text), s.color, s.alignment, s.font.bold, s.font.pixelSize)
    }

    Component.onCompleted: {
        show("at first")
        for (const r of [[0, 2], [4, 6], [5, 9], [8, 10], [13, 14]]) {
            s.selectionStart = r[0]; s.selectionEnd = r[1]
            show(r)
        }
        s.selectionStart = 0; s.selectionEnd = 3
        s.color = "blue"; show("blue")
        s.font.italic = true; show("italic " + s.font.italic)
        s.alignment = Qt.AlignRight; show("right")
        s.text = "1"; show("text")
        console.log(t.cursorPosition, t.selectionStart, t.cursorSelection.color, JSON.stringify(t.getText(0, 99)))
        t.undo(); t.undo(); show("undone")
        for (const at of [4, 15, 17, 20, 22, 25, 27])
            for (const move of ["NextCell", "PreviousCell", "NextRow", "PreviousRow", "StartOfBlock", "EndOfBlock"]) {
                s.selectionStart = 0; s.selectionEnd = 0; s.selectionStart = at; s.selectionEnd = at
                show(at + " " + move + " " + s.moveSelectionEnd(TextSelection[move]))
            }
        // Into a table and across its cells.
        for (const r of [[0, 15], [0, 18], [2, 22], [15, 16], [15, 18], [18, 20], [16, 20], [20, 28], [15, 26], [25, 26]]) {
            s.selectionStart = 0; s.selectionEnd = 0; s.selectionStart = r[0]; s.selectionEnd = r[1]
            show(r)
            t.select(r[0], r[1]); console.log("  own", t.selectionStart, t.selectionEnd, t.cursorPosition, JSON.stringify(t.selectedText))
            t.select(r[1], r[0]); console.log("  back", t.selectionStart, t.selectionEnd, t.cursorPosition)
        }
        Qt.quit()
    }
}
