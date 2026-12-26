import QtQuick
// macOS: cocoa

// Spaces in front of a line break take no room, at the end of a paragraph or of the text they do.
Item {
    width: 400; height: 300
    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 20; horizontalAlignment: Text.AlignHCenter }
    readonly property var texts: ["ab        \nxx", "ab\u00a0\u00a0\u00a0\u00a0\nxx", "        \nxx", "ab    \n", "xx\n      ", "ab      \n      \nxx     ", "\u05d0\u05d1      \nxx", "xx xx xx xx      \nab"]
    Repeater { id: r; model: parent.texts; T { required property string modelData; text: modelData } }
    Repeater { id: r2; model: parent.texts; T { required property string modelData; text: modelData; width: 60; wrapMode: Text.WordWrap } }
    Repeater { id: r3; model: parent.texts; T { required property string modelData; text: modelData; width: 40; elide: Text.ElideRight } }
    Repeater { id: r4; model: parent.texts; T { required property string modelData; text: modelData.replace(/\n/g, "<br>"); textFormat: Text.StyledText } }
    Repeater { id: r5; model: parent.texts; T { required property string modelData; text: "<p style='white-space: pre'>" + modelData.replace(/\n/g, "<br>") + "</p>"; textFormat: Text.RichText } }
    Repeater { id: r6; model: parent.texts; TextEdit { font.family: "Google Sans Flex"; font.pixelSize: 20; required property string modelData; text: modelData; textFormat: TextEdit.PlainText } }
    Repeater { id: r7; model: parent.texts; T { required property string modelData; text: modelData; width: 60; maximumLineCount: 1; wrapMode: Text.WordWrap; elide: Text.ElideRight } }
    Component.onCompleted: {
        for (let i = 0; i < texts.length; i++) {
            const l = [JSON.stringify(texts[i])]
            for (const q of [r, r2, r3, r4, r5, r6, r7]) { const t = q.itemAt(i); l.push(t.implicitWidth.toFixed(2) + "/" + t.contentWidth.toFixed(2) + "/" + t.lineCount) }
            console.log(l.join(" "))
        }
        Qt.quit()
    }
}
