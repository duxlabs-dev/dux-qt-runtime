import QtQuick

// A non-breaking space as a letter is a space like others, only the entity keeps the line together.
Item {
    component T: Text { font.family: "Google Sans Flex"; font.pixelSize: 20; textFormat: Text.StyledText }
    readonly property var texts: ["a\u00a0\u00a0\u00a0b", "a \u00a0 b", "a&nbsp;&nbsp;b", "a\u2003\u2003b", "a b", "\u00a0\u00a0a", "aaaa\u00a0bbbb", "aaaa&nbsp;bbbb", "a\u00a0<b>b</b>", "a\u3000b", "a\u2009b"]
    Repeater { id: r; model: parent.texts; T { required property string modelData; text: modelData } }
    Repeater { id: r2; model: parent.texts; T { required property string modelData; text: modelData; width: 60; wrapMode: Text.WordWrap } }
    Component.onCompleted: {
        for (let i = 0; i < texts.length; i++) {
            const l = [i]
            for (const q of [r, r2]) { const t = q.itemAt(i); l.push(t.implicitWidth.toFixed(2) + "/" + t.contentWidth.toFixed(2) + "/" + t.lineCount) }
            console.log(l.join(" "))
        }
        Qt.quit()
    }
}
