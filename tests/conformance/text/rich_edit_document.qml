// textDocument: loading files, what is modified, and what goes wrong.
import QtQuick

Item {
    function body(s) {
        const from = s.indexOf("<body"), to = s.indexOf("</body>")
        return from < 0 ? s : s.slice(s.indexOf("\n", from) + 1, to)
            .replace(/ margin-top:0px; margin-bottom:0px; margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;/g, "~")
            .replace(/margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;/g, "")
            .replace(/margin-top: 0px; margin-bottom: 0px; margin-left: 0px; margin-right: 0px; /g, "")
    }

    property Component edit: Component { TextEdit { font.pixelSize: 16 } }

    Component.onCompleted: {
        for (const format of [TextEdit.PlainText, TextEdit.RichText, TextEdit.AutoText])
            for (const name of ["a.html", "a.md", "a.txt", "none.html"]) {
                const t = edit.createObject(null, { textFormat: format }), d = t.textDocument
                console.log(d === t.textDocument, d.source, d.status, d.modified, JSON.stringify(d.errorString))
                d.source = Qt.resolvedUrl("rich_edit_document/" + name)
                console.log(format, name, t.textFormat, d.status, JSON.stringify(d.errorString), JSON.stringify(t.getText(0, 99)), d.modified)
                t.insert(0, "Z")
                console.log(d.modified, d.status)
                t.undo()
                console.log(d.modified)
            }
        const t = edit.createObject(null, {}), d = t.textDocument
        d.statusChanged.connect(() => console.log("status changed", d.status))
        d.saveAs("file:///nodir/x")
        console.log(d.status, d.errorString)
        t.text = "abc"; console.log(d.modified)
        d.modifiedChanged.connect(() => console.log("modified changed", d.modified))
        t.insert(0, "x"); console.log(d.modified)
        t.undo(); console.log(d.modified)
        d.modified = true; console.log(d.modified)
        d.modified = false; console.log(d.modified)
        console.log(TextDocument.Null, TextDocument.Loading, TextDocument.Loaded, TextDocument.Saving, TextDocument.Saved,
                    TextDocument.ReadError, TextDocument.WriteError, TextDocument.NonLocalFileError)
        Qt.quit()
    }
}
