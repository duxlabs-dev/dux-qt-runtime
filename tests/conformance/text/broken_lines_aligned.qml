import QtQuick

// Lines that end in a line break: where they start, and what lineLaidOut says of them.
Item {
    width: 400; height: 300
    component T: Text {
        property var xs: []
        font.family: "Google Sans Flex"; font.pixelSize: 20; width: 300; horizontalAlignment: Text.AlignHCenter
        onLineLaidOut: line => xs.push(line.x.toFixed(2) + "+" + line.implicitWidth.toFixed(2))
    }
    component E: TextEdit {
        font.family: "Google Sans Flex"; font.pixelSize: 20; width: 300; horizontalAlignment: Text.AlignHCenter; textFormat: TextEdit.PlainText
    }
    readonly property var texts: ["   ab   \nxx\n   cd   ", "   ab   \nxxxxxxxx", "ab   \nxxxxxxxx\nab   ", "ab   ", "   ab\nxxxxxxxx\n   ab", "ab     cd"]
    Repeater { id: r; model: parent.texts; T { required property string modelData; text: modelData } }
    Repeater { id: r2; model: parent.texts; T { required property string modelData; text: modelData; wrapMode: Text.WordWrap } }
    Repeater { id: r3; model: parent.texts; T { required property string modelData; text: modelData; horizontalAlignment: Text.AlignRight } }
    Repeater { id: r4; model: parent.texts; E { required property string modelData; text: modelData } }
    Component.onCompleted: {
        for (const q of [r, r2, r3]) for (let i = 0; i < 6; i++) { const t = q.itemAt(i); console.log(JSON.stringify(t.text), t.contentWidth.toFixed(2), t.xs.join(" ")) }
        for (let i = 0; i < 6; i++) { const t = r4.itemAt(i), l = []; for (let k = 0; k <= t.length; k++) l.push(t.positionToRectangle(k).x.toFixed(1)); console.log(l.join(" ")) }
        Qt.quit()
    }
}
