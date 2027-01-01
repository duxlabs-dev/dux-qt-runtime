import QtQuick

// Who hears of a font that comes with the format or the text sets another text: that one stays.
Item {
    id: root

    function rich() { return TextEdit.RichText }
    function old() { return "<b>old</b>" }
    component Edit: TextEdit { onFontChanged: text = "x" }

    Edit { id: a; textFormat: root.rich(); font: Qt.font({ pixelSize: 31 }) }
    Edit { id: b; textFormat: TextEdit.RichText; text: root.old(); font: Qt.font({ pixelSize: 31 }) }
    Edit { id: c; textFormat: root.rich(); text: root.old(); font: Qt.font({ pixelSize: 31 }) }
    Edit { id: d; textFormat: root.rich(); text: "<b>old</b>"; font: Qt.font({ pixelSize: 31 }) }

    Edit { id: e; text: root.old(); textFormat: root.rich(); font: Qt.font({ pixelSize: 31 }) }
    Edit { id: f; textFormat: root.rich(); text: root.old(); font.pixelSize: 31; font.bold: root.visible }

    // It sets none, the same, or only another format.
    component Empty: TextEdit { onFontChanged: text = "" }
    Empty { id: g; text: root.old(); textFormat: root.rich(); font: Qt.font({ pixelSize: 31 }) }
    Empty { id: h; textFormat: TextEdit.RichText; text: root.old(); font: Qt.font({ pixelSize: 31 }) }
    component Same: TextEdit { onFontChanged: text = text }
    Same { id: i; textFormat: root.rich(); text: root.old(); font: Qt.font({ pixelSize: 31 }) }
    Same { id: j; text: root.old(); textFormat: root.rich(); font: Qt.font({ pixelSize: 31 }) }
    component Plain: TextEdit { onFontChanged: textFormat = TextEdit.PlainText }
    Plain { id: k; text: root.old(); textFormat: TextEdit.RichText; font: Qt.font({ pixelSize: 31 }) }
    Plain { id: l; textFormat: root.rich(); text: root.old(); font: Qt.font({ pixelSize: 31 }) }

    Component.onCompleted: {
        for (const edit of [a, b, c, d, e, f, g, h, i, j, k, l]) console.log(edit.length, edit.getText(0, edit.length), edit.font.pixelSize)
        Qt.quit()
    }
}
